//! The JSON envelope every API response uses, and the extractor that builds it.
//!
//! ```text
//! { "code": "OK", "message": "ok", "data": ..., "request_id": "..." }
//! ```
//!
//! A success has `code: "OK"`. Everything else has a stable machine-readable
//! `code`, an HTTP status that tells the truth, and a message that is safe to
//! show to a user. `request_id` matches the `X-Request-ID` response header, so a
//! user who reports a problem can be traced back to exactly one log line.

use axum::{
    Json,
    extract::FromRequestParts,
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER},
    },
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::{
    error::{AppError, RefusalDetail},
    middleware::request_id::RequestId,
};

pub const CODE_OK: &str = "OK";
pub const HEADER_REQUEST_ID: &str = "x-request-id";

/// Framework error bodies are capped at this many bytes when copied into the envelope.
const MAX_ERROR_DETAIL_BYTES: usize = 2048;

#[derive(Serialize, utoipa::ToSchema)]
pub struct ApiEnvelope<T> {
    /// `"OK"`. Anything else is a refusal: the same envelope, with what the
    /// client needs in `data` ([`RefusalDetail`]) when there is something.
    #[schema(value_type = String)]
    pub code: &'static str,
    pub message: String,
    /// Always there: `null` when the answer carries nothing.
    #[schema(required = true)]
    pub data: Option<T>,
    pub request_id: String,
}

/// Extractor for handlers: knows the request ID, so it can answer in the envelope.
///
/// ```ignore
/// async fn handler(api: Api, State(state): State<Arc<AppState>>) -> Response {
///     api.result(list_users(&state).await)
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Api {
    request_id: String,
}

impl Api {
    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    pub fn ok<T: Serialize>(self, data: T) -> Response {
        self.envelope(StatusCode::OK, CODE_OK, "ok", Some(data))
    }

    /// Answer with `result`, whichever way it goes.
    pub fn result<T: Serialize>(self, result: Result<T, AppError>) -> Response {
        match result {
            Ok(data) => self.ok(data),
            Err(error) => self.error(error),
        }
    }

    /// Answer with a refusal.
    pub fn error(self, error: AppError) -> Response {
        error_response(&self.request_id, &error)
    }

    /// Answer with `result` as a creation: 201 when it went through.
    pub fn created<T: Serialize>(self, result: Result<T, AppError>) -> Response {
        match result {
            Ok(data) => self.envelope(StatusCode::CREATED, CODE_OK, "ok", Some(data)),
            Err(error) => self.error(error),
        }
    }

    fn envelope<T: Serialize>(
        self,
        status: StatusCode,
        code: &'static str,
        message: &str,
        data: Option<T>,
    ) -> Response {
        (
            status,
            Json(ApiEnvelope {
                code,
                message: message.to_owned(),
                data,
                request_id: self.request_id,
            }),
        )
            .into_response()
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Api {
    /// Always a finished response: there is nothing for a caller to recover.
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        match parts.extensions.get::<RequestId>() {
            Some(request_id) => Ok(Self {
                request_id: request_id.0.clone(),
            }),
            // Only reachable from a router built without the request-id layer.
            None => Err(error_response(
                "",
                &AppError::bug("request id middleware is not installed"),
            )),
        }
    }
}

pub fn error_response(request_id: &str, error: &AppError) -> Response {
    log_error(error);
    let status = error.status();
    let mut response = (
        status,
        Json(ApiEnvelope {
            code: error.code(),
            message: error.to_string(),
            data: envelope_data(error),
            request_id: request_id.to_owned(),
        }),
    )
        .into_response();
    // A client that is told to wait is told for how long in the header its
    // HTTP library reads on its own, not only in the body.
    if let Some(secs) = seconds_to_wait(error) {
        response.headers_mut().insert(
            RETRY_AFTER,
            HeaderValue::from_str(&secs.to_string()).expect("digits are a valid header value"),
        );
    }
    response
}

/// For how long a refusal says the client should wait, if it says.
fn seconds_to_wait(error: &AppError) -> Option<i64> {
    error.data()?.retry_after_secs.filter(|secs| *secs > 0)
}

/// axum and tower answer some invalid requests with an empty or plain-text body
/// (unknown route, wrong method, body too large, a timeout, a rejected
/// extractor). This gives every one of them the standard envelope.
pub async fn normalize_error_response(response: Response, request_id: &str) -> Response {
    let status = response.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return response;
    }
    let is_json = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if is_json {
        return response;
    }

