//! The two logs: every login attempt, and every write an administrator makes.
//!
//! Both are append-only and both are written after the fact: a log that fails
//! must never fail the request it describes.

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;

use crate::error::{AppError, AppResult};

/// Column widths, in characters. Anything longer is clipped before it reaches
/// the database, because a value too long for its column would reject the
/// whole batch.
pub const MAX_USERNAME: usize = 64;
pub const MAX_USER_AGENT: usize = 255;
pub const MAX_MODULE: usize = 32;
pub const MAX_ACTION: usize = 32;
pub const MAX_TARGET: usize = 128;
pub const MAX_ERROR_MESSAGE: usize = 255;

/// Why a login attempt ended the way it did. Stored as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginReason {
    Ok,
    WrongPassword,
    UnknownUser,
    Locked,
    Captcha,
    Disabled,
    RateLimited,
}

impl LoginReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::WrongPassword => "wrong_password",
            Self::UnknownUser => "unknown_user",
            Self::Locked => "locked",
            Self::Captcha => "captcha",
            Self::Disabled => "disabled",
            Self::RateLimited => "rate_limited",
        }
    }
}

/// One login attempt, successful or not.
#[derive(Debug, Clone)]
pub struct LoginLog {
    pub username: String,
    /// `None` when the username does not belong to a user.
    pub user_id: Option<i64>,
    pub success: bool,
    pub reason: LoginReason,
    pub ip: Option<IpAddr>,
    pub user_agent: String,
    pub at: DateTime<Utc>,
}

impl LoginLog {
    pub fn new(
        username: &str,
        user_id: Option<i64>,
        reason: LoginReason,
        ip: Option<IpAddr>,
        user_agent: &str,
    ) -> Self {
        Self {
            username: clip(username, MAX_USERNAME),
            user_id,
            success: reason == LoginReason::Ok,
            reason,
            ip,
            user_agent: clip(user_agent, MAX_USER_AGENT),
            at: Utc::now(),
        }
    }
}

/// Who asked for a change, and from where: what the record of it is built
/// from.
#[derive(Debug, Clone)]
pub struct Origin {
    /// `None` when the request was let through with no user to name.
    pub user_id: Option<i64>,
    pub username: String,
    pub ip: Option<IpAddr>,
    pub request_id: String,
}

/// One write made through an administrative endpoint.
#[derive(Debug, Clone)]
pub struct OperationLog {
    pub user_id: Option<i64>,
    pub username: String,
    pub module: String,
    pub action: String,
    pub target: String,
    /// The request's parameters with every secret replaced by `***`.
    pub params: Option<serde_json::Value>,
    pub success: bool,
    pub error_message: String,
    pub duration_ms: i64,
    pub ip: Option<IpAddr>,
    pub request_id: String,
    pub at: DateTime<Utc>,
}

impl OperationLog {
    pub fn new(
        origin: Origin,
        module: &str,
        action: &str,
        target: &str,
        params: Option<serde_json::Value>,
    ) -> Self {
        Self {
            user_id: origin.user_id,
            username: clip(&origin.username, MAX_USERNAME),
            module: clip(module, MAX_MODULE),
            action: clip(action, MAX_ACTION),
            target: clip(target, MAX_TARGET),
            params,
            // Filled in once the request is over.
            success: false,
            error_message: String::new(),
            duration_ms: 0,
            ip: origin.ip,
            request_id: clip(&origin.request_id, 128),
            at: Utc::now(),
        }
    }

    /// Say how the request ended.
    pub fn finished(mut self, success: bool, error_message: &str, duration_ms: i64) -> Self {
        self.success = success;
        self.error_message = clip(error_message, MAX_ERROR_MESSAGE);
        self.duration_ms = duration_ms.max(0);
        self
    }
}

/// The first `max` characters, and nothing beyond.
pub fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The stretch of time a list is bounded to. Both ends count: a row made
/// exactly at `to` is in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimeRange {
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

impl TimeRange {
    /// From what a query string says. A moment is written as RFC 3339 has
    /// it, `2026-12-11T09:30:00Z` or `2026-12-11T17:30:00+08:00`: an offset
    /// means the same instant, wherever the client's clock is set.
    pub fn parse(from: Option<&str>, to: Option<&str>) -> AppResult<Self> {
        let from = match from.map(str::trim) {
            None | Some("") => None,
            Some(text) => {
                Some(moment(text).ok_or_else(|| AppError::validation("from", TIME_SHAPE))?)
            }
        };
        let to = match to.map(str::trim) {
            None | Some("") => None,
            Some(text) => Some(moment(text).ok_or_else(|| AppError::validation("to", TIME_SHAPE))?),
        };
        if let (Some(from), Some(to)) = (from, to)
            && from > to
        {
            return Err(AppError::validation("to", "结束时间不能早于开始时间"));
        }
        Ok(Self { from, to })
    }
}

