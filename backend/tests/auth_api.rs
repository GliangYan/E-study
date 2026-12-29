//! The HTTP surface of authentication: the endpoints, the refresh cookie, and
//! what each refusal looks like on the wire.
//!
//! Requests go through the real router against the real `estudy_test` and
//! Redis. The peer address is attached the way the server attaches it.

#[allow(dead_code)]
mod common;

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};
use common::{
    SOUND_PASSWORD, any_client, business_state, delete_test_user, holding, state_with,
    unique_username,
};
use estudy_backend::{
    auth::extract::CurrentUser, middleware::request_id::request_id, routes::build_router,
    state::AppState,
};
use tower::ServiceExt;

const API: &str = "/api/v1";
const NEW_PASSWORD: &str = "Another-sound-7c1d";
const WRONG: &str = "Not-the-password-1";

/// A logged-in session, as a client holds it.
struct Session {
    access_token: String,
    refresh_cookie: String,
    user: serde_json::Value,
}

fn app(state: Arc<AppState>) -> Router {
    build_router(state)
}

/// A router with one protected route of our own, to see what a logged-in
/// user may reach.
fn probe_app(state: Arc<AppState>) -> Router {
    async fn probe(State(_state): State<Arc<AppState>>, user: CurrentUser) -> Response {
        axum::Json(serde_json::json!({ "user_id": user.user_id, "username": user.username }))
            .into_response()
    }
    Router::new()
        .route("/probe", get(probe))
        .layer(middleware::from_fn(request_id))
        .with_state(state)
}

/// A request from an address no other call in this test run uses.
fn call(method: Method, uri: &str) -> Request<Body> {
    from_address(method, uri, any_client().ip.expect("an address"))
}

fn from_address(method: Method, uri: &str, ip: std::net::IpAddr) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::USER_AGENT, "estudy-test/http")
        .extension(ConnectInfo(SocketAddr::new(ip, 40000)))
        .body(Body::empty())
        .expect("request")
}

fn json_body_of(method: Method, uri: &str, body: &serde_json::Value) -> Request<Body> {
    let mut request = call(method, uri);
    *request.body_mut() = Body::from(body.to_string());
    request.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    request
}

/// The same as the client holds it: `Cookie: <name>=<value>`.
fn with_cookie(mut request: Request<Body>, name: &str, value: &str) -> Request<Body> {
    request.headers_mut().insert(
        header::COOKIE,
        format!("{name}={value}").parse().expect("header"),
    );
    request
}

fn with_token(mut request: Request<Body>, token: &str) -> Request<Body> {
    request.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().expect("header"),
    );
    request
}

/// Send a request, and give its status, headers and envelope.
async fn envelope(
    app: &Router,
    request: Request<Body>,
) -> (StatusCode, HeaderMap, serde_json::Value) {
    let response = app.clone().oneshot(request).await.expect("a response");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let body = serde_json::from_slice(&bytes).expect("the body is the envelope");
    (status, headers, body)
}

async fn login(
    app: &Router,
    username: &str,
    password: &str,
) -> (StatusCode, HeaderMap, serde_json::Value) {
    envelope(
        app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/login"),
            &serde_json::json!({ "username": username, "password": password }),
        ),
    )
    .await
}

/// Register, then log in.
async fn signed_in(app: &Router, username: &str) -> Session {
    register(app, username).await;
    log_in(app, username).await
}

