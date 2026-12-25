//! User administration: who an administrator can see, and what they can do
//! to them.
//!
//! The actor is hardly ever the super administrator. It is a user holding
//! exactly the `system:user:*` permissions, which is who will really use
//! these endpoints, and which is who the rules about super administrators
//! are there to restrain.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::{
    Actor, SOUND_PASSWORD, business_state, call, clean_up, give_role, json_request, new_user,
    operation_logs, role_granting, super_administrator,
};
use estudy_backend::{routes::build_router, state::AppState};
use serde_json::{Value, json};

const USERS: &str = "/api/v1/system/users";
const USER_PERMISSIONS: &[&str] = &[
    "system:user:view",
    "system:user:create",
    "system:user:update",
    "system:user:delete",
];
const FRESH_PASSWORD: &str = "Fresh-sound-5e2b";
const RESET_PASSWORD: &str = "Reset-sound-6f3c";

/// Tests that put a super administrator into the database take turns: the
/// rule about "the last one" is only true when they are alone.
static SUPER_ADMINISTRATORS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A user who may do everything to users, and sees `scope` of them.
async fn manager(state: &Arc<AppState>, scope: &'static str) -> (Actor, i64) {
    let actor = new_user(state).await;
    let role = role_granting(state, USER_PERMISSIONS, scope).await;
    give_role(state, actor.id, role).await;
    (actor, role)
}

async fn send(
    state: &Arc<AppState>,
    method: Method,
    uri: &str,
    body: Option<&Value>,
    token: &str,
) -> (StatusCode, Value) {
    let (status, _, body) = call(
        &build_router(state.clone()),
        json_request(method, uri, body, Some(token)),
    )
    .await;
    (status, body)
}

/// Create a user through the API, as `by`.
async fn create_user(state: &Arc<AppState>, by: &Actor, username: &str, role_ids: &[i64]) -> Value {
    let (status, body) = send(
        state,
        Method::POST,
        USERS,
        Some(&json!({ "username": username, "password": FRESH_PASSWORD, "display_name": "Grace", "role_ids": role_ids })),
        &by.token,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["data"].clone()
}

async fn login(state: &Arc<AppState>, username: &str, password: &str) -> (StatusCode, Value) {
    let (status, _, body) = call(
        &build_router(state.clone()),
        json_request(
            Method::POST,
            "/api/v1/auth/login",
            Some(&json!({ "username": username, "password": password })),
            None,
        ),
    )
    .await;
    (status, body)
}

/// Log in as a user the API created, who is on an initial password.
async fn token_of(state: &Arc<AppState>, username: &str, password: &str) -> String {
    let (status, body) = login(state, username, password).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"]["access_token"].as_str().unwrap().to_owned()
}

/// The super administrator role's id.
async fn super_role(state: &AppState) -> i64 {
    sqlx::query_scalar("SELECT `id` FROM `sys_role` WHERE `code` = 'super_admin'")
        .fetch_one(&state.db)
        .await
        .expect("the role exists")
}

fn names_of(page: &Value) -> Vec<&str> {
    page["data"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["username"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn admin_can_list_users() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let prefix = common::unique_username("list");
    let ada = format!("{prefix}_ada");
    let grace = format!("{prefix}_grace");
    assert!(ada.len() <= 32, "usernames are at most 32 characters");
    create_user(&state, &admin, &ada, &[]).await;
    let grace_id = create_user(&state, &admin, &grace, &[]).await;
    let grace_id = grace_id["id"].as_i64().unwrap();

    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}?username={prefix}"),
        None,
        &admin.token,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let page = &body["data"];
    assert_eq!(page["total"], 2, "{page}");
    assert_eq!(page["page"], 1);
    assert_eq!(page["page_size"], 20);
    // Newest first.
    assert_eq!(names_of(&body), vec![grace.as_str(), ada.as_str()]);
    let item = &page["items"][0];
    assert_eq!(item["id"], grace_id);
    assert_eq!(item["display_name"], "Grace");
    assert_eq!(item["status"], "active");
    assert_eq!(
        item["must_change_password"], true,
        "created on an initial password"
    );
    assert_eq!(item["is_builtin_admin"], false);
    assert_eq!(item["roles"], json!([]));
    assert!(item["email"].is_null());
    assert!(item["created_at"].as_str().is_some(), "{item}");
    // The hash is in none of them.
    assert!(item.get("password_hash").is_none(), "{item}");
    assert!(!body.to_string().contains("argon2"), "{body}");

    // Paging is the common one.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}?username={prefix}&page=2&page_size=1"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names_of(&body), vec![ada.as_str()]);
    assert_eq!(body["data"]["total"], 2);

    // An id that does not exist is not found.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}/99999999"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    for name in [&ada, &grace] {
        delete_user(&state, name).await;
    }
    clean_up(&state, &[&admin], &[role]).await;
}

async fn delete_user(state: &AppState, username: &str) {
    common::delete_test_user(state, username).await;
}

#[tokio::test]
async fn self_scoped_user_sees_only_self() {
    let state = business_state().await;
    let (narrow, role) = manager(&state, "SELF").await;
    let (other, other_role) = manager(&state, "SELF").await;

    let (status, body) = send(&state, Method::GET, USERS, None, &narrow.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names_of(&body), vec![narrow.username.as_str()], "{body}");
    assert_eq!(body["data"]["total"], 1);

    // A filter that would match somebody else matches nobody.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}?username={}", other.username),
        None,
        &narrow.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 0, "{body}");

    // The other user might as well not exist.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}/{}", other.id),
        None,
        &narrow.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}", other.id),
        Some(&json!({ "display_name": "Changed" })),
        &narrow.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{USERS}/{}", other.id),
        None,
        &narrow.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // Their own row is theirs to change.
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}", narrow.id),
        Some(&json!({ "display_name": "Mine" })),
        &narrow.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["display_name"], "Mine");
    clean_up(&state, &[&narrow, &other], &[role, other_role]).await;
}

