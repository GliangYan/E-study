//! What stands between a password and someone guessing it: the lockout, the
//! captcha and the per-address rate limits.

#[allow(dead_code)]
mod common;

use std::time::Duration;

use common::{
    SOUND_PASSWORD, any_client, business_state, delete_test_user, state_with, unique_username,
};
use estudy_backend::{
    auth::{
        domain::{ClientInfo, LoginInput, LoginResult, RegisterInput},
        service::AuthService,
    },
    error::AppResult,
    state::AppState,
};

const WRONG: &str = "Not-the-password-1";

async fn register(service: &AuthService, username: &str) {
    service
        .register(
            RegisterInput {
                username: username.to_owned(),
                password: SOUND_PASSWORD.to_owned(),
                display_name: None,
            },
            &any_client(),
        )
        .await
        .expect("register");
}

async fn attempt(
    service: &AuthService,
    client: &ClientInfo,
    username: &str,
    password: &str,
    captcha: Option<(&str, &str)>,
) -> AppResult<LoginResult> {
    let (captcha_id, captcha_code) = match captcha {
        Some((id, code)) => (Some(id.to_owned()), Some(code.to_owned())),
        None => (None, None),
    };
    service
        .login(
            LoginInput {
                username: username.to_owned(),
                password: password.to_owned(),
                captcha_id,
                captcha_code,
            },
            client,
        )
        .await
}

/// One wrong password, counted. From the third failure on the service wants a
/// captcha first; the helper fetches one, so that every attempt really does
/// reach the password check.
async fn fail_once(
    state: &AppState,
    service: &AuthService,
    client: &ClientInfo,
    username: &str,
    password: &str,
) {
    let error = attempt(service, client, username, password, None)
        .await
        .expect_err("a wrong password");
    let error = if error.code() == "CAPTCHA_REQUIRED" {
        let (id, code) = issued_captcha(state, service).await;
        attempt(service, client, username, password, Some((&id, &code)))
            .await
            .expect_err("a wrong password behind a valid captcha")
    } else {
        error
    };
    // The one failure that reaches the threshold answers "locked" instead.
    assert!(
        matches!(error.code(), "INVALID_CREDENTIALS" | "ACCOUNT_LOCKED"),
        "{error}"
    );
}

async fn fail_n_times(
    state: &AppState,
    service: &AuthService,
    client: &ClientInfo,
    username: &str,
    times: usize,
) {
    for _ in 0..times {
        fail_once(state, service, client, username, WRONG).await;
    }
}

/// A captcha that has been issued, with its answer. The answer is read
/// straight from Redis: the one place it exists, which no client can reach.
async fn issued_captcha(state: &AppState, service: &AuthService) -> (String, String) {
    let captcha = service.captchas().issue().await.expect("issue a captcha");
    let key = format!(
        "{}auth:captcha:{}",
        state.config.redis.key_prefix, captcha.id
    );
    let mut connection = state.redis.clone();
    let code: String = redis::cmd("GET")
        .arg(key)
        .query_async(&mut connection)
        .await
        .expect("the captcha is stored");
    (captcha.id, code)
}

/// A code that is certainly not `code`, and still four characters.
fn a_different_code(code: &str) -> String {
    let mut characters: Vec<char> = code.chars().collect();
    // The answer is stored in lower case, so compare it that way.
    characters[0] = if characters[0].eq_ignore_ascii_case(&'A') {
        'B'
    } else {
        'A'
    };
    characters.into_iter().collect()
}

