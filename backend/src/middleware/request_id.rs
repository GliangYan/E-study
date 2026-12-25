//! Gives every request an ID and writes one access-log line per request.
//!
//! The ID is returned in the `X-Request-ID` header and in the `request_id`
//! field of every response body, and it is attached to every service call, so
//! one user-reported ID leads to exactly the related log lines.

use std::time::Instant;

use axum::{
    extract::Request,
    http::{HeaderValue, header::HeaderName},
    middleware::Next,
    response::Response,
};
use uuid::Uuid;

use crate::response::{HEADER_REQUEST_ID, normalize_error_response};

pub const REQUEST_ID_HEADER: HeaderName = HeaderName::from_static(HEADER_REQUEST_ID);

/// A caller-supplied ID longer than this is replaced, not logged.
const MAX_INCOMING_ID_LEN: usize = 128;

/// The ID of the current request. Available to handlers as `Extension<RequestId>`.
#[derive(Clone, Debug)]
pub struct RequestId(pub String);

pub async fn request_id(mut request: Request, next: Next) -> Response {
    let request_id = incoming_id(&request)
        .map(str::to_owned)
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    let method = request.method().to_owned();
    let path = request.uri().path().to_owned();
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));

    let started = Instant::now();
    let mut response = next.run(request).await;
    // Outermost layer, so framework errors from any inner layer end up here.
    response = normalize_error_response(response, &request_id).await;
    response.headers_mut().insert(
        REQUEST_ID_HEADER,
        HeaderValue::from_str(&request_id).expect("request ids are visible ASCII"),
    );

    tracing::info!(
        request_id = %request_id,
        method = %method,
        path = %path,
        status = response.status().as_u16(),
        duration_ms = started.elapsed().as_millis() as u64,
        "request completed",
    );
    response
}

/// Accept a caller-supplied ID only when it is short, printable ASCII. It ends
/// up in log files, so newlines and other control characters must never get in.
fn incoming_id<B>(request: &axum::http::Request<B>) -> Option<&str> {
    let value = request.headers().get(REQUEST_ID_HEADER)?.to_str().ok()?;
    let value = value.trim();
    let acceptable = (1..=MAX_INCOMING_ID_LEN).contains(&value.len())
        && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte));
    acceptable.then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request whose only custom header is `bytes` under the request-ID name.
    /// `from_bytes` accepts what a real parser would accept (visible ASCII and
    /// obs-text); a newline or DEL cannot even be built, which is why they are
    /// not cases here.
    fn id_from_bytes(bytes: &[u8]) -> Option<String> {
        let mut request = axum::http::Request::builder().uri("/").body(()).unwrap();
        request
            .headers_mut()
            .insert(REQUEST_ID_HEADER, HeaderValue::from_bytes(bytes).unwrap());
        incoming_id(&request).map(str::to_owned)
    }

    #[test]
    fn absent_id_means_generate_one() {
        let request = axum::http::Request::builder().uri("/").body(()).unwrap();
        assert_eq!(incoming_id(&request), None);
    }

    #[test]
    fn valid_ids_are_kept() {
        assert_eq!(
            id_from_bytes(b"req-abc-123").as_deref(),
            Some("req-abc-123")
        );
    }

    #[test]
    fn non_ascii_or_oversized_ids_are_replaced() {
        assert_eq!(id_from_bytes("中文".as_bytes()).as_deref(), None);
        assert_eq!(id_from_bytes(&[b'x'; 129]).as_deref(), None);
    }
}
