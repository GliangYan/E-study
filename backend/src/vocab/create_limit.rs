//! How many dictionaries a user may build in an hour.
//!
//! One counter per user, `vocab:create:<user>`, kept in Redis and gone an
//! hour after the first dictionary of that hour. The hour does not start over
//! with every dictionary, so that nobody gets a new ten by building one just
//! before the hour is up.
//!
//! The place is taken before anything is written. A request that is refused
//! costs nothing: its count is taken back at once.

use std::sync::LazyLock;

use redis::{Script, aio::ConnectionManager};

use crate::{error::AppError, state::AppState};

const PREFIX: &str = "vocab:create:";
/// An hour, in seconds: how long one count of a user's lasts.
const WINDOW_SECS: i64 = 3_600;
/// How many dictionaries a user may build while the count lasts.
const MOST: i64 = 10;

static TAKE: LazyLock<Script> = LazyLock::new(|| {
    // The first of the hour sets when the hour is over. Over the limit, the
    // count is taken back at once, so that a refusal costs nothing.
    Script::new(
        r#"
        local count = redis.call('INCR', KEYS[1])
        if count == 1 then
            redis.call('EXPIRE', KEYS[1], ARGV[1])
        end
        if count > tonumber(ARGV[2]) then
            redis.call('DECR', KEYS[1])
            local ttl = redis.call('TTL', KEYS[1])
            if ttl < 0 then
                redis.call('EXPIRE', KEYS[1], ARGV[1])
                ttl = redis.call('TTL', KEYS[1])
            end
            return {0, ttl}
        end
        return {1, 0}
        "#,
    )
});

#[derive(Clone)]
pub struct CreateLimit {
    redis: ConnectionManager,
    prefix: String,
}

impl CreateLimit {
    pub fn from_state(state: &AppState) -> Self {
        Self::new(state.redis.clone(), &state.config.redis.key_prefix)
    }

    pub fn new(redis: ConnectionManager, prefix: &str) -> Self {
        Self {
            redis,
            prefix: prefix.to_owned(),
        }
    }

    /// Take one of the user's places in the hour. None left: refused, with
    /// how long it is until the hour is over.
    pub async fn take(&self, user_id: i64) -> Result<(), AppError> {
        let key = key(&self.prefix, user_id);
        let mut call = TAKE.prepare_invoke();
        call.key(&key).arg(WINDOW_SECS).arg(MOST);
        let (admitted, ttl): (i64, i64) = call
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        if admitted == 1 {
            return Ok(());
        }
        Err(AppError::rate_limited_retry(if ttl > 0 {
            ttl
        } else {
            WINDOW_SECS
        }))
    }
}

/// The counter of the user's dictionaries in this hour.
fn key(prefix: &str, user_id: i64) -> String {
    format!("{prefix}{PREFIX}{user_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_counter_is_one_users() {
        assert_eq!(key("estudy:", 7), "estudy:vocab:create:7");
        assert_ne!(key("estudy:", 7), key("estudy:", 8));
    }
}
