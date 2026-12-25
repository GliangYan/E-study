//! What stands between an endpoint and somebody who may not use it.
//!
//! The guarded route here is a probe: one handler, behind the same route
//! layer the administration endpoints are put behind. It answers with what it
//! was told about the user, which is how the tests see what the guard decided.
//!
//! Roles are given and taken the way an administrator's change ends up: the
//! rows first, then [`PermissionService::invalidate_all`]. These tests hold
//! the cache to both halves of that.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{HeaderMap, Method, StatusCode, header},
    middleware,
    response::Response,
    routing::get,
};
use common::{
    SOUND_PASSWORD, announce_change, any_client, business_state, clean_up, forget_own_keys,
    give_role, holding, new_user, role_granting, state_with, super_administrator, take_role,
};
use estudy_backend::{
    auth::{
        domain::LoginInput, extract::CurrentUser, guard::require_permission, service::AuthService,
    },
    middleware::request_id::request_id,
    permission::service::PermissionService,
    response::Api,
    routes::build_router,
    state::AppState,
};
use serde_json::{Value, json};
use tower::ServiceExt;

const USER_VIEW: &str = "system:user:view";
const ROLE_VIEW: &str = "system:role:view";
/// Nothing the seed defines: only the super administrator may pass it.
const SOMETHING_NEW: &str = "dialogue:session:start";

/// A router with one guarded route.
fn guarded(state: Arc<AppState>, code: &'static str) -> Router {
    async fn probe(api: Api, user: CurrentUser) -> Response {
        api.ok(json!({
            "user_id": user.user_id,
            "username": user.username,
            "permissions": user.permissions.sorted_codes(),
            "is_superuser": user.permissions.is_superuser,
            "data_scope": user.permissions.data_scope,
        }))
    }
    Router::new()
        .route("/probe", require_permission(&state, code, get(probe)))
        .layer(middleware::from_fn(request_id))
        .with_state(state)
}

/// A GET on the probe, with a token or without one.
async fn probe(app: &Router, token: Option<&str>) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder()
        .uri("/probe")
        .body(Body::empty())
        .expect("request");
    if let Some(token) = token {
        request.headers_mut().insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().expect("header"),
        );
    }
    read(app, request).await
}

async fn read(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let response = app.clone().oneshot(request).await.expect("a response");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body");
    let body = serde_json::from_slice(&bytes).expect("the envelope");
    (status, headers, body)
}

/// The cache entry for the user under the version in force: the one the next
/// request reads.
async fn current_entry(state: &AppState, user_id: i64) -> String {
    let prefix = &state.config.redis.key_prefix;
    let mut connection = state.redis.clone();
    let version: Option<String> = redis::cmd("GET")
        .arg(format!("{prefix}rbac:version"))
        .query_async(&mut connection)
        .await
        .expect("the version");
    // Until the first change, entries live under version 0.
    let version = version.as_deref().unwrap_or("0");
    format!("{prefix}rbac:perm:{version}:{user_id}")
}

async fn exists(state: &AppState, key: &str) -> Option<i64> {
    let mut connection = state.redis.clone();
    let ttl: Option<i64> = redis::cmd("TTL")
        .arg(key)
        .query_async(&mut connection)
        .await
        .expect("the ttl");
    ttl.filter(|secs| *secs > 0)
}

async fn read_entry(state: &AppState, key: &str) -> String {
    let mut connection = state.redis.clone();
    redis::cmd("GET")
        .arg(key)
        .query_async(&mut connection)
        .await
        .expect("the entry")
}

async fn overwrite_entry(state: &AppState, key: &str, value: &str) {
    let mut connection = state.redis.clone();
    let _: () = redis::cmd("SET")
        .arg(key)
        .arg(value)
        .query_async(&mut connection)
        .await
        .expect("write the entry");
}

#[tokio::test]
async fn request_without_token_is_rejected() {
    let state = business_state().await;
    let app = guarded(state.clone(), USER_VIEW);

    let (status, headers, body) = probe(&app, None).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "UNAUTHORIZED");
    assert_eq!(headers[header::WWW_AUTHENTICATE], "Bearer");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn request_with_a_garbage_token_is_rejected() {
    let state = business_state().await;
    let app = guarded(state.clone(), USER_VIEW);

    let (status, headers, body) = probe(&app, Some("not.a.token")).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "UNAUTHORIZED");
    assert_eq!(
        headers[header::WWW_AUTHENTICATE],
        "Bearer error=\"invalid_token\""
    );
}

