//! Online sessions: who is signed in, as an administrator sees them, and
//! what an administrator may do about it.
//!
//! A session is over from the moment it is ended. The access token it issued
//! may not have expired; it stops working all the same.

#[allow(dead_code)]
mod common;

use std::{net::IpAddr, sync::Arc};

use axum::http::{Method, StatusCode, header};
use common::{
    Actor, any_client, business_state, call, clean_up, forget_own_keys, give_role, json_request,
    new_user, open_session, operation_logs, role_granting, session_id_of, state_with,
    super_administrator, unique_username, user_with,
};
use estudy_backend::{auth::domain::ClientInfo, routes::build_router, state::AppState};
use serde_json::{Value, json};

const SESSIONS: &str = "/api/v1/system/online/sessions";
const ME: &str = "/api/v1/auth/me";

/// Somebody who may see sessions and end them, and is not the super
/// administrator.
async fn operator(state: &Arc<AppState>, scope: &'static str) -> (Actor, i64) {
    let actor = new_user(state).await;
    let role = role_granting(
        state,
        &["system:online:view", "system:online:logout"],
        scope,
    )
    .await;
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

async fn me(state: &Arc<AppState>, token: &str) -> (StatusCode, Value) {
    send(state, Method::GET, ME, token).await
}

/// A session opened from a fixed address with a fixed user agent, so that it
/// says where it came from. Gives the session's id.
async fn login_from(
    state: &Arc<AppState>,
    username: &str,
    address: [u8; 4],
    user_agent: &str,
) -> String {
    let opened = open_session(
        state,
        username,
        &ClientInfo {
            ip: Some(IpAddr::from(address)),
            user_agent: user_agent.to_owned(),
        },
    )
    .await;
    session_id_of(&opened.tokens.refresh_cookie).to_owned()
}

fn items_of(body: &Value) -> &Vec<Value> {
    body["data"]["items"].as_array().expect("a page of items")
}

fn ids_of(body: &Value) -> Vec<&str> {
    items_of(body)
        .iter()
        .map(|item| item["id"].as_str().expect("a session id"))
        .collect()
}

fn item_of<'a>(body: &'a Value, id: &str) -> &'a Value {
    items_of(body)
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("{id} is not in the page: {body}"))
}

fn moment(value: &Value) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(value.as_str().expect("a time"))
        .expect("RFC 3339")
        .with_timezone(&chrono::Utc)
}

