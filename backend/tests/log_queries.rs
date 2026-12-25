//! The two logs as an administrator reads them: every login attempt, and
//! every write made through an administration endpoint.
//!
//! Logs are written after the fact, in batches. A test that is about to read
//! them waits for its batch first.

#[allow(dead_code)]
mod common;

use std::{net::IpAddr, sync::Arc};

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, FixedOffset, Utc};
use common::{
    Actor, SOUND_PASSWORD, business_state, call, clean_up, forget_login_attempts, give_role,
    json_request, new_user, open_session, role_granting, unique_username,
};
use estudy_backend::{
    auth::{
        domain::{ClientInfo, LoginInput},
        service::AuthService,
    },
    routes::build_router,
    state::AppState,
};
use serde_json::{Value, json};

const LOGIN_LOGS: &str = "/api/v1/system/logs/login";
const OPERATION_LOGS: &str = "/api/v1/system/logs/operation";
const USERS: &str = "/api/v1/system/users";
const ROLES: &str = "/api/v1/system/roles";

/// Somebody who may read the logs, and whatever else the test needs them to
/// do.
async fn log_reader(state: &Arc<AppState>, scope: &'static str, more: &[&str]) -> (Actor, i64) {
    let actor = new_user(state).await;
    let mut codes = vec!["system:log:view"];
    codes.extend_from_slice(more);
    let role = role_granting(state, &codes, scope).await;
    give_role(state, actor.id, role).await;
    (actor, role)
}

async fn send(
    state: &Arc<AppState>,
    method: Method,
    uri: &str,
    token: &str,
) -> (StatusCode, Value) {
    let (status, _, body) = call(
        &build_router(state.clone()),
        json_request(method, uri, None, Some(token)),
    )
    .await;
    (status, body)
}

async fn send_json(
    state: &Arc<AppState>,
    method: Method,
    uri: &str,
    body: &Value,
    token: &str,
) -> (StatusCode, Value) {
    let (status, _, body) = call(
        &build_router(state.clone()),
        json_request(method, uri, Some(body), Some(token)),
    )
    .await;
    (status, body)
}

fn items_of(body: &Value) -> &Vec<Value> {
    body["data"]["items"].as_array().expect("a page of items")
}

fn total_of(body: &Value) -> i64 {
    body["data"]["total"].as_i64().expect("a total")
}

fn reasons_of(body: &Value) -> Vec<&str> {
    items_of(body)
        .iter()
        .map(|item| item["reason"].as_str().expect("a reason"))
        .collect()
}

fn moment(value: &Value) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value.as_str().expect("a time"))
        .expect("RFC 3339")
        .with_timezone(&Utc)
}

/// A moment as a client writes it in a query string.
fn written(when: DateTime<Utc>) -> String {
    when.to_rfc3339()
}

/// The same, as a client whose clock shows UTC+8 writes it. A `+` in a query
/// string has to be sent as `%2B`; a form that did not do that is understood
/// all the same (see `an_offset_written_as_a_space_is_still_an_offset`).
fn written_in_china(when: DateTime<Utc>, escape_plus: bool) -> String {
    let text = when
        .with_timezone(&FixedOffset::east_opt(8 * 3600).expect("an offset"))
        .to_rfc3339();
    if escape_plus {
        text.replace('+', "%2B")
    } else {
        text
    }
}

/// A login that fails: one row in the login log, from `address`.
async fn failed_login(state: &Arc<AppState>, username: &str, address: [u8; 4]) {
    AuthService::new(state.clone())
        .login(
            LoginInput {
                username: username.to_owned(),
                password: "Not-the-password-1".to_owned(),
                captcha_id: None,
                captcha_code: None,
            },
            &ClientInfo {
                ip: Some(IpAddr::from(address)),
                user_agent: "estudy-test/attempts".to_owned(),
            },
        )
        .await
        .expect_err("a wrong password is refused");
}

/// A login that succeeds: one row in the login log, from `address`.
async fn login_from(state: &Arc<AppState>, username: &str, address: [u8; 4]) {
    open_session(
        state,
        username,
        &ClientInfo {
            ip: Some(IpAddr::from(address)),
            user_agent: "estudy-test/attempts".to_owned(),
        },
    )
    .await;
}

