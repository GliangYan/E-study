//! The batched log writer: it writes, it never blocks, and a database that
//! refuses costs the request nothing.

#[allow(dead_code)]
mod common;

use std::{
    net::{IpAddr, Ipv4Addr},
    time::{Duration, Instant},
};

use common::{business_state, dead_port, forget_login_attempts, state_with, unique_username};
use estudy_backend::{
    audit::domain::{LoginLog, LoginReason, OperationLog, Origin},
    state::AppState,
};
use serde_json::Value;

const ADDRESS: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4)));

/// Who a record of this file is written for.
fn origin(username: &str, request_id: &str) -> Origin {
    Origin {
        user_id: Some(1),
        username: username.to_owned(),
        ip: ADDRESS,
        request_id: request_id.to_owned(),
    }
}

type LoginRow = (bool, String, Option<String>, String);
type OperationRow = (String, String, Option<Value>, bool, i64);

async fn login_rows(state: &AppState, username: &str) -> Vec<LoginRow> {
    sqlx::query_as(
        "SELECT `success`, `reason`, `ip`, `user_agent` FROM `sys_login_log`
         WHERE `username` = ? ORDER BY `id`",
    )
    .bind(username)
    .fetch_all(&state.db)
    .await
    .expect("login logs")
}

async fn operation_rows(state: &AppState, request_id: &str) -> Vec<OperationRow> {
    sqlx::query_as(
        "SELECT `module`, `action`, `params`, `success`, `duration_ms` FROM `sys_operation_log`
         WHERE `request_id` = ? ORDER BY `id`",
    )
    .bind(request_id)
    .fetch_all(&state.db)
    .await
    .expect("operation logs")
}

async fn clean_up(state: &AppState, username: &str, request_id: &str) {
    sqlx::query("DELETE FROM `sys_login_log` WHERE `username` = ?")
        .bind(username)
        .execute(&state.db)
        .await
        .expect("cleaning up");
    sqlx::query("DELETE FROM `sys_operation_log` WHERE `request_id` = ?")
        .bind(request_id)
        .execute(&state.db)
        .await
        .expect("cleaning up");
}

#[tokio::test]
async fn flush_writes_everything_handed_over_before_it() {
    let state = business_state().await;
    let username = unique_username("writer");
    let request_id = common::random_request_id();

    state.audit.login(LoginLog::new(
        &username,
        Some(1),
        LoginReason::Ok,
        ADDRESS,
        "estudy-test/1.0",
    ));
    state.audit.operation(
        OperationLog::new(
            origin(&username, &request_id),
            "user",
            "create",
            "user:42",
            Some(serde_json::json!({ "username": "someone", "password": "***" })),
        )
        .finished(true, "", 12),
    );
    assert!(
        login_rows(&state, &username).await.is_empty(),
        "nothing is written before the batch goes out"
    );

    state.audit.flush().await.expect("the writer is alive");

    let logins = login_rows(&state, &username).await;
    assert_eq!(logins.len(), 1);
    let (success, reason, ip, agent) = &logins[0];
    assert!(success);
    assert_eq!(reason, "ok");
    assert_eq!(ip.as_deref(), Some("198.51.100.4"));
    assert_eq!(agent, "estudy-test/1.0");

    let operations = operation_rows(&state, &request_id).await;
    assert_eq!(operations.len(), 1);
    let (module, action, params, success, duration_ms) = &operations[0];
    assert_eq!(module, "user");
    assert_eq!(action, "create");
    let params = params.as_ref().expect("params");
    assert_eq!(params["username"], "someone");
    assert_eq!(
        params["password"], "***",
        "what was handed over is what is stored"
    );
    assert!(success);
    assert_eq!(*duration_ms, 12);
    clean_up(&state, &username, &request_id).await;
}

