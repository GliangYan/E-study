//! Registration, login, refresh, logout and password change at the service
//! level: the behaviour the HTTP layer only wraps.
//!
//! Every test works on the real `estudy_test` and Redis, under a username and
//! a client address of its own, so tests never see each other's data.

#[allow(dead_code)]
mod common;

use std::{
    net::{IpAddr, Ipv4Addr},
    time::{Duration, Instant},
};

use common::{
    SOUND_PASSWORD, any_client, business_state, delete_test_user, forget_login_attempts, holding,
    state_with, unique_username,
};
use estudy_backend::{
    auth::{
        domain::{ClientInfo, LoginInput, LoginResult, RegisterInput, RegisteredUser},
        service::AuthService,
    },
    error::{AppError, AppResult},
    infra::jwt::Claims,
    state::AppState,
};
use sqlx::FromRow;

const NEW_PASSWORD: &str = "Another-sound-7c1d";

/// What `sys_login_log` says about one attempt.
#[derive(Debug, FromRow)]
struct LoginLogRow {
    username: String,
    user_id: Option<i64>,
    success: bool,
    reason: String,
    ip: Option<String>,
    user_agent: String,
}

fn registration(username: &str, password: &str) -> RegisterInput {
    RegisterInput {
        username: username.to_owned(),
        password: password.to_owned(),
        display_name: None,
    }
}

async fn register(
    service: &AuthService,
    username: &str,
    password: &str,
) -> AppResult<RegisteredUser> {
    service
        .register(registration(username, password), &any_client())
        .await
}

async fn attempt(
    service: &AuthService,
    username: &str,
    password: &str,
    client: &ClientInfo,
) -> AppResult<LoginResult> {
    service
        .login(
            LoginInput {
                username: username.to_owned(),
                password: password.to_owned(),
                captcha_id: None,
                captcha_code: None,
            },
            client,
        )
        .await
}

/// What the service's own tokens assert.
fn claims_of(state: &AppState, access_token: &str) -> Claims {
    state
        .jwt
        .verify(access_token)
        .expect("the service issued this token")
}

/// Log in: one session.
async fn signed_in_again(
    state: &AppState,
    service: &AuthService,
    username: &str,
) -> (LoginResult, Claims) {
    let login = attempt(service, username, SOUND_PASSWORD, &any_client())
        .await
        .expect("login");
    let claims = claims_of(state, &login.tokens.access_token);
    (login, claims)
}

/// Register, then log in: a session to start from.
async fn signed_in(
    state: &AppState,
    service: &AuthService,
    username: &str,
) -> (LoginResult, Claims) {
    register(service, username, SOUND_PASSWORD)
        .await
        .expect("register");
    signed_in_again(state, service, username).await
}

fn is_validation(error: &AppError, field: &str) -> bool {
    matches!(error, AppError::Validation { field: found, .. } if found == field)
}

#[tokio::test]
async fn registers_a_new_user_with_the_learner_role() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("reg");

    let registered = register(&service, &username, SOUND_PASSWORD)
        .await
        .expect("a sound registration is accepted");

    assert_eq!(registered.username, username);
    assert_eq!(
        registered.display_name, username,
        "the username is the default display name"
    );
    let (must_change, status, hash): (bool, String, String) = sqlx::query_as(
        "SELECT `must_change_password`, `status`, `password_hash` FROM `sys_user` WHERE `id` = ?",
    )
    .bind(registered.id)
    .fetch_one(&state.db)
    .await
    .expect("the user row");
    assert!(
        !must_change,
        "a user who chose a password need not change it"
    );
    assert_eq!(status, "active");
    assert!(
        state.password.verify(SOUND_PASSWORD, &hash),
        "only the hash is stored"
    );

    let roles: Vec<String> = sqlx::query_scalar(
        "SELECT r.`code` FROM `sys_user_role` ur JOIN `sys_role` r ON r.`id` = ur.`role_id`
         WHERE ur.`user_id` = ?",
    )
    .bind(registered.id)
    .fetch_all(&state.db)
    .await
    .expect("roles");
    assert_eq!(roles, vec!["learner"], "a new user starts as a learner");

    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn rejects_a_short_password() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("short");

    let error = register(&service, &username, "a1b2c3")
        .await
        .expect_err("seven characters are too few");

    assert!(is_validation(&error, "password"), "{error}");
    assert_eq!(error.code(), "VALIDATION_ERROR");
    assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `sys_user` WHERE `username` = ?")
        .bind(&username)
        .fetch_one(&state.db)
        .await
        .expect("count");
    assert_eq!(count, 0, "a refused registration leaves nothing behind");
}

