//! Role and permission administration: what a role is, what it lets its
//! holders do, and the catalogue of things that can be let.
//!
//! The actor is a user holding exactly the `system:role:*` and
//! `system:permission:*` permissions. The super administrator appears where
//! the rules are about the built-in roles.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use axum::{
    Router,
    http::{Method, StatusCode},
    middleware,
    response::Response,
    routing::get,
};
use common::{
    Actor, business_state, call, clean_up, give_role, holding, json_request, new_user,
    operation_logs, role_granting, super_administrator,
};
use estudy_backend::{
    auth::{extract::CurrentUser, guard::require_permission},
    middleware::request_id::request_id,
    response::Api,
    routes::build_router,
    state::AppState,
};
use serde_json::{Value, json};

const ROLES: &str = "/api/v1/system/roles";
const PERMISSIONS: &str = "/api/v1/system/permissions";
/// Every learner holds it from the migration on.
const DIALOGUE: &str = "practice:dialogue:view";
const EVERYTHING: &[&str] = &[
    "system:role:view",
    "system:role:create",
    "system:role:update",
    "system:role:delete",
    "system:permission:view",
    "system:permission:create",
    "system:permission:update",
    "system:permission:delete",
];

/// Somebody who may do everything to roles and permissions, and is not the
/// super administrator.
async fn manager(state: &Arc<AppState>) -> (Actor, i64) {
    let actor = new_user(state).await;
    let role = role_granting(state, EVERYTHING, "ALL").await;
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

/// The id of the role the seed put there under `code`.
async fn role_id(state: &AppState, code: &str) -> i64 {
    sqlx::query_scalar("SELECT `id` FROM `sys_role` WHERE `code` = ?")
        .bind(code)
        .fetch_one(&state.db)
        .await
        .expect("the seeded role")
}

async fn permission_id(state: &AppState, code: &str) -> i64 {
    sqlx::query_scalar("SELECT `id` FROM `sys_permission` WHERE `code` = ?")
        .bind(code)
        .fetch_one(&state.db)
        .await
        .expect("the seeded permission")
}

/// A role of the test's own, through the API, granting one permission.
async fn create_role(state: &Arc<AppState>, by: &Actor, code: &str) -> Value {
    create_role_granting(state, by, code, &["system:log:view"]).await
}

/// The same, granting exactly `codes`.
async fn create_role_granting(
    state: &Arc<AppState>,
    by: &Actor,
    code: &str,
    codes: &[&str],
) -> Value {
    let (status, body) = send(
        state,
        Method::POST,
        ROLES,
        Some(&json!({
            "name": "审核员",
            "code": code,
            "description": "看日志",
            "data_scope": "SELF",
            "permission_codes": codes,
        })),
        &by.token,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["data"].clone()
}

/// What an earlier run that failed halfway may have left behind: the
/// permission, and every link to it.
async fn forget_permission(state: &AppState, code: &str) {
    sqlx::query(
        "DELETE links FROM `sys_role_permission` links
         JOIN `sys_permission` p ON p.`id` = links.`permission_id`
         WHERE p.`code` = ?",
    )
    .bind(code)
    .execute(&state.db)
    .await
    .expect("drop the links");
    sqlx::query("DELETE FROM `sys_permission` WHERE `code` = ?")
        .bind(code)
        .execute(&state.db)
        .await
        .expect("drop the permission");
    common::announce_change(state).await;
}

/// Find a node in the tree by its code.
fn node<'a>(tree: &'a Value, code: &str) -> Option<&'a Value> {
    tree.as_array()?.iter().find_map(|root| under(root, code))
}

fn under<'a>(node: &'a Value, code: &str) -> Option<&'a Value> {
    if node["code"] == code {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| under(child, code))
}

