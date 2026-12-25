//! The guard on a protected route.
//!
//! Taking [`CurrentUser`] in a handler says "somebody has to be logged in,
//! and off their initial password". [`require_permission`] says "and they
//! have to hold this permission".
//!
//! It is a route layer, so it runs after routing: a path that matches nothing
//! still answers 404 to everybody, and a wrong method is still 405. What it
//! lets through is never for a cache to keep.

use std::sync::Arc;

use axum::{
    extract::{FromRequestParts, Request, State},
    http::{HeaderValue, header::CACHE_CONTROL},
    middleware::{Next, from_fn_with_state},
    response::Response,
    routing::MethodRouter,
};

use crate::{
    auth::extract::{CurrentUser, request_id_of},
    error::AppError,
    response::error_response,
    state::AppState,
};

/// `methods`, open only to a user who holds `code`.
///
/// ```ignore
/// .route("/users", require_permission(&state, "system:user:view", get(list_users)))
/// ```
pub fn require_permission(
    state: &Arc<AppState>,
    code: &'static str,
    methods: MethodRouter<Arc<AppState>>,
) -> MethodRouter<Arc<AppState>> {
    methods.route_layer(from_fn_with_state(
        Required {
            state: state.clone(),
            code,
        },
        enforce,
    ))
}

#[derive(Clone)]
struct Required {
    state: Arc<AppState>,
    code: &'static str,
}

async fn enforce(
    State(Required { state, code }): State<Required>,
    request: Request,
    next: Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    let request_id = request_id_of(&parts).to_owned();
    let mut response = match CurrentUser::from_request_parts(&mut parts, &state).await {
        Ok(user) if user.permissions.has(code) => next.run(Request::from_parts(parts, body)).await,
        // Logged in, and that is all that will be said about it.
        Ok(_) => error_response(&request_id, &AppError::Forbidden),
        // Not logged in, or on an initial password: the extractor's answer.
        Err(response) => response,
    };
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
