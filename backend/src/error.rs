//! The one error type every handler returns, and how it maps onto HTTP.
//!
//! [`AppError::Display`] is the message a user may see. Anything that could
//! help an attacker (SQL, addresses, stack traces) stays in the `source` chain
//! and goes to the log only.

use std::sync::Arc;

use axum::http::StatusCode;
use serde::Serialize;

pub type AppResult<T> = Result<T, AppError>;

/// An error kept for logging. Never sent to clients.
pub type ErrorSource = Arc<dyn std::error::Error + Send + Sync>;

/// What a refusal carries in the envelope's `data` when the client needs it
/// in order to act. Nothing in it helps an attacker: each field is written
/// for the user's screen or for the client's clock.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct RefusalDetail {
    /// 出错的输入，`VALIDATION_ERROR` 才有。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// 它错在哪里。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// 要等多久，`ACCOUNT_LOCKED` 和 `RATE_LIMITED` 才有。`Retry-After` 响应头说的是同一件事。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_secs: Option<i64>,
    /// 框架自己对一个读不了的请求的解释，比如这个路由不存在。只有客户端的错误才有。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl RefusalDetail {
    /// A refusal whose client has to wait.
    pub fn waiting(retry_after_secs: i64) -> Self {
        Self {
            retry_after_secs: Some(retry_after_secs),
            ..Self::default()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The request is malformed; `field` names the offending input.
    #[error("{message}")]
    Validation { field: String, message: String },

    /// No valid login. The client should refresh its token or log in again.
    #[error("{message}")]
    Unauthorized { message: String },

    /// Logged in, but not allowed to do this.
    #[error("没有权限执行此操作")]
    Forbidden,

    #[error("{message}")]
    NotFound { message: String },

    #[error("{message}")]
    Conflict { message: String },

    /// A business rule refused the request, with a code of its own: the
    /// client has to branch on it (show a captcha, wait for the lock to lift,
    /// change the initial password). Built through the named constructors
    /// below, so a code and its status can never be mixed up.
    #[error("{message}")]
    Rejected {
        code: &'static str,
        status: StatusCode,
        message: String,
        /// Boxed: an `AppError` travels through every `Result` in the
        /// service, and has to stay small enough to (see
        /// `an_error_stays_small_enough_to_travel`).
        data: Option<Box<RefusalDetail>>,
    },

    #[error("请求过于频繁，请稍后再试")]
    RateLimited,

    /// An unexpected failure inside this service. Details go to the log only.
    #[error("服务内部出错了，请稍后再试")]
    Internal {
        #[source]
        source: Option<ErrorSource>,
    },

    /// A dependency (MySQL, Redis, the AI service) is unreachable or failing.
    #[error("依赖的服务暂时不可用，请稍后再试")]
    Upstream {
        #[source]
        source: Option<ErrorSource>,
    },

    /// An error raised by the HTTP framework itself (wrong method, body too
    /// large, a timeout, a rejected extractor), kept with its original status.
    #[error("{message}")]
    Request {
        code: &'static str,
        status: StatusCode,
        message: String,
        /// The framework's own explanation. For client errors only.
        detail: Option<String>,
    },
}

impl AppError {
    pub fn validation(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Validation {
            field: field.into(),
            message: message.into(),
        }
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::Unauthorized {
            message: message.into(),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound {
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict {
            message: message.into(),
        }
    }

    /// A business refusal without extra detail.
    pub fn rejected(code: &'static str, status: StatusCode, message: impl Into<String>) -> Self {
        Self::Rejected {
            code,
            status,
            message: message.into(),
            data: None,
        }
    }

    /// A business refusal that carries something the client needs.
    pub fn rejected_with_data(
        code: &'static str,
        status: StatusCode,
        message: impl Into<String>,
        data: RefusalDetail,
    ) -> Self {
        Self::Rejected {
            code,
            status,
            message: message.into(),
            data: Some(Box::new(data)),
        }
    }

    /// Wrong username or password. One message covers both, so nobody can
    /// find out which usernames exist.
    pub fn invalid_credentials() -> Self {
        Self::rejected(
            "INVALID_CREDENTIALS",
            StatusCode::UNAUTHORIZED,
            "用户名或密码不正确",
        )
    }

    /// Too many failures on this account: the next attempt needs a captcha.
    pub fn captcha_required() -> Self {
        Self::rejected(
            "CAPTCHA_REQUIRED",
            StatusCode::PRECONDITION_REQUIRED,
            "请输入验证码",
        )
    }

    pub fn invalid_captcha() -> Self {
        Self::rejected("INVALID_CAPTCHA", StatusCode::BAD_REQUEST, "验证码不正确")
    }

    /// The account is locked for `lockout_secs` more seconds.
    pub fn account_locked(lockout_secs: i64) -> Self {
        Self::rejected_with_data(
            "ACCOUNT_LOCKED",
            StatusCode::LOCKED,
            "账号已被锁定，请稍后再试",
            RefusalDetail::waiting(lockout_secs),
        )
    }

    pub fn account_disabled() -> Self {
        Self::rejected(
            "ACCOUNT_DISABLED",
            StatusCode::FORBIDDEN,
            "账号已被停用，请联系管理员",
        )
    }

    /// Logged in, but still on the initial password. Only the endpoints that
    /// let the user change it are open until then.
    pub fn password_change_required() -> Self {
        Self::rejected(
            "PASSWORD_CHANGE_REQUIRED",
            StatusCode::FORBIDDEN,
            "请先修改初始密码",
        )
    }

    /// Self-registration is switched off on this installation.
    pub fn registration_disabled() -> Self {
        Self::rejected(
            "REGISTRATION_DISABLED",
            StatusCode::FORBIDDEN,
            "本系统未开放自助注册，请联系管理员开通账号",
        )
    }

    /// Too many attempts from one address. The client is told when to come
    /// back.
    pub fn rate_limited_retry(retry_after_secs: i64) -> Self {
        Self::rejected_with_data(
            "RATE_LIMITED",
            StatusCode::TOO_MANY_REQUESTS,
            "请求过于频繁，请稍后再试",
            RefusalDetail::waiting(retry_after_secs.max(1)),
        )
    }

    /// The refresh cookie is missing, unknown, expired, or was already used.
    pub fn refresh_token_invalid() -> Self {
        Self::rejected(
            "REFRESH_TOKEN_INVALID",
            StatusCode::UNAUTHORIZED,
            "登录已失效，请重新登录",
        )
    }

    /// The detail a business refusal carries for the client, if any.
    pub fn data(&self) -> Option<&RefusalDetail> {
        match self {
            Self::Rejected { data, .. } => data.as_deref(),
            _ => None,
        }
    }

    pub fn internal(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Internal {
            source: Some(Arc::new(source)),
        }
    }

    pub fn upstream(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Upstream {
            source: Some(Arc::new(source)),
        }
    }

    /// An internal error that has no underlying error object: a broken
    /// invariant. The message is logged, never shown.
    pub fn bug(message: impl Into<String>) -> Self {
        Self::internal(std::io::Error::other(message.into()))
    }

    /// The error that corresponds to a status code produced by the framework.
    pub fn from_status(status: StatusCode) -> Self {
        let (code, message): (&'static str, &str) = match status.as_u16() {
            400 => ("VALIDATION_ERROR", "请求参数有误"),
            401 => ("UNAUTHORIZED", "请先登录"),
            403 => ("FORBIDDEN", "没有权限执行此操作"),
            404 => ("NOT_FOUND", "请求的资源不存在"),
            405 => ("METHOD_NOT_ALLOWED", "该接口不支持这种请求方法"),
            408 => ("REQUEST_TIMEOUT", "请求处理超时，请稍后重试"),
            409 => ("CONFLICT", "请求与当前状态冲突"),
            413 => ("PAYLOAD_TOO_LARGE", "请求内容过大"),
            415 => ("UNSUPPORTED_MEDIA_TYPE", "请求的内容格式不受支持"),
            422 => ("VALIDATION_ERROR", "请求参数未通过校验"),
            429 => ("RATE_LIMITED", "请求过于频繁，请稍后再试"),
            502..=504 => ("UPSTREAM_UNAVAILABLE", "依赖的服务暂时不可用，请稍后再试"),
            code if code >= 500 => ("INTERNAL_ERROR", "服务内部出错了，请稍后再试"),
            _ => ("ERROR", "请求未能完成"),
        };
        Self::Request {
            code,
            status,
            message: message.to_owned(),
            detail: None,
        }
    }

    pub(crate) fn with_detail(mut self, detail: Option<String>) -> Self {
        if let Self::Request { detail: slot, .. } = &mut self {
            *slot = detail;
        }
        self
    }

    /// Stable, machine-readable code. Clients branch on this, never on the text.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation { .. } => "VALIDATION_ERROR",
            Self::Unauthorized { .. } => "UNAUTHORIZED",
            Self::Forbidden => "FORBIDDEN",
            Self::NotFound { .. } => "NOT_FOUND",
            Self::Conflict { .. } => "CONFLICT",
            Self::Rejected { code, .. } => code,
            Self::RateLimited => "RATE_LIMITED",
            Self::Internal { .. } => "INTERNAL_ERROR",
            Self::Upstream { .. } => "UPSTREAM_UNAVAILABLE",
            Self::Request { code, .. } => code,
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::Validation { .. } => StatusCode::BAD_REQUEST,
            Self::Unauthorized { .. } => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound { .. } => StatusCode::NOT_FOUND,
            Self::Conflict { .. } => StatusCode::CONFLICT,
            Self::Rejected { status, .. } => *status,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::Internal { .. } => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Upstream { .. } => StatusCode::BAD_GATEWAY,
            Self::Request { status, .. } => *status,
        }
    }

    /// The chain of underlying error messages, outermost first. For logs only.
    pub fn detail(&self) -> String {
        let mut chain = Vec::new();
        let mut source = std::error::Error::source(self);
        while let Some(error) = source {
            chain.push(error.to_string());
            source = error.source();
        }
        chain.join(": ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_has_its_own_status_and_code() {
        let cases: Vec<(AppError, StatusCode, &str)> = vec![
            (
                AppError::validation("name", "必填"),
                StatusCode::BAD_REQUEST,
                "VALIDATION_ERROR",
            ),
            (
                AppError::unauthorized("请先登录"),
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
            ),
            (AppError::Forbidden, StatusCode::FORBIDDEN, "FORBIDDEN"),
            (
                AppError::not_found("不存在"),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (
                AppError::conflict("已存在"),
                StatusCode::CONFLICT,
                "CONFLICT",
            ),
            (
                AppError::RateLimited,
                StatusCode::TOO_MANY_REQUESTS,
                "RATE_LIMITED",
            ),
            (
                AppError::bug("invariant"),
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
            ),
            (
                AppError::upstream(std::io::Error::other("down")),
                StatusCode::BAD_GATEWAY,
                "UPSTREAM_UNAVAILABLE",
            ),
            (
                AppError::from_status(StatusCode::METHOD_NOT_ALLOWED),
                StatusCode::METHOD_NOT_ALLOWED,
                "METHOD_NOT_ALLOWED",
            ),
        ];
        for (error, status, code) in cases {
            assert_eq!(error.status(), status, "{code}");
            assert_eq!(error.code(), code);
        }
    }

    #[test]
    fn rejected_carries_its_own_code_status_and_data() {
        let error = AppError::rejected_with_data(
            "ACCOUNT_LOCKED",
            StatusCode::LOCKED,
            "账号已被锁定，请稍后再试",
            RefusalDetail::waiting(900),
        );
        assert_eq!(error.code(), "ACCOUNT_LOCKED");
        assert_eq!(error.status(), StatusCode::LOCKED);
        assert_eq!(error.to_string(), "账号已被锁定，请稍后再试");
        assert_eq!(error.data(), Some(&RefusalDetail::waiting(900)));
        assert_eq!(error.detail(), "", "nothing is hidden behind it");

        let bare = AppError::rejected("X", StatusCode::IM_A_TEAPOT, "x");
        assert_eq!(bare.data(), None);
    }

    #[test]
    fn every_business_error_has_its_documented_code_and_status() {
        let cases = vec![
            (
                AppError::registration_disabled(),
                "REGISTRATION_DISABLED",
                StatusCode::FORBIDDEN,
            ),
            (
                AppError::rate_limited_retry(30),
                "RATE_LIMITED",
                StatusCode::TOO_MANY_REQUESTS,
            ),
            (
                AppError::invalid_credentials(),
                "INVALID_CREDENTIALS",
                StatusCode::UNAUTHORIZED,
            ),
            (
                AppError::captcha_required(),
                "CAPTCHA_REQUIRED",
                StatusCode::PRECONDITION_REQUIRED,
            ),
            (
                AppError::invalid_captcha(),
                "INVALID_CAPTCHA",
                StatusCode::BAD_REQUEST,
            ),
            (
                AppError::account_locked(900),
                "ACCOUNT_LOCKED",
                StatusCode::LOCKED,
            ),
            (
                AppError::account_disabled(),
                "ACCOUNT_DISABLED",
                StatusCode::FORBIDDEN,
            ),
            (
                AppError::password_change_required(),
                "PASSWORD_CHANGE_REQUIRED",
                StatusCode::FORBIDDEN,
            ),
            (
                AppError::refresh_token_invalid(),
                "REFRESH_TOKEN_INVALID",
                StatusCode::UNAUTHORIZED,
            ),
        ];
        for (error, code, status) in cases {
            assert_eq!(error.code(), code);
            assert_eq!(error.status(), status, "{code}");
            assert!(
                !error.to_string().is_empty(),
                "{code} needs a message for users"
            );
        }
    }

    #[test]
    fn a_locked_account_is_told_how_long_to_wait() {
        let error = AppError::account_locked(300);
        assert_eq!(error.data(), Some(&RefusalDetail::waiting(300)));
    }

    #[test]
    fn an_error_stays_small_enough_to_travel() {
        // An `AppError` is the `Err` of nearly every fallible call in the
        // service, so it is copied from return value to return value all
        // day. What it carries for a client is on the heap for that reason;
        // clippy (`result_large_err`) holds the type to the same limit.
        assert!(
            std::mem::size_of::<AppError>() <= 128,
            "{} bytes: put more of it on the heap",
            std::mem::size_of::<AppError>()
        );
    }

    #[test]
    fn the_detail_on_the_wire_is_what_the_document_is_written_from() {
        let shown = serde_json::to_value(RefusalDetail::waiting(900)).expect("serializes");
        assert_eq!(shown, serde_json::json!({ "retry_after_secs": 900 }));

        let shown = serde_json::to_value(RefusalDetail {
            field: Some("username".to_owned()),
            message: Some("已被使用".to_owned()),
            ..RefusalDetail::default()
        })
        .expect("serializes");
        assert_eq!(
            shown,
            serde_json::json!({ "field": "username", "message": "已被使用" })
        );

        // Nothing that is not there is sent as `null`.
        let shown = serde_json::to_value(RefusalDetail::default()).expect("serializes");
        assert_eq!(shown, serde_json::json!({}));
    }

    #[test]
    fn login_failures_do_not_say_which_part_was_wrong() {
        // "No such user" and "wrong password" must be indistinguishable.
        let message = AppError::invalid_credentials().to_string();
        for leak in ["用户名不存在", "密码错误"] {
            assert!(!message.contains(leak), "{message}");
        }
    }

    #[test]
    fn user_message_never_contains_internal_details() {
        let error = AppError::internal(std::io::Error::other("SELECT secret FROM users"));
        let shown = error.to_string();
        assert!(!shown.contains("SELECT"), "{shown}");
        assert!(
            error.detail().contains("SELECT"),
            "the log side must keep the detail"
        );
    }

    #[test]
    fn detail_joins_the_whole_chain() {
        use std::error::Error;
        #[derive(Debug)]
        struct Outer;
        #[derive(Debug)]
        struct Inner;
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("outer")
            }
        }
        impl std::fmt::Display for Inner {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("inner")
            }
        }
        impl Error for Outer {
            fn source(&self) -> Option<&(dyn Error + 'static)> {
                Some(&Inner)
            }
        }
        impl Error for Inner {}

        let error = AppError::internal(Outer);
        assert_eq!(error.detail(), "outer: inner");
    }

    #[test]
    fn framework_statuses_map_to_distinct_codes() {
        assert_eq!(
            AppError::from_status(StatusCode::PAYLOAD_TOO_LARGE).code(),
            "PAYLOAD_TOO_LARGE"
        );
        assert_eq!(
            AppError::from_status(StatusCode::REQUEST_TIMEOUT).code(),
            "REQUEST_TIMEOUT"
        );
        assert_eq!(
            AppError::from_status(StatusCode::SERVICE_UNAVAILABLE).code(),
            "UPSTREAM_UNAVAILABLE"
        );
        assert_eq!(
            AppError::from_status(StatusCode::IM_A_TEAPOT).code(),
            "ERROR"
        );
    }
}