#[tokio::test]
async fn token_from_a_logged_out_session_is_rejected() {
    let state = business_state().await;
    let actor = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    give_role(&state, actor.id, role).await;
    let app = guarded(state.clone(), USER_VIEW);

    let (status, _, body) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Log out, the way a client does.
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/logout")
        .header(header::AUTHORIZATION, format!("Bearer {}", actor.token))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .expect("request");
    let (status, _, body) = read(&build_router(state.clone()), request).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The token has not expired, and gets nowhere.
    let (status, _, body) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "UNAUTHORIZED");
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn user_without_the_permission_gets_403() {
    let state = business_state().await;
    let actor = new_user(&state).await;
    let app = guarded(state.clone(), USER_VIEW);

    let (status, headers, body) = probe(&app, Some(&actor.token)).await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert!(
        body["data"].is_null(),
        "nothing about what lies behind: {body}"
    );
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    clean_up(&state, &[&actor], &[]).await;
}

#[tokio::test]
async fn user_with_the_permission_gets_200() {
    let state = business_state().await;
    let actor = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    give_role(&state, actor.id, role).await;

    let app = guarded(state.clone(), USER_VIEW);
    let (status, headers, body) = probe(&app, Some(&actor.token)).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let data = &body["data"];
    assert_eq!(data["user_id"], actor.id);
    assert_eq!(data["username"], actor.username);
    assert_eq!(data["permissions"], json!(holding(&[USER_VIEW])));
    assert_eq!(data["is_superuser"], false);
    assert_eq!(data["data_scope"], "SELF");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");

    // Holding one permission says nothing about another.
    let other = guarded(state.clone(), ROLE_VIEW);
    let (status, _, body) = probe(&other, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn super_admin_passes_every_permission_check() {
    let state = business_state().await;
    let actor = super_administrator(&state).await;

    let app = guarded(state.clone(), SOMETHING_NEW);
    let (status, _, body) = probe(&app, Some(&actor.token)).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let data = &body["data"];
    assert_eq!(data["permissions"], json!(["*"]));
    assert_eq!(data["is_superuser"], true);
    assert_eq!(data["data_scope"], "ALL");
    clean_up(&state, &[&actor], &[]).await;
}

#[tokio::test]
async fn permission_change_takes_effect_at_once() {
    let state = business_state().await;
    let actor = new_user(&state).await;
    let app = guarded(state.clone(), USER_VIEW);
    let (status, _, _) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // An administrator grants the role, and the change is complete.
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    give_role(&state, actor.id, role).await;

    // The same token, no new login.
    let (status, _, body) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(body["data"]["permissions"], json!(holding(&[USER_VIEW])));
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn revoked_permission_stops_working_at_once() {
    let state = business_state().await;
    let actor = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    give_role(&state, actor.id, role).await;
    let app = guarded(state.clone(), USER_VIEW);
    let (status, _, _) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::OK);

    take_role(&state, actor.id, role).await;

    let (status, _, body) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn the_cache_serves_what_it_has_until_invalidated() {
    // Keys of this test's own: every other test counts the version up, and
    // this one is about what happens when nobody does.
    let state = state_with(|config| {
        config.redis.key_prefix = "estudy:test:staleness:".to_owned();
    })
    .await;
    let actor = new_user(&state).await;
    let app = guarded(state.clone(), USER_VIEW);
    let (status, _, _) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "now it is cached: nothing");

    // The rows change and nobody tells the cache.
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    sqlx::query("INSERT INTO `sys_user_role` (`user_id`, `role_id`) VALUES (?, ?)")
        .bind(actor.id)
        .bind(role)
        .execute(&state.db)
        .await
        .expect("give the role, quietly");
    let (status, _, _) = probe(&app, Some(&actor.token)).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the change was not announced"
    );

    // What was written lives for half an hour, and no longer.
    let stale = current_entry(&state, actor.id).await;
    let ttl = exists(&state, &stale).await.expect("the entry is there");
    assert!(ttl > 29 * 60 && ttl <= 30 * 60, "{ttl} seconds");

    announce_change(&state).await;
    let (status, _, _) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::OK);

    // The old entry is left to expire; nothing had to go and find it.
    assert!(exists(&state, &stale).await.is_some());
    let fresh = current_entry(&state, actor.id).await;
    assert_ne!(fresh, stale);
    assert!(read_entry(&state, &fresh).await.contains(USER_VIEW));
    clean_up(&state, &[&actor], &[role]).await;
    forget_own_keys(&state).await;
}