/// All the codes in the tree, in the order it lists them.
fn codes(tree: &Value) -> Vec<String> {
    fn walk(node: &Value, out: &mut Vec<String>) {
        out.push(node["code"].as_str().unwrap().to_owned());
        for child in node["children"].as_array().unwrap() {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    for root in tree.as_array().expect("a list of roots") {
        walk(root, &mut out);
    }
    out
}

#[tokio::test]
async fn create_update_delete_role() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let code = common::unique_username("editor");

    let created = create_role(&state, &admin, &code).await;
    let id = created["id"].as_i64().unwrap();
    assert_eq!(created["name"], "审核员");
    assert_eq!(created["code"], code);
    assert_eq!(created["description"], "看日志");
    assert_eq!(created["data_scope"], "SELF");
    assert_eq!(created["is_builtin"], false);
    assert_eq!(created["enabled"], true);
    assert_eq!(created["permissions"], json!(["system:log:view"]));

    // In the list, with what it grants.
    let (status, body) = send(&state, Method::GET, ROLES, None, &admin.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let listed = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|role| role["id"] == id)
        .expect("listed");
    assert_eq!(listed["permissions"], json!(["system:log:view"]));

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{id}"),
        Some(&json!({ "name": "高级审核员", "description": "看更多", "data_scope": "ALL", "enabled": false })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["name"], "高级审核员");
    assert_eq!(body["data"]["description"], "看更多");
    assert_eq!(body["data"]["data_scope"], "ALL");
    assert_eq!(body["data"]["enabled"], false);
    // A code is what the program finds a role by: it stays.
    assert_eq!(body["data"]["code"], code);

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{id}/permissions"),
        Some(&json!({ "permission_codes": ["system:user:view", "system:role:view"] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["permissions"],
        json!(["system:role:view", "system:user:view"])
    );

    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{ROLES}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["permissions"],
        json!(["system:role:view", "system:user:view"])
    );

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{ROLES}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["data"].is_null());
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{ROLES}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    clean_up(&state, &[&admin], &[own_role]).await;
}

#[tokio::test]
async fn builtin_roles_cannot_be_deleted() {
    let state = business_state().await;
    let admin = super_administrator(&state).await;

    for code in ["super_admin", "content_admin", "learner"] {
        let id = role_id(&state, code).await;
        let (status, body) = send(
            &state,
            Method::DELETE,
            &format!("{ROLES}/{id}"),
            None,
            &admin.token,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{code}: {body}");
        assert_eq!(body["code"], "CONFLICT");
        // Nor switched off: registration and the super administrator are
        // found by these codes.
        let (status, body) = send(
            &state,
            Method::PUT,
            &format!("{ROLES}/{id}"),
            Some(
                &json!({ "name": "x", "description": "", "data_scope": "SELF", "enabled": false }),
            ),
            &admin.token,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{code}: {body}");
        // Still there, still on.
        let (_, body) = send(
            &state,
            Method::GET,
            &format!("{ROLES}/{id}"),
            None,
            &admin.token,
        )
        .await;
        assert_eq!(body["data"]["enabled"], true, "{code}");
        assert_eq!(body["data"]["is_builtin"], true);
    }
    clean_up(&state, &[&admin], &[]).await;
}

#[tokio::test]
async fn super_administrator_permissions_cannot_be_changed() {
    let state = business_state().await;
    let admin = super_administrator(&state).await;
    let id = role_id(&state, "super_admin").await;

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{id}/permissions"),
        Some(&json!({ "permission_codes": ["system:user:view"] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CONFLICT");

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{id}"),
        Some(&json!({ "name": "超级管理员", "description": "全部", "data_scope": "SELF", "enabled": true })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Nothing about it moved.
    let (_, body) = send(
        &state,
        Method::GET,
        &format!("{ROLES}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(body["data"]["data_scope"], "ALL");
    assert_eq!(
        body["data"]["permissions"],
        json!([]),
        "it holds the wildcard, not a list"
    );
    let linked: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `sys_role_permission` WHERE `role_id` = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(linked, 0);
    clean_up(&state, &[&admin], &[]).await;
}

#[tokio::test]
async fn assigning_permissions_takes_effect_at_once() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let holder = new_user(&state).await;
    let role = create_role_granting(&state, &admin, &common::unique_username("later"), &[]).await;
    let role_id = role["id"].as_i64().unwrap();
    // Holds nothing yet, and the user is logged in already.
    sqlx::query("INSERT INTO `sys_user_role` (`user_id`, `role_id`) VALUES (?, ?)")
        .bind(holder.id)
        .bind(role_id)
        .execute(&state.db)
        .await
        .unwrap();
    common::announce_change(&state).await;
    async fn logs_page(api: Api, user: CurrentUser) -> Response {
        api.ok(json!({ "user_id": user.user_id, "codes": user.permissions.sorted_codes() }))
    }
    let guarded = Router::new()
        .route(
            "/logs",
            require_permission(&state, "system:log:view", get(logs_page)),
        )
        .layer(middleware::from_fn(request_id))
        .with_state(state.clone());
    let (status, _, body) = call(
        &guarded,
        json_request(Method::GET, "/logs", None, Some(&holder.token)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{role_id}/permissions"),
        Some(&json!({ "permission_codes": ["system:log:view"] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, _, body) = call(
        &guarded,
        json_request(Method::GET, "/logs", None, Some(&holder.token)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    // What the user holds: the log, and what every learner has.
    assert_eq!(body["data"]["codes"], json!(holding(&["system:log:view"])));
    let (_, _, me) = call(
        &build_router(state.clone()),
        json_request(Method::GET, "/api/v1/auth/me", None, Some(&holder.token)),
    )
    .await;
    assert_eq!(
        me["data"]["permissions"],
        json!(holding(&["system:log:view"]))
    );

    // And off again.
    let (status, _) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{role_id}/permissions"),
        Some(&json!({ "permission_codes": [] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = call(
        &guarded,
        json_request(Method::GET, "/logs", None, Some(&holder.token)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    clean_up(&state, &[&admin, &holder], &[own_role, role_id]).await;
}

#[tokio::test]
async fn invalid_permission_code_is_rejected() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let created = create_role(&state, &admin, &common::unique_username("picky")).await;
    let id = created["id"].as_i64().unwrap();

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{id}/permissions"),
        Some(&json!({ "permission_codes": ["system:log:view", "system:log:destroy"] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "permission_codes");
    // The whole list is refused, not the good half of it kept.
    let (_, body) = send(
        &state,
        Method::GET,
        &format!("{ROLES}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(body["data"]["permissions"], json!(["system:log:view"]));

    let (status, body) = send(
        &state,
        Method::POST,
        ROLES,
        Some(&json!({ "name": "x", "code": common::unique_username("bad"), "data_scope": "SELF", "permission_codes": ["nope:at:all"] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "permission_codes");

    for (bad, field) in [
        (
            json!({ "name": "x", "code": "Bad-Code", "data_scope": "SELF" }),
            "code",
        ),
        (
            json!({ "name": "x", "code": "ab", "data_scope": "SELF" }),
            "code",
        ),
        (
            json!({ "name": "", "code": "shortname_1", "data_scope": "SELF" }),
            "name",
        ),
        (
            json!({ "name": "x", "code": "scopework_1", "data_scope": "EVERYWHERE" }),
            "data_scope",
        ),
        // The code of a role that is already there.
        (
            json!({ "name": "x", "code": "learner", "data_scope": "SELF" }),
            "code",
        ),
        (
            json!({ "name": "x", "code": &created["code"].as_str().unwrap(), "data_scope": "SELF" }),
            "code",
        ),
    ] {
        let (status, body) = send(&state, Method::POST, ROLES, Some(&bad), &admin.token).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(body["data"]["field"], field, "{bad}");
    }
    clean_up(&state, &[&admin], &[own_role, id]).await;
}

#[tokio::test]
async fn permission_tree_is_well_formed() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;

    let (status, body) = send(&state, Method::GET, PERMISSIONS, None, &admin.token).await;

    assert_eq!(status, StatusCode::OK, "{}", body);
    let tree = &body["data"];
    // Three menus at the top: the dialogue practice on its own, the folder of
    // the vocabulary study, and the folder holding every page of the system
    // module.
    assert_eq!(tree.as_array().unwrap().len(), 3, "{tree}");
    let dialogue = node(tree, DIALOGUE).unwrap();
    assert_eq!(dialogue["kind"], "menu");
    assert_eq!(dialogue["path"], "/practice");
    assert!(dialogue["parent_id"].is_null());
    let vocabulary = node(tree, "vocab:study:view").unwrap();
    assert_eq!(vocabulary["kind"], "menu");
    assert_eq!(vocabulary["path"], "/vocab");
    assert!(vocabulary["parent_id"].is_null());
    let folder = node(tree, "system:manage:view").unwrap();
    assert_eq!(folder["kind"], "menu");
    assert_eq!(folder["path"], "/system");
    assert!(folder["parent_id"].is_null());
    let pages: Vec<&str> = folder["children"]
        .as_array()
        .unwrap()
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
    // Every page holds its buttons; a button is not a page and has no path.
    let users = node(tree, "system:user:view").unwrap();
    assert_eq!(users["path"], "/system/users");
    let buttons: Vec<&str> = users["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|button| button["code"].as_str().unwrap())
        .collect();
    for code in [
        "system:user:create",
        "system:user:update",
        "system:user:delete",
    ] {
        assert!(
            buttons.contains(&code),
            "{code} is not under the page: {buttons:?}"
        );
    }
    // Of what the seed defines. Another test of this file puts a menu under
    // this page for a moment, to see what is refused; the tree is asked for
    // by then, now and then.
    let seeded = common::seeded_codes();
    assert!(
        users["children"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|button| seeded.contains(&button["code"].as_str().unwrap_or("")))
            .all(|button| button["kind"] == "button" && button["path"] == ""),
        "a page holds buttons, and a button has no route: {}",
        users["children"]
    );
    let create = node(tree, "system:user:create").unwrap();
    assert_eq!(create["kind"], "button");
    assert_eq!(create["path"], "");
    assert!(create["children"].as_array().unwrap().is_empty());
    for code in common::seeded_codes() {
        assert!(
            node(tree, code).is_some(),
            "{code} is missing from the tree"
        );
    }
    // Each one appears once: a node has one parent.
    let all = codes(tree);
    let mut unique = all.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(all.len(), unique.len());
    clean_up(&state, &[&admin], &[own_role]).await;
}

#[tokio::test]
async fn a_role_in_use_cannot_be_deleted() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let (holder, holder_role) = common::user_with(&state, &["system:log:view"]).await;

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{ROLES}/{holder_role}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CONFLICT");

    common::take_role(&state, holder.id, holder_role).await;
    let (status, _) = send(
        &state,
        Method::DELETE,
        &format!("{ROLES}/{holder_role}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    clean_up(&state, &[&admin, &holder], &[own_role]).await;
}

#[tokio::test]
async fn only_a_super_administrator_changes_a_builtin_role() {
    // Every registered user is a learner, and content administrators are
    // meant to hold `content_admin`: what those grant is not for just
    // anybody with `system:role:update` to decide.
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let content = role_id(&state, "content_admin").await;
    let log_view = permission_id(&state, "system:log:view").await;

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{content}/permissions"),
        Some(&json!({ "permission_codes": ["system:log:view"] })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{content}"),
        Some(&json!({ "name": "改了", "description": "", "data_scope": "ALL", "enabled": true })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let root = super_administrator(&state).await;
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{content}/permissions"),
        Some(&json!({ "permission_codes": ["system:log:view"] })),
        &root.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["permissions"], json!(["system:log:view"]));
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{content}"),
        Some(&json!({ "name": "内容管理员", "description": "管理学习内容", "data_scope": "ALL", "enabled": true })),
        &root.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Back to what the seed says.
    sqlx::query("DELETE FROM `sys_role_permission` WHERE `role_id` = ? AND `permission_id` = ?")
        .bind(content)
        .bind(log_view)
        .execute(&state.db)
        .await
        .unwrap();
    common::announce_change(&state).await;
    clean_up(&state, &[&admin, &root], &[own_role]).await;
}

#[tokio::test]
async fn create_update_delete_permission() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let users = permission_id(&state, "system:user:view").await;
    forget_permission(&state, "system:user:export").await;

    let (status, body) = send(
        &state,
        Method::POST,
        PERMISSIONS,
        Some(&json!({ "parent_id": users, "name": "导出用户", "code": "system:user:export", "kind": "button" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let created = &body["data"];
    let id = created["id"].as_i64().unwrap();
    assert_eq!(created["code"], "system:user:export");
    assert_eq!(created["kind"], "button");
    assert_eq!(created["parent_id"], users);
    assert_eq!(created["path"], "");
    assert_eq!(created["enabled"], true);

    // It is in the tree under its parent, and a role can be given it.
    let (_, body) = send(&state, Method::GET, PERMISSIONS, None, &admin.token).await;
    let export = node(&body["data"], "system:user:export").expect("in the tree");
    assert_eq!(export["name"], "导出用户");
    let holder = create_role_granting(
        &state,
        &admin,
        &common::unique_username("holder"),
        &["system:user:export"],
    )
    .await;
    let holder_role = holder["id"].as_i64().unwrap();

    // A permission a role holds cannot be deleted from under it.
    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{PERMISSIONS}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CONFLICT");

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{PERMISSIONS}/{id}"),
        Some(&json!({ "name": "导出全部用户", "path": "", "icon": "", "sort_order": 99, "enabled": false })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["name"], "导出全部用户");
    assert_eq!(body["data"]["sort_order"], 99);
    assert_eq!(body["data"]["enabled"], false);
    assert_eq!(
        body["data"]["code"], "system:user:export",
        "a code is what routes are guarded by"
    );

    // Held is held, switched off or not.
    let (status, _) = send(
        &state,
        Method::DELETE,
        &format!("{PERMISSIONS}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // And what is switched off cannot be given to anybody else.
    let mut wanted: Vec<&str> = EVERYTHING.to_vec();
    wanted.push("system:user:export");
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{own_role}/permissions"),
        Some(&json!({ "permission_codes": wanted })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["data"]["field"], "permission_codes");

    sqlx::query("DELETE FROM `sys_role_permission` WHERE `role_id` = ?")
        .bind(holder_role)
        .execute(&state.db)
        .await
        .unwrap();
    common::announce_change(&state).await;
    let (status, _) = send(
        &state,
        Method::DELETE,
        &format!("{PERMISSIONS}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = send(&state, Method::GET, PERMISSIONS, None, &admin.token).await;
    assert!(node(&body["data"], "system:user:export").is_none());
    clean_up(&state, &[&admin], &[own_role, holder_role]).await;
}

#[tokio::test]
async fn the_permissions_that_guard_administration_are_kept() {
    // These are what the routes are guarded by. Without them nobody but the
    // super administrator could ever administer anything again.
    let state = business_state().await;
    let root = super_administrator(&state).await;
    let users = permission_id(&state, "system:user:view").await;

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{PERMISSIONS}/{users}"),
        None,
        &root.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{PERMISSIONS}/{users}"),
        Some(&json!({ "name": "用户", "path": "/system/users", "icon": "user", "sort_order": 10, "enabled": false })),
        &root.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    // Renaming it is harmless, and allowed.
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{PERMISSIONS}/{users}"),
        Some(&json!({ "name": "用户与角色", "path": "/system/users", "icon": "user", "sort_order": 10, "enabled": true })),
        &root.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["name"], "用户与角色");

    // Back as the seed had it, for whoever reads it next.
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{PERMISSIONS}/{users}"),
        Some(&json!({ "name": "用户管理", "path": "/system/users", "icon": "user", "sort_order": 10, "enabled": true })),
        &root.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    clean_up(&state, &[&root], &[]).await;
}

#[tokio::test]
async fn a_permission_cannot_be_its_own_ancestor() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let folder = permission_id(&state, "system:manage:view").await;
    let users = permission_id(&state, "system:user:view").await;

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{PERMISSIONS}/{users}"),
        Some(&json!({ "name": "用户管理", "path": "/system/users", "icon": "user", "sort_order": 10, "enabled": true, "parent_id": folder })),
        &admin.token,
    )
    .await;
    // The folder is its parent already: fine, and no change.
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["parent_id"], folder);

    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{PERMISSIONS}/{folder}"),
        Some(&json!({ "name": "系统管理", "path": "/system", "icon": "setting", "sort_order": 900, "enabled": true, "parent_id": users })),
        &admin.token,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "under its own child: {body}"
    );
    assert_eq!(body["data"]["field"], "parent_id");
    let (status, body) = send(
        &state,
        Method::PUT,
        &format!("{PERMISSIONS}/{users}"),
        Some(&json!({ "name": "用户管理", "path": "/system/users", "icon": "user", "sort_order": 10, "enabled": true, "parent_id": users })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "under itself: {body}");
    assert_eq!(body["data"]["field"], "parent_id");
    clean_up(&state, &[&admin], &[own_role]).await;
}

#[tokio::test]
async fn a_permission_is_refused_in_shape() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let users = permission_id(&state, "system:user:view").await;
    forget_permission(&state, "report:daily:view").await;

    for (bad, field) in [
        // A page needs somewhere to go.
        (
            json!({ "name": "报表", "code": "report:daily:view", "kind": "menu" }),
            "path",
        ),
        // A button does not.
        (
            json!({ "name": "导出", "code": "system:user:export", "kind": "button", "path": "/system/users" }),
            "path",
        ),
        (
            json!({ "name": "报表", "code": "report:daily", "kind": "api" }),
            "code",
        ),
        (
            json!({ "name": "报表", "code": "Report:Daily:View", "kind": "api" }),
            "code",
        ),
        (
            json!({ "name": "报表", "code": "system:user:view", "kind": "api" }),
            "code",
        ),
        (
            json!({ "name": "", "code": "report:daily:view", "kind": "api" }),
            "name",
        ),
        (
            json!({ "name": "报表", "code": "report:daily:view", "kind": "spell" }),
            "kind",
        ),
        (
            json!({ "name": "报表", "code": "report:daily:view", "kind": "api", "parent_id": 99999999 }),
            "parent_id",
        ),
        (
            json!({ "name": "报表", "code": "report:daily:view", "kind": "menu", "path": "no-slash" }),
            "path",
        ),
    ] {
        let (status, body) =
            send(&state, Method::POST, PERMISSIONS, Some(&bad), &admin.token).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(body["data"]["field"], field, "{bad}");
    }
    // A page can be created, and moved to where it belongs.
    let (status, body) = send(
        &state,
        Method::POST,
        PERMISSIONS,
        Some(&json!({ "parent_id": users, "name": "报表", "code": "report:daily:view", "kind": "menu", "path": "/system/reports" })),
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["data"]["id"].as_i64().unwrap();
    let (status, _) = send(
        &state,
        Method::DELETE,
        &format!("{PERMISSIONS}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    clean_up(&state, &[&admin], &[own_role]).await;
}

#[tokio::test]
async fn a_permission_with_children_cannot_be_deleted() {
    let state = business_state().await;
    let root = super_administrator(&state).await;
    let folder = permission_id(&state, "system:manage:view").await;

    let (status, body) = send(
        &state,
        Method::DELETE,
        &format!("{PERMISSIONS}/{folder}"),
        None,
        &root.token,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    clean_up(&state, &[&root], &[]).await;
}

#[tokio::test]
async fn a_user_without_the_permission_is_refused() {
    let state = business_state().await;
    let (outsider, own_role) = common::user_with(&state, &["system:role:view"]).await;
    let learner = role_id(&state, "learner").await;

    let (status, _) = send(&state, Method::GET, ROLES, None, &outsider.token).await;
    assert_eq!(status, StatusCode::OK, "viewing is what they hold");
    for (method, uri, body) in [
        (
            Method::POST,
            ROLES.to_owned(),
            Some(json!({ "name": "x", "code": "nope_role_1", "data_scope": "SELF" })),
        ),
        (
            Method::PUT,
            format!("{ROLES}/{learner}"),
            Some(json!({ "name": "x", "description": "", "data_scope": "SELF", "enabled": true })),
        ),
        (
            Method::PUT,
            format!("{ROLES}/{learner}/permissions"),
            Some(json!({ "permission_codes": [] })),
        ),
        (Method::DELETE, format!("{ROLES}/{learner}"), None),
        (Method::GET, PERMISSIONS.to_owned(), None),
        (
            Method::POST,
            PERMISSIONS.to_owned(),
            Some(json!({ "name": "x", "code": "a:b:c", "kind": "api" })),
        ),
    ] {
        let (status, body) = send(&state, method, &uri, body.as_ref(), &outsider.token).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
    }
    clean_up(&state, &[&outsider], &[own_role]).await;
}

// The three that follow ask for many changes at once, each of them several
// inserts wide, so that their transactions are bound to overlap. Each change
// used to delete every link the role had before inserting the new ones, and
// a delete that finds nothing locks the gap where the row would have been.
// Asked for two roles that hold nothing yet — they are next to each other at
// the end of the index — each change held that lock, and each insert waited
// for the other's: a deadlock (1213), answered with 502.
const AT_ONCE: usize = 12;
const GIVEN: &[&str] = &[
    "system:log:view",
    "system:permission:view",
    "system:role:view",
    "system:user:view",
];

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn several_roles_may_be_given_their_first_permissions_at_once() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let mut ids = vec![own_role];
    for _ in 0..AT_ONCE {
        let role =
            create_role_granting(&state, &admin, &common::unique_username("atonce"), &[]).await;
        ids.push(role["id"].as_i64().unwrap());
    }

    let answers = common::answered_at_once(
        &state,
        ids[1..]
            .iter()
            .map(|id| {
                (
                    Method::PUT,
                    format!("{ROLES}/{id}/permissions"),
                    json!({ "permission_codes": GIVEN }),
                    admin.token.clone(),
                )
            })
            .collect(),
    )
    .await;

    assert_eq!(answers.len(), AT_ONCE);
    for (status, body) in answers {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    for id in &ids[1..] {
        let (status, body) = send(
            &state,
            Method::GET,
            &format!("{ROLES}/{id}"),
            None,
            &admin.token,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["permissions"], json!(GIVEN));
    }
    clean_up(&state, &[&admin], &ids).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_role_may_be_changed_many_times_at_once() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let role = create_role_granting(&state, &admin, &common::unique_username("twice"), &[]).await;
    let id = role["id"].as_i64().unwrap();
    // Eight changes, asking in turn for one of two lists.
    let requests = (0..8)
        .map(|at| {
            let codes: &[&str] = if at % 2 == 0 {
                GIVEN
            } else {
                &["system:log:view"]
            };
            (
                Method::PUT,
                format!("{ROLES}/{id}/permissions"),
                json!({ "permission_codes": codes }),
                admin.token.clone(),
            )
        })
        .collect();

    let answers = common::answered_at_once(&state, requests).await;

    assert_eq!(answers.len(), 8);
    for (status, body) in answers {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // Whichever was made last, the role holds exactly what it asked for.
    let (status, body) = send(
        &state,
        Method::GET,
        &format!("{ROLES}/{id}"),
        None,
        &admin.token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let held = &body["data"]["permissions"];
    assert!(
        held == &json!(GIVEN) || held == &json!(["system:log:view"]),
        "{held}"
    );
    clean_up(&state, &[&admin], &[own_role, id]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn several_roles_may_be_made_with_permissions_at_once() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let codes: Vec<String> = (0..AT_ONCE)
        .map(|_| common::unique_username("madeatonce"))
        .collect();
    let requests = codes
        .iter()
        .map(|code| {
            (
                Method::POST,
                ROLES.to_owned(),
                json!({
                    "name": "审核员",
                    "code": code,
                    "description": "看日志",
                    "data_scope": "SELF",
                    "permission_codes": GIVEN,
                }),
                admin.token.clone(),
            )
        })
        .collect();

    let answers = common::answered_at_once(&state, requests).await;

    let mut roles = vec![own_role];
    for (status, body) in answers {
        assert_eq!(status, StatusCode::CREATED, "{body}");
        roles.push(body["data"]["id"].as_i64().unwrap());
    }
    clean_up(&state, &[&admin], &roles).await;
}

#[tokio::test]
async fn every_change_is_written_down() {
    let state = business_state().await;
    let (admin, own_role) = manager(&state).await;
    let created = create_role(&state, &admin, &common::unique_username("noted")).await;
    let id = created["id"].as_i64().unwrap();
    send(
        &state,
        Method::PUT,
        &format!("{ROLES}/{id}/permissions"),
        Some(&json!({ "permission_codes": ["system:log:view"] })),
        &admin.token,
    )
    .await;
    send(
        &state,
        Method::DELETE,
        &format!("{ROLES}/{id}"),
        None,
        &admin.token,
    )
    .await;

    state.audit.flush().await.expect("the writer is alive");
    let rows = operation_logs(&state, &admin.username).await;
    let written: Vec<(String, String, String, bool)> = rows
        .iter()
        .map(|row| (row.0.clone(), row.1.clone(), row.2.clone(), row.4))
        .collect();
    assert_eq!(
        written,
        vec![
            (
                "role".to_owned(),
                "create".to_owned(),
                format!("role:{id}"),
                true
            ),
            (
                "role".to_owned(),
                "set_permissions".to_owned(),
                format!("role:{id}"),
                true
            ),
            (
                "role".to_owned(),
                "delete".to_owned(),
                format!("role:{id}"),
                true
            ),
        ]
    );
    clean_up(&state, &[&admin], &[own_role]).await;
}
