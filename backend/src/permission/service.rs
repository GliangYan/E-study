//! What a user is allowed, resolved from their roles and kept in Redis.
//!
//! The guard on every protected route needs a user's permissions, and it
//! needs them on every request. Reading them from MySQL each time would be
//! two queries per request, so the answer is cached under
//! `rbac:perm:<version>:<user id>` for [`TTL`].
//!
//! The `version` is what keeps the cache honest. Every change to a role, to a
//! permission, or to who holds a role is committed first and then calls
//! [`PermissionService::invalidate_all`], which counts the version up. The
//! entries written before are never read again and expire on their own: a
//! change is in effect from the next request on, with nothing to look up and
//! nothing to delete. The service counts the version up once more when it
//! starts, in case a migration brought new permissions.
//!
//! An entry holds what the user's roles are, not only what they grant: the
//! super administrator is recognised by holding its role, and nothing else
//! has to be kept true about them.

use std::{sync::LazyLock, time::Duration};

use redis::{Script, aio::ConnectionManager};
use serde::{Deserialize, Serialize};
use sqlx::MySqlPool;

use crate::{
    error::{AppError, AppResult},
    permission::{domain::PermissionSet, repository as permission, seed},
    role::{domain::DataScope, repository as role},
    state::AppState,
};

/// How long an answer may be served without asking MySQL again.
const TTL: Duration = Duration::from_secs(30 * 60);

const VERSION_KEY: &str = "rbac:version";
/// The entry for user 7 under version 12 is `rbac:perm:12:7`.
const ENTRY_PREFIX: &str = "rbac:perm:";

static READ_ENTRY: LazyLock<Script> = LazyLock::new(|| {
    // The version and the entry under it are read together. Two commands
    // would let a change fall in between, and read an entry that is being
    // left behind as if it were the current one.
    Script::new(
        r#"
        local version = redis.call('GET', KEYS[1]) or '0'
        local entry = redis.call('GET', ARGV[1] .. version .. ':' .. ARGV[2])
        return {version, entry}
        "#,
    )
});

/// What a user holds through the roles that are switched on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grants {
    /// Codes of the user's roles.
    pub roles: Vec<String>,
    pub permissions: PermissionSet,
}

/// What goes into Redis.
#[derive(Serialize, Deserialize)]
struct Entry {
    roles: Vec<String>,
    /// Empty for the super administrator, whose set is the wildcard.
    codes: Vec<String>,
    data_scope: String,
}

impl From<&Grants> for Entry {
    fn from(grants: &Grants) -> Self {
        Self {
            roles: grants.roles.clone(),
            codes: if grants.permissions.is_superuser {
                Vec::new()
            } else {
                grants.permissions.sorted_codes()
            },
            data_scope: grants.permissions.data_scope.as_str().to_owned(),
        }
    }
}

impl Entry {
    /// `None` for an entry that is not one the service could have written.
    fn into_grants(self) -> Option<Grants> {
        let permissions = if self.roles.iter().any(|code| code == seed::SUPER_ADMIN_ROLE) {
            PermissionSet::superuser()
        } else {
            PermissionSet::new(self.codes, DataScope::parse(&self.data_scope)?)
        };
        Some(Grants {
            roles: self.roles,
            permissions,
        })
    }
}

#[derive(Clone)]
pub struct PermissionService {
    db: MySqlPool,
    redis: ConnectionManager,
    prefix: String,
}

impl PermissionService {
    pub fn new(db: MySqlPool, redis: ConnectionManager, key_prefix: &str) -> Self {
        Self {
            db,
            redis,
            prefix: key_prefix.to_owned(),
        }
    }

    pub fn from_state(state: &AppState) -> Self {
        Self::new(
            state.db.clone(),
            state.redis.clone(),
            &state.config.redis.key_prefix,
        )
    }