#[tokio::test]
async fn a_damaged_cache_entry_is_a_miss() {
    let state = state_with(|config| {
        config.redis.key_prefix = "estudy:test:damaged:".to_owned();
    })
    .await;
    let actor = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    give_role(&state, actor.id, role).await;
    let service = PermissionService::from_state(&state);
    let grants = service.resolve(actor.id).await.expect("resolve");
    assert!(grants.permissions.has(USER_VIEW));
    let entry = current_entry(&state, actor.id).await;
    assert!(read_entry(&state, &entry).await.contains(USER_VIEW));

    // Something that is not what the service writes.
    overwrite_entry(&state, &entry, "{\"roles\": [").await;
    let grants = service.resolve(actor.id).await.expect("resolve");
    assert!(grants.permissions.has(USER_VIEW), "read again from MySQL");

    // And repaired on the way past.
    let repaired = read_entry(&state, &entry).await;
    assert!(repaired.starts_with("{\"roles\":["), "{repaired}");

    // A data scope the code does not know is damage as well.
    overwrite_entry(
        &state,
        &entry,
        "{\"roles\":[\"learner\"],\"codes\":[\"system:user:view\"],\"data_scope\":\"EVERYWHERE\"}",
    )
    .await;
    let grants = service.resolve(actor.id).await.expect("resolve");
    assert_eq!(grants.permissions.data_scope.as_str(), "SELF");
    clean_up(&state, &[&actor], &[role]).await;
    forget_own_keys(&state).await;
}

#[tokio::test]
async fn the_handler_sees_everything_the_user_holds() {
    // The guard asks about one code. The handler is handed the whole set:
    // the same user the guard resolved, not a second lookup.
    let state = business_state().await;
    let actor = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW, ROLE_VIEW], "ALL").await;
    give_role(&state, actor.id, role).await;

    let app = guarded(state.clone(), ROLE_VIEW);
    let (status, _, body) = probe(&app, Some(&actor.token)).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(
        body["data"]["permissions"],
        json!(holding(&[ROLE_VIEW, USER_VIEW]))
    );
    assert_eq!(body["data"]["data_scope"], "ALL");
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn what_the_profile_says_is_what_the_guard_enforces() {
    // `/auth/me` and the guard read the same answer. A client that shows a
    // button because `/auth/me` lists its permission gets a 200 behind it.
    let state = business_state().await;
    let actor = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW], "ALL").await;
    give_role(&state, actor.id, role).await;

    let (status, _, body) = read(
        &build_router(state.clone()),
        Request::builder()
            .uri("/api/v1/auth/me")
            .header(header::AUTHORIZATION, format!("Bearer {}", actor.token))
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["permissions"], json!(holding(&[USER_VIEW])));
    assert_eq!(
        body["data"]["roles"],
        json!(["learner", role_code(&state, role).await])
    );
    assert_eq!(body["data"]["data_scope"], "ALL");

    let (status, _, body) = probe(&guarded(state.clone(), USER_VIEW), Some(&actor.token)).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    clean_up(&state, &[&actor], &[role]).await;
}

async fn role_code(state: &AppState, role_id: i64) -> String {
    sqlx::query_scalar("SELECT `code` FROM `sys_role` WHERE `id` = ?")
        .bind(role_id)
        .fetch_one(&state.db)
        .await
        .expect("the role")
}