#[tokio::test]
async fn account_locks_after_five_failures() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("lock");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 4).await;

    // The fifth, behind a valid captcha: the account locks from here.
    let (id, code) = issued_captcha(&state, &service).await;
    let fifth = attempt(&service, &client, &username, WRONG, Some((&id, &code)))
        .await
        .expect_err("the fifth failure locks the account");

    assert_eq!(fifth.code(), "ACCOUNT_LOCKED");
    assert_eq!(fifth.status(), axum::http::StatusCode::LOCKED);
    let retry = fifth
        .data()
        .and_then(|data| data.retry_after_secs)
        .expect("the client is told how long to wait");
    let configured = state.config.auth.lockout_secs;
    assert!(retry > 0 && retry <= configured, "{retry} of {configured}");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn locked_account_cannot_login_with_the_right_password() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("locked");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 5).await;

    // Another address does not help: the lock is on the account.
    let error = attempt(&service, &any_client(), &username, SOUND_PASSWORD, None)
        .await
        .expect_err("locked");
    assert_eq!(error.code(), "ACCOUNT_LOCKED");
    // Neither does a captcha.
    let (id, code) = issued_captcha(&state, &service).await;
    let error = attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some((&id, &code)),
    )
    .await
    .expect_err("still locked");
    assert_eq!(error.code(), "ACCOUNT_LOCKED");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn a_locked_account_is_also_locked_for_unknown_usernames() {
    // The lock is keyed on what was typed, whether or not such a user exists.
    // Otherwise "locked" against "wrong password" would reveal which
    // usernames exist.
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("ghost");
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 5).await;

    let error = attempt(&service, &client, &username, SOUND_PASSWORD, None)
        .await
        .expect_err("locked");
    assert_eq!(error.code(), "ACCOUNT_LOCKED");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn lock_has_the_configured_duration() {
    let state = state_with(|config| config.auth.lockout_secs = 2).await;
    let service = AuthService::new(state.clone());
    let username = unique_username("timed");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 5).await;
    assert_eq!(
        attempt(&service, &client, &username, SOUND_PASSWORD, None)
            .await
            .expect_err("locked")
            .code(),
        "ACCOUNT_LOCKED"
    );

    tokio::time::sleep(Duration::from_millis(2300)).await;

    attempt(&service, &client, &username, SOUND_PASSWORD, None)
        .await
        .expect("the lock lifted after the configured time");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn captcha_required_after_three_failures() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("captcha");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 3).await;

    // Even the right password is not enough without a captcha.
    let error = attempt(&service, &client, &username, SOUND_PASSWORD, None)
        .await
        .expect_err("a captcha is required");
    assert_eq!(error.code(), "CAPTCHA_REQUIRED");
    assert_eq!(
        error.status(),
        axum::http::StatusCode::PRECONDITION_REQUIRED
    );
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn asking_for_a_captcha_is_not_a_failure() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("nofail");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 3).await;
    // Send the right password without a captcha, four times over. None of
    // that may bring the lock any closer.
    for _ in 0..4 {
        let error = attempt(&service, &client, &username, SOUND_PASSWORD, None)
            .await
            .expect_err("a captcha is required");
        assert_eq!(error.code(), "CAPTCHA_REQUIRED", "and not ACCOUNT_LOCKED");
    }

    let (id, code) = issued_captcha(&state, &service).await;
    attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some((&id, &code)),
    )
    .await
    .expect("still three failures: the captcha opens the door");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn the_right_captcha_lets_the_right_password_in() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("pass");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 3).await;
    let (id, code) = issued_captcha(&state, &service).await;

    attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some((&id, &code)),
    )
    .await
    .expect("captcha and password are right");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn wrong_captcha_is_rejected() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("badcap");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 3).await;
    let (id, code) = issued_captcha(&state, &service).await;

    let error = attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some((&id, &a_different_code(&code))),
    )
    .await
    .expect_err("a wrong captcha");
    assert_eq!(error.code(), "INVALID_CAPTCHA");
    assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);

    // A wrong answer spends the captcha as well: the right one is refused next.
    let error = attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some((&id, &code)),
    )
    .await
    .expect_err("a captcha is good once");
    assert_eq!(error.code(), "INVALID_CAPTCHA");

    // A captcha id that was never issued.
    let error = attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some(("no-such-captcha", &code)),
    )
    .await
    .expect_err("unknown captcha");
    assert_eq!(error.code(), "INVALID_CAPTCHA");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn captcha_cannot_be_used_twice() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("twice");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 3).await;
    let (id, code) = issued_captcha(&state, &service).await;

    // First use: a valid captcha, but the wrong password.
    let error = attempt(&service, &client, &username, WRONG, Some((&id, &code)))
        .await
        .expect_err("wrong password");
    assert_eq!(error.code(), "INVALID_CREDENTIALS");
    // Second use with everything right: the captcha is gone.
    let error = attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some((&id, &code)),
    )
    .await
    .expect_err("the captcha was used");
    assert_eq!(error.code(), "INVALID_CAPTCHA");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn captcha_expires() {
    let state = state_with(|config| config.auth.captcha_ttl_secs = 1).await;
    let service = AuthService::new(state.clone());
    let username = unique_username("expired");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 3).await;
    let (id, code) = issued_captcha(&state, &service).await;
    tokio::time::sleep(Duration::from_millis(1300)).await;

    let error = attempt(
        &service,
        &client,
        &username,
        SOUND_PASSWORD,
        Some((&id, &code)),
    )
    .await
    .expect_err("the captcha is gone");
    assert_eq!(error.code(), "INVALID_CAPTCHA");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn login_is_rate_limited_per_ip() {
    let state = state_with(|config| config.auth.login_rate_limit_per_minute = 3).await;
    let service = AuthService::new(state.clone());
    let username = unique_username("ratelimit");
    let other = unique_username("other");
    register(&service, &username).await;
    register(&service, &other).await;
    let client = any_client();

    for _ in 0..3 {
        attempt(&service, &client, &username, WRONG, None)
            .await
            .expect_err("counted");
    }
    let error = attempt(&service, &client, &other, SOUND_PASSWORD, None)
        .await
        .expect_err("the fourth attempt from one address in a minute");
    assert_eq!(error.code(), "RATE_LIMITED");
    assert_eq!(error.status(), axum::http::StatusCode::TOO_MANY_REQUESTS);

    // The limit is on the address, not on the account.
    attempt(&service, &any_client(), &other, SOUND_PASSWORD, None)
        .await
        .expect("from another address it goes through");
    delete_test_user(&state, &username).await;
    delete_test_user(&state, &other).await;
}

