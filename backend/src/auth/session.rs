//! Login sessions in Redis.
//!
//! A session is a hash, `auth:session:<id>`, holding the user it belongs to
//! and the hash of the refresh secret. Each user also has an ordered set,
//! `auth:user_sessions:<user id>`, of their session ids: it enforces the
//! limit on simultaneous sessions, and it is how a password change or a
//! disabled account finds every session to end.
//!
//! Every live session is named once more in `auth:sessions`, ordered by when
//! it was opened: it is what the list of who is signed in is read from, page
//! by page, instead of walking the whole keyspace. A session never outlives
//! it. A name whose session has run out stays there until the next listing,
//! which drops it.
//!
//! The refresh cookie is `<session id>.<secret>`. The secret itself is never
//! stored, only its SHA-256: someone who can read Redis still cannot present
//! a valid cookie.
//!
//! Every multi-key operation is a small Lua script, so it cannot be observed
//! half-done. The scripts address keys by computed name, which a single
//! Redis instance allows and Redis Cluster would not.

use std::{collections::HashMap, sync::LazyLock, time::Duration};

use redis::{Script, aio::ConnectionManager};
use sha2::{Digest, Sha256};

use crate::{
    auth::domain::ClientInfo,
    error::AppError,
    shared::{pagination::PageRequest, random},
    state::AppState,
};

const SESSION_PREFIX: &str = "auth:session:";
const USER_SESSIONS_PREFIX: &str = "auth:user_sessions:";
const SESSIONS_OF_EVERYONE: &str = "auth:sessions";

/// How the scripts report what they did.
const STATUS_ROTATED: &str = "rotated";
const STATUS_REUSED: &str = "reused";
const STATUS_MISMATCH: &str = "mismatch";

static CREATE: LazyLock<Script> = LazyLock::new(|| {
    Script::new(
        r#"
        local max = tonumber(ARGV[2])
        while redis.call('ZCARD', KEYS[2]) >= max do
            local oldest = redis.call('ZRANGE', KEYS[2], 0, 0)[1]
            if not oldest then break end
            redis.call('DEL', ARGV[1] .. oldest)
            redis.call('ZREM', KEYS[2], oldest)
            redis.call('ZREM', KEYS[3], oldest)
        end
        redis.call('HSET', KEYS[1],
            'user_id', ARGV[3], 'username', ARGV[4], 'secret_hash', ARGV[5],
            'created_at', ARGV[6], 'last_seen_at', ARGV[6],
            'must_change_password', ARGV[7], 'ip', ARGV[8], 'user_agent', ARGV[9])
        redis.call('EXPIRE', KEYS[1], ARGV[10])
        redis.call('ZADD', KEYS[2], ARGV[6], ARGV[11])
        redis.call('EXPIRE', KEYS[2], ARGV[10])
        redis.call('ZADD', KEYS[3], ARGV[6], ARGV[11])
        redis.call('EXPIRE', KEYS[3], ARGV[10])
        return 1
        "#,
    )
});

static ROTATE: LazyLock<Script> = LazyLock::new(|| {
    Script::new(
        r#"
        if redis.call('EXISTS', KEYS[1]) == 0 then return 'missing' end
        local current = redis.call('HGET', KEYS[1], 'secret_hash')
        if current == ARGV[1] then
            redis.call('HSET', KEYS[1],
                'previous_hash', current, 'secret_hash', ARGV[2],
                'last_seen_at', ARGV[3], 'ip', ARGV[4], 'user_agent', ARGV[5])
            redis.call('EXPIRE', KEYS[1], ARGV[6])
            redis.call('ZADD', KEYS[2], ARGV[8], ARGV[7])
            redis.call('EXPIRE', KEYS[2], ARGV[6])
            redis.call('ZADD', KEYS[3], ARGV[8], ARGV[7])
            redis.call('EXPIRE', KEYS[3], ARGV[6])
            return 'rotated'
        end
        if redis.call('HGET', KEYS[1], 'previous_hash') == ARGV[1] then
            redis.call('DEL', KEYS[1])
            redis.call('ZREM', KEYS[2], ARGV[7])
            redis.call('ZREM', KEYS[3], ARGV[7])
            return 'reused'
        end
        return 'mismatch'
        "#,
    )
});

