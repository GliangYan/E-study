//! Every change made through an administrative endpoint is written down:
//! who made it, what they asked for, and how it ended.
//!
//! The routes here are probes behind the same two layers the administration
//! endpoints are put behind: the permission guard, and inside it the record.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{Method, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use common::{
    Actor, SOUND_PASSWORD, business_state, call, clean_up, dead_port, json_request, operation_logs,
    state_with, user_with,
};
use estudy_backend::{
    audit::middleware::{guarded_write, record_operation},
    auth::guard::require_permission,
    error::AppError,
    middleware::request_id::request_id,
    response::Api,
    routes::build_router,
    state::AppState,
};
use serde_json::{Value, json};

/// The administration endpoints, stood in for: a handler that answers as it
/// is told to by the body.
fn app(state: Arc<AppState>) -> Router {
    async fn create(api: Api, Json(body): Json<Value>) -> Response {
        // A creation answers 201, with the id of what it created.
        api.created(Ok(json!({ "id": 42, "handed": body })))
    }
    async fn update(api: Api, Path(id): Path<i64>, Json(body): Json<Value>) -> Response {
        answered(api, id, &body)
    }
    async fn read(_: State<Arc<AppState>>) -> Response {
        Json(json!([1, 2, 3])).into_response()
    }
    Router::new()
        .route(
            "/things",
            guarded_write(&state, "system:user:create", "user", "create", post(create)),
        )
        .route(
            "/things/{id}",
            guarded_write(&state, "system:user:update", "user", "update", put(update)),
        )
        .route(
            "/things/{id}",
            require_permission(&state, "system:user:view", get(read)),
        )
        .layer(middleware::from_fn(request_id))
        .with_state(state)
}

/// `id` is the answer, unless the body says otherwise. What the handler was
/// handed comes back too: that is how a test sees what reached it.
fn answered(api: Api, id: i64, body: &Value) -> Response {
    if body["refuse"] == true {
        return api.error(AppError::validation("name", "名字不合法"));
    }
    if body["conflict"] == true {
        return api.error(AppError::conflict("已被占用"));
    }
    if body["crash"] == true {
        return api.error(AppError::internal(std::io::Error::other(
            "SELECT secret FROM users",
        )));
    }
    api.ok(json!({ "id": id, "handed": body }))
}

async fn send_put(
    _state: &Arc<AppState>,
    app: &Router,
    actor: &Actor,
    uri: &str,
    body: &Value,
) -> (StatusCode, Value) {
    let (status, _, body) = call(
        app,
        json_request(Method::PUT, uri, Some(body), Some(&actor.token)),
    )
    .await;
    (status, body)
}