#[tokio::test]
async fn all_scoped_user_sees_everyone() {
    let state = business_state().await;
    let (wide, role) = manager(&state, "ALL").await;
    let (stranger, stranger_role) = manager(&state, "SELF").await;

    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}/{}", stranger.id),
        None,
        &wide.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["username"], stranger.username);
    clean_up(&state, &[&wide, &stranger], &[role, stranger_role]).await;
}

#[tokio::test]
async fn create_user_assigns_roles() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let reader = role_granting(&state, &["system:log:view"], "SELF").await;
    let username = common::unique_username("made");

    let created = create_user(&state, &admin, &username, &[reader]).await;

    assert_eq!(created["username"], username);
    assert_eq!(created["display_name"], "Grace");
    assert_eq!(created["must_change_password"], true);
    assert_eq!(created["roles"], json!([role_code(&state, reader).await]));
    assert!(created.get("password").is_none());

    // The user can log in with what the administrator set, and is held to
    // changing it.
    let token = token_of(&state, &username, FRESH_PASSWORD).await;
    let (status, body) = send(&state, Method::GET, "/api/v1/auth/me", None, &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["must_change_password"], true);

    // An email is kept when given.
    let (status, body) = send(
        &state,
        Method::POST,
        USERS,
        Some(&json!({
            "username": common::unique_username("mail"),
            "password": FRESH_PASSWORD,
            "email": "grace@example.com",
            "role_ids": [],
        })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["data"]["email"], "grace@example.com");
    delete_user(&state, &username).await;
    delete_user(&state, body["data"]["username"].as_str().unwrap()).await;
    clean_up(&state, &[&admin], &[role, reader]).await;
}

async fn role_code(state: &AppState, role_id: i64) -> String {
    sqlx::query_scalar("SELECT `code` FROM `sys_role` WHERE `id` = ?")
        .bind(role_id)
        .fetch_one(&state.db)
        .await
        .expect("the role")
}