#[tokio::test]
async fn records_are_written_by_the_timer_without_a_flush() {
    let state = business_state().await;
    let username = unique_username("timer");

    for _ in 0..3 {
        state.audit.login(LoginLog::new(
            &username,
            None,
            LoginReason::UnknownUser,
            ADDRESS,
            "",
        ));
    }
    // The writer waits half a second at most. A little more than that, and
    // the rows are there without anybody asking.
    tokio::time::sleep(Duration::from_millis(900)).await;

    let rows = login_rows(&state, &username).await;
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter().all(|row| !row.0 && row.1 == "unknown_user"),
        "{rows:?}"
    );
    clean_up(&state, &username, "").await;
}

#[tokio::test]
async fn a_refusing_database_costs_the_request_nothing() {
    let state = state_with(|config| {
        config.database.port = dead_port();
        config.database.acquire_timeout_secs = 1;
    })
    .await;
    let username = unique_username("dead");

    // Handing over never waits for the database.
    let started = Instant::now();
    state
        .audit
        .login(LoginLog::new(&username, None, LoginReason::Ok, ADDRESS, ""));
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "handing over waited"
    );

    // Waiting is optional, and it ends even though nothing can be written.
    let started = Instant::now();
    state
        .audit
        .flush()
        .await
        .expect("the writer outlives its database");
    assert!(started.elapsed() < Duration::from_secs(10), "flush hung");

    // It is still open for business afterwards.
    state
        .audit
        .login(LoginLog::new(&username, None, LoginReason::Ok, ADDRESS, ""));
    state.audit.flush().await.expect("still alive");
}

#[tokio::test]
async fn long_values_fit_their_columns() {
    // Strict mode makes the database refuse a row with a value too long for
    // its column, which would take the whole batch with it.
    let state = business_state().await;
    let long = "字".repeat(300);
    // What the columns hold, and therefore what the rows must come back as.
    // Both are unique to this test, which is how the rows are found again.
    let clipped_agent = "字".repeat(255);
    let clipped_request = "字".repeat(128);

    state
        .audit
        .login(LoginLog::new(&long, None, LoginReason::Ok, ADDRESS, &long));
    state.audit.operation(
        OperationLog::new(
            Origin {
                user_id: Some(1),
                username: long.clone(),
                ip: ADDRESS,
                request_id: long.clone(),
            },
            "user",
            "create",
            &long,
            None,
        )
        .finished(false, &long, 3),
    );
    state.audit.flush().await.expect("the writer is alive");

    let (name_length, agent): (i64, String) = sqlx::query_as(
        "SELECT CHAR_LENGTH(`username`), `user_agent` FROM `sys_login_log`
         WHERE `user_agent` = ?",
    )
    .bind(&clipped_agent)
    .fetch_one(&state.db)
    .await
    .expect("the clipped login row was written");
    assert_eq!(name_length, 64);
    assert_eq!(agent, clipped_agent);

    let (error_length, request): (i64, String) = sqlx::query_as(
        "SELECT CHAR_LENGTH(`error_message`), `request_id` FROM `sys_operation_log`
         WHERE `request_id` = ?",
    )
    .bind(&clipped_request)
    .fetch_one(&state.db)
    .await
    .expect("the clipped operation row was written");
    assert_eq!(error_length, 255);
    assert_eq!(request, clipped_request);

    sqlx::query("DELETE FROM `sys_login_log` WHERE `user_agent` = ?")
        .bind(&clipped_agent)
        .execute(&state.db)
        .await
        .expect("cleaning up");
    sqlx::query("DELETE FROM `sys_operation_log` WHERE `request_id` = ?")
        .bind(&clipped_request)
        .execute(&state.db)
        .await
        .expect("cleaning up");
}

#[tokio::test]
async fn a_dropped_state_flushes_its_last_records() {
    // Every writer handle gone: the task writes what it still holds before
    // it ends.
    let username = unique_username("last");
    let db = {
        let state = business_state().await;
        state
            .audit
            .login(LoginLog::new(&username, None, LoginReason::Ok, ADDRESS, ""));
        state.db.clone()
    };
    tokio::time::sleep(Duration::from_millis(300)).await;

    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `sys_login_log` WHERE `username` = ?")
            .bind(&username)
            .fetch_one(&db)
            .await
            .expect("count");
    assert_eq!(count, 1);
    forget_login_attempts(&db, &username).await;
}