#[tokio::test]
async fn login_logs_can_be_filtered_by_result() {
    let state = business_state().await;
    let (reader, own_role) = log_reader(&state, "ALL", &[]).await;
    let ada = new_user(&state).await;
    failed_login(&state, &ada.username, [198, 51, 100, 21]).await;
    // Attempts on a name nobody has are the ones most worth keeping.
    let ghost = unique_username("ghost");
    failed_login(&state, &ghost, [198, 51, 100, 22]).await;
    state.audit.flush().await.expect("the writer is alive");

    // One user's attempts, the latest first.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{LOGIN_LOGS}?username={}", ada.username),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 2);
    assert_eq!(reasons_of(&body), ["wrong_password", "ok"]);
    let latest = &items_of(&body)[0];
    assert_eq!(latest["username"], ada.username.as_str());
    assert_eq!(latest["user_id"], ada.id);
    assert_eq!(latest["success"], false);
    assert_eq!(latest["reason"], "wrong_password");
    assert_eq!(latest["ip"], "198.51.100.21");
    assert_eq!(latest["user_agent"], "estudy-test/attempts");
    assert!(latest["id"].as_i64().unwrap() > 0);
    assert!(Utc::now() - moment(&latest["created_at"]) < Duration::minutes(1));
    // A row is what happened, and nothing that could be used to make it
    // happen again.
    let mut keys: Vec<&str> = latest
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "created_at",
            "id",
            "ip",
            "reason",
            "success",
            "user_agent",
            "user_id",
            "username"
        ]
    );

    // By result.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{LOGIN_LOGS}?username={}&result=success", ada.username),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1);
    assert_eq!(reasons_of(&body), ["ok"]);
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{LOGIN_LOGS}?username={}&result=failure", ada.username),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1);
    assert_eq!(reasons_of(&body), ["wrong_password"]);

    // The name nobody has.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{LOGIN_LOGS}?username={ghost}"),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1);
    assert_eq!(reasons_of(&body), ["unknown_user"]);
    assert_eq!(items_of(&body)[0]["user_id"], Value::Null);

    // Not asked for anybody: everybody's, the reader's own attempts among them.
    let (status, body) = send(&state, Method::GET, LOGIN_LOGS, &reader.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let names: Vec<&str> = items_of(&body)
        .iter()
        .map(|item| item["username"].as_str().expect("a name"))
        .collect();
    assert!(names.contains(&reader.username.as_str()), "{body}");
    assert!(names.contains(&ada.username.as_str()), "{body}");
    assert!(names.contains(&ghost.as_str()), "{body}");

    forget_login_attempts(&state.db, &ghost).await;
    clean_up(&state, &[&reader, &ada], &[own_role]).await;
}

