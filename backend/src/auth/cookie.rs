//! The refresh cookie.
//!
//! The refresh token travels as a cookie, and only as a cookie:
//!
//! - `HttpOnly`: no script can read it, whatever gets onto the page.
//! - `SameSite=Lax`: the browser does not attach it to a cross-site request,
//!   which is what a forged request would need.
//! - `Path`: it is sent to the auth endpoints and to nothing else, so no
//!   other request, access log or proxy carries the token around.
//! - `Secure` in production: never over plain HTTP.
//!
//! The value is `<session id>.<secret>`. Both are made of characters a cookie
//! value may contain, so nothing here is ever encoded.

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    extract::FromRequestParts,
    http::{HeaderValue, header, request::Parts},
};

use crate::{config::AuthConfig, routes::API_PREFIX, state::AppState};

/// Where the cookie is sent back to. Only the endpoints under `/auth` have
/// any use for it.
const AUTH_PATH: &str = "/auth";

#[derive(Debug, Clone)]
pub struct RefreshCookie {
    name: String,
    path: String,
    secure: bool,
    max_age: Duration,
}

impl RefreshCookie {
    pub fn new(name: &str, path: &str, secure: bool, max_age: Duration) -> Self {
        Self {
            name: name.to_owned(),
            path: path.to_owned(),
            secure,
            max_age,
        }
    }

    pub fn from_config(auth: &AuthConfig) -> Self {
        Self::new(
            &auth.refresh_cookie_name,
            &format!("{API_PREFIX}{AUTH_PATH}"),
            auth.cookie_secure,
            auth.refresh_token_ttl(),
        )
    }

    /// The header that sets the cookie to `value`.
    pub fn set(&self, value: &str) -> HeaderValue {
        self.header(value, seconds(self.max_age))
    }

    /// The header that has the browser drop the cookie: the same cookie, with
    /// nothing in it and no time left.
    pub fn clear(&self) -> HeaderValue {
        self.header("", 0)
    }

    /// One `Set-Cookie` header. The attributes are in the order a browser
    /// reads them: what, then where it may go, then how long it lasts.
    fn header(&self, value: &str, max_age: u64) -> HeaderValue {
        let mut text = format!(
            "{}={value}; HttpOnly; SameSite=Lax; Path={}; Max-Age={max_age}",
            self.name, self.path
        );
        if self.secure {
            text.push_str("; Secure");
        }
        HeaderValue::from_str(&text)
            .expect("the name is a token and the value is hex, both valid in a header")
    }

    /// The cookie's value as the request carries it, if the request has it.
    pub fn read<'a>(&self, headers: &'a axum::http::HeaderMap) -> Option<&'a str> {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|header| header.split(';'))
            .find_map(|pair| pair_of(pair, &self.name))
    }
}

/// `pair` as a cookie pair, when it is the one named `name`.
fn pair_of<'a>(pair: &'a str, name: &str) -> Option<&'a str> {
    // Browsers put a space after the semicolon, or none.
    let (found, value) = pair.trim().split_once('=')?;
    (found == name).then_some(value)
}

fn seconds(duration: Duration) -> u64 {
    duration.as_secs().max(1)
}

/// The refresh token as the request carries it: the value of the refresh
/// cookie, or `None` when the request has none.
///
/// There is no `Debug` on purpose: the value is the token.
#[derive(Clone)]
pub struct RefreshToken(pub Option<String>);

impl FromRequestParts<Arc<AppState>> for RefreshToken {
    /// A request without the cookie is not a failure of the extractor; the
    /// handler is the one that answers it.
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let cookie = RefreshCookie::from_config(&state.config.auth);
        Ok(Self(cookie.read(&parts.headers).map(str::to_owned)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    const PATH: &str = "/api/v1/auth";
    const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);

    fn cookie(secure: bool) -> RefreshCookie {
        RefreshCookie::new("estudy_refresh", PATH, secure, WEEK)
    }

    #[test]
    fn cookie_is_secure_in_production() {
        // What production gets: the browser sends the cookie over HTTPS only.
        assert_eq!(
            cookie(true).set("session-1.secret").to_str().unwrap(),
            "estudy_refresh=session-1.secret; HttpOnly; SameSite=Lax; \
             Path=/api/v1/auth; Max-Age=604800; Secure"
        );
        // Local development runs on plain HTTP. With `Secure` the browser
        // would never send the cookie back.
        assert_eq!(
            cookie(false).set("session-1.secret").to_str().unwrap(),
            "estudy_refresh=session-1.secret; HttpOnly; SameSite=Lax; \
             Path=/api/v1/auth; Max-Age=604800"
        );
    }

    #[test]
    fn clearing_the_cookie_expires_it_on_the_spot() {
        assert_eq!(
            cookie(false).clear().to_str().unwrap(),
            "estudy_refresh=; HttpOnly; SameSite=Lax; Path=/api/v1/auth; Max-Age=0"
        );
        // Clearing keeps the `Secure` attribute the cookie was set with: a
        // browser refuses to let a plain-HTTP answer touch a secure cookie.
        assert!(
            cookie(true)
                .clear()
                .to_str()
                .unwrap()
                .ends_with("Max-Age=0; Secure")
        );
    }

    #[test]
    fn the_cookie_is_found_among_the_others() {
        let mut headers = HeaderMap::new();
        let send = |headers: &mut HeaderMap, value: &'static str| {
            headers.insert(header::COOKIE, value.parse().expect("header value"));
        };

        send(
            &mut headers,
            "theme=dark; estudy_refresh=session-1.secret; size=12",
        );
        assert_eq!(cookie(false).read(&headers), Some("session-1.secret"));

        send(&mut headers, "theme=dark;estudy_refresh=session-1.secret");
        assert_eq!(cookie(false).read(&headers), Some("session-1.secret"));

        // A cookie whose name merely ends with ours is somebody else's.
        send(&mut headers, "xestudy_refresh=not-mine");
        assert_eq!(cookie(false).read(&headers), None);

        // An empty value is read as what it is; the service refuses it.
        send(&mut headers, "estudy_refresh=");
        assert_eq!(cookie(false).read(&headers), Some(""));

        headers.remove(header::COOKIE);
        assert_eq!(cookie(false).read(&headers), None);
    }

    #[test]
    fn a_cookie_split_over_two_headers_is_still_found() {
        // HTTP/2 sends each cookie as a header of its own.
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, "theme=dark".parse().unwrap());
        headers.append(
            header::COOKIE,
            "estudy_refresh=session-1.secret".parse().unwrap(),
        );
        assert_eq!(cookie(false).read(&headers), Some("session-1.secret"));
    }

    #[test]
    fn a_short_lifetime_still_lasts_a_second() {
        // `Max-Age=0` is how a cookie is deleted, not how one is set.
        let cookie = RefreshCookie::new("sid", PATH, false, Duration::ZERO);
        assert!(cookie.set("a.b").to_str().unwrap().contains("Max-Age=1"));
    }
}