const TIME_SHAPE: &str = "时间格式有误，应形如 2026-12-11T09:30:00Z";

/// A moment as a client writes it, as one on UTC.
fn moment(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&repaired(text))
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// What a query string does to a moment, undone.
///
/// In a query string `+` is a space. A client that wrote `+08:00` without
/// escaping it sent ` 08:00`, and meant the same instant: the `+` is put
/// back. A space anywhere else is left alone; between the day and the time
/// it is what RFC 3339 allows.
fn repaired(text: &str) -> String {
    let mut text = text.to_owned();
    if let Some(space) = text.rfind(' ')
        && is_an_offset(&text[space + 1..])
    {
        text.replace_range(space..space + 1, "+");
    }
    text
}

/// `08` or `08:00`: digits, with a colon in the middle when there is one.
fn is_an_offset(text: &str) -> bool {
    let bytes = text.as_bytes();
    match bytes.len() {
        2 => bytes.iter().all(u8::is_ascii_digit),
        5 => {
            bytes[..2].iter().all(u8::is_ascii_digit)
                && bytes[2] == b':'
                && bytes[3..].iter().all(u8::is_ascii_digit)
        }
        _ => false,
    }
}

/// Whether a list is asked for the attempts and changes that worked, or for
/// the ones that did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Failed,
}

impl Outcome {
    /// From `result=success` or `result=failure`. Left out: either.
    pub fn parse(value: Option<&str>) -> AppResult<Option<Self>> {
        match value.map(str::trim) {
            None | Some("") => Ok(None),
            Some("success") => Ok(Some(Self::Succeeded)),
            Some("failure") => Ok(Some(Self::Failed)),
            Some(_) => Err(AppError::validation(
                "result",
                "结果只能是 success 或 failure",
            )),
        }
    }

    pub(crate) fn success(self) -> bool {
        matches!(self, Self::Succeeded)
    }
}

/// What a list of login attempts is narrowed to. Left out: nothing.
#[derive(Debug, Clone, Default)]
pub struct LoginFilter {
    /// Attempts on this name, exactly.
    pub username: Option<String>,
    pub outcome: Option<Outcome>,
    pub time: TimeRange,
}

/// What a list of writes is narrowed to. Left out: nothing.
#[derive(Debug, Clone, Default)]
pub struct OperationFilter {
    /// The writes of the user with this name, exactly.
    pub username: Option<String>,
    /// The writes of one module, for example `user`.
    pub module: Option<String>,
    pub outcome: Option<Outcome>,
    pub time: TimeRange,
}

/// One login attempt as an administrator reads it.
#[derive(Debug, Clone, Serialize, FromRow, utoipa::ToSchema)]
pub struct LoginLogView {
    pub id: i64,
    pub username: String,
    /// `None` when the name belonged to no user, or when the attempt was
    /// refused before that was looked at.
    pub user_id: Option<i64>,
    pub success: bool,
    pub reason: String,
    pub ip: Option<String>,
    pub user_agent: String,
    pub created_at: DateTime<Utc>,
}

