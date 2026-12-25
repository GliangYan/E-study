//! The interface document, and whether it can be trusted.
//!
//! The document is not copied from the routes by hand: each handler
//! describes itself, and the route table is written as the router is built.
//! Two writings drift apart unless something reads both, so these tests do.
//! No route is served that is not documented, none is documented that is not
//! served, and what an operation says it needs is what its guard asks for.
//!
//! The last tests turn to the router itself and ask: with no token, does it
//! let through exactly what the table calls open; sent only what the
//! document calls required, does it accept.

#[allow(dead_code)]
mod common;

use std::{collections::BTreeSet, sync::Arc};

use axum::{
    Router,
    http::{Method, StatusCode, header},
};
use common::*;
use estudy_backend::{
    routes::{self, Guard, build_router, docs},
    shared::random,
    state::AppState,
};
use serde_json::{Value, json};

/// Every method a path of the document can carry.
const METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

/// The policy of every answer that is not the page: nothing in it runs,
/// and no other site frames it.
const JSON_POLICY: &str = "default-src 'none'; frame-ancestors 'none'";

type Operation<'a> = (Method, &'a str, &'a Value);

/// Every operation of the document: its method, its path, and itself.
fn operations(document: &Value) -> Vec<Operation<'_>> {
    let mut out = Vec::new();
    for (path, item) in document["paths"].as_object().expect("`paths` is an object") {
        for name in METHODS {
            if let Some(operation) = item.get(name) {
                let method = Method::from_bytes(name.to_uppercase().as_bytes()).expect("a method");
                out.push((method, path.as_str(), operation));
            }
        }
    }
    out
}

/// The application, the state behind it, and the document it serves.
async fn served() -> (Router, Arc<AppState>, Value) {
    let state = business_state().await;
    let app = build_router(state.clone());
    let document = served_by(&app).await;
    (app, state, document)
}

async fn served_by(app: &Router) -> Value {
    let response = get(app.clone(), docs::DOCUMENT).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 4 << 20)
        .await
        .expect("the document");
    serde_json::from_slice(&bytes).expect("the document is JSON")
}

async fn say(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<&Value>,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let (status, _, body) = call(app, json_request(method, uri, body, token)).await;
    (status, body)
}

/// Every `$ref` in `value`.
fn references(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(target) = map.get("$ref").and_then(Value::as_str) {
                out.push(target.to_owned());
            }
            for member in map.values() {
                references(member, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| references(item, out)),
        _ => {}
    }
}