#[tokio::test]
async fn forbidden_response_does_not_reveal_the_resource() {
    let state = business_state().await;
    let outsider = new_user(&state).await;
    // Somebody who may see users, and asks for roles: the same 403.
    let insider = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    give_role(&state, insider.id, role).await;

    let (_, _, for_users) = probe(&guarded(state.clone(), USER_VIEW), Some(&outsider.token)).await;
    let (_, _, for_roles) = probe(&guarded(state.clone(), ROLE_VIEW), Some(&outsider.token)).await;
    let (_, _, for_insider) = probe(&guarded(state.clone(), ROLE_VIEW), Some(&insider.token)).await;

    assert_eq!(for_users["message"], "没有权限执行此操作");
    for body in [&for_roles, &for_insider] {
        assert_eq!(body["code"], for_users["code"]);
        assert_eq!(body["message"], for_users["message"]);
        assert_eq!(body["data"], for_users["data"]);
    }
    // Neither route, nor permission, nor who asked.
    let said = for_users.to_string();
    for secret in ["system:", "user", "role", "probe", &outsider.username] {
        assert!(!said.contains(secret), "{secret} was said: {said}");
    }

    // A path that matches nothing answers 404 to everybody, before any
    // question of who is asking.
    let (status, _, body) = read(
        &guarded(state.clone(), USER_VIEW),
        Request::builder()
            .uri("/probe/999999")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "NOT_FOUND");
    clean_up(&state, &[&outsider], &[]).await;
    clean_up(&state, &[&insider], &[role]).await;
}

#[tokio::test]
async fn must_change_password_limits_the_allowed_endpoints() {
    let state = business_state().await;
    let actor = new_user(&state).await;
    let role = role_granting(&state, &[USER_VIEW], "SELF").await;
    give_role(&state, actor.id, role).await;
    // The permission is there. The obligation comes first.
    sqlx::query("UPDATE `sys_user` SET `must_change_password` = 1 WHERE `id` = ?")
        .bind(actor.id)
        .execute(&state.db)
        .await
        .expect("flag the password");
    let client = any_client();
    let login = AuthService::new(state.clone())
        .login(
            LoginInput {
                username: actor.username.clone(),
                password: SOUND_PASSWORD.to_owned(),
                captcha_id: None,
                captcha_code: None,
            },
            &client,
        )
        .await
        .expect("log in under the obligation");

    let (status, _, body) = probe(
        &guarded(state.clone(), USER_VIEW),
        Some(&login.tokens.access_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "PASSWORD_CHANGE_REQUIRED");

    // The whitelisted endpoint is the one that tells the client why.
    let (status, _, body) = read(
        &build_router(state.clone()),
        Request::builder()
            .uri("/api/v1/auth/me")
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", login.tokens.access_token),
            )
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["must_change_password"], true);
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn a_wrong_method_is_answered_before_the_guard() {
    // The layer sits behind routing: a wrong method is a wrong method, not a
    // reason to talk about logins.
    let state = business_state().await;
    let actor = new_user(&state).await;
    let app = guarded(state.clone(), USER_VIEW);

    for token in [Some(&actor.token), None] {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/probe")
            .body(Body::empty())
            .expect("request");
        if let Some(token) = token {
            request.headers_mut().insert(
                header::AUTHORIZATION,
                format!("Bearer {token}").parse().expect("header"),
            );
        }
        let (status, _, body) = read(&app, request).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{body}");
        assert_eq!(body["code"], "METHOD_NOT_ALLOWED");
    }
    clean_up(&state, &[&actor], &[]).await;
}

#[tokio::test]
async fn a_learner_is_shown_the_dialogue_from_the_start() {
    // The menu a new account sees is what `/auth/me` says; the grant comes
    // with the migration, not from an administrator's change.
    let state = business_state().await;
    let actor = new_user(&state).await;

    let (status, _, body) = read(
        &build_router(state.clone()),
        Request::builder()
            .uri("/api/v1/auth/me")
            .header(header::AUTHORIZATION, format!("Bearer {}", actor.token))
            .body(Body::empty())
            .expect("request"),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let permissions = body["data"]["permissions"].as_array().expect("permissions");
    assert!(
        permissions
            .iter()
            .any(|held| held == "practice:dialogue:view"),
        "{permissions:?}"
    );
    let menus = body["data"]["menus"].as_array().expect("menus");
    let dialogue = menus
        .iter()
        .find(|menu| menu["path"] == "/practice")
        .expect("the dialogue is on the menu");
    assert_eq!(dialogue["name"], "情景对话");
    clean_up(&state, &[&actor], &[]).await;
}
