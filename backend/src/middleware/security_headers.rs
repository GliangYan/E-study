//! Baseline response headers for a JSON API, and for the one page that is
//! not JSON.

use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{
        HeaderValue,
        header::{
            CACHE_CONTROL, CONTENT_SECURITY_POLICY, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
            X_FRAME_OPTIONS,
        },
    },
    middleware::Next,
    response::Response,
};

use crate::{routes::docs, state::AppState};

/// What every answer but one says: nothing in it is a script, and no other
/// site frames it.
const JSON_POLICY: &str = "default-src 'none'; frame-ancestors 'none'";

/// Needs the state for one thing: whether the page of the interface document
/// is served at all.
pub async fn security_headers(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let is_api = path.starts_with("/api/");
    // That page is the one answer with scripts in it, and it runs only the
    // policy written for it.
    let policy = if state.config.server.docs_enabled && docs::is_page(path) {
        docs::PAGE_POLICY
    } else {
        JSON_POLICY
    };
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    // API responses are per-user and must never be reused from a shared cache.
    if is_api {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}