/// One write made through an administrative endpoint, as an administrator
/// reads it.
#[derive(Debug, Clone, Serialize, FromRow, utoipa::ToSchema)]
pub struct OperationLogView {
    pub id: i64,
    pub user_id: Option<i64>,
    pub username: String,
    pub module: String,
    pub action: String,
    pub target: String,
    /// The request's parameters with every secret replaced by `***`.
    pub params: Option<serde_json::Value>,
    pub success: bool,
    pub error_message: String,
    pub duration_ms: i64,
    pub ip: Option<String>,
    pub request_id: String,
    pub created_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("a well-formed moment")
            .with_timezone(&Utc)
    }

    fn field_of(error: crate::error::AppError) -> String {
        match error {
            crate::error::AppError::Validation { field, .. } => field,
            other => panic!("not a validation error: {other}"),
        }
    }

    #[test]
    fn a_range_is_read_from_what_a_query_string_says() {
        assert_eq!(
            TimeRange::parse(None, Some("  ")).expect("nothing asked"),
            TimeRange::default()
        );

        let range = TimeRange::parse(Some("2026-12-11T00:00:00Z"), Some("2026-12-12T00:00:00Z"))
            .expect("well formed");
        assert_eq!(range.from, Some(utc("2026-12-11T00:00:00Z")));
        assert_eq!(range.to, Some(utc("2026-12-12T00:00:00Z")));

        // The same instant from a clock on UTC+8, written properly and as a
        // form that let the query string turn its `+` into a space.
        for text in ["2026-12-11T08:00:00+08:00", "2026-12-11T08:00:00 08:00"] {
            let china = TimeRange::parse(Some(text), None).expect("an offset");
            assert_eq!(china.from, range.from, "{text}");
        }
        // Fractions of a second are kept as they are.
        let precise = TimeRange::parse(Some("2026-12-11T08:00:00.250+08:00"), None)
            .expect("an offset and a fraction");
        assert_eq!(
            precise.from.map(|at| at.timestamp_millis()),
            range.from.map(|at| at.timestamp_millis() + 250)
        );
        // A space for the `T` is what RFC 3339 allows, and is left there.
        let spaced = TimeRange::parse(Some("2026-12-11 00:00:00Z"), None).expect("a space for T");
        assert_eq!(spaced.from, range.from);
    }

    #[test]
    fn a_range_that_cannot_be_read_names_its_end() {
        let cases: [(Option<&str>, Option<&str>, &str); 6] = [
            (Some("yesterday"), None, "from"),
            (Some("2026-12-11"), None, "from"),
            (Some("2026-13-45T00:00:00Z"), None, "from"),
            (None, Some("later"), "to"),
            (None, Some("2026-12-11"), "to"),
            // The end before the start is the end's fault.
            (
                Some("2026-12-12T00:00:00Z"),
                Some("2026-12-11T00:00:00Z"),
                "to",
            ),
        ];
        for (from, to, field) in cases {
            let error = TimeRange::parse(from, to).expect_err("not a range");
            assert_eq!(field_of(error), field, "{from:?} {to:?}");
        }
        // The same instant at both ends is an empty range, not a backwards one.
        assert!(
            TimeRange::parse(
                Some("2026-12-11T00:00:00Z"),
                Some("2026-12-11T08:00:00+08:00")
            )
            .is_ok()
        );
    }

    #[test]
    fn a_space_is_made_a_plus_only_where_an_offset_is() {
        for text in ["08", "08:00", "00:00"] {
            assert!(is_an_offset(text), "{text:?}");
        }
        for text in ["8:00", "08:0", "0800", "08:00:00", ""] {
            assert!(!is_an_offset(text), "{text:?}");
        }
        assert_eq!(
            repaired("2026-12-11T00:00:00.5 08:00"),
            "2026-12-11T00:00:00.5+08:00"
        );
        // A time is not an offset: it has seconds.
        assert_eq!(repaired("2026-12-11 00:00:00Z"), "2026-12-11 00:00:00Z");
        assert_eq!(repaired("2026-12-11T00:00:00Z"), "2026-12-11T00:00:00Z");
    }

    #[test]
    fn an_outcome_is_success_or_failure_or_not_asked() {
        assert_eq!(Outcome::parse(None).expect("nothing"), None);
        assert_eq!(Outcome::parse(Some(" ")).expect("nothing"), None);
        assert_eq!(
            Outcome::parse(Some(" success ")).expect("a result"),
            Some(Outcome::Succeeded)
        );
        assert_eq!(
            Outcome::parse(Some("failure")).expect("a result"),
            Some(Outcome::Failed)
        );
        assert!(Outcome::Succeeded.success() && !Outcome::Failed.success());
        let error = Outcome::parse(Some("maybe")).expect_err("not a result");
        assert_eq!(field_of(error), "result");
    }

    #[test]
    fn reasons_are_stored_as_stable_words() {
        for (reason, text) in [
            (LoginReason::Ok, "ok"),
            (LoginReason::WrongPassword, "wrong_password"),
            (LoginReason::UnknownUser, "unknown_user"),
            (LoginReason::Locked, "locked"),
            (LoginReason::Captcha, "captcha"),
            (LoginReason::Disabled, "disabled"),
            (LoginReason::RateLimited, "rate_limited"),
        ] {
            assert_eq!(reason.as_str(), text);
        }
    }

    #[test]
    fn only_the_ok_reason_counts_as_a_success() {
        let ok = LoginLog::new("ada", Some(1), LoginReason::Ok, None, "agent");
        let locked = LoginLog::new("ada", Some(1), LoginReason::Locked, None, "agent");
        assert!(ok.success);
        assert!(!locked.success);
    }

    #[test]
    fn values_are_clipped_to_what_the_columns_hold() {
        let long = "字".repeat(300);
        let log = LoginLog::new(&long, None, LoginReason::Ok, None, &long);
        assert_eq!(log.username.chars().count(), MAX_USERNAME);
        assert_eq!(log.user_agent.chars().count(), MAX_USER_AGENT);
        // Counted in characters, not bytes.
        assert_eq!(clip("abcd", 2), "ab");
        assert_eq!(clip("ab", 8), "ab");
    }
}