static REVOKE: LazyLock<Script> = LazyLock::new(|| {
    // Only the session's owner may end it: ARGV[3] is the user the caller
    // claims to be.
    Script::new(
        r#"
        local owner = redis.call('HGET', KEYS[1], 'user_id')
        if not owner or owner ~= ARGV[3] then return 0 end
        redis.call('DEL', KEYS[1])
        redis.call('ZREM', ARGV[1] .. 'auth:user_sessions:' .. owner, ARGV[2])
        redis.call('ZREM', KEYS[2], ARGV[2])
        return 1
        "#,
    )
});

static REVOKE_ALL_EXCEPT: LazyLock<Script> = LazyLock::new(|| {
    Script::new(
        r#"
        local kept = 0
        local ids = redis.call('ZRANGE', KEYS[1], 0, -1)
        for _, id in ipairs(ids) do
            if id == ARGV[2] and redis.call('EXISTS', ARGV[1] .. id) == 1 then
                kept = 1
            else
                redis.call('DEL', ARGV[1] .. id)
                redis.call('ZREM', KEYS[1], id)
                redis.call('ZREM', KEYS[2], id)
            end
        end
        return kept
        "#,
    )
});

static REVOKE_ALL: LazyLock<Script> = LazyLock::new(|| {
    Script::new(
        r#"
        local ids = redis.call('ZRANGE', KEYS[1], 0, -1)
        for _, id in ipairs(ids) do
            redis.call('DEL', ARGV[1] .. id)
            redis.call('ZREM', KEYS[2], id)
        end
        redis.call('DEL', KEYS[1])
        return #ids
        "#,
    )
});

static EVICT: LazyLock<Script> = LazyLock::new(|| {
    // Whoever the session belongs to: what an administrator does.
    Script::new(
        r#"
        local owner = redis.call('HGET', KEYS[1], 'user_id')
        if not owner then return 0 end
        redis.call('DEL', KEYS[1])
        redis.call('ZREM', ARGV[1] .. 'auth:user_sessions:' .. owner, ARGV[2])
        redis.call('ZREM', KEYS[2], ARGV[2])
        return 1
        "#,
    )
});

static LIST: LazyLock<Script> = LazyLock::new(|| {
    // KEYS[1] is the set to read. ARGV[1] is the key prefix of a session,
    // ARGV[2] how many to skip and ARGV[3] how many to take.
    //
    // A name is kept only while its session is: the set is swept as it is
    // read, so that `total` counts sessions and not names. What comes back
    // holds no hash of any secret: the list has no use for one.
    Script::new(
        r#"
        local named = redis.call('ZRANGE', KEYS[1], 0, -1)
        local live = {}
        for _, id in ipairs(named) do
            if redis.call('EXISTS', ARGV[1] .. id) == 1 then
                table.insert(live, id)
            else
                redis.call('ZREM', KEYS[1], id)
            end
        end
        local total = #live
        local page = {}
        local newest = total - tonumber(ARGV[2])
        local oldest = math.max(newest - tonumber(ARGV[3]) + 1, 1)
        for index = newest, oldest, -1 do
            local id = live[index]
            local fields = redis.call('HGETALL', ARGV[1] .. id)
            local kept = {}
            for i = 1, #fields, 2 do
                local name = fields[i]
                if name ~= 'secret_hash' and name ~= 'previous_hash' then
                    table.insert(kept, name)
                    table.insert(kept, fields[i + 1])
                end
            end
            table.insert(kept, 'id')
            table.insert(kept, id)
            table.insert(page, kept)
        end
        return {total, page}
        "#,
    )
});

static TOUCH: LazyLock<Script> = LazyLock::new(|| {
    // HSET alone would bring an expired session back, without a TTL.
    Script::new(
        r#"
        if redis.call('EXISTS', KEYS[1]) == 1 then
            return redis.call('HSET', KEYS[1], 'last_seen_at', ARGV[1])
        end
        return 0
        "#,
    )
});

static PASSWORD_CHANGED: LazyLock<Script> = LazyLock::new(|| {
    Script::new(
        r#"
        if redis.call('EXISTS', KEYS[1]) == 1 then
            redis.call('HSET', KEYS[1], 'must_change_password', '0')
            return 1
        end
        return 0
        "#,
    )
});

/// One live session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub user_id: i64,
    pub username: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    pub last_seen_at: i64,
    pub must_change_password: bool,
    pub ip: Option<String>,
    pub user_agent: String,
}

/// Whose sessions a listing is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionsOf {
    Everyone,
    User(i64),
}

