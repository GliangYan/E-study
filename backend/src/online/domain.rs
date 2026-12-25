//! What a listing of sessions says about one session, and about one that was
//! ended.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::auth::session::Session;

/// One live session, as an administrator sees it.
///
/// It says where the session came from and when it was last seen. It holds
/// nothing that could be presented as the session: the hashes of its refresh
/// secrets are left in Redis.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SessionView {
    pub id: String,
    pub user_id: i64,
    pub username: String,
    /// When it was opened.
    pub created_at: DateTime<Utc>,
    /// When it was last seen. Activity is written down at most once a
    /// minute, so it may be that far behind.
    pub last_seen_at: DateTime<Utc>,
    pub ip: Option<String>,
    pub user_agent: String,
    /// Whether this is the session the asker is signed in with.
    pub current: bool,
}

impl SessionView {
    pub fn of(session: &Session, current: bool) -> Self {
        Self {
            id: session.id.clone(),
            user_id: session.user_id,
            username: session.username.clone(),
            created_at: millisecond(session.created_at),
            last_seen_at: millisecond(session.last_seen_at),
            ip: session.ip.clone(),
            user_agent: session.user_agent.clone(),
            current,
        }
    }
}

/// A session that was ended, and whose it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Ended {
    pub session_id: String,
    pub user_id: i64,
    pub username: String,
}

/// Milliseconds since the epoch as a moment. A value too far out to be one
/// is the epoch: it cannot be shown as what it claims to be.
fn millisecond(millis: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(millis).unwrap_or(DateTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(created_at: i64, last_seen_at: i64) -> Session {
        Session {
            id: "sid".to_owned(),
            user_id: 7,
            username: "ada".to_owned(),
            created_at,
            last_seen_at,
            must_change_password: false,
            ip: Some("203.0.113.7".to_owned()),
            user_agent: "estudy-test/tablet".to_owned(),
        }
    }

    #[test]
    fn a_view_says_when_and_from_where_and_whose() {
        let view = SessionView::of(&session(1_700_000_000_000, 1_700_000_000_500), true);
        assert_eq!(view.created_at.timestamp(), 1_700_000_000);
        assert_eq!(view.last_seen_at.timestamp_millis(), 1_700_000_000_500);
        assert_eq!(view.ip.as_deref(), Some("203.0.113.7"));
        assert!(view.current);
        // Written as JSON, the moments are what a client parses.
        let shown = serde_json::to_value(&view).expect("serializable");
        assert_eq!(shown["created_at"], "2023-11-14T22:13:20Z");
        assert_eq!(shown["user_id"], 7);
    }

    #[test]
    fn a_moment_that_cannot_be_one_is_the_epoch() {
        let view = SessionView::of(&session(i64::MAX, i64::MIN), false);
        assert_eq!(view.created_at, DateTime::UNIX_EPOCH);
        assert_eq!(view.last_seen_at, DateTime::UNIX_EPOCH);
        assert!(!view.current);
    }
}
