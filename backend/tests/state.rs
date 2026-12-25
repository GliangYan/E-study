//! The shared state really talks to the local Redis, and really refuses to
//! come up without it. Uses the real Redis started by `make infra-up`.

#[allow(dead_code)]
mod common;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use estudy_backend::{
    config::{Config, RedisConfig},
    error::AppError,
    state::AppState,
};

/// The test configuration with `change` applied to its Redis settings.
fn redis_config(change: impl FnOnce(&mut RedisConfig)) -> Arc<Config> {
    let mut config = (*common::test_config()).clone();
    change(&mut config.redis);
    Arc::new(config)
}

async fn connect_error(config: Arc<Config>) -> AppError {
    match AppState::connect(config, None).await {
        Ok(_) => panic!("the service must not start without Redis"),
        Err(error) => error,
    }
}

#[tokio::test]
async fn the_shared_connection_reaches_the_real_redis() {
    let state = AppState::lazy(common::test_config()).await.expect("state");
    state.check_redis().await.expect("Redis answers PING");
    let mut connection = state.redis.clone();
    let pong: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .expect("PING over the shared connection");
    assert_eq!(pong, "PONG");
}

#[tokio::test]
async fn connect_fails_fast_when_redis_is_down() {
    let started = Instant::now();
    let config = redis_config(|redis| {
        redis.port = common::dead_port();
        redis.connection_timeout_ms = 500;
    });
    let error = connect_error(config).await;
    let detail = error.detail();
    assert!(detail.contains("Redis"), "{detail}");
    assert!(detail.contains("127.0.0.1"), "{detail}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "a missing Redis must be reported at once, took {:?}",
        started.elapsed()
    );
    // The user-facing message stays generic.
    assert_eq!(error.code(), "INTERNAL_ERROR");
}

#[tokio::test]
async fn connect_refuses_a_wrong_redis_password_without_echoing_it() {
    const WRONG: &str = "definitely-not-the-redis-password";
    let error = connect_error(redis_config(|redis| {
        redis.password = WRONG.to_owned().into();
    }))
    .await;
    let detail = error.detail();
    assert!(detail.contains("Redis"), "{detail}");
    assert!(!detail.contains(WRONG), "{detail}");
}

#[tokio::test]
async fn the_state_carries_working_token_and_password_services() {
    let state = AppState::lazy(common::test_config()).await.expect("state");
    let token = state
        .jwt
        .sign(&estudy_backend::infra::jwt::Claims {
            sub: "1".to_owned(),
            sid: "s".to_owned(),
            jti: "j".to_owned(),
            iat: 0,
            exp: 9_000_000_000,
        })
        .expect("sign");
    assert_eq!(state.jwt.verify(&token).expect("verify").sub, "1");
    let stored = state.password.hash("a-password").expect("hash");
    assert!(state.password.verify("a-password", &stored));
}