#[tokio::test]
async fn only_a_super_administrator_can_create_one() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let super_role = super_role(&state).await;

    let (status, body) = send(
        &state,
        Method::POST,
        USERS,
        Some(&json!({
            "username": common::unique_username("sneaky"),
            "password": FRESH_PASSWORD,
            "role_ids": [super_role],
        })),
        &admin.token,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    // Nor by editing their way there.
    let target = new_user(&state).await;
    let (status, _) = set_roles(&state, &admin, target.id, &[super_role]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let held: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `sys_user_role` ur JOIN `sys_role` r ON r.`id` = ur.`role_id`
         WHERE ur.`user_id` = ? AND r.`code` = 'super_admin'",
    )
    .bind(target.id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_eq!(held, 0, "nobody was made a super administrator");
    clean_up(&state, &[&admin, &target], &[role]).await;
}

#[tokio::test]
async fn reset_password_revokes_sessions() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let username = common::unique_username("reset");
    let created = create_user(&state, &admin, &username, &[]).await;
    let id = created["id"].as_i64().unwrap();
    // The user has changed their password and is logged in on two devices.
    let token = token_of(&state, &username, FRESH_PASSWORD).await;
    let second = login(&state, &username, FRESH_PASSWORD).await;
    assert_eq!(second.0, StatusCode::OK);

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{id}/password"),
        Some(&json!({ "new_password": RESET_PASSWORD })),
        &admin.token,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["data"].is_null());
    // Every device is out, at once, and the old password is gone.
    let (status, _) = send(&state, Method::GET, "/api/v1/auth/me", None, &token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = login(&state, &username, FRESH_PASSWORD).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    // The new one works, and has to be changed.
    let (status, body) = login(&state, &username, RESET_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["user"]["must_change_password"], true);

    // The password the administrator set is not in the record of it.
    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &admin.username).await;
    assert_eq!(rows.len(), 2, "the creation, then the reset: {rows:?}");
    let reset = &rows[1];
    assert_eq!(
        (reset.1.as_str(), reset.2.as_str()),
        ("reset_password", format!("user:{id}").as_str())
    );
    assert_eq!(reset.3.as_ref().unwrap()["new_password"], "***");
    assert!(reset.4);
    delete_user(&state, &username).await;
    clean_up(&state, &[&admin], &[role]).await;
}