#[tokio::test]
async fn every_write_is_logged_with_actor_and_result() {
    let state = business_state().await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:create", "system:user:update"]).await;

    let (status, body) =
        send_put(&state, &app, &actor, "/things/7", &json!({ "name": "Ada" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let request_id = body["request_id"].as_str().unwrap().to_owned();

    let (status, _, _) = call(
        &app,
        json_request(
            Method::POST,
            "/things",
            Some(&json!({ "name": "Grace" })),
            Some(&actor.token),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &actor.username).await;
    assert_eq!(rows.len(), 2, "{rows:?}");

    let (module, action, target, params, success, error, duration, ip, logged_request) = &rows[0];
    assert_eq!((module.as_str(), action.as_str()), ("user", "update"));
    assert_eq!(target, "user:7");
    assert_eq!(params.as_ref().unwrap(), &json!({ "name": "Ada" }));
    assert!(success);
    assert_eq!(error, "");
    assert_eq!(
        logged_request, &request_id,
        "one ID ties the row to the answer"
    );
    assert!(*duration >= 0);
    // The address the request came from, as the server was told it.
    assert!(
        ip.as_deref().is_some_and(|ip| ip.starts_with("10.")),
        "{ip:?}"
    );

    // A creation is named by what it created, which only the answer knows.
    let (_, action, target, _, success, _, _, _, _) = &rows[1];
    assert_eq!((action.as_str(), target.as_str()), ("create", "user:42"));
    assert!(success);

    let logged_actor: Option<i64> =
        sqlx::query_scalar("SELECT `user_id` FROM `sys_operation_log` WHERE `request_id` = ?")
            .bind(&request_id)
            .fetch_one(&state.db)
            .await
            .expect("the row");
    assert_eq!(logged_actor, Some(actor.id));
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn passwords_are_redacted() {
    let state = business_state().await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:create"]).await;
    let secret = "Test-only-127";

    let (status, _, body) = call(
        &app,
        json_request(
            Method::POST,
            "/things",
            Some(&json!({
                "username": "ada",
                "password": secret,
                "nested": { "new_password": secret, "access_token": secret, "Authorization": secret },
                "refresh_cookie": secret,
                "customer_secret_key": secret,
                "role_ids": [1, 2],
                "display_name": "Ada",
            })),
            Some(&actor.token),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // The handler was handed the real values: only the record loses them.
    let handed = &body["data"]["handed"];
    assert_eq!(handed["password"], secret);
    assert_eq!(handed["nested"]["new_password"], secret);

    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &actor.username).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    let params = rows[0].3.as_ref().expect("parameters were logged");
    assert_eq!(params["password"], "***");
    assert_eq!(params["nested"]["new_password"], "***");
    assert_eq!(params["nested"]["access_token"], "***");
    assert_eq!(params["nested"]["Authorization"], "***");
    assert_eq!(params["refresh_cookie"], "***");
    assert_eq!(params["customer_secret_key"], "***");
    // What is not a secret is still worth reading.
    assert_eq!(params["username"], "ada");
    assert_eq!(params["display_name"], "Ada");
    assert_eq!(params["role_ids"], json!([1, 2]));
    assert!(!params.to_string().contains(secret), "{params}");
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn a_failing_write_is_logged_as_a_failure() {
    let state = business_state().await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:update"]).await;

    let (status, _) = send_put(
        &state,
        &app,
        &actor,
        "/things/7",
        &json!({ "refuse": true }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send_put(
        &state,
        &app,
        &actor,
        "/things/7",
        &json!({ "conflict": true }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // What the client is told is what is written: never the cause behind it.
    let (status, _) = send_put(&state, &app, &actor, "/things/7", &json!({ "crash": true })).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &actor.username).await;
    assert_eq!(rows.len(), 3, "{rows:?}");
    for (row, message) in rows
        .iter()
        .zip(["名字不合法", "已被占用", "服务内部出错了，请稍后再试"])
    {
        let (_, _, target, _, success, error, _, _, _) = row;
        assert!(!success, "{row:?}");
        assert_eq!(target, "user:7");
        assert_eq!(error, message);
        assert!(
            !error.contains("SELECT"),
            "the cause went into the log: {error}"
        );
    }
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn log_writer_failure_does_not_fail_the_request() {
    // The database that the log would go to is not there. The request is
    // answered all the same.
    let state = state_with(|config| {
        config.database.port = dead_port();
        config.database.acquire_timeout_secs = 1;
    })
    .await;

    async fn change(api: Api, Json(body): Json<Value>) -> Response {
        api.ok(json!({ "handed": body }))
    }
    let app = Router::new()
        .route(
            "/things/{id}",
            record_operation(&state, "user", "update", put(change)),
        )
        .layer(middleware::from_fn(request_id))
        .with_state(state.clone());

    let request = json_request(
        Method::PUT,
        "/things/1",
        Some(&json!({ "name": "Ada" })),
        None,
    );
    let (status, _, body) = call(&app, request).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["handed"]["name"], "Ada");
}

#[tokio::test]
async fn a_body_too_large_to_look_at_is_refused() {
    // The limit is the service's own. A body past it is 413 whichever layer
    // meets it first, and it is written down like any other refusal.
    let state = state_with(|config| config.server.body_limit_bytes = 1024).await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:update"]).await;
    let padding = "x".repeat(4096);

    let (status, _) = send_put(
        &state,
        &app,
        &actor,
        "/things/7",
        &json!({ "name": padding }),
    )
    .await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &actor.username).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    let (_, _, _, params, success, _, _, _, _) = &rows[0];
    assert!(params.is_none(), "there was nothing to keep: {params:?}");
    assert!(!success);
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn a_refused_write_leaves_no_record() {
    // The record sits inside the guard. What the guard stopped never became
    // a change anybody made.
    let state = business_state().await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:view"]).await;

    let (status, _) = send_put(&state, &app, &actor, "/things/7", &json!({ "name": "Ada" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // A read is not a change either.
    let (status, _, _) = call(
        &app,
        json_request(Method::GET, "/things/7", None, Some(&actor.token)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    state.audit.flush().await.expect("the writer is alive");
    assert!(operation_logs(&state, &actor.username).await.is_empty());
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn a_body_that_is_not_json_is_not_read() {
    let state = business_state().await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:update"]).await;

    let mut request = json_request(Method::PUT, "/things/7", None, Some(&actor.token));
    *request.body_mut() = axum::body::Body::from("name=Ada");
    request.headers_mut().insert(
        header::CONTENT_TYPE,
        "application/x-www-form-urlencoded".parse().expect("header"),
    );
    let (status, _, _) = call(&app, request).await;

    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &actor.username).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].3.is_none(), "nothing was made of it: {:?}", rows[0]);
    assert!(!rows[0].4);
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn a_parameters_too_big_to_keep_are_summarised() {
    let state = state_with(|config| config.server.body_limit_bytes = 1 << 20).await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:update"]).await;

    let (status, _) = send_put(
        &state,
        &app,
        &actor,
        "/things/7",
        &json!({ "name": SOUND_PASSWORD, "notes": "n".repeat(64 * 1024) }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &actor.username).await;
    // Something valid for the column, saying that there was more.
    let params = rows[0].3.as_ref().expect("a summary was logged");
    assert!(params.get("omitted").is_some(), "{params}");
    assert!(params.get("name").is_none(), "{params}");
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn a_write_without_a_body_logs_no_parameters() {
    async fn remove(api: Api, Path(id): Path<i64>) -> Response {
        api.ok(json!({ "id": id }))
    }
    let state = business_state().await;
    let (actor, role) = user_with(&state, &["system:user:delete"]).await;
    let app = Router::new()
        .route(
            "/things/{id}",
            guarded_write(
                &state,
                "system:user:delete",
                "user",
                "delete",
                axum::routing::delete(remove),
            ),
        )
        .layer(middleware::from_fn(request_id))
        .with_state(state.clone());

    let (status, _, _) = call(
        &app,
        json_request(Method::DELETE, "/things/9", None, Some(&actor.token)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &actor.username).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        (rows[0].1.as_str(), rows[0].2.as_str()),
        ("delete", "user:9")
    );
    assert!(rows[0].3.is_none());
    assert!(rows[0].4);
    clean_up(&state, &[&actor], &[role]).await;
}

#[tokio::test]
async fn logs_can_be_queried() {
    // What is written down is what can be read back: the record of one
    // request, found by the ID of the answer that request got.
    let state = business_state().await;
    let app = app(state.clone());
    let (actor, role) = user_with(&state, &["system:user:update", "system:log:view"]).await;

    let (status, body) =
        send_put(&state, &app, &actor, "/things/7", &json!({ "name": "Ada" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let request_id = body["request_id"].as_str().unwrap().to_owned();
    state.audit.flush().await.expect("the writer is alive");

    let (status, _, body) = call(
        &build_router(state.clone()),
        json_request(
            Method::GET,
            &format!("/api/v1/system/logs/operation?username={}", actor.username),
            None,
            Some(&actor.token),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = body["data"]["items"]
        .as_array()
        .expect("a page")
        .iter()
        .find(|row| row["request_id"] == request_id)
        .unwrap_or_else(|| panic!("the record is not in the page: {body}"));
    assert_eq!(row["module"], "user");
    assert_eq!(row["action"], "update");
    assert_eq!(row["target"], "user:7");
    assert_eq!(row["params"]["name"], "Ada");
    assert_eq!(row["success"], true);
    assert_eq!(row["error_message"], "");

    clean_up(&state, &[&actor], &[role]).await;
}