/// The names in `required` of a schema, sorted so that order is not a claim.
fn required<'a>(schemas: &'a Value, name: &str) -> BTreeSet<&'a str> {
    schemas[name]["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

#[tokio::test]
async fn the_document_is_served_as_itself_to_anybody() {
    let (app, state, document) = served().await;

    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(document["info"]["title"], "E study API");
    assert_eq!(document["info"]["version"], env!("CARGO_PKG_VERSION"));
    let license = &document["info"]["license"];
    assert_eq!(license["name"], env!("CARGO_PKG_LICENSE"));
    assert_eq!(license["identifier"], "GPL-3.0-only");
    assert!(operations(&document).len() >= 30);

    // It is JSON, answerable without a login, and not for a cache to keep.
    let response = get(app, docs::DOCUMENT).await;
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(
        content_type.starts_with("application/json"),
        "{content_type}"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[header::CONTENT_SECURITY_POLICY],
        JSON_POLICY
    );

    // The refresh cookie is named as this installation names it.
    let cookie = &document["components"]["securitySchemes"]["refreshCookie"];
    assert_eq!(cookie["name"], state.config.auth.refresh_cookie_name);

    // And what is served is what the committed snapshot holds. The
    // comparison is made without printing: on the day it fails, printing
    // both documents would bury the reason.
    let committed: Value = serde_json::from_str(&docs::snapshot()).expect("the snapshot is JSON");
    assert!(
        document == committed,
        "the served document and the snapshot differ"
    );
}

#[tokio::test]
async fn the_document_lists_every_route_the_router_serves_and_nothing_else() {
    let (_, state, document) = served().await;

    let mut served: Vec<(Method, String)> = routes::served_routes(&state)
        .into_iter()
        .map(|route| (route.method, route.path))
        .collect();
    let mut described: Vec<(Method, String)> = operations(&document)
        .into_iter()
        .map(|(method, path, _)| (method, path.to_owned()))
        .collect();
    served.sort();
    described.sort();

    // Enough that two empty lists would not pass as a match.
    assert!(served.len() >= 30, "{} routes", served.len());
    let undocumented: Vec<_> = served
        .iter()
        .filter(|route| !described.contains(route))
        .collect();
    let unserved: Vec<_> = described
        .iter()
        .filter(|route| !served.contains(route))
        .collect();
    assert!(
        undocumented.is_empty(),
        "served but not in the document: {undocumented:?}"
    );
    assert!(
        unserved.is_empty(),
        "in the document but not served: {unserved:?}"
    );
}

#[tokio::test]
async fn what_a_route_needs_is_what_its_operation_says() {
    let (_, state, document) = served().await;

    for route in routes::served_routes(&state) {
        let operation =
            &document["paths"][route.path.as_str()][route.method.as_str().to_lowercase()];
        let said = format!("{} {}", route.method, route.path);

        // Absent and empty mean the same: anybody may call.
        let ways_in = match &operation["security"] {
            Value::Null => json!([]),
            ways_in => ways_in.clone(),
        };
        // An extension is written beside the operation, under its own name.
        let permission = operation[docs::REQUIRED_PERMISSION].as_str();
        let statuses: Vec<&str> = operation["responses"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(status, _)| status.as_str())
            .collect();

        match route.guard {
            Guard::Open => {
                assert_eq!(ways_in, json!([]), "{said} is open to everybody");
                assert!(permission.is_none(), "{said} asks for no permission");
            }
            Guard::Cookie => {
                assert_eq!(ways_in, json!([{ "refreshCookie": [] }]), "{said}");
                assert!(permission.is_none(), "{said} asks for no permission");
                assert!(
                    statuses.contains(&"401"),
                    "{said} can be refused for the cookie"
                );
            }
            Guard::SignedIn => {
                assert_eq!(ways_in, json!([{ "bearer": [] }]), "{said}");
                assert!(permission.is_none(), "{said} asks for no permission");
                assert!(
                    statuses.contains(&"401"),
                    "{said} can be refused for the login"
                );
            }
            Guard::Permission(code) => {
                assert_eq!(ways_in, json!([{ "bearer": [] }]), "{said}");
                assert_eq!(permission, Some(code), "{said}");
                assert!(
                    statuses.contains(&"401") && statuses.contains(&"403"),
                    "{said} can be refused for the login and for the permission: {statuses:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_way_in_is_defined() {
    let (_, _, document) = served().await;
    let schemes = document["components"]["securitySchemes"]
        .as_object()
        .expect("security schemes");

    let mut used = BTreeSet::new();
    for (_, _, operation) in operations(&document) {
        for way_in in operation["security"].as_array().into_iter().flatten() {
            for name in way_in.as_object().expect("a way in is an object").keys() {
                assert!(
                    schemes.contains_key(name),
                    "`{name}` is used but never defined"
                );
                used.insert(name.clone());
            }
        }
    }
    assert_eq!(
        used,
        BTreeSet::from(["bearer".to_owned(), "refreshCookie".to_owned()])
    );

    let bearer = &schemes["bearer"];
    assert_eq!(bearer["type"], "http");
    assert_eq!(bearer["scheme"], "bearer");
    assert_eq!(bearer["bearerFormat"], "JWT");
}

#[tokio::test]
async fn every_reference_in_the_document_resolves() {
    let (_, _, document) = served().await;
    let schemas = document["components"]["schemas"]
        .as_object()
        .expect("schemas");

    let mut targets = Vec::new();
    references(&document, &mut targets);
    assert!(targets.len() >= 40, "{} references", targets.len());
    for target in &targets {
        let name = target
            .strip_prefix("#/components/schemas/")
            .unwrap_or_else(|| panic!("a reference to somewhere else: {target}"));
        assert!(
            schemas.contains_key(name),
            "`{name}` is referenced but never defined"
        );
    }
}

#[tokio::test]
async fn every_operation_says_what_it_is_and_what_it_answers() {
    let (_, _, document) = served().await;
    let tags: BTreeSet<&str> = document["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tag| tag["name"].as_str())
        .collect();
    let mut ids = BTreeSet::new();

    for (method, path, operation) in operations(&document) {
        let said = format!("{} {path}", method);

        let id = operation["operationId"].as_str().unwrap_or_default();
        assert!(!id.is_empty(), "{said} has no operation id");
        assert!(ids.insert(id), "the operation id `{id}` is used twice");
        for field in ["summary", "description"] {
            assert!(
                !operation[field]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .is_empty(),
                "{said} has no {field}"
            );
        }
        let own: Vec<&str> = operation["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(own.len(), 1, "{said} is filed under {own:?}");
        assert!(
            tags.contains(own[0]),
            "the tag `{}` is not described",
            own[0]
        );

        let responses = operation["responses"].as_object().expect("responses");
        assert!(
            responses.keys().any(|status| status.starts_with('2')),
            "{said} documents no success"
        );
        // API JSON answers, including refusals, always use the envelope.
        // A probe answers without one; what it answers when it fails is the
        // framework's, which wraps that too.
        let is_api = path.starts_with(routes::API_PREFIX);
        for (status, response) in responses {
            assert!(
                !response["description"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .is_empty(),
                "{said} says nothing about {status}"
            );
            if id == "compiler_events" && status == "200" {
                assert_eq!(path, "/api/v1/compiler/sessions/{id}/events");
                assert_eq!(
                    response["content"],
                    json!({"text/event-stream":{"schema":{"type":"string"}}})
                );
                continue;
            }
            let carries = &response["content"]["application/json"]["schema"];
            let named = carries["$ref"].as_str().unwrap_or_default();
            let is_envelope = named.starts_with("#/components/schemas/ApiEnvelope_");
            if is_api {
                assert!(is_envelope, "{said}: what {status} carries is {carries}");
            } else if status.starts_with('2') {
                assert!(
                    !is_envelope,
                    "{said}: a probe answers {status} without the envelope"
                );
            } else if is_envelope {
                assert_eq!(
                    named, "#/components/schemas/ApiEnvelope_RefusalDetail",
                    "{said}: what {status} carries"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_request_bodies_say_what_is_required_and_what_is_secret() {
    let (_, _, document) = served().await;
    let schemas = &document["components"]["schemas"];

    // What a client has to send: nothing that is left out is refused.
    let bodies = [
        ("RegisterRequest", vec!["password", "username"]),
        ("LoginRequest", vec!["password", "username"]),
        ("UpdateProfileRequest", vec!["display_name"]),
        (
            "ChangePasswordRequest",
            vec!["new_password", "old_password"],
        ),
        ("CreateUser", vec!["password", "username"]),
        ("UpdateUser", vec![]),
        ("SetRoles", vec!["role_ids"]),
        ("ResetPassword", vec!["new_password"]),
        ("SetStatus", vec!["status"]),
        ("CreateRole", vec!["code", "name"]),
        ("UpdateRole", vec!["data_scope", "enabled", "name"]),
        ("SetPermissions", vec!["permission_codes"]),
        ("CreatePermission", vec!["code", "kind", "name"]),
        ("UpdatePermission", vec!["name"]),
        ("StartSession", vec!["difficulty"]),
        ("Attempt", vec!["choice"]),
        ("VocabCreateDictionary", vec!["name", "words"]),
        ("VocabAddMine", vec![]),
        ("VocabPatchMine", vec![]),
        (
            "VocabResultRequest",
            vec![
                "attempt_id",
                "gave_up",
                "ms_spent",
                "word_id",
                "wrong_count",
            ],
        ),
    ];
    for (name, expected) in bodies {
        let expected: BTreeSet<&str> = expected.into_iter().collect();
        assert_eq!(required(schemas, name), expected, "`{name}`");
    }

    // A field that can be sent as `null` says so.
    for (name, field, kind) in [
        ("UpdateUser", "email", "string"),
        ("CreateUser", "display_name", "string"),
        ("UpdatePermission", "parent_id", "integer"),
    ] {
        assert_eq!(
            schemas[name]["properties"][field]["type"],
            json!([kind, "null"]),
            "`{name}.{field}` may be `null`"
        );
    }

    // Every password is marked as one, and none is given as an example.
    for (name, schema) in schemas.as_object().expect("schemas") {
        for (field, property) in schema["properties"].as_object().into_iter().flatten() {
            if field.ends_with("password") && field != "must_change_password" {
                assert_eq!(property["format"], "password", "`{name}.{field}`");
                assert!(property.get("example").is_none(), "`{name}.{field}`");
            }
        }
    }

    // A tree is described as a tree: the children are a reference back to it.
    for name in ["PermissionNode", "MenuNode"] {
        let back = format!("#/components/schemas/{name}");
        assert_eq!(
            schemas[name]["properties"]["children"]["items"]["$ref"],
            back
        );
    }

    // The envelope always carries its four fields; a refusal's detail only
    // what it has.
    for name in [
        "ApiEnvelope_Nothing",
        "ApiEnvelope_UserView",
        "ApiEnvelope_Profile",
    ] {
        let fields = required(schemas, name);
        for field in ["code", "data", "message", "request_id"] {
            assert!(fields.contains(field), "`{name}` always carries `{field}`");
        }
    }
    assert!(required(schemas, "RefusalDetail").is_empty());
    assert_eq!(schemas["Nothing"]["type"], json!(["null"]));
}

#[tokio::test]
async fn the_document_names_nothing_that_is_kept_secret() {
    let (_, _, document) = served().await;
    let text = document.to_string();

    for secret in [
        "password_hash",
        "secret_hash",
        "previous_hash",
        "refresh_cookie",
        "token_hash",
    ] {
        assert!(!text.contains(secret), "the document mentions `{secret}`");
    }
}

#[tokio::test]
async fn the_page_is_served_to_anybody_who_can_reach_the_service() {
    let state = business_state().await;
    let app = build_router(state.clone());

    // The short address leads to the page.
    let response = get(app.clone(), "/api/docs").await;
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(response.headers()[header::LOCATION], "/api/docs/");

    // The page, under the one policy that lets it run.
    let response = get(app.clone(), "/api/docs/").await;
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response.headers()[header::CONTENT_TYPE].to_str().unwrap();
    assert!(content_type.starts_with("text/html"), "{content_type}");
    assert_eq!(
        response.headers()[header::CONTENT_SECURITY_POLICY],
        docs::PAGE_POLICY
    );
    assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "DENY");
    let page = text_body(response).await;
    assert!(page.contains("swagger-ui"));

    // Every file it asks for is served from inside the binary, under the
    // same policy.
    let asked_for: BTreeSet<String> = page
        .split('"')
        .filter(|part| part.starts_with("/api/docs/") && *part != "/api/docs/")
        .map(str::to_owned)
        .collect();
    assert_eq!(
        asked_for,
        BTreeSet::from([
            "/api/docs/favicon-32x32.png".to_owned(),
            "/api/docs/swagger-ui.css".to_owned(),
            "/api/docs/swagger-ui-bundle.js".to_owned(),
            "/api/docs/swagger-ui-standalone-preset.js".to_owned(),
            "/api/docs/swagger-initializer.js".to_owned(),
        ]),
    );
    let mut initializer = String::new();
    for uri in &asked_for {
        let response = get(app.clone(), uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            docs::PAGE_POLICY
        );
        let content_type = response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .to_owned();
        let file = uri.rsplit('/').next().unwrap();
        let expected = match file.rsplit('.').next() {
            Some("css") => "text/css",
            Some("js") => "text/javascript",
            Some("png") => "image/png",
            _ => panic!("a file of a kind the test does not know: {file}"),
        };
        assert!(content_type.starts_with(expected), "{uri}: {content_type}");
        let bytes = axum::body::to_bytes(response.into_body(), 4 << 20)
            .await
            .expect("the file");
        assert!(!bytes.is_empty(), "{uri}");
        if file == "swagger-initializer.js" {
            initializer = String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    // The page's own script is told where the document is, by the server.
    assert!(initializer.contains(docs::DOCUMENT), "{initializer}");

    // What is not in the binary is not there.
    let response = get(app.clone(), "/api/docs/nothing.js").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = json_body(response).await;
    assert_eq!(body["code"], "NOT_FOUND");
}

#[tokio::test]
async fn the_page_and_the_document_are_not_served_where_they_are_switched_off() {
    let state = state_with(|config| config.server.docs_enabled = false).await;
    let app = build_router(state);

    for uri in [
        "/api/docs",
        "/api/docs/",
        docs::DOCUMENT,
        "/api/docs/swagger-ui.css",
    ] {
        let response = get(app.clone(), uri).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            JSON_POLICY,
            "{uri}: the policy of the page is not handed out where there is no page"
        );
    }
}

#[tokio::test]
async fn the_router_asks_for_what_the_table_says_it_does() {
    let state = business_state().await;
    let app = build_router(state.clone());
    let empty = json!({});

    for route in routes::served_routes(&state) {
        let method = route.method.clone();
        let uri = route.path.replace("{id}", "1").replace("{n}", "1");
        let carries = !matches!(method, Method::GET | Method::DELETE);
        let (status, body) = say(&app, method.clone(), &uri, carries.then_some(&empty), None).await;
        match route.guard {
            Guard::Open => assert!(
                status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN,
                "{} {uri} is open, but answered {status}: {body}",
                method
            ),
            _ => assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "{} {uri} needs a login, but answered {status}: {body}",
                method
            ),
        }
    }
}

/// A value for a field of a request body that the service accepts.
fn sample(kind: &str, field: &str, tag: &str) -> Value {
    match (kind, field) {
        (_, "username") => json!(unique_username("doc")),
        (_, "password") => json!(SOUND_PASSWORD),
        (_, "name") => json!("按文档建出来的"),
        // Each part starts with a letter; a hex string need not.
        ("permission", "code") => json!(format!("doc:p{tag}:view")),
        (_, "code") => json!(format!("doc_{tag}")),
        (_, "kind") => json!("button"),
        (_, other) => panic!("no value is written down for `{other}`"),
    }
}

/// The body with exactly the fields the document says are required.
fn only_required(schema: &Value, value: impl Fn(&str) -> Value) -> Value {
    let mut body = serde_json::Map::new();
    for field in schema["required"].as_array().into_iter().flatten() {
        let field = field.as_str().expect("a field name");
        body.insert(field.to_owned(), value(field));
    }
    Value::Object(body)
}

#[tokio::test]
async fn what_the_document_calls_required_is_all_it_takes() {
    let state = business_state().await;
    let admin = super_administrator(&state).await;
    let app = build_router(state.clone());
    let document = served_by(&app).await;
    let schemas = &document["components"]["schemas"];
    let tag = random::hex(6);

    // ---- Created with nothing but the required fields.
    let making = [
        (
            "RegisterRequest",
            Method::POST,
            "/api/v1/auth/register",
            "auth",
        ),
        ("CreateUser", Method::POST, "/api/v1/system/users", "user"),
        ("CreateRole", Method::POST, "/api/v1/system/roles", "role"),
        (
            "CreatePermission",
            Method::POST,
            "/api/v1/system/permissions",
            "permission",
        ),
    ];
    let mut made = Vec::new();
    for (schema, method, uri, kind) in making {
        let body = only_required(&schemas[schema], |field| sample(kind, field, &tag));
        let (status, answer) = say(&app, method, uri, Some(&body), Some(&admin.token)).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "`{schema}` sent with only its required fields: {answer}"
        );
        made.push((kind, body, answer["data"].clone()));
    }

    // What was left out took the value the document says it takes.
    let registered = &made[0].2;
    assert_eq!(registered["username"], made[0].1["username"]);
    let user = &made[1].2;
    assert_eq!(user["roles"], json!([]), "no roles were given");
    assert_eq!(
        user["display_name"], user["username"],
        "no display name was given"
    );
    let role = &made[2].2;
    assert_eq!(role["data_scope"], "SELF", "no data scope was given");
    assert_eq!(role["permissions"], json!([]), "no permissions were given");
    assert_eq!(role["description"], "", "no description was given");
    let permission = &made[3].2;
    assert_eq!(permission["path"], "", "a button has no route");
    assert_eq!(permission["sort_order"], 0, "no place was given");
    assert!(permission["parent_id"].is_null(), "no parent was given");

    // ---- Left out or `null`, on a change, mean what the document says.
    let user_id = user["id"].as_i64().expect("the user's id");
    let email = format!("{tag}@example.com");
    for (body, expected) in [
        (
            json!({ "display_name": "甲", "email": email }),
            json!(email),
        ),
        // Left out: unchanged.
        (json!({ "display_name": "乙" }), json!(email)),
        // `null`: no email any more.
        (json!({ "display_name": "丙", "email": null }), Value::Null),
    ] {
        let uri = format!("/api/v1/system/users/{user_id}");
        let (status, answer) = say(&app, Method::PUT, &uri, Some(&body), Some(&admin.token)).await;
        assert_eq!(status, StatusCode::OK, "{body}: {answer}");
        assert_eq!(answer["data"]["email"], expected, "{body}");
    }

    let role_id = role["id"].as_i64().expect("the role's id");
    let uri = format!("/api/v1/system/roles/{role_id}");
    let (status, answer) = say(
        &app,
        Method::PUT,
        &uri,
        Some(&json!({ "name": "改过的", "data_scope": "ALL", "enabled": true })),
        Some(&admin.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["data"]["data_scope"], "ALL");

    let permission_id = permission["id"].as_i64().expect("the permission's id");
    let uri = format!("/api/v1/system/permissions/{permission_id}");
    let (status, answer) = say(
        &app,
        Method::PUT,
        &uri,
        Some(&json!({ "name": "改过的" })),
        Some(&admin.token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    // `enabled` was left out, and the permission is still switched on; the
    // route left out is cleared, as the document says.
    assert_eq!(answer["data"]["enabled"], true);
    assert_eq!(answer["data"]["path"], "");

    // ---- What the test made is gone again.
    delete_test_user(&state, registered["username"].as_str().unwrap()).await;
    delete_test_user(&state, user["username"].as_str().unwrap()).await;
    remove_role(&state, role_id).await;
    sqlx::query("DELETE FROM `sys_permission` WHERE `id` = ?")
        .bind(permission_id)
        .execute(&state.db)
        .await
        .expect("remove the permission");
    announce_change(&state).await;
    clean_up(&state, &[&admin], &[]).await;
}

/// The committed snapshot of the document, as `make openapi` writes it.
const SNAPSHOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../contracts/openapi.json");

/// Where two JSON values part ways, as JSON pointers: the operation or the
/// schema, not the ninety kilobytes around it.
fn differences(left: &Value, right: &Value, at: String, out: &mut Vec<String>) {
    if left == right {
        return;
    }
    // Not two objects, or two empty ones that still differ: nothing to go
    // into, so this is where they part.
    let (Some(before), Some(after)) = (left.as_object(), right.as_object()) else {
        out.push(at);
        return;
    };
    if before.is_empty() && after.is_empty() {
        out.push(at);
        return;
    }
    let mut names: Vec<&str> = before
        .keys()
        .chain(after.keys())
        .map(String::as_str)
        .collect();
    names.sort_unstable();
    names.dedup();
    for name in names {
        match (before.get(name), after.get(name)) {
            (Some(old), Some(new)) => differences(old, new, format!("{at}/{name}"), out),
            (Some(_), None) => out.push(format!("{at}/{name}：只在快照里")),
            (None, Some(_)) => out.push(format!("{at}/{name}：只在代码里")),
            (None, None) => {}
        }
    }
}

/// `contracts/openapi.json` is what the frontend's types are generated from.
/// A handler changed without the snapshot following would leave the frontend
/// compiling against shapes the service no longer answers with, and nothing
/// would say so until a page broke.
#[test]
fn the_committed_snapshot_is_the_document() {
    let written = docs::snapshot();
    let committed = std::fs::read_to_string(SNAPSHOT).unwrap_or_else(|error| {
        panic!("contracts/openapi.json 读不出来（{error}）：运行 make openapi")
    });

    let mut part = Vec::new();
    differences(
        &serde_json::from_str(&committed).expect("the snapshot is JSON"),
        &serde_json::from_str(&written).expect("the document is JSON"),
        String::new(),
        &mut part,
    );
    assert!(
        part.is_empty(),
        "contracts/openapi.json 落后于代码。运行 make openapi，然后 cd web && npm run gen:api。不一样的地方：\n{}",
        part.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
    assert_eq!(
        committed, written,
        "快照的排版和 make openapi 写出来的不一样：重新运行它"
    );
}