#[tokio::test]
async fn rejects_a_weak_password() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("weak");

    for weak in ["password123", "abcdefgh", username.as_str()] {
        let error = register(&service, &username, weak).await.expect_err(weak);
        assert!(is_validation(&error, "password"), "{weak}: {error}");
    }
    let error = register(&service, &username, &"a1".repeat(33))
        .await
        .expect_err("65 characters are too many");
    assert!(is_validation(&error, "password"), "{error}");
}

#[tokio::test]
async fn rejects_a_malformed_username() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());

    for bad in [
        "",
        "ab",
        "1admin",
        "has space",
        "has-dash",
        "adalovelace1234567890123456789012",
    ] {
        let error = register(&service, bad, SOUND_PASSWORD)
            .await
            .expect_err(bad);
        assert!(is_validation(&error, "username"), "{bad:?}: {error}");
    }
}

#[tokio::test]
async fn rejects_a_duplicate_username_case_insensitively() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let first = unique_username("dup");
    let second = first.to_ascii_uppercase();

    register(&service, &first, SOUND_PASSWORD)
        .await
        .expect("the first one is fine");
    let error = register(&service, &second, SOUND_PASSWORD)
        .await
        .expect_err("the same name in another case");

    assert!(is_validation(&error, "username"), "{error}");
    assert!(error.to_string().contains("已被"), "{}", error.to_string());
    delete_test_user(&state, &first).await;
}

#[tokio::test]
async fn registration_can_be_disabled() {
    let state = state_with(|config| config.auth.registration_enabled = false).await;
    let service = AuthService::new(state.clone());
    let username = unique_username("closed");

    let error = register(&service, &username, SOUND_PASSWORD)
        .await
        .expect_err("registration is closed");

    assert_eq!(error.code(), "REGISTRATION_DISABLED");
    assert_eq!(error.status(), axum::http::StatusCode::FORBIDDEN);
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn login_returns_tokens_and_sets_a_session() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("login");

    let (login, claims) = signed_in(&state, &service, &username).await;

    let tokens = &login.tokens;
    assert!(!tokens.access_token.is_empty());
    assert_eq!(tokens.expires_in, state.config.auth.access_token_ttl_secs);
    assert_eq!(claims.sub.parse::<i64>().unwrap(), login.user.id);
    let (sid, secret) = tokens
        .refresh_cookie
        .split_once('.')
        .expect("a refresh cookie is <sid>.<secret>");
    assert_eq!(sid.len(), 36, "a UUID");
    assert_eq!(secret.len(), 64, "256 bits of secret, as hex");

    let user = &login.user;
    assert_eq!(user.username, username);
    assert_eq!(user.roles, vec!["learner"]);
    assert_eq!(
        user.permissions,
        holding(&[]),
        "a learner holds what the migrations give learners, and nothing else"
    );
    assert!(!user.is_superuser);
    assert_eq!(
        user.menus.len(),
        3,
        "dialogue, listening and the folder of the vocabulary study are on the menu from the start"
    );
    assert_eq!(user.menus[0].path, "/practice");
    assert_eq!(user.menus[1].path, "/listening");
    assert_eq!(user.menus[2].path, "/vocab");
    assert_eq!(user.menus[2].code, "vocab:study:view");
    assert!(!user.must_change_password);

    let session = service
        .sessions()
        .find(sid)
        .await
        .expect("redis")
        .expect("the session exists");
    assert_eq!(session.user_id, user.id);
    assert_eq!(session.username, username);

    let principal = service.principal(&claims).await.expect("a live session");
    assert_eq!(principal.user_id, user.id);
    assert_eq!(principal.session_id, sid);
    assert!(!principal.must_change_password);

    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn login_fails_with_generic_message_for_unknown_user() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let known = unique_username("known");
    register(&service, &known, SOUND_PASSWORD)
        .await
        .expect("register");

    let unknown = attempt(
        &service,
        &format!("{known}z"),
        SOUND_PASSWORD,
        &any_client(),
    )
    .await
    .expect_err("no such user");
    let wrong = attempt(&service, &known, "Not-the-password-1", &any_client())
        .await
        .expect_err("wrong password");

    // One answer for both: nothing tells the two cases apart.
    assert_eq!(unknown.code(), "INVALID_CREDENTIALS");
    assert_eq!(wrong.code(), "INVALID_CREDENTIALS");
    assert_eq!(unknown.status(), wrong.status());
    assert_eq!(unknown.to_string(), wrong.to_string());
    assert_eq!(unknown.data(), wrong.data());
    delete_test_user(&state, &known).await;
}