/// A refresh token just issued.
#[derive(Clone, PartialEq, Eq)]
pub struct RefreshGrant {
    pub session_id: String,
    pub user_id: i64,
    pub must_change_password: bool,
    /// The value for the cookie: `<session id>.<secret>`.
    pub cookie_value: String,
}

impl std::fmt::Debug for RefreshGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The cookie value is the refresh token.
        f.debug_struct("RefreshGrant")
            .field("session_id", &self.session_id)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

/// What a refresh attempt ran into.
#[derive(Debug, PartialEq, Eq)]
pub enum RotateOutcome {
    Rotated(RefreshGrant),
    /// No session under that id: expired, logged out, or never existed.
    Missing,
    /// The secret was used before: it was stolen or replayed. The session is
    /// gone, for the thief and the victim alike.
    Reused,
    /// A real session, a secret that never belonged to it.
    Mismatch,
}

#[derive(Clone)]
pub struct SessionStore {
    redis: ConnectionManager,
    prefix: String,
    ttl: Duration,
    max_sessions: i64,
}

impl SessionStore {
    pub fn new(redis: ConnectionManager, prefix: &str, ttl: Duration, max_sessions: i64) -> Self {
        Self {
            redis,
            prefix: prefix.to_owned(),
            ttl,
            max_sessions: max_sessions.max(1),
        }
    }

    /// The store on an application's own Redis, named and bounded by its
    /// configuration.
    pub fn from_state(state: &AppState) -> Self {
        let auth = &state.config.auth;
        Self::new(
            state.redis.clone(),
            &state.config.redis.key_prefix,
            auth.refresh_token_ttl(),
            i64::from(auth.max_sessions_per_user),
        )
    }

    pub fn session_key(&self, session_id: &str) -> String {
        format!("{}{SESSION_PREFIX}{session_id}", self.prefix)
    }

    fn user_key(&self, user_id: i64) -> String {
        format!("{}{USER_SESSIONS_PREFIX}{user_id}", self.prefix)
    }

    /// The set every live session is named in.
    pub fn index_key(&self) -> String {
        format!("{}{SESSIONS_OF_EVERYONE}", self.prefix)
    }

    fn ttl_secs(&self) -> i64 {
        self.ttl.as_secs().max(1) as i64
    }

    /// Open a session and issue its first refresh token. When the user is at
    /// the limit of simultaneous sessions, the oldest one is ended.
    pub async fn create(
        &self,
        user_id: i64,
        username: &str,
        must_change_password: bool,
        client: &ClientInfo,
    ) -> Result<RefreshGrant, AppError> {
        let grant = grant_for(new_session_id(), user_id, must_change_password);
        let now = now_millis();
        let mut invocation = CREATE.prepare_invoke();
        invocation
            .key(self.session_key(&grant.session_id))
            .key(self.user_key(user_id))
            .key(self.index_key())
            .arg(format!("{}{SESSION_PREFIX}", self.prefix))
            .arg(self.max_sessions)
            .arg(user_id)
            .arg(username)
            .arg(hash_secret(secret_of(&grant)))
            .arg(now)
            .arg(u8::from(must_change_password))
            .arg(client.ip.map(|ip| ip.to_string()).unwrap_or_default())
            .arg(client.user_agent.chars().take(255).collect::<String>())
            .arg(self.ttl_secs())
            .arg(&grant.session_id);
        let _: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(grant)
    }

    /// Replace the refresh token of a session, and start its lifetime over.
    pub async fn rotate(
        &self,
        session_id: &str,
        presented_secret: &str,
        client: &ClientInfo,
    ) -> Result<RotateOutcome, AppError> {
        // The user id is needed for the new grant; read it first. If the
        // session vanishes in between, the script answers `missing`.
        let Some(current) = self.find(session_id).await? else {
            return Ok(RotateOutcome::Missing);
        };
        // The session keeps its id; only the secret is new.
        let grant = grant_for(
            session_id.to_owned(),
            current.user_id,
            current.must_change_password,
        );
        let mut invocation = ROTATE.prepare_invoke();
        invocation
            .key(self.session_key(session_id))
            .key(self.user_key(current.user_id))
            .key(self.index_key())
            .arg(hash_secret(presented_secret))
            .arg(hash_secret(secret_of(&grant)))
            .arg(now_millis())
            .arg(client.ip.map(|ip| ip.to_string()).unwrap_or_default())
            .arg(client.user_agent.chars().take(255).collect::<String>())
            .arg(self.ttl_secs())
            .arg(session_id)
            .arg(current.created_at);
        let status: String = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        match status.as_str() {
            STATUS_ROTATED => Ok(RotateOutcome::Rotated(grant)),
            STATUS_REUSED => Ok(RotateOutcome::Reused),
            STATUS_MISMATCH => Ok(RotateOutcome::Mismatch),
            _ => Ok(RotateOutcome::Missing),
        }
    }