#[tokio::test]
async fn disable_user_revokes_sessions_and_blocks_login() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let target = new_user(&state).await;

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/status", target.id),
        Some(&json!({ "status": "disabled" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "disabled");

    let (status, _) = send(&state, Method::GET, "/api/v1/auth/me", None, &target.token).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the token died with the sessions"
    );
    let (status, body) = login(&state, &target.username, SOUND_PASSWORD).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "ACCOUNT_DISABLED");

    // And back.
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/status", target.id),
        Some(&json!({ "status": "active" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "active");
    let (status, _) = login(&state, &target.username, SOUND_PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    clean_up(&state, &[&admin, &target], &[role]).await;
}

#[tokio::test]
async fn cannot_disable_yourself() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/status", admin.id),
        Some(&json!({ "status": "disabled" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CONFLICT");

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{USERS}/{}", admin.id),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Nothing came of either.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}/{}", admin.id),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "active");
    clean_up(&state, &[&admin], &[role]).await;
}

#[tokio::test]
async fn cannot_delete_the_builtin_administrator() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let username = common::unique_username("builtin");
    let created = create_user(&state, &admin, &username, &[]).await;
    let id = created["id"].as_i64().unwrap();
    // What the first start makes: flagged as the built-in administrator.
    sqlx::query("UPDATE `sys_user` SET `is_builtin_admin` = 1 WHERE `id` = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .expect("flag");

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{USERS}/{id}"),
        None,
        &admin.token,
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CONFLICT");
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["status"], "active", "still there");
    assert_eq!(body["data"]["is_builtin_admin"], true);
    sqlx::query("UPDATE `sys_user` SET `is_builtin_admin` = 0 WHERE `id` = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .expect("unflag");
    delete_user(&state, &username).await;
    clean_up(&state, &[&admin], &[role]).await;
}

#[tokio::test]
async fn cannot_remove_the_last_super_administrator() {
    // Alone in the database with the role, the rule can bite.
    let _alone = SUPER_ADMINISTRATORS.lock().await;
    let state = business_state().await;
    let first = super_administrator(&state).await;
    let put_aside = sideline_other_super_administrators(&state, first.id).await;

    let (status, body) = demote(&state, &first, first.id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CONFLICT");
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/status", first.id),
        Some(&json!({ "status": "disabled" })),
        &first.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // A second one arrives. The first may now step down.
    let second = new_user(&state).await;
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(second.id)
        .execute(&state.db)
        .await
        .unwrap();
    give_role(&state, second.id, super_role(&state).await).await;
    let (status, body) = demote(&state, &first, first.id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["roles"], json!([]));

    // And the second is now the last one.
    let (status, body) = demote(&state, &second, second.id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{USERS}/{}", second.id),
        None,
        &second.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    clean_up(&state, &[&first, &second], &[]).await;
    bring_back(&state, &put_aside).await;
}

/// A test that failed half-way may have left a super administrator behind.
/// Whoever else is switched on is switched off while the test runs, so that
/// "the last one" is really the last one.
async fn sideline_other_super_administrators(state: &AppState, keep: i64) -> Vec<i64> {
    let others: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT u.`id` FROM `sys_user` u
         JOIN `sys_user_role` ur ON ur.`user_id` = u.`id`
         JOIN `sys_role` r ON r.`id` = ur.`role_id`
         WHERE r.`code` = 'super_admin' AND u.`status` = 'active' AND u.`id` <> ?",
    )
    .bind(keep)
    .fetch_all(&state.db)
    .await
    .expect("the other super administrators");
    for id in &others {
        sqlx::query("UPDATE `sys_user` SET `status` = 'disabled' WHERE `id` = ?")
            .bind(id)
            .execute(&state.db)
            .await
            .expect("switch one off");
    }
    others
}

async fn bring_back(state: &AppState, ids: &[i64]) {
    for id in ids {
        sqlx::query("UPDATE `sys_user` SET `status` = 'active' WHERE `id` = ?")
            .bind(id)
            .execute(&state.db)
            .await
            .expect("switch one back on");
    }
}

/// `by` takes every role off the user `id`.
async fn demote(state: &Arc<AppState>, by: &Actor, id: i64) -> (StatusCode, Value) {
    set_roles(state, by, id, &[]).await
}

/// `by` makes the user `id` hold exactly `role_ids`.
async fn set_roles(
    state: &Arc<AppState>,
    by: &Actor,
    id: i64,
    role_ids: &[i64],
) -> (StatusCode, Value) {
    send(
        state,
        Method::PUT,
        &format!("{USERS}/{id}/roles"),
        Some(&json!({ "role_ids": role_ids })),
        &by.token,
    )
    .await
}

#[tokio::test]
async fn only_a_super_administrator_may_change_one() {
    let _turn = SUPER_ADMINISTRATORS.lock().await;
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let target = super_administrator(&state).await;

    // Seeing is allowed; touching is not.
    let (status, _) = send(
        &state,
        Method::GET,
        &format!("{USERS}/{}", target.id),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}", target.id),
        Some(&json!({ "display_name": "Changed" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/password", target.id),
        Some(&json!({ "new_password": RESET_PASSWORD })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/status", target.id),
        Some(&json!({ "status": "disabled" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &state,
        Method::DELETE,
        &format!("{USERS}/{}", target.id),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Untouched.
    let (status, _) = send(&state, Method::GET, "/api/v1/auth/me", None, &target.token).await;
    assert_eq!(status, StatusCode::OK);
    clean_up(&state, &[&admin, &target], &[role]).await;
}

#[tokio::test]
async fn deleting_a_user_releases_the_name_and_ends_the_sessions() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let target = new_user(&state).await;

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{USERS}/{}", target.id),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["data"].is_null());

    // Out of the session, out of the list, and not found by id.
    let (status, _) = send(&state, Method::GET, "/api/v1/auth/me", None, &target.token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}?username={}", target.username),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 0, "{body}");
    let (status, _) = send(
        &state,
        Method::GET,
        &format!("{USERS}/{}", target.id),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Asked for by name, the deleted ones can be listed.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}?status=deleted&username={}", target.username),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 1, "{body}");
    let row = &body["data"]["items"][0];
    assert_eq!(row["status"], "deleted");
    assert!(
        row["username"].as_str().unwrap().starts_with("deleted~"),
        "{row}"
    );

    // A deleted user is not brought back by a status change.
    let (status, _) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/status", target.id),
        Some(&json!({ "status": "active" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The name is free again.
    let again = create_user(&state, &admin, &target.username, &[]).await;
    assert_ne!(again["id"], target.id);
    sqlx::query("DELETE FROM `sys_user` WHERE `id` = ?")
        .bind(target.id)
        .execute(&state.db)
        .await
        .expect("the deleted row");
    delete_user(&state, &target.username).await;
    clean_up(&state, &[&admin], &[role]).await;
}

#[tokio::test]
async fn a_refused_change_names_the_field() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;

    let (status, body) = send(
        &state,
        Method::POST,
        USERS,
        Some(&json!({ "username": "ab", "password": FRESH_PASSWORD, "role_ids": [] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "username");

    let (status, body) = send(
        &state,
        Method::POST,
        USERS,
        Some(&json!({ "username": "weakpw_1x", "password": "password123", "role_ids": [] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "password");

    let (status, body) = send(
        &state,
        Method::POST,
        USERS,
        Some(
            &json!({ "username": "roles_1x", "password": FRESH_PASSWORD, "role_ids": [99999999] }),
        ),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "role_ids");

    let (status, body) = send(
        &state,
        Method::POST,
        USERS,
        Some(&json!({ "username": "mail_1x", "password": FRESH_PASSWORD, "email": "nope", "role_ids": [] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "email");

    // A name that is taken.
    let taken = new_user(&state).await;
    let (status, body) = send(
        &state,
        Method::POST,
        USERS,
        Some(&json!({ "username": taken.username, "password": FRESH_PASSWORD, "role_ids": [] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "username");

    // A status that is not one.
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}/status", taken.id),
        Some(&json!({ "status": "sleeping" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "status");

    let (status, body) = set_roles(&state, &admin, taken.id, &[99999999]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "role_ids");

    // An update with nothing in it.
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{USERS}/{}", taken.id),
        Some(&json!({})),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "display_name");

    // Nothing was written down for any of these... except the refusals.
    clean_up(&state, &[&admin, &taken], &[role]).await;
}

#[tokio::test]
async fn a_user_without_the_permission_is_refused() {
    let state = business_state().await;
    let outsider = new_user(&state).await;
    let target = new_user(&state).await;

    for (method, uri, body) in [
        (Method::GET, USERS.to_owned(), None),
        (Method::GET, format!("{USERS}/{}", target.id), None),
        (
            Method::POST,
            USERS.to_owned(),
            Some(json!({ "username": "nope_1xx", "password": FRESH_PASSWORD })),
        ),
        (
            Method::PUT,
            format!("{USERS}/{}", target.id),
            Some(json!({ "display_name": "x" })),
        ),
        (
            Method::PUT,
            format!("{USERS}/{}/roles", target.id),
            Some(json!({ "role_ids": [] })),
        ),
        (
            Method::PUT,
            format!("{USERS}/{}/password", target.id),
            Some(json!({ "new_password": RESET_PASSWORD })),
        ),
        (
            Method::PUT,
            format!("{USERS}/{}/status", target.id),
            Some(json!({ "status": "disabled" })),
        ),
        (Method::DELETE, format!("{USERS}/{}", target.id), None),
    ] {
        let (status, body) = send(&state, method, &uri, body.as_ref(), &outsider.token).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
        assert_eq!(body["code"], "FORBIDDEN");
    }
    let (status, _) = send(&state, Method::GET, "/api/v1/auth/me", None, &target.token).await;
    assert_eq!(status, StatusCode::OK, "the target came to no harm");
    clean_up(&state, &[&outsider, &target], &[]).await;
}

#[tokio::test]
async fn role_changes_take_effect_at_once() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let target = new_user(&state).await;
    let reader = role_granting(&state, &["system:log:view"], "SELF").await;
    let code = role_code(&state, reader).await;

    let (status, body) = set_roles(&state, &admin, target.id, &[reader]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["roles"], json!([code]));

    // Without logging in again.
    let (status, body) = send(&state, Method::GET, "/api/v1/auth/me", None, &target.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["roles"], json!([code]));
    assert_eq!(body["data"]["permissions"], json!(["system:log:view"]));

    let (status, body) = demote(&state, &admin, target.id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = send(&state, Method::GET, "/api/v1/auth/me", None, &target.token).await;
    assert_eq!(body["data"]["permissions"], json!([]));
    clean_up(&state, &[&admin, &target], &[role, reader]).await;
}

// A change used to delete every role the user held before inserting the new
// ones, and a delete that finds nothing locks the gap where the row would
// have been. Asked for two users that hold no role yet — next to each other
// at the end of the index — each change held that lock, and each insert
// waited for the other's: a deadlock (1213), answered with 502. Twelve are
// asked for at once, so that their transactions are bound to overlap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn several_users_may_be_given_their_first_roles_at_once() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let reader = role_granting(&state, &["system:log:view"], "SELF").await;
    let mut usernames = Vec::new();
    let mut requests = Vec::new();
    for _ in 0..12 {
        let username = common::unique_username("atonce");
        let user = create_user(&state, &admin, &username, &[]).await;
        usernames.push(username);
        requests.push((
            Method::PUT,
            format!("{USERS}/{}/roles", user["id"].as_i64().unwrap()),
            json!({ "role_ids": [reader] }),
            admin.token.clone(),
        ));
    }

    let answers = common::answered_at_once(&state, requests).await;

    assert_eq!(answers.len(), 12);
    for (status, body) in answers {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    for username in &usernames {
        delete_user(&state, username).await;
    }
    clean_up(&state, &[&admin], &[role, reader]).await;
}

// Eight changes to one user, asked for at once: they are made one after
// another, each on what the one before it left.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_user_may_be_changed_many_times_at_once() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let first = role_granting(&state, &["system:log:view"], "SELF").await;
    let second = role_granting(&state, &["system:user:view"], "SELF").await;
    let username = common::unique_username("manytimes");
    let user = create_user(&state, &admin, &username, &[]).await;
    let id = user["id"].as_i64().unwrap();
    // Asking in turn for one of two lists: one role, or both.
    let requests = (0..8)
        .map(|at| {
            let ids: &[i64] = if at % 2 == 0 {
                &[first]
            } else {
                &[second, first]
            };
            (
                Method::PUT,
                format!("{USERS}/{id}/roles"),
                json!({ "role_ids": ids }),
                admin.token.clone(),
            )
        })
        .collect();

    let answers = common::answered_at_once(&state, requests).await;

    assert_eq!(answers.len(), 8);
    for (status, body) in answers {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // Whichever was made last, the user holds exactly what it asked for.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{USERS}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // Compared as sorted lists: the two codes are made at random, and either may come first.
    let one = role_code(&state, first).await;
    let mut both = vec![role_code(&state, second).await, one.clone()];
    both.sort();
    let mut held: Vec<String> = body["data"]["roles"]
        .as_array()
        .expect("the roles are a list")
        .iter()
        .map(|code| code.as_str().expect("a code").to_owned())
        .collect();
    held.sort();
    assert!(held == vec![one] || held == both, "{held:?}");
    delete_user(&state, &username).await;
    clean_up(&state, &[&admin], &[role, first, second]).await;
}

#[tokio::test]
async fn every_change_is_written_down() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let username = common::unique_username("noted");
    let created = create_user(&state, &admin, &username, &[]).await;
    let id = created["id"].as_i64().unwrap();
    send(
        &state,
        Method::PUT,
        &format!("{USERS}/{id}/status"),
        Some(&json!({ "status": "disabled" })),
        &admin.token,
    )
    .await;
    send(
        &state,
        Method::DELETE,
        &format!("{USERS}/{id}"),
        None,
        &admin.token,
    )
    .await;

    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &admin.username).await;
    let written: Vec<(String, String, bool)> = rows
        .iter()
        .map(|row| (row.1.clone(), row.2.clone(), row.4))
        .collect();
    assert_eq!(
        written,
        vec![
            ("create".to_owned(), format!("user:{id}"), true),
            ("change_status".to_owned(), format!("user:{id}"), true),
            ("delete".to_owned(), format!("user:{id}"), true),
        ]
    );
    let password = rows[0].3.as_ref().unwrap()["password"].as_str().unwrap();
    assert_eq!(password, "***");
    // Deleted through the API, the row stays behind under a released name;
    // nothing looks for it by that name, so take it by its id.
    sqlx::query("DELETE FROM `sys_user` WHERE `id` = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .expect("the deleted row");
    clean_up(&state, &[&admin], &[role]).await;
}

#[tokio::test]
async fn users_admin_is_unreachable_on_a_wrong_method() {
    let state = business_state().await;
    let (admin, role) = manager(&state, "ALL").await;
    let (status, body) = send(
        &state,
        Method::POST,
        &format!("{USERS}/{}", admin.id),
        Some(&json!({})),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{body}");
    let (status, body) = send(
        &state,
        Method::PATCH,
        &format!("{USERS}/{}/status", admin.id),
        Some(&json!({ "status": "active" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{body}");
    clean_up(&state, &[&admin], &[role]).await;
}