/// Log in as a user the test has created itself.
async fn log_in(app: &Router, username: &str) -> Session {
    let (status, headers, body) = login(app, username, SOUND_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    let set_cookie = headers
        .get(header::SET_COOKIE)
        .expect("a refresh cookie is set")
        .to_str()
        .expect("ASCII");
    Session {
        access_token: body["data"]["access_token"]
            .as_str()
            .expect("token")
            .to_owned(),
        refresh_cookie: set_cookie_value(set_cookie).to_owned(),
        user: body["data"]["user"].clone(),
    }
}

/// The value inside a `Set-Cookie` header.
fn set_cookie_value(header: &str) -> &str {
    header
        .split(';')
        .next()
        .expect("a cookie pair")
        .split_once('=')
        .map(|(_, value)| value)
        .expect("name=value")
}

async fn register(app: &Router, username: &str) -> serde_json::Value {
    let (status, _, body) = envelope(
        app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/register"),
            &serde_json::json!({ "username": username, "password": SOUND_PASSWORD }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{}", body);
    body["data"].clone()
}

async fn me(app: &Router, token: &str) -> (StatusCode, serde_json::Value) {
    let (status, _, body) = envelope(
        app,
        with_token(call(Method::GET, &format!("{API}/auth/me")), token),
    )
    .await;
    (status, body)
}

#[tokio::test]
async fn register_answers_201_with_the_envelope() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("api");

    let (status, headers, body) = envelope(
        &app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/register"),
            &serde_json::json!({
                "username": username,
                "password": SOUND_PASSWORD,
                "display_name": "Ada",
            }),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["code"], "OK");
    assert_eq!(body["message"], "ok");
    assert_eq!(body["data"]["username"], username);
    assert_eq!(body["data"]["display_name"], "Ada");
    assert!(body["data"]["id"].as_i64().unwrap() > 0);
    assert_eq!(
        body["request_id"],
        headers["x-request-id"].to_str().unwrap()
    );
    assert!(
        !body.to_string().contains(SOUND_PASSWORD),
        "the password never comes back"
    );
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn a_request_that_is_not_json_is_refused_by_the_framework() {
    let state = business_state().await;
    let app = app(state.clone());

    // No content type at all: the body cannot be read as JSON.
    let (status, _, body) =
        envelope(&app, call(Method::POST, &format!("{API}/auth/register"))).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(body["code"], "UNSUPPORTED_MEDIA_TYPE");

    // JSON with a field missing.
    let (status, _, body) = envelope(
        &app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/register"),
            &serde_json::json!({ "username": "somebody" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "VALIDATION_ERROR");
    assert!(
        body["data"]["detail"]
            .as_str()
            .unwrap()
            .contains("password"),
        "the framework names the field: {body}"
    );
}

#[tokio::test]
async fn a_refused_registration_names_the_field() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("dup");
    register(&app, &username).await;

    let (status, _, body) = envelope(
        &app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/register"),
            &serde_json::json!({ "username": username, "password": SOUND_PASSWORD }),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "VALIDATION_ERROR");
    assert_eq!(body["data"]["field"], "username");

    let (status, _, body) = envelope(
        &app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/register"),
            &serde_json::json!({
                "username": unique_username("pw"),
                "password": "password123",
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["data"]["field"], "password");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn login_sets_an_http_only_cookie() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("cookie");
    register(&app, &username).await;

    let (status, headers, body) = login(&app, &username, SOUND_PASSWORD).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let data = &body["data"];
    assert!(data["access_token"].as_str().unwrap().len() > 20);
    assert_eq!(data["token_type"], "Bearer");
    assert_eq!(data["expires_in"], state.config.auth.access_token_ttl_secs);
    assert_eq!(data["user"]["username"], username);
    assert_eq!(data["user"]["roles"], serde_json::json!(["learner"]));
    assert!(
        !body.to_string().contains(SOUND_PASSWORD),
        "the password never comes back"
    );
    // The refresh token is in the cookie and nowhere else.
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    let value = set_cookie_value(set_cookie);
    assert!(
        !body.to_string().contains(value),
        "the refresh token leaked into the body"
    );

    let name = &state.config.auth.refresh_cookie_name;
    assert!(set_cookie.starts_with(&format!("{name}=")), "{set_cookie}");
    let (sid, secret) = value.split_once('.').expect("sid.secret");
    assert_eq!(sid.len(), 36);
    assert_eq!(secret.len(), 64);
    for attribute in [
        "HttpOnly",
        "SameSite=Lax",
        "Path=/api/v1/auth",
        "Max-Age=604800",
    ] {
        assert!(
            set_cookie.contains(attribute),
            "{attribute} missing from {set_cookie}"
        );
    }
    // Local development runs on plain HTTP.
    assert!(!set_cookie.contains("Secure"), "{set_cookie}");
    // Tokens are never to be stored by a cache.
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn the_cookie_is_marked_secure_when_the_configuration_says_so() {
    // What production runs with: the cookie never travels over plain HTTP.
    let state = state_with(|config| config.auth.cookie_secure = true).await;
    let app = app(state.clone());
    let username = unique_username("secure");
    register(&app, &username).await;

    let (status, headers, body) = login(&app, &username, SOUND_PASSWORD).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.contains("; Secure"), "{set_cookie}");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn a_wrong_password_answers_401_without_a_cookie() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("wrongpw");
    register(&app, &username).await;

    let (status, headers, body) = login(&app, &username, WRONG).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "INVALID_CREDENTIALS");
    assert_eq!(body["message"], "用户名或密码不正确");
    assert!(headers.get(header::SET_COOKIE).is_none());
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn refresh_reads_the_cookie_and_rotates_it() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("refresh");
    let session = signed_in(&app, &username).await;
    let name = state.config.auth.refresh_cookie_name.clone();

    let (status, headers, body) = envelope(
        &app,
        with_cookie(
            json_body_of(
                Method::POST,
                &format!("{API}/auth/refresh"),
                &serde_json::json!({}),
            ),
            &name,
            &session.refresh_cookie,
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_ne!(body["data"]["access_token"], session.access_token.as_str());
    assert_eq!(body["data"]["user"]["username"], username);
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    let rotated = set_cookie_value(set_cookie).to_owned();
    assert_ne!(rotated, session.refresh_cookie, "a new refresh token");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");

    // Same session: the first access token is still good.
    let (status, body) = me(&app, &session.access_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The cookie that was used cannot be used again.
    let (status, headers, body) = envelope(
        &app,
        with_cookie(
            json_body_of(
                Method::POST,
                &format!("{API}/auth/refresh"),
                &serde_json::json!({}),
            ),
            &name,
            &session.refresh_cookie,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", body);
    assert_eq!(body["code"], "REFRESH_TOKEN_INVALID");
    // And the browser is told to drop it.
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.starts_with(&format!("{name}=;")), "{set_cookie}");

    // Reusing a spent token ended the session: the new token is dead too.
    let (status, _) = me(&app, &session.access_token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn refresh_without_a_cookie_is_refused() {
    let state = business_state().await;
    let app = app(state.clone());

    let (status, _, body) = envelope(
        &app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/refresh"),
            &serde_json::json!({}),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "REFRESH_TOKEN_INVALID");

    // A value that was never issued.
    let name = state.config.auth.refresh_cookie_name.clone();
    let (status, _, body) = envelope(
        &app,
        with_cookie(
            json_body_of(
                Method::POST,
                &format!("{API}/auth/refresh"),
                &serde_json::json!({}),
            ),
            &name,
            "00000000-0000-7000-8000-000000000000.deadbeef",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "REFRESH_TOKEN_INVALID");
}

#[tokio::test]
async fn refresh_without_json_content_type_is_rejected() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("media");
    let session = signed_in(&app, &username).await;
    let name = state.config.auth.refresh_cookie_name.clone();

    // A cross-site form or a plain `<img>` can produce these, and none of
    // them may reach the refresh token.
    for content_type in ["text/plain", "application/x-www-form-urlencoded", ""] {
        let mut refresh = with_cookie(
            call(Method::POST, &format!("{API}/auth/refresh")),
            &name,
            &session.refresh_cookie,
        );
        let mut logout = with_token(
            call(Method::POST, &format!("{API}/auth/logout")),
            &session.access_token,
        );
        if !content_type.is_empty() {
            let value: HeaderValue = content_type.parse().expect("header value");
            refresh
                .headers_mut()
                .insert(header::CONTENT_TYPE, value.clone());
            logout.headers_mut().insert(header::CONTENT_TYPE, value);
        }
        let (status, _, body) = envelope(&app, refresh).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{content_type}");
        assert_eq!(body["code"], "UNSUPPORTED_MEDIA_TYPE", "{content_type}");
        let (status, _, body) = envelope(&app, logout).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{content_type}");
        assert_eq!(body["code"], "UNSUPPORTED_MEDIA_TYPE", "{content_type}");
    }

    // A refused request consumed nothing: the same refresh token still works,
    // and the session is still open.
    let (status, _, body) = envelope(
        &app,
        with_cookie(
            json_body_of(
                Method::POST,
                &format!("{API}/auth/refresh"),
                &serde_json::json!({}),
            ),
            &name,
            &session.refresh_cookie,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn logout_clears_the_cookie_and_ends_the_session() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("logout");
    let session = signed_in(&app, &username).await;

    let (status, headers, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::POST,
                &format!("{API}/auth/logout"),
                &serde_json::json!({}),
            ),
            &session.access_token,
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    assert!(body["data"].is_null());
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    let name = &state.config.auth.refresh_cookie_name;
    assert!(
        set_cookie.starts_with(&format!("{name}=;")),
        "an empty value: {set_cookie}"
    );
    assert!(set_cookie.contains("Max-Age=0"), "{set_cookie}");
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Lax"), "{set_cookie}");

    // The access token has not expired, and is dead all the same.
    let (status, body) = me(&app, &session.access_token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", body);
    assert_eq!(body["code"], "UNAUTHORIZED");

    // So is the refresh token.
    let (status, _, body) = envelope(
        &app,
        with_cookie(
            json_body_of(
                Method::POST,
                &format!("{API}/auth/refresh"),
                &serde_json::json!({}),
            ),
            name,
            &session.refresh_cookie,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", body);

    // Asking again is the request of somebody who is not logged in.
    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::POST,
                &format!("{API}/auth/logout"),
                &serde_json::json!({}),
            ),
            &session.access_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn logout_requires_login() {
    let state = business_state().await;
    let app = app(state.clone());

    let (status, headers, body) = envelope(
        &app,
        json_body_of(
            Method::POST,
            &format!("{API}/auth/logout"),
            &serde_json::json!({}),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", body);
    assert_eq!(body["code"], "UNAUTHORIZED");
    // [RFC 6750]: a refusal says which scheme would have been accepted.
    assert_eq!(headers[header::WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn captcha_endpoint_returns_an_svg() {
    let state = business_state().await;
    let app = app(state.clone());

    let (status, headers, body) =
        envelope(&app, call(Method::GET, &format!("{API}/auth/captcha"))).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    assert!(body["data"]["id"].as_str().unwrap().len() >= 20);
    assert!(
        body["data"]["image"].as_str().unwrap().starts_with("<svg"),
        "{}",
        body["data"]["image"]
    );
    assert_eq!(
        body["data"]["expires_in"],
        state.config.auth.captcha_ttl_secs
    );
    assert!(!body["data"]["image"].as_str().unwrap().contains("<text"));
    // It is single-use: a cached answer would be refused when used.
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn captcha_issuance_is_rate_limited() {
    let state = state_with(|config| config.auth.captcha_rate_limit_per_minute = 2).await;
    let app = app(state.clone());
    let ip = any_client().ip.expect("an address");

    let uri = format!("{API}/auth/captcha");
    let (first, _, _) = envelope(&app, from_address(Method::GET, &uri, ip)).await;
    let (second, _, _) = envelope(&app, from_address(Method::GET, &uri, ip)).await;
    let (third, headers, body) = envelope(&app, from_address(Method::GET, &uri, ip)).await;

    assert_eq!(first, StatusCode::OK);
    assert_eq!(second, StatusCode::OK);
    assert_eq!(third, StatusCode::TOO_MANY_REQUESTS, "{}", body);
    assert_eq!(body["code"], "RATE_LIMITED");
    let retry: u64 = body["data"]["retry_after_secs"].as_u64().expect("seconds");
    assert_eq!(
        headers[header::RETRY_AFTER].to_str().unwrap(),
        retry.to_string()
    );
}

#[tokio::test]
async fn me_requires_login() {
    let state = business_state().await;
    let app = app(state.clone());

    let (status, headers, body) =
        envelope(&app, call(Method::GET, &format!("{API}/auth/me"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", body);
    assert_eq!(body["code"], "UNAUTHORIZED");
    assert_eq!(headers[header::WWW_AUTHENTICATE], "Bearer");

    // A header that is not a bearer token at all.
    let mut request = call(Method::GET, &format!("{API}/auth/me"));
    request.headers_mut().insert(
        header::AUTHORIZATION,
        "Basic YWRhOnNlY3JldA==".parse().expect("header"),
    );
    let (status, _, body) = envelope(&app, request).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", body);

    for token in ["not.a.token", "", "    "] {
        let (status, headers, body) = envelope(
            &app,
            with_token(call(Method::GET, &format!("{API}/auth/me")), token),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{token:?}: {body}");
        assert_eq!(
            headers[header::WWW_AUTHENTICATE],
            "Bearer error=\"invalid_token\"",
            "{token:?}"
        );
    }

    // Signed, but with a key that is not ours.
    let forged = estudy_backend::infra::jwt::Jwt::new("abcdefghijabcdefghijabcdefghijabcdefghij")
        .expect("keys")
        .sign(&estudy_backend::infra::jwt::Claims {
            sub: "1".to_owned(),
            sid: "00000000-0000-7000-8000-000000000000".to_owned(),
            jti: "x".to_owned(),
            iat: 0,
            exp: 9_000_000_000,
        })
        .expect("sign");
    let (status, _, body) = envelope(
        &app,
        with_token(call(Method::GET, &format!("{API}/auth/me")), &forged),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{}", body);
}

#[tokio::test]
async fn me_returns_the_users_permissions_and_menus() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("me");
    let learner = signed_in(&app, &username).await;

    let (status, body) = me(&app, &learner.access_token).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let me = &body["data"];
    assert_eq!(me["username"], username);
    assert_eq!(me["roles"], serde_json::json!(["learner"]));
    assert_eq!(me["permissions"], serde_json::json!(holding(&[])));
    assert_eq!(me["is_superuser"], false);
    assert_eq!(me["data_scope"], "SELF");
    let menus = me["menus"].as_array().expect("menus");
    assert_eq!(
        menus.len(),
        3,
        "dialogue, listening and the folder of the vocabulary study are on the menu from the start"
    );
    assert_eq!(menus[0]["code"], "practice:dialogue:view");
    assert_eq!(menus[0]["path"], "/practice");
    assert_eq!(menus[0]["children"].as_array().unwrap().len(), 0);
    assert_eq!(menus[1]["path"], "/listening");
    let vocabulary = &menus[2];
    assert_eq!(vocabulary["code"], "vocab:study:view");
    assert_eq!(vocabulary["path"], "/vocab");
    let pages: Vec<&str> = vocabulary["children"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|page| page["code"].as_str().unwrap())
        .collect();
    assert_eq!(pages, ["vocab:dictionary:view", "vocab:stats:view"]);
    assert_eq!(me["must_change_password"], false);

    // The same body is part of the login answer.
    assert_eq!(learner.user, *me);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn the_super_administrator_sees_every_menu() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("root");
    let registered = register(&app, &username).await;
    let id = registered["id"].as_i64().unwrap();
    // Registration made the user a learner. Here they are the super
    // administrator instead, and nothing else.
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .expect("drop the learner role");
    sqlx::query(
        "INSERT INTO `sys_user_role` (`user_id`, `role_id`)
         SELECT ?, `id` FROM `sys_role` WHERE `code` = 'super_admin'",
    )
    .bind(id)
    .execute(&state.db)
    .await
    .expect("make the user a super administrator");
    let admin = log_in(&app, &username).await;

    let (status, body) = me(&app, &admin.access_token).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let me = &body["data"];
    assert_eq!(me["roles"], serde_json::json!(["super_admin"]));
    assert_eq!(me["permissions"], serde_json::json!(["*"]));
    assert_eq!(me["is_superuser"], true);
    assert_eq!(me["data_scope"], "ALL");
    let menus = me["menus"].as_array().expect("menus");
    assert_eq!(
        menus.len(),
        4,
        "dialogue, listening, the folder of the vocabulary study, and the system folder"
    );
    let folder = menus
        .iter()
        .find(|menu| menu["code"] == "system:manage:view")
        .expect("the folder");
    let vocabulary = menus
        .iter()
        .find(|menu| menu["code"] == "vocab:study:view")
        .expect("the vocabulary study");
    let vocabulary_pages: Vec<&str> = vocabulary["children"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|page| page["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        vocabulary_pages,
        ["vocab:dictionary:view", "vocab:stats:view"]
    );
    let dialogue = menus
        .iter()
        .find(|menu| menu["code"] == "practice:dialogue:view")
        .expect("the dialogue");
    assert_eq!(dialogue["path"], "/practice");
    assert_eq!(folder["path"], "/system");
    let pages: Vec<&str> = folder["children"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|page| page["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        pages,
        [
            "system:user:view",
            "system:role:view",
            "system:permission:view",
            "system:online:view",
            "system:log:view",
        ]
    );
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn update_profile() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("profile");
    let session = signed_in(&app, &username).await;
    let uri = format!("{API}/me/profile");

    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::PUT,
                &uri,
                &serde_json::json!({ "display_name": "Ada Lovelace", "email": "ada@example.com" }),
            ),
            &session.access_token,
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(body["data"]["display_name"], "Ada Lovelace");
    assert_eq!(body["data"]["email"], "ada@example.com");
    assert_eq!(
        body["data"]["username"], username,
        "the name does not change"
    );

    // It stuck, and `/auth/me` agrees.
    let (_, body) = me(&app, &session.access_token).await;
    assert_eq!(body["data"]["display_name"], "Ada Lovelace");

    // An empty email clears it.
    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::PUT,
                &uri,
                &serde_json::json!({ "display_name": "Ada", "email": "" }),
            ),
            &session.access_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert!(body["data"]["email"].is_null());

    for (bad, field) in [
        (serde_json::json!({ "display_name": "" }), "display_name"),
        (
            serde_json::json!({ "display_name": "n".repeat(65) }),
            "display_name",
        ),
        (
            serde_json::json!({ "display_name": "Ada", "email": "not-an-address" }),
            "email",
        ),
        (
            serde_json::json!({ "display_name": "Ada", "email": "a@b c" }),
            "email",
        ),
    ] {
        let (status, _, body) = envelope(
            &app,
            with_token(json_body_of(Method::PUT, &uri, &bad), &session.access_token),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(body["data"]["field"], field, "{bad}");
    }

    // Not without a login.
    let (status, _, _) = envelope(
        &app,
        json_body_of(
            Method::PUT,
            &uri,
            &serde_json::json!({ "display_name": "Ada" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn change_password_via_api() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("pw");
    let session = signed_in(&app, &username).await;
    let uri = format!("{API}/me/password");

    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::POST,
                &uri,
                &serde_json::json!({ "old_password": WRONG, "new_password": NEW_PASSWORD }),
            ),
            &session.access_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", body);
    assert_eq!(body["data"]["field"], "old_password");

    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::POST,
                &uri,
                &serde_json::json!({
                    "old_password": SOUND_PASSWORD,
                    "new_password": NEW_PASSWORD,
                }),
            ),
            &session.access_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert!(body["data"].is_null());
    assert!(!body.to_string().contains(NEW_PASSWORD));

    // The session that changed the password is still good; the old password
    // is not.
    let (status, _) = me(&app, &session.access_token).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = login(&app, &username, SOUND_PASSWORD).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = login(&app, &username, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn guessing_the_password_through_a_stolen_token_locks_the_account() {
    // Whoever holds an access token can ask "is this the password?" here.
    // Left uncounted, that would be a way to guess a password that no lock
    // watches. A wrong old password is a wrong password: it counts.
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("guess");
    let session = signed_in(&app, &username).await;
    let uri = format!("{API}/me/password");
    let attempt = |app: &Router| {
        let app = app.clone();
        let token = session.access_token.clone();
        let uri = uri.clone();
        async move {
            envelope(
                &app,
                with_token(
                    json_body_of(
                        Method::POST,
                        &uri,
                        &serde_json::json!({
                            "old_password": WRONG,
                            "new_password": NEW_PASSWORD,
                        }),
                    ),
                    &token,
                ),
            )
            .await
        }
    };

    let limit = usize::try_from(state.config.auth.max_failed_attempts).unwrap();
    for _ in 1..limit {
        let (status, _, body) = attempt(&app).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{}", body);
    }
    let (status, _, body) = attempt(&app).await;
    assert_eq!(status, StatusCode::LOCKED, "{}", body);
    assert_eq!(body["code"], "ACCOUNT_LOCKED");

    // The lock is the account's: it holds at the door, too.
    let (status, _, body) = login(&app, &username, SOUND_PASSWORD).await;
    assert_eq!(status, StatusCode::LOCKED, "{}", body);
    assert_eq!(body["code"], "ACCOUNT_LOCKED");

    // Even the right old password gets nowhere while the lock holds.
    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::POST,
                &uri,
                &serde_json::json!({
                    "old_password": SOUND_PASSWORD,
                    "new_password": NEW_PASSWORD,
                }),
            ),
            &session.access_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::LOCKED, "{}", body);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn a_user_on_an_initial_password_may_only_change_it() {
    let state = business_state().await;
    let app = app(state.clone());
    let probe = probe_app(state.clone());
    let username = unique_username("initial");
    let registered = register(&app, &username).await;
    sqlx::query("UPDATE `sys_user` SET `must_change_password` = 1 WHERE `id` = ?")
        .bind(registered["id"].as_i64().unwrap())
        .execute(&state.db)
        .await
        .expect("flag the password");

    let session = log_in(&app, &username).await;
    assert_eq!(session.user["must_change_password"], true);

    // The whitelisted endpoints are open.
    let (status, body) = me(&app, &session.access_token).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(body["data"]["must_change_password"], true);

    // Anything else that needs a login is closed until the password is
    // changed.
    let (status, _, body) = envelope(
        &probe,
        with_token(call(Method::GET, "/probe"), &session.access_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", body);
    assert_eq!(body["code"], "PASSWORD_CHANGE_REQUIRED");

    // The profile is not on the whitelist either.
    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::PUT,
                &format!("{API}/me/profile"),
                &serde_json::json!({ "display_name": "Ada" }),
            ),
            &session.access_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", body);
    assert_eq!(body["code"], "PASSWORD_CHANGE_REQUIRED");

    let (status, _, body) = envelope(
        &app,
        with_token(
            json_body_of(
                Method::POST,
                &format!("{API}/me/password"),
                &serde_json::json!({
                    "old_password": SOUND_PASSWORD,
                    "new_password": NEW_PASSWORD,
                }),
            ),
            &session.access_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", body);

    // The same token now reaches everything, and says whose it is.
    let (status, _, body) = envelope(
        &probe,
        with_token(call(Method::GET, "/probe"), &session.access_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(body["username"], username);
    let (_, body) = me(&app, &session.access_token).await;
    assert_eq!(body["data"]["must_change_password"], false);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn the_client_address_and_agent_reach_the_login_log() {
    let state = business_state().await;
    let app = app(state.clone());
    let username = unique_username("ip");
    register(&app, &username).await;
    let ip = any_client().ip.expect("an address");
    let mut request = from_address(Method::POST, &format!("{API}/auth/login"), ip);
    *request.body_mut() = Body::from(
        serde_json::json!({ "username": username, "password": SOUND_PASSWORD }).to_string(),
    );
    request.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    request.headers_mut().insert(
        header::USER_AGENT,
        "estudy-test/address-check".parse().expect("header"),
    );

    let (status, _, body) = envelope(&app, request).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    state.audit.flush().await.expect("writer");

    let (logged_ip, agent): (Option<String>, String) = sqlx::query_as(
        "SELECT `ip`, `user_agent` FROM `sys_login_log` WHERE `username` = ? AND `success` = 1",
    )
    .bind(&username)
    .fetch_one(&state.db)
    .await
    .expect("the login was logged");
    assert_eq!(logged_ip.as_deref(), Some(ip.to_string().as_str()));
    assert_eq!(agent, "estudy-test/address-check");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn a_rate_limited_answer_says_when_to_come_back() {
    let state = state_with(|config| config.auth.login_rate_limit_per_minute = 2).await;
    let app = app(state.clone());
    let username = unique_username("limited");
    register(&app, &username).await;
    // All attempts from one address.
    let ip = any_client().ip.expect("an address");
    let attempt = |password: &'static str| {
        let mut request = from_address(Method::POST, &format!("{API}/auth/login"), ip);
        *request.body_mut() = Body::from(
            serde_json::json!({ "username": username, "password": password }).to_string(),
        );
        request.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        request
    };

    let (first, _, _) = envelope(&app, attempt(WRONG)).await;
    let (second, _, _) = envelope(&app, attempt(WRONG)).await;
    let (third, headers, body) = envelope(&app, attempt(SOUND_PASSWORD)).await;

    assert_eq!(first, StatusCode::UNAUTHORIZED);
    assert_eq!(second, StatusCode::UNAUTHORIZED);
    assert_eq!(third, StatusCode::TOO_MANY_REQUESTS, "{}", body);
    assert_eq!(body["code"], "RATE_LIMITED");
    let retry: u64 = body["data"]["retry_after_secs"].as_u64().expect("seconds");
    assert!((1..=60).contains(&retry), "{retry}");
    assert_eq!(
        headers[header::RETRY_AFTER].to_str().unwrap(),
        retry.to_string()
    );
    delete_test_user(&state, &username).await;
}
