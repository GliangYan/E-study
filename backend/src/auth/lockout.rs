//! What stands between a password and someone guessing it.
//!
//! - A counter of consecutive failures per username, `auth:fail:<username>`.
//!   At [`LoginGuard::max_failed_attempts`] the account is locked for the
//!   lockout period; a few failures short of that, a captcha is required.
//! - A counter of attempts per address and per action, `ratelimit:<action>:<ip>`,
//!   over one minute.
//!
//! The failure counter is keyed on what was typed, whether or not such a user
//! exists. So "locked" is an answer that unknown usernames get too, and it
//! tells an attacker nothing about which names exist.

use std::{net::IpAddr, sync::LazyLock, time::Duration};

use redis::{Script, aio::ConnectionManager};

use crate::{config::AuthConfig, error::AppError};

const FAILURE_PREFIX: &str = "auth:fail:";
const RATE_LIMIT_PREFIX: &str = "ratelimit:";

/// Actions that are counted per address.
pub const LOGIN: &str = "login";
pub const REGISTER: &str = "register";
pub const REFRESH: &str = "refresh";
pub const CAPTCHA: &str = "captcha";

static COUNT_FAILURE: LazyLock<Script> = LazyLock::new(|| {
    // The first failure starts the window. The failure that reaches the
    // threshold starts it again, so the lock lasts the full period from the
    // moment the account is locked.
    Script::new(
        r#"
        local count = redis.call('INCR', KEYS[1])
        if count == 1 or count >= tonumber(ARGV[2]) then
            redis.call('EXPIRE', KEYS[1], ARGV[1])
        end
        return {count, redis.call('TTL', KEYS[1])}
        "#,
    )
});

static COUNT_ATTEMPT: LazyLock<Script> = LazyLock::new(|| {
    Script::new(
        r#"
        local count = redis.call('INCR', KEYS[1])
        if count == 1 then redis.call('EXPIRE', KEYS[1], ARGV[1]) end
        local ttl = redis.call('TTL', KEYS[1])
        if count > tonumber(ARGV[2]) then return {0, ttl} end
        return {1, ttl}
        "#,
    )
});

#[derive(Clone)]
pub struct LoginGuard {
    redis: ConnectionManager,
    prefix: String,
    max_failed_attempts: i64,
    lockout_secs: i64,
    window: Duration,
}

impl LoginGuard {
    pub fn new(redis: ConnectionManager, prefix: &str, config: &AuthConfig) -> Self {
        Self {
            redis,
            prefix: prefix.to_owned(),
            max_failed_attempts: i64::from(config.max_failed_attempts).max(1),
            lockout_secs: config.lockout_secs.max(1),
            window: Duration::from_secs(60),
        }
    }

    pub fn max_failed_attempts(&self) -> i64 {
        self.max_failed_attempts
    }

    fn failure_key(&self, username: &str) -> String {
        failure_key(&self.prefix, username)
    }

    /// Consecutive failures recorded for the username.
    pub async fn failures(&self, username: &str) -> Result<i64, AppError> {
        let count: Option<i64> = redis::cmd("GET")
            .arg(self.failure_key(username))
            .query_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(count.unwrap_or(0))
    }

    /// For how long the account is still locked, if it is.
    pub async fn lock_remaining(&self, username: &str) -> Result<Option<i64>, AppError> {
        if self.failures(username).await? < self.max_failed_attempts {
            return Ok(None);
        }
        let ttl: i64 = redis::cmd("TTL")
            .arg(self.failure_key(username))
            .query_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok((ttl > 0).then_some(ttl))
    }

    /// Record a failure. Returns the count and, once the account is locked,
    /// for how long.
    pub async fn record_failure(&self, username: &str) -> Result<(i64, Option<i64>), AppError> {
        let mut invocation = COUNT_FAILURE.prepare_invoke();
        invocation
            .key(self.failure_key(username))
            .arg(self.lockout_secs)
            .arg(self.max_failed_attempts);
        let (count, ttl): (i64, i64) = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        let locked = count >= self.max_failed_attempts;
        Ok((count, locked.then_some(ttl.max(1))))
    }

    /// A login worked: the count starts over.
    pub async fn record_success(&self, username: &str) -> Result<(), AppError> {
        let _: () = redis::cmd("DEL")
            .arg(self.failure_key(username))
            .query_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }

    /// Count one attempt from the address. `None` when it is admitted;
    /// otherwise the seconds until an attempt would be admitted.
    pub async fn admit(
        &self,
        action: &str,
        ip: &IpAddr,
        limit_per_minute: i64,
    ) -> Result<Option<i64>, AppError> {
        let key = format!("{}{RATE_LIMIT_PREFIX}{action}:{ip}", self.prefix);
        let mut invocation = COUNT_ATTEMPT.prepare_invoke();
        invocation
            .key(key)
            .arg(self.window.as_secs() as i64)
            .arg(limit_per_minute.max(1));
        let (admitted, ttl): (i64, i64) = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok((admitted == 0).then_some(ttl.max(1)))
    }
}

/// The counter's key for a username: lower-cased and clipped, so that `Ada`
/// and `ada` share one counter and one request cannot make an oversized key.
fn failure_key(prefix: &str, username: &str) -> String {
    let name: String = username.trim().to_lowercase().chars().take(64).collect();
    format!("{prefix}{FAILURE_PREFIX}{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_keys_ignore_case_and_surrounding_space() {
        assert_eq!(
            failure_key("estudy:", "  Ada "),
            failure_key("estudy:", "ada")
        );
        assert_eq!(failure_key("estudy:", "ada"), "estudy:auth:fail:ada");
    }

    #[test]
    fn a_long_name_makes_no_long_key() {
        let key = failure_key("estudy:", &"a".repeat(500));
        assert_eq!(key, format!("estudy:auth:fail:{}", "a".repeat(64)));
    }
}
