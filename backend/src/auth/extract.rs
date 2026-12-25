//! What a handler can ask for about who is calling.
//!
//! - [`Caller`]: the connection the request came in on, for rate limits and
//!   logs. It never rejects a request.
//! - [`SignedIn`]: a logged-in user, whatever state their account is in. The
//!   few endpoints that exist to get an account into order take this one.
//! - [`CurrentUser`]: a logged-in user who is free to use the application,
//!   with what they may do. Every business endpoint takes this one, so that
//!   the check cannot be forgotten; [`super::guard`] adds a permission on top.
//!
//! An access token counts only while its session exists, which is what makes
//! logout immediate. That check is [`AuthService::principal`], and it costs
//! one Redis read per request. The permissions cost one more, from the cache
//! in [`PermissionService`].

use std::{convert::Infallible, ops::Deref, sync::Arc};

use axum::{
    extract::FromRequestParts,
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{AUTHORIZATION, USER_AGENT, WWW_AUTHENTICATE},
        request::Parts,
    },
    response::Response,
};

use crate::{
    auth::{
        domain::{ClientInfo, NOT_SIGNED_IN, Principal, SESSION_OVER},
        service::AuthService,
    },
    error::AppError,
    middleware::request_id::RequestId,
    permission::{domain::PermissionSet, service::PermissionService},
    response::error_response,
    shared::client_ip::client_ip,
    state::AppState,
};

/// How much of a User-Agent is kept. It is the width of the column it ends
/// up in.
const USER_AGENT_MAX_CHARS: usize = 255;

/// The connection a request came in on.
#[derive(Debug, Clone)]
pub struct Caller(pub ClientInfo);

impl FromRequestParts<Arc<AppState>> for Caller {
    /// An unknown address is `None`, not a failure.
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self(client_info(
            parts,
            state.config.server.trust_forwarded_for,
        )))
    }
}