#[tokio::test]
async fn operation_logs_can_be_filtered_by_module() {
    let state = business_state().await;
    let (reader, own_role) =
        log_reader(&state, "ALL", &["system:user:update", "system:role:create"]).await;
    let ada = new_user(&state).await;

    // Three writes: two about users, one of which is refused; and one about
    // a role.
    let (status, body) = send_json(
        &state,
        Method::PUT,
        &format!("{USERS}/{}", ada.id),
        &json!({ "display_name": "Ada L" }),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let code = unique_username("filter");
    let (status, body) = send_json(
        &state,
        Method::POST,
        ROLES,
        &json!({ "name": "审核员", "code": code, "data_scope": "SELF" }),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let made = body["data"]["id"].as_i64().expect("the role's id");
    let (status, _) = send_json(
        &state,
        Method::PUT,
        &format!("{USERS}/{}", ada.id),
        &json!({}),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    state.audit.flush().await.expect("the writer is alive");

    let by_reader = format!("{OPERATION_LOGS}?username={}", reader.username);
    let (status, body) = send(&state, Method::GET, &by_reader, &reader.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 3);
    let trail: Vec<(&str, &str, bool)> = items_of(&body)
        .iter()
        .map(|row| {
            (
                row["module"].as_str().expect("a module"),
                row["action"].as_str().expect("an action"),
                row["success"].as_bool().expect("a result"),
            )
        })
        .collect();
    assert_eq!(
        trail,
        [
            ("user", "update", false),
            ("role", "create", true),
            ("user", "update", true)
        ]
    );

    // By module.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{by_reader}&module=user"),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 2);
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{by_reader}&module=role"),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1);
    let row = &items_of(&body)[0];
    assert_eq!(row["action"], "create");
    assert_eq!(row["target"], format!("role:{made}"));
    assert_eq!(row["user_id"], reader.id);
    assert_eq!(row["username"], reader.username.as_str());
    assert_eq!(row["params"]["name"], "审核员");
    assert_eq!(row["params"]["code"], code.as_str());
    assert_eq!(row["success"], true);
    assert_eq!(row["error_message"], "");
    assert!(row["duration_ms"].as_i64().unwrap() >= 0);
    assert!(row["ip"].is_string());
    assert!(!row["request_id"].as_str().unwrap().is_empty());
    assert!(Utc::now() - moment(&row["created_at"]) < Duration::minutes(1));

    // By result, alone and with a module.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{by_reader}&result=failure"),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1);
    let row = &items_of(&body)[0];
    assert_eq!(row["module"], "user");
    assert_eq!(row["success"], false);
    assert!(!row["error_message"].as_str().unwrap().is_empty());
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{by_reader}&module=user&result=success"),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1);
    assert_eq!(items_of(&body)[0]["params"]["display_name"], "Ada L");

    clean_up(&state, &[&reader, &ada], &[own_role, made]).await;
}

#[tokio::test]
async fn logs_can_be_bounded_in_time() {
    let state = business_state().await;
    let (reader, own_role) = log_reader(&state, "ALL", &[]).await;
    let ada = new_user(&state).await;
    login_from(&state, &ada.username, [198, 51, 100, 31]).await;
    state.audit.flush().await.expect("the writer is alive");

    let now = Utc::now();
    let hour = Duration::hours(1);
    for (bounds, expected) in [
        (format!("from={}", written(now - hour)), 2),
        (format!("to={}", written(now + hour)), 2),
        (
            format!("from={}&to={}", written(now - hour), written(now + hour)),
            2,
        ),
        // Nothing yet, or nothing any more.
        (format!("from={}", written(now + hour)), 0),
        (format!("to={}", written(now - hour)), 0),
        (
            format!(
                "from={}&to={}",
                written(now - hour * 2),
                written(now - hour)
            ),
            0,
        ),
        // The same instants from a clock that shows UTC+8.
        (
            format!(
                "from={}&to={}",
                written_in_china(now - hour, true),
                written_in_china(now + hour, true)
            ),
            2,
        ),
    ] {
        let (status, body) = send(
            &state,
            Method::GET,
            &format!("{LOGIN_LOGS}?username={}&{bounds}", ada.username),
            &reader.token,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{bounds}: {body}");
        assert_eq!(total_of(&body), expected, "{bounds}: {body}");
    }

    // The bounds are the same for the other log.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!(
            "{OPERATION_LOGS}?from={}",
            written_in_china(now + hour, true)
        ),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 0);

    clean_up(&state, &[&reader, &ada], &[own_role]).await;
}

#[tokio::test]
async fn an_offset_written_as_a_space_is_still_an_offset() {
    // In a query string a `+` is a space. A client that wrote `+08:00`
    // without escaping it said the same instant, and is understood.
    let state = business_state().await;
    let (reader, own_role) = log_reader(&state, "ALL", &[]).await;
    let ada = new_user(&state).await;
    state.audit.flush().await.expect("the writer is alive");

    let hour = Duration::hours(1);
    let now = Utc::now();
    let (status, body) = send(
        &state,
        Method::GET,
        &format!(
            "{LOGIN_LOGS}?username={}&from={}&to={}",
            ada.username,
            written_in_china(now - hour, false),
            written_in_china(now + hour, false)
        ),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1, "{body}");

    // A space is not turned into a `+` wherever it stands: between the date
    // and the time it is what RFC 3339 allows, and it stays.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!(
            "{LOGIN_LOGS}?username={}&from={}",
            ada.username,
            written(now - hour).replace('T', "%20")
        ),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1, "{body}");

    clean_up(&state, &[&reader, &ada], &[own_role]).await;
}

#[tokio::test]
async fn log_queries_require_the_permission() {
    let state = business_state().await;
    let outsider = new_user(&state).await;
    let (reader, own_role) = log_reader(&state, "ALL", &[]).await;

    // Not signed in.
    for uri in [LOGIN_LOGS, OPERATION_LOGS] {
        let (status, _, body) = call(
            &build_router(state.clone()),
            json_request(Method::GET, uri, None, None),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}: {body}");
    }

    // Signed in, without the permission.
    for uri in [LOGIN_LOGS, OPERATION_LOGS] {
        let (status, body) = send(&state, Method::GET, uri, &outsider.token).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
        assert_eq!(body["code"], "FORBIDDEN");
    }

    // With it.
    for uri in [LOGIN_LOGS, OPERATION_LOGS] {
        let (status, body) = send(&state, Method::GET, uri, &reader.token).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        // A list an administrator reads is never cached.
        let (_, headers, _) = call(
            &build_router(state.clone()),
            json_request(Method::GET, uri, None, Some(&reader.token)),
        )
        .await;
        assert_eq!(headers["cache-control"], "no-store", "{uri}");
    }

    // A change is not asked for on either path.
    for uri in [LOGIN_LOGS, OPERATION_LOGS] {
        let (status, _) = send(&state, Method::DELETE, uri, &reader.token).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{uri}");
    }

    clean_up(&state, &[&outsider, &reader], &[own_role]).await;
}