#[tokio::test]
async fn register_is_rate_limited_per_ip() {
    let state = state_with(|config| config.auth.register_rate_limit_per_minute = 2).await;
    let service = AuthService::new(state.clone());
    let client = any_client();
    let usernames = [
        unique_username("reg"),
        unique_username("reg"),
        unique_username("reg"),
    ];

    for username in &usernames[..2] {
        service
            .register(
                RegisterInput {
                    username: username.clone(),
                    password: SOUND_PASSWORD.to_owned(),
                    display_name: None,
                },
                &client,
            )
            .await
            .expect("within the limit");
    }
    let error = service
        .register(
            RegisterInput {
                username: usernames[2].clone(),
                password: SOUND_PASSWORD.to_owned(),
                display_name: None,
            },
            &client,
        )
        .await
        .expect_err("the third registration from one address in a minute");
    assert_eq!(error.code(), "RATE_LIMITED");
    for username in &usernames[..2] {
        delete_test_user(&state, username).await;
    }
}

#[tokio::test]
async fn refresh_is_rate_limited_per_ip() {
    let state = state_with(|config| config.auth.refresh_rate_limit_per_minute = 2).await;
    let service = AuthService::new(state.clone());
    let username = unique_username("refresh");
    register(&service, &username).await;
    let client = any_client();

    let mut cookie = attempt(&service, &client, &username, SOUND_PASSWORD, None)
        .await
        .expect("login")
        .tokens
        .refresh_cookie;
    for _ in 0..2 {
        cookie = service
            .refresh(&cookie, &client)
            .await
            .expect("within the limit")
            .tokens
            .refresh_cookie;
    }
    let error = service
        .refresh(&cookie, &client)
        .await
        .expect_err("the third refresh from one address in a minute");
    assert_eq!(error.code(), "RATE_LIMITED");
    delete_test_user(&state, &username).await;
}

#[tokio::test]
async fn counter_resets_after_a_successful_login() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let username = unique_username("reset");
    register(&service, &username).await;
    let client = any_client();

    fail_n_times(&state, &service, &client, &username, 2).await;
    attempt(&service, &client, &username, SOUND_PASSWORD, None)
        .await
        .expect("a success");
    // Four failures in all, but only two since the success.
    fail_n_times(&state, &service, &client, &username, 2).await;

    attempt(&service, &client, &username, SOUND_PASSWORD, None)
        .await
        .expect("the counter started over after the success");
    delete_test_user(&state, &username).await;
}