    pub async fn find(&self, session_id: &str) -> Result<Option<Session>, AppError> {
        let fields: HashMap<String, String> = redis::cmd("HGETALL")
            .arg(self.session_key(session_id))
            .query_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(Session::from_fields(session_id, fields))
    }

    /// End the session, but only if it belongs to `user_id`. Ending a session
    /// that is already gone is not an error.
    pub async fn revoke(&self, session_id: &str, user_id: i64) -> Result<(), AppError> {
        let mut invocation = REVOKE.prepare_invoke();
        invocation
            .key(self.session_key(session_id))
            .key(self.index_key())
            .arg(&self.prefix)
            .arg(session_id)
            .arg(user_id.to_string());
        let _: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }

    /// End the session whoever it belongs to. `false` when there is no such
    /// session; that is for the caller to decide about.
    pub async fn evict(&self, session_id: &str) -> Result<bool, AppError> {
        let mut invocation = EVICT.prepare_invoke();
        invocation
            .key(self.session_key(session_id))
            .key(self.index_key())
            .arg(&self.prefix)
            .arg(session_id);
        let ended: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(ended == 1)
    }

    /// End every session of the user except `keep`.
    pub async fn revoke_all_except(&self, user_id: i64, keep: &str) -> Result<(), AppError> {
        let mut invocation = REVOKE_ALL_EXCEPT.prepare_invoke();
        invocation
            .key(self.user_key(user_id))
            .key(self.index_key())
            .arg(format!("{}{SESSION_PREFIX}", self.prefix))
            .arg(keep);
        let _: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }

    /// End every session of the user. Returns how many there were.
    pub async fn revoke_all(&self, user_id: i64) -> Result<usize, AppError> {
        let mut invocation = REVOKE_ALL.prepare_invoke();
        invocation
            .key(self.user_key(user_id))
            .key(self.index_key())
            .arg(format!("{}{SESSION_PREFIX}", self.prefix));
        let count: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(count.max(0) as usize)
    }

    /// One page of live sessions, the newest first, and how many there are
    /// in all. Names whose session has run out are dropped from the set as
    /// they are met.
    pub async fn list(
        &self,
        of: SessionsOf,
        request: &PageRequest,
    ) -> Result<(Vec<Session>, i64), AppError> {
        let set = match of {
            SessionsOf::Everyone => self.index_key(),
            SessionsOf::User(user_id) => self.user_key(user_id),
        };
        let mut invocation = LIST.prepare_invoke();
        invocation
            .key(set)
            .arg(format!("{}{SESSION_PREFIX}", self.prefix))
            .arg(request.offset())
            .arg(i64::from(request.page_size));
        let (total, page): (i64, Vec<HashMap<String, String>>) = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        let sessions = page
            .into_iter()
            .filter_map(|fields| {
                let id = fields.get("id")?.clone();
                Session::from_fields(&id, fields)
            })
            .collect();
        Ok((sessions, total))
    }

    /// Record that the session was seen at `at` (milliseconds).
    pub async fn touch(&self, session_id: &str, at: i64) -> Result<(), AppError> {
        let mut invocation = TOUCH.prepare_invoke();
        invocation.key(self.session_key(session_id)).arg(at);
        let _: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }

    /// The user has changed their password: this session is no longer held
    /// to it.
    pub async fn password_changed(&self, session_id: &str) -> Result<(), AppError> {
        let mut invocation = PASSWORD_CHANGED.prepare_invoke();
        invocation
            .key(self.session_key(session_id))
            .arg(&self.prefix);
        let _: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }
}

/// A session id nobody has had before.
fn new_session_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Whether `text` is shaped like a session id. One that is not names no
/// session, whatever else it says.
pub fn is_session_id(text: &str) -> bool {
    uuid::Uuid::parse_str(text).is_ok()
}

/// A refresh token for a session: the cookie value, and what the service
/// needs to know about the session.
fn grant_for(session_id: String, user_id: i64, must_change_password: bool) -> RefreshGrant {
    let secret = random::hex(32);
    RefreshGrant {
        cookie_value: format!("{session_id}.{secret}"),
        session_id,
        user_id,
        must_change_password,
    }
}

