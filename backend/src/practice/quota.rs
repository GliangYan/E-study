//! How many sessions a player may start in a day.
//!
//! One counter per player and per day, `practice:daily:<user>:<date>`, kept
//! in Redis and gone at midnight by the clock of the machine this runs on.
//!
//! The place is taken **before** the AI service is asked for anything, so
//! that no number of requests at once gets past the limit. Whatever does not
//! end in a session a model wrote is given back: a dialogue that could not
//! be written, a demo, a request the browser stopped waiting for
//! ([`Reservation`]).

use std::sync::LazyLock;

use chrono::{Local, NaiveDate};
use redis::{Script, aio::ConnectionManager};

use crate::{error::AppError, state::AppState};

const PREFIX: &str = "practice:daily:";

static RESERVE: LazyLock<Script> = LazyLock::new(|| {
    // The first of the day sets when the day is over. Over the limit, the
    // count is taken back at once, so that a refusal costs nothing.
    Script::new(
        r#"
        local count = redis.call('INCR', KEYS[1])
        if count == 1 then
            redis.call('PEXPIREAT', KEYS[1], ARGV[2])
        end
        if count > tonumber(ARGV[1]) then
            redis.call('DECR', KEYS[1])
            local ttl = redis.call('TTL', KEYS[1])
            if ttl < 0 then
                redis.call('PEXPIREAT', KEYS[1], ARGV[2])
                ttl = redis.call('TTL', KEYS[1])
            end
            return {0, ttl}
        end
        return {1, 0}
        "#,
    )
});

static RELEASE: LazyLock<Script> = LazyLock::new(|| {
    // Never below nothing: a counter that is gone stays gone.
    Script::new(
        r#"
        if tonumber(redis.call('GET', KEYS[1]) or '0') > 0 then
            redis.call('DECR', KEYS[1])
        end
        return 1
        "#,
    )
});

#[derive(Clone)]
pub struct DailyQuota {
    redis: ConnectionManager,
    prefix: String,
    /// Sessions a player may start in a day. `0`: as many as they like.
    limit: i64,
}

impl DailyQuota {
    pub fn from_state(state: &AppState) -> Self {
        Self::new(
            state.redis.clone(),
            &state.config.redis.key_prefix,
            state.config.practice.daily_session_limit,
        )
    }

    pub fn new(redis: ConnectionManager, prefix: &str, limit: u32) -> Self {
        Self {
            redis,
            prefix: prefix.to_owned(),
            limit: i64::from(limit),
        }
    }

    /// Take a place in the player's day.
    pub async fn reserve(&self, user_id: i64) -> Result<Taken, AppError> {
        if self.limit == 0 {
            return Ok(Taken::Counted(Reservation::nothing()));
        }
        let day = Local::now().date_naive();
        let key = key(&self.prefix, user_id, day);
        let mut call = RESERVE.prepare_invoke();
        call.key(&key).arg(self.limit).arg(midnight_after(day));
        let (admitted, ttl): (i64, i64) = call
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        if admitted == 1 {
            return Ok(Taken::Counted(Reservation::held(self.clone(), key)));
        }
        // The counter's own idea of when the day is over; it always has one,
        // and the clock here is the fallback.
        Ok(Taken::Full(if ttl > 0 { ttl } else { seconds_left(day) }))
    }

    async fn give_back(&self, key: &str) -> Result<(), AppError> {
        let _: i64 = RELEASE
            .prepare_invoke()
            .key(key)
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }
}

/// What taking a place in the day came to.
pub enum Taken {
    /// A place is held. [`Reservation::keep`] it once a session a model
    /// wrote comes of it; anything else gives it back.
    Counted(Reservation),
    /// The day is full, for this many seconds more.
    Full(i64),
}

/// A place taken out of a player's day, and not yet a session.
///
/// A place that is neither kept nor given back by hand is given back when
/// this is dropped: that is what happens to a request the browser stopped
/// waiting for.
pub struct Reservation {
    /// The counter, and the day it counts. `None` when nothing is counted.
    counter: Option<(DailyQuota, String)>,
    held: bool,
}

impl Reservation {
    fn nothing() -> Self {
        Self {
            counter: None,
            held: false,
        }
    }

    fn held(quota: DailyQuota, key: String) -> Self {
        Self {
            counter: Some((quota, key)),
            held: true,
        }
    }

    /// A session a model wrote came of it: the place stays taken.
    pub fn keep(mut self) {
        self.held = false;
    }

    /// Nothing came of it that counts — no dialogue, or a demo — and the
    /// day gets the place back now.
    pub async fn release(&mut self) {
        self.held = false;
        let Some((quota, key)) = &self.counter else {
            return;
        };
        if let Err(error) = quota.give_back(key).await {
            tracing::warn!(%error, "a place in a player's day could not be given back");
        }
    }
}

impl Drop for Reservation {
    /// A request that never finished — the browser went away, or the service
    /// was stopped — gives its place back without being asked.
    fn drop(&mut self) {
        if !self.held {
            return;
        }
        if let Some((quota, key)) = self.counter.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn(async move {
                if let Err(error) = quota.give_back(&key).await {
                    tracing::warn!(%error, "a place in a player's day could not be given back");
                }
            });
        }
    }
}

/// The counter of the player's sessions on `day`.
fn key(prefix: &str, user_id: i64, day: NaiveDate) -> String {
    format!("{prefix}{PREFIX}{user_id}:{day}")
}

/// When `day` is over, in milliseconds since the epoch, by the clock of the
/// machine this runs on.
fn midnight_after(day: NaiveDate) -> i64 {
    use chrono::TimeZone;

    let next = day
        .succ_opt()
        .unwrap_or(day)
        .and_hms_opt(0, 0, 0)
        .expect("midnight is a time");
    // Where the clock jumps, there can be two of a small hour: the first
    // is when the day is over.
    match Local.from_local_datetime(&next).earliest() {
        Some(midnight) => midnight.timestamp_millis(),
        // And where it jumps over midnight altogether, that moment is.
        None => next.and_utc().timestamp_millis(),
    }
}

/// How much of `day` is left, in whole seconds and at least one.
fn seconds_left(day: NaiveDate) -> i64 {
    let now = chrono::Utc::now().timestamp_millis();
    ((midnight_after(day) - now).div_euclid(1000)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_counter_is_one_players_and_one_days() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 11).expect("a date");
        assert_eq!(key("estudy:", 7, day), "estudy:practice:daily:7:2026-12-11");
        let tomorrow = day.succ_opt().expect("a tomorrow");
        assert_ne!(key("estudy:", 7, day), key("estudy:", 8, day));
        assert_ne!(key("estudy:", 7, day), key("estudy:", 7, tomorrow));
    }

    #[test]
    fn a_day_is_over_at_the_morning_after_it() {
        let day = Local::now().date_naive();
        let morning = Local
            .from_local_datetime(&day.and_hms_opt(9, 0, 0).expect("a time"))
            .earliest()
            .expect("nine in the morning is a time")
            .timestamp_millis();
        let over = midnight_after(day);
        // Fifteen hours after nine in the morning, give or take an hour for
        // wherever the clock jumps in the night.
        let hours = (over - morning) / 3_600_000;
        assert!(
            (14..=16).contains(&hours),
            "{} hours after nine in the morning",
            hours
        );
        // And so it is in the future all day.
        assert!(over > chrono::Utc::now().timestamp_millis());
        let tomorrow = day.succ_opt().expect("a tomorrow");
        assert!(
            seconds_left(tomorrow) >= 86_000,
            "{}",
            seconds_left(tomorrow)
        );
        assert!(seconds_left(day) >= 1);
    }
}