#[tokio::test]
async fn unknown_user_takes_as_long_as_wrong_password() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let known = unique_username("timing");
    register(&service, &known, SOUND_PASSWORD)
        .await
        .expect("register");
    let client = any_client();

    // Three rounds stay below the captcha threshold, so every attempt does
    // the full work.
    let (mut unknown, mut wrong) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        let started = Instant::now();
        attempt(
            &service,
            &format!("{known}z"),
            "Not-the-password-1",
            &client,
        )
        .await
        .expect_err("unknown user");
        unknown.push(started.elapsed());
        let started = Instant::now();
        attempt(&service, &known, "Not-the-password-1", &client)
            .await
            .expect_err("wrong password");
        wrong.push(started.elapsed());
    }
    let quickest = |times: &[Duration]| times.iter().min().unwrap().as_secs_f64();
    let (unknown, wrong) = (quickest(&unknown), quickest(&wrong));
    let ratio = unknown / wrong;

    assert!(
        (0.5..=2.0).contains(&ratio),
        "an unknown user took {unknown:.4}s against {wrong:.4}s for a wrong password"
    );
    delete_test_user(&state, &known).await;
}

#[tokio::test]
async fn refresh_rotates_the_token() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("refresh");
    let (login, claims) = signed_in(&state, &service, &username).await;

    let refreshed = service
        .refresh(&login.tokens.refresh_cookie, &any_client())
        .await
        .expect("a valid cookie refreshes");

    let new_claims = claims_of(&state, &refreshed.tokens.access_token);
    assert_ne!(
        refreshed.tokens.refresh_cookie, login.tokens.refresh_cookie,
        "a new secret every time"
    );
    assert_ne!(new_claims.jti, claims.jti, "a new access token");
    assert_eq!(new_claims.sid, claims.sid, "but the same session");
    assert_eq!(refreshed.user.id, login.user.id);
    // Rotation replaces the refresh token, not the session: an access token
    // issued before is good until it expires.
    service
        .principal(&claims)
        .await
        .expect("the session is unchanged");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn refresh_with_the_previous_token_kills_the_session() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("reuse");
    let (login, _) = signed_in(&state, &service, &username).await;
    let first = login.tokens.refresh_cookie;

    let second = service
        .refresh(&first, &any_client())
        .await
        .expect("the first refresh")
        .tokens
        .refresh_cookie;

    // The cookie that was just used shows up again: assume it was stolen.
    let reused = service
        .refresh(&first, &any_client())
        .await
        .expect_err("a used cookie is refused");
    assert_eq!(reused.code(), "REFRESH_TOKEN_INVALID");

    // The thief and the victim lose the session together.
    let also = service
        .refresh(&second, &any_client())
        .await
        .expect_err("the session is gone");
    assert_eq!(also.code(), "REFRESH_TOKEN_INVALID");
    let claims = claims_of(&state, &login.tokens.access_token);
    assert_eq!(
        service
            .principal(&claims)
            .await
            .expect_err("logged out")
            .code(),
        "UNAUTHORIZED"
    );
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn refresh_with_an_unknown_token_is_rejected() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("unknown");
    let (login, _) = signed_in(&state, &service, &username).await;
    let (sid, secret) = login.tokens.refresh_cookie.split_once('.').unwrap();
    let stranger = estudy_backend::shared::random::hex(16);

    for bad in [
        String::new(),
        "no-separator".to_owned(),
        format!("{stranger}.{secret}"),
        // A real session id with the wrong secret.
        format!("{sid}.{}", "0".repeat(64)),
        "..".to_owned(),
    ] {
        let error = service
            .refresh(&bad, &any_client())
            .await
            .expect_err("nothing valid here");
        assert_eq!(error.code(), "REFRESH_TOKEN_INVALID", "{bad:?}");
    }
    // A wrong secret did not kill the real session.
    service
        .refresh(&login.tokens.refresh_cookie, &any_client())
        .await
        .expect("the real cookie still works");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn logout_invalidates_the_access_token_at_once() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("logout");
    let (login, claims) = signed_in(&state, &service, &username).await;
    let principal = service.principal(&claims).await.expect("logged in");

    service.logout(&principal).await.expect("logout");

    assert_eq!(
        service
            .principal(&claims)
            .await
            .expect_err("the token is dead")
            .code(),
        "UNAUTHORIZED",
        "an access token that has not expired must stop working"
    );
    let error = service
        .refresh(&login.tokens.refresh_cookie, &any_client())
        .await
        .expect_err("the refresh token went with the session");
    assert_eq!(error.code(), "REFRESH_TOKEN_INVALID");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn change_password_keeps_the_current_session_and_kills_the_others() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("change");
    let (phone, phone_claims) = signed_in(&state, &service, &username).await;
    let (_, laptop_claims) = signed_in_again(&state, &service, &username).await;
    assert_ne!(phone_claims.sid, laptop_claims.sid, "two sessions");
    let on_laptop = service.principal(&laptop_claims).await.expect("logged in");

    service
        .change_password(&on_laptop, SOUND_PASSWORD, NEW_PASSWORD)
        .await
        .expect("change the password");

    service
        .principal(&laptop_claims)
        .await
        .expect("the device that changed the password stays logged in");
    assert_eq!(
        service
            .principal(&phone_claims)
            .await
            .expect_err("other sessions end")
            .code(),
        "UNAUTHORIZED"
    );
    assert_eq!(
        service
            .refresh(&phone.tokens.refresh_cookie, &any_client())
            .await
            .expect_err("its refresh token ended too")
            .code(),
        "REFRESH_TOKEN_INVALID"
    );
    // The old password is gone, the new one works.
    assert_eq!(
        attempt(&service, &username, SOUND_PASSWORD, &any_client())
            .await
            .expect_err("old password")
            .code(),
        "INVALID_CREDENTIALS"
    );
    attempt(&service, &username, NEW_PASSWORD, &any_client())
        .await
        .expect("new password");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn old_password_required_to_change() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("oldpw");
    let (_, claims) = signed_in(&state, &service, &username).await;
    let principal = service.principal(&claims).await.expect("logged in");

    let wrong = service
        .change_password(&principal, "Not-the-password-1", NEW_PASSWORD)
        .await
        .expect_err("the old password has to be right");
    assert!(is_validation(&wrong, "old_password"), "{wrong}");

    let same = service
        .change_password(&principal, SOUND_PASSWORD, SOUND_PASSWORD)
        .await
        .expect_err("a new password has to be new");
    assert!(is_validation(&same, "new_password"), "{same}");

    let weak = service
        .change_password(&principal, SOUND_PASSWORD, "password123")
        .await
        .expect_err("the rules apply to the new password too");
    assert!(is_validation(&weak, "new_password"), "{weak}");

    // Nothing changed, and the session survived the attempts.
    attempt(&service, &username, SOUND_PASSWORD, &any_client())
        .await
        .expect("the password is still the old one");
    service.principal(&claims).await.expect("still logged in");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn changing_the_password_clears_the_obligation() {
    // The built-in administrator is created with the obligation, and logs
    // in under it.
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("obliged");
    register(&service, &username, SOUND_PASSWORD)
        .await
        .expect("register");
    sqlx::query("UPDATE `sys_user` SET `must_change_password` = 1 WHERE `username` = ?")
        .bind(&username)
        .execute(&state.db)
        .await
        .expect("mark the password as initial");
    let (_, claims) = signed_in_again(&state, &service, &username).await;

    let before = service.principal(&claims).await.expect("logged in");
    assert!(before.must_change_password);
    assert!(
        service
            .profile(before.user_id)
            .await
            .expect("profile")
            .must_change_password
    );

    service
        .change_password(&before, SOUND_PASSWORD, NEW_PASSWORD)
        .await
        .expect("change");

    let after = service.principal(&claims).await.expect("logged in");
    assert!(!after.must_change_password);
    assert!(
        !service
            .profile(after.user_id)
            .await
            .expect("profile")
            .must_change_password
    );
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn oldest_session_is_evicted_beyond_the_limit() {
    let state = state_with(|config| config.auth.max_sessions_per_user = 2).await;
    let service = AuthService::new(state.clone());
    let username = unique_username("evict");
    register(&service, &username, SOUND_PASSWORD)
        .await
        .expect("register");

    let mut sessions = Vec::new();
    for _ in 0..3 {
        let (_, claims) = signed_in_again(&state, &service, &username).await;
        sessions.push(claims);
        // Sessions are ordered by the millisecond they are created in.
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    assert_eq!(
        service
            .principal(&sessions[0])
            .await
            .expect_err("the oldest is gone")
            .code(),
        "UNAUTHORIZED"
    );
    service
        .principal(&sessions[1])
        .await
        .expect("the second one is kept");
    service
        .principal(&sessions[2])
        .await
        .expect("the newest one is kept");
    assert!(
        service
            .sessions()
            .find(&sessions[0].sid)
            .await
            .unwrap()
            .is_none()
    );
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn disabled_account_cannot_login() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("disabled");
    let registered = register(&service, &username, SOUND_PASSWORD)
        .await
        .expect("register");
    attempt(&service, &username, SOUND_PASSWORD, &any_client())
        .await
        .expect("active accounts can log in");
    sqlx::query("UPDATE `sys_user` SET `status` = 'disabled' WHERE `id` = ?")
        .bind(registered.id)
        .execute(&state.db)
        .await
        .expect("disable");

    let right = attempt(&service, &username, SOUND_PASSWORD, &any_client())
        .await
        .expect_err("the account is disabled");
    assert_eq!(right.code(), "ACCOUNT_DISABLED");
    assert_eq!(right.status(), axum::http::StatusCode::FORBIDDEN);
    // With the wrong password it is still "wrong password": only someone who
    // knows the password learns that the account is disabled.
    assert_eq!(
        attempt(&service, &username, "Not-the-password-1", &any_client())
            .await
            .expect_err("wrong password")
            .code(),
        "INVALID_CREDENTIALS"
    );
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn both_success_and_failure_write_a_login_log() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("audit");
    register(&service, &username, SOUND_PASSWORD)
        .await
        .expect("register");
    let failure = any_client();
    let success = ClientInfo {
        ip: Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9))),
        user_agent: "estudy-test/success".to_owned(),
    };
    let unknown_name = format!("{username}z");

    attempt(&service, &username, "Not-the-password-1", &failure)
        .await
        .expect_err("wrong password");
    attempt(&service, &unknown_name, SOUND_PASSWORD, &failure)
        .await
        .expect_err("unknown user");
    attempt(&service, &username, SOUND_PASSWORD, &success)
        .await
        .expect("right password");
    state.audit.flush().await.expect("the writer is alive");

    let rows: Vec<LoginLogRow> = sqlx::query_as(
        "SELECT `username`, `user_id`, `success`, `reason`, `ip`, `user_agent`
         FROM `sys_login_log` WHERE `username` IN (?, ?) ORDER BY `id`",
    )
    .bind(&username)
    .bind(&unknown_name)
    .fetch_all(&state.db)
    .await
    .expect("login logs");

    assert_eq!(rows.len(), 3, "one row per attempt");
    let wrong = &rows[0];
    assert_eq!(wrong.username, username);
    assert!(wrong.user_id.is_some(), "the user exists");
    assert!(!wrong.success);
    assert_eq!(wrong.reason, "wrong_password");
    assert_eq!(wrong.ip, failure.ip.map(|ip| ip.to_string()));
    assert_eq!(wrong.user_agent, failure.user_agent);
    let unknown = &rows[1];
    assert_eq!(unknown.username, unknown_name);
    assert!(unknown.user_id.is_none(), "no such user");
    assert!(!unknown.success);
    assert_eq!(unknown.reason, "unknown_user");
    let ok = &rows[2];
    assert!(ok.success);
    assert_eq!(ok.reason, "ok");
    assert_eq!(ok.ip, success.ip.map(|ip| ip.to_string()));
    assert_eq!(ok.user_agent, success.user_agent);

    for row in &rows {
        let text = format!("{row:?}");
        assert!(
            !text.contains(SOUND_PASSWORD),
            "a password never reaches the log"
        );
    }
    delete_test_user(&state, &username).await;
    forget_login_attempts(&state.db, &unknown_name).await;
}