    let (parts, body) = response.into_parts();
    let detail = match axum::body::to_bytes(body, MAX_ERROR_DETAIL_BYTES).await {
        Ok(bytes) => String::from_utf8_lossy(&bytes).trim().to_owned(),
        Err(_) => String::new(),
    };
    let detail = (!detail.is_empty()).then_some(detail);
    let mut enveloped = error_response(
        request_id,
        &AppError::from_status(status).with_detail(detail),
    );

    // Security headers and similar were set on the way out by inner layers;
    // the envelope replaces the body, not them.
    for (name, value) in parts.headers {
        // A header name is `None` only for pseudo-headers, which never get here.
        if let Some(name) = name
            && name != CONTENT_TYPE
            && name != CONTENT_LENGTH
        {
            enveloped.headers_mut().entry(name).or_insert(value);
        }
    }
    enveloped
}

/// What a refusal carries in `data`: only what the client needs in order
/// to act, never why the server failed.
fn envelope_data(error: &AppError) -> Option<RefusalDetail> {
    match error {
        AppError::Validation { field, message } => Some(RefusalDetail {
            field: Some(field.clone()),
            message: Some(message.clone()),
            ..RefusalDetail::default()
        }),
        // A business refusal hands the client what it needs in order to react.
        AppError::Rejected { data, .. } => data.as_deref().cloned(),
        // Framework rejections explain themselves in English. Keep that text for
        // client developers, but never for server-side failures.
        AppError::Request {
            detail: Some(detail),
            status,
            ..
        } if status.is_client_error() => Some(RefusalDetail {
            detail: Some(detail.clone()),
            ..RefusalDetail::default()
        }),
        _ => None,
    }
}