#[tokio::test]
async fn lists_the_sessions_of_every_user() {
    let state = business_state().await;
    let (admin, own_role) = operator(&state, "ALL").await;
    let ada = new_user(&state).await;
    let tablet = login_from(
        &state,
        &ada.username,
        [203, 0, 113, 7],
        "estudy-test/tablet",
    )
    .await;
    let bob = new_user(&state).await;

    let (status, body) = send(&state, Method::GET, SESSIONS, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids = ids_of(&body);
    for id in [&ada.session_id, &tablet, &bob.session_id, &admin.session_id] {
        assert!(ids.contains(&id.as_str()), "{id} is not listed: {body}");
    }
    assert!(body["data"]["total"].as_i64().unwrap() >= 4);
    assert_eq!(body["data"]["page"], 1);

    // Asked for one user: exactly their sessions, the newest first.
    let uri = format!("{SESSIONS}?username={}", ada.username);
    let (status, body) = send(&state, Method::GET, &uri, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(ids_of(&body), [tablet.as_str(), ada.session_id.as_str()]);
    let item = item_of(&body, &tablet);
    assert_eq!(item["user_id"], ada.id);
    assert_eq!(item["username"], ada.username.as_str());
    assert_eq!(item["ip"], "203.0.113.7");
    assert_eq!(item["user_agent"], "estudy-test/tablet");
    assert_eq!(item["current"], false);
    let opened = moment(&item["created_at"]);
    let seen = moment(&item["last_seen_at"]);
    assert!(opened <= seen);
    assert!(chrono::Utc::now() - opened < chrono::Duration::minutes(1));
    // Nothing in a session is a way in: no hash, no secret.
    assert!(
        item.get("secret_hash").is_none() && item.get("previous_hash").is_none(),
        "{item}"
    );

    // The page says which one is the administrator's own.
    let uri = format!("{SESSIONS}?username={}", admin.username);
    let (status, body) = send(&state, Method::GET, &uri, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(item_of(&body, &admin.session_id)["current"], true);

    // And it is paged like every list.
    let uri = format!("{SESSIONS}?username={}&page_size=1&page=2", ada.username);
    let (status, body) = send(&state, Method::GET, &uri, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(body["data"]["page"], 2);
    assert_eq!(body["data"]["page_size"], 1);
    assert_eq!(ids_of(&body), [ada.session_id.as_str()]);

    clean_up(&state, &[&admin, &ada, &bob], &[own_role]).await;
}

#[tokio::test]
async fn forced_logout_ends_the_session_at_once() {
    let state = business_state().await;
    let (admin, own_role) = operator(&state, "ALL").await;
    let ada = new_user(&state).await;
    let opened = open_session(&state, &ada.username, &any_client()).await;
    let sid = session_id_of(&opened.tokens.refresh_cookie).to_owned();
    let app = build_router(state.clone());

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{sid}"),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"],
        json!({ "session_id": sid, "user_id": ada.id, "username": ada.username })
    );

    // The access token has not expired, and is no good any more.
    let (status, _, body) = call(
        &app,
        json_request(Method::GET, ME, None, Some(&opened.tokens.access_token)),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");

    // Nor is the refresh token that belonged to the session.
    let name = state.config.auth.refresh_cookie_name.clone();
    let mut request = json_request(Method::POST, "/api/v1/auth/refresh", Some(&json!({})), None);
    request.headers_mut().insert(
        header::COOKIE,
        format!("{}={}", name, opened.tokens.refresh_cookie)
            .parse()
            .expect("a cookie header"),
    );
    let (status, _, body) = call(&app, request).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "REFRESH_TOKEN_INVALID");

    // It is one session that was ended, not the user: their other one goes on.
    let (status, body) = me(&state, &ada.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    clean_up(&state, &[&admin, &ada], &[own_role]).await;
}

#[tokio::test]
async fn an_ended_session_is_gone_from_the_list_and_cannot_be_ended_twice() {
    let state = business_state().await;
    let (admin, own_role) = operator(&state, "ALL").await;
    let ada = new_user(&state).await;
    let phone = login_from(&state, &ada.username, [203, 0, 113, 8], "estudy-test/phone").await;
    let uri = format!("{SESSIONS}?username={}", ada.username);

    let (status, body) = send(&state, Method::GET, &uri, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 2);

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{phone}"),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = send(&state, Method::GET, &uri, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(ids_of(&body), [ada.session_id.as_str()]);

    // There is no such session any more.
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{phone}"),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "NOT_FOUND");

    clean_up(&state, &[&admin, &ada], &[own_role]).await;
}

#[tokio::test]
async fn a_self_scoped_operator_sees_no_sessions_but_their_own() {
    let state = business_state().await;
    let (op, own_role) = operator(&state, "SELF").await;
    login_from(&state, &op.username, [203, 0, 113, 9], "estudy-test/second").await;
    let ada = new_user(&state).await;

    // Not asked for anybody in particular: their own, and nothing else.
    let (status, body) = send(&state, Method::GET, SESSIONS, &op.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 2);
    assert!(
        items_of(&body).iter().all(|item| item["user_id"] == op.id),
        "{body}"
    );

    // Somebody else's name: nothing, whether or not there is such a user.
    for username in [ada.username.clone(), unique_username("nobody")] {
        let uri = format!("{SESSIONS}?username={username}");
        let (status, body) = send(&state, Method::GET, &uri, &op.token).await;
        assert_eq!(status, StatusCode::OK, "{username}: {body}");
        assert_eq!(body["data"]["total"], 0, "{username}: {body}");
        assert!(items_of(&body).is_empty());
    }

    // And not theirs to end: the answer does not say the session exists.
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{}", ada.session_id),
        &op.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = me(&state, &ada.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    clean_up(&state, &[&op, &ada], &[own_role]).await;
}

#[tokio::test]
async fn only_a_super_administrator_ends_a_super_administrators_session() {
    let state = business_state().await;
    let (admin, own_role) = operator(&state, "ALL").await;
    let root = super_administrator(&state).await;

    // Listed like anybody's…
    let uri = format!("{SESSIONS}?username={}", root.username);
    let (status, body) = send(&state, Method::GET, &uri, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(ids_of(&body), [root.session_id.as_str()]);

    // …but not for anybody to end.
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{}", root.session_id),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let (status, body) = me(&state, &root.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // One super administrator may end another's.
    let other = super_administrator(&state).await;
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{}", root.session_id),
        &other.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = me(&state, &root.token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // And their own: that is only this device logging out.
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{}", other.session_id),
        &other.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = me(&state, &other.token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    clean_up(&state, &[&admin, &root, &other], &[own_role]).await;
}

#[tokio::test]
async fn a_session_that_is_not_there_is_not_found() {
    let state = business_state().await;
    let (admin, own_role) = operator(&state, "ALL").await;

    for id in [uuid::Uuid::now_v7().to_string(), "not-a-session".to_owned()] {
        let (status, body) = send(
            &state,
            Method::DELETE,
            &format!("{SESSIONS}/{id}"),
            &admin.token,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{id}: {body}");
    }

    clean_up(&state, &[&admin], &[own_role]).await;
}

#[tokio::test]
async fn every_attempt_is_written_down() {
    let state = business_state().await;
    let (admin, own_role) = operator(&state, "ALL").await;
    let ada = new_user(&state).await;

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{}", ada.session_id),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The second try finds nothing, and that is written down too.
    send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/{}", ada.session_id),
        &admin.token,
    )
    .await;
    // Nor is whatever else was typed into the path: it is not a session,
    // and it is not put into the record.
    send(
        &state,
        Method::DELETE,
        &format!("{SESSIONS}/not-a-session"),
        &admin.token,
    )
    .await;
    state.audit.flush().await.expect("the writer is alive");

    let rows = operation_logs(&state, &admin.username).await;
    let written: Vec<(String, String, String, bool)> = rows
        .iter()
        .map(|row| (row.0.clone(), row.1.clone(), row.2.clone(), row.4))
        .collect();
    let target = format!("session:{}", ada.session_id);
    assert_eq!(
        written,
        vec![
            (
                "online".to_owned(),
                "force_logout".to_owned(),
                target.clone(),
                true
            ),
            (
                "online".to_owned(),
                "force_logout".to_owned(),
                target,
                false
            ),
            (
                "online".to_owned(),
                "force_logout".to_owned(),
                "online".to_owned(),
                false
            ),
        ]
    );
    // A session id names the session; it is not a way to become it.
    assert_eq!(rows[0].3, None, "a DELETE carries no parameters");
    // A refusal says why, in the words the client was given.
    assert_eq!(rows[0].5, "");
    assert_eq!(rows[1].5, rows[2].5);
    assert!(!rows[2].5.is_empty());

    clean_up(&state, &[&admin, &ada], &[own_role]).await;
}

#[tokio::test]
async fn sessions_that_expired_on_their_own_are_not_listed() {
    use redis::AsyncCommands;

    // Keys of this test's own, so that nobody else's sessions are in the way.
    let prefix = format!("estudy:test:{}:", unique_username("idx"));
    let state = state_with(|config| config.redis.key_prefix = prefix.clone()).await;
    let (admin, own_role) = operator(&state, "ALL").await;
    let ada = new_user(&state).await;

    // The index names a session whose own key has run out.
    let index = format!("{prefix}auth:sessions");
    let dead = "00000000-0000-0000-0000-00000000dead";
    let mut redis = state.redis.clone();
    let _: i64 = redis
        .zadd(&index, dead, 1)
        .await
        .expect("put a name in the index");

    let (status, body) = send(&state, Method::GET, SESSIONS, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(
        ids_of(&body),
        [ada.session_id.as_str(), admin.session_id.as_str()],
        "the newest first, and not what has expired: {body}"
    );
    // Listing is what sweeps the index: a name whose session is gone is dropped.
    let left: i64 = redis.zcard(&index).await.expect("read the index");
    assert_eq!(left, 2);

    clean_up(&state, &[&admin, &ada], &[own_role]).await;
    forget_own_keys(&state).await;
}

#[tokio::test]
async fn the_index_follows_every_way_a_session_ends() {
    use estudy_backend::auth::session::SessionStore;
    use redis::AsyncCommands;

    // Keys of this test's own, so that the index is nobody's but its own to
    // read.
    let prefix = format!("estudy:test:{}:", unique_username("ways"));
    let state = state_with(|config| {
        config.redis.key_prefix = prefix.clone();
        // Two at a time for one user: a third opening ends the oldest.
        config.auth.max_sessions_per_user = 2;
    })
    .await;
    let (admin, own_role) = operator(&state, "ALL").await;
    let ada = new_user(&state).await;
    let index = format!("{prefix}auth:sessions");
    let mut redis = state.redis.clone();

    async fn named(redis: &mut redis::aio::ConnectionManager, index: &str) -> i64 {
        redis.zcard(index).await.expect("read the index")
    }

    let second = login_from(
        &state,
        &ada.username,
        [203, 0, 113, 11],
        "estudy-test/second",
    )
    .await;
    // The administrator's own, and the user's two.
    assert_eq!(named(&mut redis, &index).await, 3);

    // Over the limit: the oldest is ended, and leaves the index with it.
    let third = login_from(
        &state,
        &ada.username,
        [203, 0, 113, 12],
        "estudy-test/third",
    )
    .await;
    assert_eq!(named(&mut redis, &index).await, 3, "the oldest made room");
    let uri = format!("{SESSIONS}?username={}", ada.username);
    let (status, body) = send(&state, Method::GET, &uri, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids_of(&body), [third.as_str(), second.as_str()]);

    let store = SessionStore::from_state(&state);
    // A logout.
    store.revoke(&second, ada.id).await.expect("revoke");
    assert_eq!(named(&mut redis, &index).await, 2);
    // A changed password: every session of the user but the one that asked.
    store
        .revoke_all_except(ada.id, &third)
        .await
        .expect("revoke all but one");
    assert_eq!(named(&mut redis, &index).await, 2);
    // A disabled or deleted account: every session of the user.
    store.revoke_all(ada.id).await.expect("revoke all");
    assert_eq!(
        named(&mut redis, &index).await,
        1,
        "the administrator's own"
    );

    clean_up(&state, &[&admin, &ada], &[own_role]).await;
    assert_eq!(named(&mut redis, &index).await, 0);
    forget_own_keys(&state).await;
}

#[tokio::test]
async fn the_endpoints_need_their_permissions() {
    let state = business_state().await;
    let outsider = new_user(&state).await;
    let (watcher, watcher_role) = user_with(&state, &["system:online:view"]).await;
    let someone = format!("{SESSIONS}/00000000-0000-0000-0000-000000000001");

    // Not signed in.
    for (method, uri) in [
        (Method::GET, SESSIONS.to_owned()),
        (Method::DELETE, someone.clone()),
    ] {
        let (status, _, body) = call(
            &build_router(state.clone()),
            json_request(method, &uri, None, None),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}: {body}");
    }

    // Signed in, holding neither.
    for (method, uri) in [
        (Method::GET, SESSIONS.to_owned()),
        (Method::DELETE, someone.clone()),
    ] {
        let (status, body) = send(&state, method, &uri, &outsider.token).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
    }

    // May look, may not touch.
    let (status, body) = send(&state, Method::GET, SESSIONS, &watcher.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = send(&state, Method::DELETE, &someone, &watcher.token).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // One way only, on either path.
    for (method, uri) in [
        (Method::PUT, SESSIONS.to_owned()),
        (Method::POST, format!("{SESSIONS}/x")),
    ] {
        let (status, body) = send(&state, method, &uri, &watcher.token).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{uri}: {body}");
    }

    clean_up(&state, &[&outsider, &watcher], &[watcher_role]).await;
}