    /// What the user is allowed right now.
    pub async fn resolve(&self, user_id: i64) -> AppResult<Grants> {
        let (version, cached) = self.cached(user_id).await?;
        // An entry that cannot be read is the same as no entry.
        if let Some(grants) = cached
            .as_deref()
            .and_then(|text| serde_json::from_str::<Entry>(text).ok())
            .and_then(Entry::into_grants)
        {
            return Ok(grants);
        }

        let grants = self.load(user_id).await?;
        let entry = serde_json::to_string(&Entry::from(&grants)).expect("an entry is plain data");
        let key = format!(
            "{prefix}{ENTRY_PREFIX}{version}:{user_id}",
            prefix = self.prefix
        );
        let _: () = redis::cmd("SET")
            .arg(key)
            .arg(entry)
            .arg("EX")
            .arg(TTL.as_secs())
            .query_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(grants)
    }

    /// Call after committing a change to a role, to a permission, or to who
    /// holds a role. Every cached answer stops counting from here on.
    pub async fn invalidate_all(&self) -> AppResult<()> {
        let _: i64 = redis::cmd("INCR")
            .arg(format!("{}{VERSION_KEY}", self.prefix))
            .query_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }

    /// The version in force, and the user's entry under it.
    async fn cached(&self, user_id: i64) -> AppResult<(String, Option<String>)> {
        let mut invocation = READ_ENTRY.prepare_invoke();
        invocation
            .key(format!("{}{VERSION_KEY}", self.prefix))
            .arg(format!("{}{ENTRY_PREFIX}", self.prefix))
            .arg(user_id.to_string());
        invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)
    }

    /// Read it all from MySQL.
    async fn load(&self, user_id: i64) -> AppResult<Grants> {
        let roles = role::enabled_of_user(&self.db, user_id).await?;
        let data_scope = roles.iter().fold(DataScope::SelfOnly, |scope, role| {
            scope.widest(role.data_scope)
        });
        // The super administrator holds every code without being linked to
        // it, including the ones that do not exist yet.
        let permissions = if roles.iter().any(|role| role.code == seed::SUPER_ADMIN_ROLE) {
            PermissionSet::superuser()
        } else {
            let role_ids: Vec<i64> = roles.iter().map(|role| role.id).collect();
            let granted = permission::granted_to_roles(&self.db, &role_ids).await?;
            PermissionSet::new(
                granted.into_iter().map(|permission| permission.code),
                data_scope,
            )
        };
        Ok(Grants {
            roles: roles.into_iter().map(|role| role.code).collect(),
            permissions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a user holds, as the cache keeps it and as it comes back.
    #[test]
    fn an_entry_round_trips() {
        let grants = Grants {
            roles: vec!["learner".to_owned(), "content_admin".to_owned()],
            permissions: PermissionSet::new(["system:user:view".to_owned()], DataScope::SelfOnly),
        };
        let text = serde_json::to_string(&Entry::from(&grants)).unwrap();
        let back = serde_json::from_str::<Entry>(&text)
            .unwrap()
            .into_grants()
            .unwrap();
        assert_eq!(back, grants);
    }

    #[test]
    fn the_super_administrator_is_kept_by_role() {
        let grants = Grants {
            roles: vec!["super_admin".to_owned()],
            permissions: PermissionSet::superuser(),
        };
        let back = Entry::from(&grants).into_grants().unwrap();
        assert_eq!(back, grants);
        assert!(back.permissions.has("anything:at:all"));
    }

    #[test]
    fn nothing_held_is_an_answer() {
        let grants = Grants {
            roles: Vec::new(),
            permissions: PermissionSet::new([], DataScope::SelfOnly),
        };
        let text = serde_json::to_string(&Entry::from(&grants)).unwrap();
        // Not the empty string, which is what a missing entry reads as.
        assert!(!text.is_empty());
        assert_eq!(Entry::from(&grants).into_grants(), Some(grants));
    }

    #[test]
    fn an_entry_with_something_unknown_in_it_is_not_an_entry() {
        let damaged = Entry {
            roles: vec!["learner".to_owned()],
            codes: vec!["system:user:view".to_owned()],
            data_scope: "EVERYWHERE".to_owned(),
        };
        assert!(damaged.into_grants().is_none());
    }
}