#[tokio::test]
async fn a_self_scoped_reader_sees_only_their_own_rows() {
    let state = business_state().await;
    let (reader, own_role) = log_reader(&state, "SELF", &["system:user:update"]).await;
    let ada = new_user(&state).await;
    // Somebody who may change users changes this one and the reader alike.
    let (writer, writer_role) = log_reader(&state, "ALL", &["system:user:update"]).await;
    for (by, id) in [
        (&writer, ada.id),
        (&writer, reader.id),
        (&reader, reader.id),
    ] {
        let (status, body) = send_json(
            &state,
            Method::PUT,
            &format!("{USERS}/{id}"),
            &json!({ "display_name": "改名" }),
            &by.token,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    state.audit.flush().await.expect("the writer is alive");

    // Not asked for anybody in particular: their own, and nothing else.
    let (status, body) = send(&state, Method::GET, LOGIN_LOGS, &reader.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(total_of(&body) >= 1);
    assert!(
        items_of(&body)
            .iter()
            .all(|row| row["username"] == reader.username.as_str()),
        "{body}"
    );

    // Somebody else's name: nothing, whether or not there is such a user.
    for username in [ada.username.clone(), unique_username("nobody")] {
        let (status, body) = send(
            &state,
            Method::GET,
            &format!("{LOGIN_LOGS}?username={username}"),
            &reader.token,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{username}: {body}");
        assert_eq!(total_of(&body), 0, "{username}: {body}");
    }

    // The other log keeps to the same scope: one write of the reader's own.
    let (status, body) = send(&state, Method::GET, OPERATION_LOGS, &reader.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 1, "{body}");
    assert_eq!(items_of(&body)[0]["user_id"], reader.id);
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{OPERATION_LOGS}?username={}", writer.username),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(total_of(&body), 0, "{body}");

    clean_up(&state, &[&reader, &ada, &writer], &[own_role, writer_role]).await;
}

#[tokio::test]
async fn a_filter_that_cannot_be_read_names_its_field() {
    let state = business_state().await;
    let (reader, own_role) = log_reader(&state, "ALL", &[]).await;
    let now = Utc::now();
    let hour = Duration::hours(1);

    for (uri, query, field) in [
        (LOGIN_LOGS, "from=yesterday".to_owned(), "from"),
        (LOGIN_LOGS, "to=2026-13-45T00:00:00Z".to_owned(), "to"),
        // A day is not a moment.
        (LOGIN_LOGS, "from=2026-12-11".to_owned(), "from"),
        (
            LOGIN_LOGS,
            format!(
                "from={}&to={}",
                written(now + hour * 2),
                written(now + hour)
            ),
            "to",
        ),
        (LOGIN_LOGS, "result=maybe".to_owned(), "result"),
        (OPERATION_LOGS, "to=later".to_owned(), "to"),
        (OPERATION_LOGS, "result=perhaps".to_owned(), "result"),
        (
            OPERATION_LOGS,
            format!(
                "from={}&to={}",
                written(now + hour * 2),
                written(now + hour)
            ),
            "to",
        ),
    ] {
        let (status, body) = send(
            &state,
            Method::GET,
            &format!("{uri}?{query}"),
            &reader.token,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}?{query}: {body}");
        assert_eq!(body["code"], "VALIDATION_ERROR", "{uri}?{query}");
        assert_eq!(body["data"]["field"], field, "{uri}?{query}: {body}");
    }

    // A parameter that means nothing here changes nothing, as everywhere.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{LOGIN_LOGS}?page=0&username="),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["data"]["field"], "page",
        "paging is checked like the rest"
    );
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{LOGIN_LOGS}?foo=bar&result=&module="),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    clean_up(&state, &[&reader], &[own_role]).await;
}

#[tokio::test]
async fn a_log_row_holds_nothing_that_opens_a_door() {
    let state = business_state().await;
    let (reader, own_role) = log_reader(&state, "ALL", &["system:user:create"]).await;
    let made = unique_username("made");

    // A creation carries a password. What is kept of it is a sign that there
    // was one.
    let (status, body) = send_json(
        &state,
        Method::POST,
        USERS,
        &json!({ "username": made, "password": SOUND_PASSWORD, "display_name": "临时" }),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    state.audit.flush().await.expect("the writer is alive");

    let (status, body) = send(
        &state,
        Method::GET,
        &format!(
            "{OPERATION_LOGS}?username={}&module=user&result=success",
            reader.username
        ),
        &reader.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = items_of(&body)
        .iter()
        .find(|row| row["action"] == "create")
        .expect("the creation is written down");
    assert_eq!(row["params"]["username"], made.as_str());
    assert_eq!(row["params"]["password"], "***");
    let shown = row.to_string();
    assert!(!shown.contains(SOUND_PASSWORD), "{shown}");
    assert!(!shown.contains("hash"), "{shown}");

    clean_up(&state, &[&reader], &[own_role]).await;
    common::delete_test_user(&state, &made).await;
}