/// What is known about the connection a request came in on.
pub fn client_info(parts: &Parts, trust_forwarded_for: bool) -> ClientInfo {
    ClientInfo {
        ip: client_ip(parts, trust_forwarded_for),
        user_agent: parts
            .headers
            .get(USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .map(|agent| {
                agent
                    .chars()
                    // A tab is allowed in a header value, and is not
                    // welcome in a log line.
                    .map(|character| {
                        if character.is_control() {
                            ' '
                        } else {
                            character
                        }
                    })
                    .take(USER_AGENT_MAX_CHARS)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// A logged-in user: the access token was valid and its session is alive.
#[derive(Debug, Clone)]
pub struct SignedIn(pub Principal);

impl FromRequestParts<Arc<AppState>> for SignedIn {
    /// A finished 401 response. There is nothing for a caller to recover.
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let request_id = request_id_of(parts).to_owned();
        let presented = match bearer_token(&parts.headers) {
            Credentials::Absent => {
                return Err(refusal(
                    &request_id,
                    false,
                    AppError::unauthorized(NOT_SIGNED_IN),
                ));
            }
            Credentials::Unusable => {
                return Err(refusal(
                    &request_id,
                    true,
                    AppError::unauthorized(SESSION_OVER),
                ));
            }
            Credentials::Token(token) => token.to_owned(),
        };

        let claims = match state.jwt.verify(&presented) {
            Ok(claims) => claims,
            // Forged, damaged, expired: one answer for all three.
            Err(_) => {
                return Err(refusal(
                    &request_id,
                    true,
                    AppError::unauthorized(SESSION_OVER),
                ));
            }
        };
        AuthService::new(state.clone())
            .principal(&claims)
            .await
            .map(SignedIn)
            .map_err(|error| refusal(&request_id, true, error))
    }
}

/// A logged-in user who may use the application, and what they may do.
///
/// A user on an initial password is held here, with
/// [`AppError::password_change_required`], until they have changed it. The
/// endpoints that let them do exactly that take [`SignedIn`] instead.
///
/// The permissions are what the user holds at this moment, not at login:
/// they come from [`PermissionService`], which keeps them current.
///
/// Resolved once per request. The guard on a route and the handler behind it
/// both ask, and the second one is handed the first one's answer.
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub user_id: i64,
    pub username: String,
    pub session_id: String,
    pub permissions: PermissionSet,
}

impl FromRequestParts<Arc<AppState>> for CurrentUser {
    /// A finished response. There is nothing for a caller to recover.
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        if let Some(user) = parts.extensions.get::<CurrentUser>() {
            return Ok(user.clone());
        }
        let principal = SignedIn::from_request_parts(parts, state).await?.0;
        if principal.must_change_password {
            return Err(error_response(
                request_id_of(parts),
                &AppError::password_change_required(),
            ));
        }
        let request_id = request_id_of(parts).to_owned();
        let grants = PermissionService::from_state(state)
            .resolve(principal.user_id)
            .await
            .map_err(|error| error_response(&request_id, &error))?;
        let user = Self {
            user_id: principal.user_id,
            username: principal.username,
            session_id: principal.session_id,
            permissions: grants.permissions,
        };
        parts.extensions.insert(user.clone());
        Ok(user)
    }
}

impl Deref for Caller {
    type Target = ClientInfo;

    fn deref(&self) -> &ClientInfo {
        &self.0
    }
}

impl Deref for SignedIn {
    type Target = Principal;

    fn deref(&self) -> &Principal {
        &self.0
    }
}

/// What the `Authorization` header holds.
#[derive(Debug, PartialEq, Eq)]
enum Credentials<'a> {
    /// No header at all.
    Absent,
    /// A header, but no bearer token in it.
    Unusable,
    /// A bearer token, as presented.
    Token(&'a str),
}

fn bearer_token(headers: &HeaderMap) -> Credentials<'_> {
    let mut values = headers.get_all(AUTHORIZATION).iter();
    let Some(value) = values.next() else {
        return Credentials::Absent;
    };
    // Two `Authorization` headers are read differently by different
    // intermediaries. The first does not quietly win.
    if values.next().is_some() {
        return Credentials::Unusable;
    }
    let Ok(value) = value.to_str() else {
        return Credentials::Unusable;
    };
    // The scheme is case-insensitive; the token is what follows it.
    let Some((scheme, token)) = value.split_once(' ') else {
        return Credentials::Unusable;
    };
    if !scheme.eq_ignore_ascii_case("Bearer") {
        return Credentials::Unusable;
    }
    match token.trim() {
        "" => Credentials::Unusable,
        token => Credentials::Token(token),
    }
}

/// The 401 for a request without a usable access token. RFC 6750 has the
/// server name the scheme it wanted, and say when what came was a token that
/// did not hold up.
fn refusal(request_id: &str, token_was_presented: bool, error: AppError) -> Response {
    let mut response = error_response(request_id, &error);
    if response.status() == StatusCode::UNAUTHORIZED {
        let challenge = if token_was_presented {
            r#"Bearer error="invalid_token""#
        } else {
            "Bearer"
        };
        response
            .headers_mut()
            .insert(WWW_AUTHENTICATE, HeaderValue::from_static(challenge));
    }
    response
}

/// The request's ID. Empty only on a router built without the request-id
/// layer.
pub(crate) fn request_id_of(parts: &Parts) -> &str {
    parts
        .extensions
        .get::<RequestId>()
        .map(|id| id.0.as_str())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    /// One `Authorization` header per value.
    fn headers(values: &[&'static str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[test]
    fn a_bearer_token_is_read_from_the_authorization_header() {
        assert_eq!(
            bearer_token(&headers(&["Bearer abc.def.ghi"])),
            Credentials::Token("abc.def.ghi")
        );
        // The scheme is case-insensitive, and the spacing is not fussy.
        assert_eq!(
            bearer_token(&headers(&["bearer abc.def.ghi"])),
            Credentials::Token("abc.def.ghi")
        );
        assert_eq!(
            bearer_token(&headers(&["Bearer   abc.def.ghi  "])),
            Credentials::Token("abc.def.ghi")
        );
    }

    #[test]
    fn anything_else_is_not_a_token() {
        assert_eq!(bearer_token(&HeaderMap::new()), Credentials::Absent);
        for value in [
            "Basic YWRhOnNlY3JldA==",
            "Bearer",
            "Bearer ",
            "Bearer    ",
            "abc.def.ghi",
        ] {
            assert_eq!(
                bearer_token(&headers(&[value])),
                Credentials::Unusable,
                "{value:?}"
            );
        }
    }

    #[test]
    fn two_authorization_headers_are_refused() {
        assert_eq!(
            bearer_token(&headers(&[
                "Bearer first.token.value",
                "Bearer second.token.value"
            ])),
            Credentials::Unusable
        );
    }

    #[test]
    fn the_user_agent_is_bounded_and_printable() {
        let mut parts = axum::http::Request::builder()
            .uri("/")
            .body(())
            .expect("request")
            .into_parts()
            .0;

        // Nothing sent, nothing claimed.
        assert_eq!(client_info(&parts, false).user_agent, "");
        assert_eq!(client_info(&parts, false).ip, None);

        let long = "a".repeat(300);
        parts
            .headers
            .insert(USER_AGENT, HeaderValue::from_str(&long).unwrap());
        assert_eq!(client_info(&parts, false).user_agent.len(), 255);

        parts.headers.insert(
            USER_AGENT,
            HeaderValue::from_str("Mozilla/5.0\t(X11; Linux x86_64)").unwrap(),
        );
        let info = client_info(&parts, false);
        assert_eq!(info.user_agent, "Mozilla/5.0 (X11; Linux x86_64)");
        assert!(!info.user_agent.chars().any(char::is_control));
    }
}