fn log_error(error: &AppError) {
    let code = error.code();
    match error {
        AppError::Internal { .. } | AppError::Upstream { .. } => {
            tracing::error!(code, detail = %error.detail(), "request failed")
        }
        AppError::Request { status, .. } if status.is_server_error() => {
            tracing::error!(code, detail = %error.detail(), "request failed")
        }
        AppError::Validation { .. } => tracing::debug!(code, "request rejected"),
        _ => tracing::warn!(code, "request rejected"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::Request;

    async fn json_of(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn error_response_carries_the_four_fields() {
        let response = error_response("req-1", &AppError::not_found("用户不存在"));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body = json_of(response).await;
        for field in ["code", "message", "data", "request_id"] {
            assert!(body.get(field).is_some(), "missing {field} in {body}");
        }
        assert_eq!(body["code"], "NOT_FOUND");
        assert_eq!(body["request_id"], "req-1");
        assert_eq!(body["message"], "用户不存在");
        assert!(body["data"].is_null());
    }

    #[tokio::test]
    async fn validation_error_adds_the_field() {
        let response = error_response("req-2", &AppError::validation("name", "不能为空"));
        let body = json_of(response).await;
        assert_eq!(body["data"]["field"], "name");
        assert_eq!(body["data"]["message"], "不能为空");
    }

    #[tokio::test]
    async fn internal_error_hides_its_details() {
        let error = AppError::internal(std::io::Error::other("SELECT password FROM users"));
        let body = json_of(error_response("req-3", &error)).await;
        let text = body.to_string();
        assert!(!text.contains("SELECT"), "{text}");
        assert_eq!(body["code"], "INTERNAL_ERROR");
    }

    #[tokio::test]
    async fn rejected_error_puts_its_data_in_the_envelope() {
        let error = AppError::rejected_with_data(
            "ACCOUNT_LOCKED",
            StatusCode::LOCKED,
            "账号已被锁定",
            RefusalDetail::waiting(60),
        );
        let response = error_response("req-11", &error);
        assert_eq!(response.status(), StatusCode::LOCKED);
        let body = json_of(response).await;
        assert_eq!(body["code"], "ACCOUNT_LOCKED");
        assert_eq!(body["message"], "账号已被锁定");
        assert_eq!(body["data"]["retry_after_secs"], 60);
        assert_eq!(body["request_id"], "req-11");
    }

    #[tokio::test]
    async fn an_answer_that_makes_the_client_wait_says_for_how_long() {
        let response = error_response("req-12", &AppError::rate_limited_retry(42));
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[RETRY_AFTER], "42");

        let response = error_response("req-13", &AppError::account_locked(300));
        assert_eq!(response.status(), StatusCode::LOCKED);
        assert_eq!(response.headers()[RETRY_AFTER], "300");

        // Only refusals that carry a wait.
        let response = error_response("req-14", &AppError::not_found("没有"));
        assert!(response.headers().get(RETRY_AFTER).is_none());
    }

    #[tokio::test]
    async fn a_creation_answers_201_and_a_refusal_keeps_its_own_status() {
        let mut parts = Request::builder().uri("/").body(()).unwrap().into_parts().0;
        parts.extensions.insert(RequestId("req-15".to_owned()));
        let api = Api::from_request_parts(&mut parts, &()).await.unwrap();

        let response = api.clone().created(Ok::<_, AppError>(vec!["a"]));
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = json_of(response).await;
        assert_eq!(body["data"], serde_json::json!(["a"]));

        let response = api.created::<()>(Err(AppError::validation("username", "已被使用")));
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = json_of(response).await;
        assert_eq!(body["data"]["field"], "username");
        assert_eq!(body["request_id"], "req-15");
    }

    fn plain(status: StatusCode, text: &'static str) -> Response {
        (status, text).into_response()
    }

    #[tokio::test]
    async fn normalize_wraps_plain_framework_errors() {
        let response = normalize_error_response(
            plain(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed"),
            "req-4",
        )
        .await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let body = json_of(response).await;
        assert_eq!(body["code"], "METHOD_NOT_ALLOWED");
        assert_eq!(body["request_id"], "req-4");
        assert_eq!(body["data"]["detail"], "Method Not Allowed");
    }

    #[tokio::test]
    async fn normalize_leaves_successful_responses_alone() {
        let original = plain(StatusCode::OK, "healthy");
        let normalized = normalize_error_response(original, "req-5").await;
        let text = String::from_utf8(
            axum::body::to_bytes(normalized.into_body(), 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert_eq!(text, "healthy");
    }

    #[tokio::test]
    async fn normalize_does_not_wrap_a_json_error_twice() {
        let original = error_response("req-6", &AppError::not_found("已经是响应包"));
        let normalized = normalize_error_response(original, "req-7").await;
        let body = json_of(normalized).await;
        assert_eq!(body["request_id"], "req-6");
        assert!(body["data"].is_null());
    }

    #[tokio::test]
    async fn normalize_keeps_headers_that_inner_layers_set() {
        let mut original = plain(StatusCode::NOT_FOUND, "");
        original.headers_mut().insert(
            axum::http::header::X_CONTENT_TYPE_OPTIONS,
            "nosniff".parse().unwrap(),
        );
        let normalized = normalize_error_response(original, "req-10").await;
        assert_eq!(normalized.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            normalized.headers()[axum::http::header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert!(normalized.headers().get(CONTENT_LENGTH).is_none());
    }

    #[tokio::test]
    async fn server_errors_do_not_expose_the_framework_body() {
        let response = normalize_error_response(
            plain(StatusCode::INTERNAL_SERVER_ERROR, "internal detail"),
            "req-8",
        )
        .await;
        let body = json_of(response).await;
        assert!(body["data"].is_null(), "{body}");
    }

    #[tokio::test]
    async fn body_of_a_request_is_accepted_by_the_api_extractor() {
        let mut parts = Request::builder().uri("/").body(()).unwrap().into_parts().0;
        parts.extensions.insert(RequestId("req-9".to_owned()));
        let api = Api::from_request_parts(&mut parts, &()).await.unwrap();
        let response = api.ok(vec!["a", "b"]);
        let body = json_of(response).await;
        assert_eq!(body["code"], CODE_OK);
        assert_eq!(body["data"], serde_json::json!(["a", "b"]));
        assert_eq!(body["request_id"], "req-9");
    }
}