/// The secret inside a grant's cookie value.
fn secret_of(grant: &RefreshGrant) -> &str {
    grant
        .cookie_value
        .split_once('.')
        .map(|(_, secret)| secret)
        .expect("a grant is built with a dot in it")
}

impl Session {
    /// `None` for a missing session, and for one whose fields cannot be read.
    fn from_fields(id: &str, fields: HashMap<String, String>) -> Option<Self> {
        if fields.is_empty() {
            return None;
        }
        let read = |name: &str| fields.get(name).cloned();
        let parse = |name: &str| -> Option<i64> { read(name)?.parse().ok() };
        let session = Self {
            id: id.to_owned(),
            user_id: parse("user_id")?,
            username: read("username")?,
            created_at: parse("created_at")?,
            last_seen_at: parse("last_seen_at")?,
            must_change_password: read("must_change_password")?.as_str() == "1",
            ip: read("ip").filter(|ip| !ip.is_empty()),
            user_agent: read("user_agent")?,
        };
        Some(session)
    }
}

/// The SHA-256 of a secret, as lowercase hex.
pub fn hash_secret(secret: &str) -> String {
    Sha256::digest(secret.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_id_is_a_uuid_and_nothing_else_is() {
        assert!(is_session_id(&new_session_id()));
        assert!(is_session_id("00000000-0000-0000-0000-00000000dead"));
        for text in ["", "not-a-session", "123", "../../etc/passwd"] {
            assert!(!is_session_id(text), "{text:?}");
        }
    }

    #[test]
    fn the_secret_hash_is_a_plain_sha256() {
        // SHA-256("abc"), the standard test vector.
        assert_eq!(
            hash_secret("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hash_secret("").len(), 64);
    }

    #[test]
    fn a_session_with_missing_fields_is_not_a_session() {
        let mut fields = HashMap::new();
        fields.insert("user_id".to_owned(), "7".to_owned());
        assert!(Session::from_fields("sid", HashMap::new()).is_none());
        assert!(Session::from_fields("sid", fields).is_none());
    }

    #[test]
    fn a_session_reads_back_its_fields() {
        let fields = HashMap::from([
            ("user_id".to_owned(), "7".to_owned()),
            ("username".to_owned(), "ada".to_owned()),
            ("created_at".to_owned(), "10".to_owned()),
            ("last_seen_at".to_owned(), "20".to_owned()),
            ("must_change_password".to_owned(), "1".to_owned()),
            ("ip".to_owned(), "127.0.0.1".to_owned()),
            ("user_agent".to_owned(), "test".to_owned()),
        ]);
        let session = Session::from_fields("sid", fields).expect("complete");
        assert_eq!(session.user_id, 7);
        assert!(session.must_change_password);
        assert_eq!(session.ip.as_deref(), Some("127.0.0.1"));
    }

    #[test]
    fn a_grant_never_shows_its_cookie_value() {
        let grant = grant_for("session-1".to_owned(), 7, false);
        assert_eq!(grant.session_id, "session-1");
        assert_eq!(grant.cookie_value.split_once('.').unwrap().0, "session-1");
        let (id, secret) = grant.cookie_value.split_once('.').expect("shape");
        assert_eq!(id, grant.session_id);
        assert_eq!(secret.len(), 64);
        assert_eq!(secret_of(&grant), secret);
        let rendered = format!("{grant:?}");
        assert!(!rendered.contains(secret), "{rendered}");
    }

    #[test]
    fn grants_do_not_repeat() {
        let first = grant_for(new_session_id(), 7, false);
        let second = grant_for(new_session_id(), 7, false);
        assert_ne!(first.cookie_value, second.cookie_value);
        assert_ne!(first.session_id, second.session_id);
        assert_eq!(first.session_id.len(), 36, "a UUID");
    }

    #[test]
    fn a_new_secret_for_the_same_session_changes_the_cookie_and_nothing_else() {
        let first = grant_for("session-1".to_owned(), 7, true);
        let second = grant_for("session-1".to_owned(), 7, true);
        assert_eq!(first.session_id, second.session_id);
        assert_ne!(secret_of(&first), secret_of(&second));
        assert_eq!(first.user_id, second.user_id);
        assert_eq!(first.must_change_password, second.must_change_password);
    }
}
