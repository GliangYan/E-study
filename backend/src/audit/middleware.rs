//! Writes down every change made through an administrative endpoint.
//!
//! [`record_operation`] is a route layer to put inside the permission guard:
//! what it sees has already been let through. It reads the body before the
//! handler does, with every secret replaced; waits for the answer; and hands
//! one record to the log writer.
//!
//! The request is never put at risk by its own record. The body goes on to
//! the handler exactly as it came, and handing a record over never waits.

use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use axum::{
    body::Body,
    extract::{Request, State},
    http::StatusCode,
    middleware::{Next, from_fn_with_state},
    response::Response,
    routing::MethodRouter,
};
use serde_json::{Value, json};

use crate::{
    audit::domain::{OperationLog, Origin},
    auth::{
        extract::{CurrentUser, client_info, request_id_of},
        guard::require_permission,
    },
    error::AppError,
    response::error_response,
    state::AppState,
};

/// What is kept of the parameters. A larger body is summed up in one line.
const MAX_PARAMS_BYTES: usize = 16 * 1024;

/// A key that holds one of these holds something no log should show.
const SECRET_MARKERS: &[&str] = &["password", "secret", "token", "authorization", "cookie"];

/// What a secret is replaced with.
const REDACTED: &str = "***";

/// `methods`, with every request written down as `module` / `action`.
pub fn record_operation(
    state: &Arc<AppState>,
    module: &'static str,
    action: &'static str,
    methods: MethodRouter<Arc<AppState>>,
) -> MethodRouter<Arc<AppState>> {
    methods.route_layer(from_fn_with_state(
        Recorded {
            state: state.clone(),
            module,
            action,
        },
        write_down,
    ))
}

/// A change an administrator makes: let through only with `permission`, and
/// written down whoever makes it.
pub fn guarded_write(
    state: &Arc<AppState>,
    permission: &'static str,
    module: &'static str,
    action: &'static str,
    methods: MethodRouter<Arc<AppState>>,
) -> MethodRouter<Arc<AppState>> {
    require_permission(
        state,
        permission,
        record_operation(state, module, action, methods),
    )
}

#[derive(Clone)]
struct Recorded {
    state: Arc<AppState>,
    module: &'static str,
    action: &'static str,
}

/// Lets a handler say what the change was about, when the path alone cannot
/// name it: a session is named by an id that is not a number.
///
/// The handler takes it as `Extension<Subject>` and names the target before
/// it does anything else, so that a request that comes to nothing is still
/// written down against what it asked for. What the handler names wins over
/// the path's guess.
#[derive(Clone, Default)]
pub struct Subject(Arc<Mutex<Option<String>>>);

impl Subject {
    pub fn name(&self, target: impl Into<String>) {
        // A poisoned lock means the mutex was dropped mid-update; the record
        // then keeps what the path said.
        if let Ok(mut named) = self.0.lock() {
            *named = Some(target.into());
        }
    }

    fn named(&self) -> Option<String> {
        self.0.lock().ok().and_then(|named| named.clone())
    }
}

async fn write_down(
    State(Recorded {
        state,
        module,
        action,
    }): State<Recorded>,
    request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let (mut parts, body) = request.into_parts();
    let subject = Subject::default();
    parts.extensions.insert(subject.clone());
    let request_id = request_id_of(&parts).to_owned();
    let client = client_info(&parts, state.config.server.trust_forwarded_for);
    // The guard put the user here. Without the guard there is no user to
    // name, and the record says so by leaving it empty.
    let (user_id, username) = match parts.extensions.get::<CurrentUser>() {
        Some(user) => (Some(user.user_id), user.username.clone()),
        // Without the guard there is no user to name, and the record says so
        // by leaving it empty.
        None => (None, String::new()),
    };
    let target = target_of(module, parts.uri.path());

    let read = read_body(body, state.config.server.body_limit_bytes).await;
    let response = match read.refusal {
        // Too large to look at is too large for the handler as well: it would
        // have been refused a moment later, by the same limit.
        Some(error) => error_response(&request_id, &error),
        None => next.run(Request::from_parts(parts, read.body)).await,
    };

    let (head, body) = response.into_parts();
    // The answer came from our own handler: small, and ours to read.
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .map(|bytes| bytes.to_vec())
        .unwrap_or_default();
    let answer = serde_json::from_slice::<Value>(&bytes).ok();
    // Why it was refused, in the words the client was given. A request that
    // went through has no reason to record.
    let message = if head.status.is_success() {
        String::new()
    } else {
        answer
            .as_ref()
            .and_then(|answer| answer["message"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let target = subject
        .named()
        .unwrap_or_else(|| created(module, &target, head.status, answer.as_ref()));

    state.audit.operation(
        OperationLog::new(
            Origin {
                user_id,
                username,
                ip: client.ip,
                request_id,
            },
            module,
            action,
            &target,
            read.params,
        )
        .finished(head.status.is_success(), &message, millis_since(started)),
    );
    Response::from_parts(head, Body::from(bytes))
}

/// The body as the handler is to get it back, and what of it is to be kept.
struct Read {
    params: Option<Value>,
    body: Body,
    /// Set when the body could not be taken in: the refusal to answer with.
    refusal: Option<AppError>,
}

async fn read_body(body: Body, limit: usize) -> Read {
    let Ok(bytes) = axum::body::to_bytes(body, limit).await else {
        return Read {
            params: None,
            body: Body::empty(),
            refusal: Some(AppError::from_status(StatusCode::PAYLOAD_TOO_LARGE)),
        };
    };
    if bytes.is_empty() {
        return Read {
            params: None,
            body: Body::empty(),
            refusal: None,
        };
    }
    // Whatever cannot be read as JSON is not read: the handler decides what
    // it is, and the record says there was a body and nothing more.
    let params = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .map(|mut value| {
            redact(&mut value);
            fitted(value)
        });
    Read {
        params,
        body: Body::from(bytes),
        refusal: None,
    }
}

/// What the change was about: the module, and the first number on the path.
/// `/system/users/7/password` is `user:7`; `/system/users` is `user`.
pub(crate) fn target_of(module: &str, path: &str) -> String {
    path.split('/')
        .find(|segment| !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|id| format!("{module}:{id}"))
        .unwrap_or_else(|| module.to_owned())
}

/// A creation is named by what it created, which only the answer knows.
fn created(module: &str, target: &str, status: StatusCode, answer: Option<&Value>) -> String {
    match answer.filter(|_| status == StatusCode::CREATED) {
        Some(answer) if target == module => answer["data"]["id"]
            .as_i64()
            .map(|id| format!("{module}:{id}"))
            .unwrap_or_else(|| target.to_owned()),
        _ => target.to_owned(),
    }
}

/// Every value under a key that names a secret is replaced, as deep as the
/// value goes. Only the key has to look like one: better to lose a harmless
/// field than to keep a secret.
pub(crate) fn redact(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                let key = key.to_ascii_lowercase();
                if SECRET_MARKERS.iter().any(|marker| key.contains(marker)) {
                    *value = Value::String(REDACTED.to_owned());
                } else {
                    redact(value);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

/// The parameters as they fit the column: themselves, or one line saying
/// how much there was. Always something the JSON column accepts.
fn fitted(value: Value) -> Value {
    let bytes = value.to_string().len();
    if bytes <= MAX_PARAMS_BYTES {
        return value;
    }
    json!({ "omitted": "参数过长，未记录", "bytes": bytes })
}

fn millis_since(started: Instant) -> i64 {
    i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redacted(value: Value) -> Value {
        let mut value = value;
        redact(&mut value);
        value
    }

    #[test]
    fn a_secret_is_replaced_wherever_it_sits() {
        let value = json!({
            "username": "ada",
            "password": "Test-only-127",
            "PASSWORD": "x",
            "nested": { "new_password": "x", "access_token": "x", "Authorization": "x" },
            "list": [{ "refresh_cookie": "x" }, "kept"],
            "nothing": null,
        });
        let kept = redacted(value);
        assert_eq!(kept["username"], "ada");
        assert_eq!(kept["password"], "***");
        assert_eq!(kept["PASSWORD"], "***");
        assert_eq!(kept["nested"]["new_password"], "***");
        assert_eq!(kept["nested"]["access_token"], "***");
        assert_eq!(kept["nested"]["Authorization"], "***");
        assert_eq!(kept["list"][0]["refresh_cookie"], "***");
        assert_eq!(kept["list"][1], "kept");
        assert_eq!(kept["nothing"], Value::Null);
    }

    #[test]
    fn a_key_that_merely_contains_the_word_is_redacted_too() {
        // Over-redacting costs a field nobody needed. Under-redacting costs
        // a secret.
        let kept = redacted(
            json!({ "tokens_used": 12, "role_ids": [1], "password_changed_at": "2026-12-11" }),
        );
        assert_eq!(kept["tokens_used"], "***", "it does contain `token`");
        assert_eq!(kept["role_ids"], json!([1]));
        assert_eq!(kept["password_changed_at"], "***", "and `password`");
    }

    #[test]
    fn the_target_is_the_first_number_on_the_path() {
        assert_eq!(target_of("user", "/api/v1/system/users"), "user");
        assert_eq!(target_of("user", "/api/v1/system/users/7"), "user:7");
        assert_eq!(
            target_of("user", "/api/v1/system/users/7/password"),
            "user:7"
        );
        assert_eq!(target_of("user", "/api/v1/system/users/7/status"), "user:7");
        assert_eq!(
            target_of("role", "/api/v1/system/roles/5/permissions"),
            "role:5"
        );
    }

    #[test]
    fn a_creation_is_named_by_what_it_created() {
        let answer = json!({ "code": "OK", "data": { "id": 42 } });
        assert_eq!(
            created("user", "user", StatusCode::CREATED, Some(&answer)),
            "user:42"
        );
        // Not a creation, or nothing created that has an id: the target stays.
        assert_eq!(
            created("user", "user", StatusCode::OK, Some(&answer)),
            "user"
        );
        assert_eq!(
            created(
                "user",
                "user",
                StatusCode::CREATED,
                Some(&json!({ "data": null }))
            ),
            "user"
        );
        assert_eq!(created("user", "user", StatusCode::CREATED, None), "user");
        assert_eq!(
            created("user", "user:7", StatusCode::CREATED, Some(&answer)),
            "user:7"
        );
    }

    #[test]
    fn a_handler_may_name_what_the_change_was_about() {
        let subject = Subject::default();
        assert_eq!(subject.named(), None, "the path's guess stands until then");
        subject.name("session:abc");
        assert_eq!(subject.named().as_deref(), Some("session:abc"));
        // A clone is the same subject: what the handler holds is what the
        // record reads.
        let held_by_handler = subject.clone();
        held_by_handler.name("session:def");
        assert_eq!(subject.named().as_deref(), Some("session:def"));
    }

    #[test]
    fn parameters_that_do_not_fit_are_summed_up() {
        let small = json!({ "name": "Ada" });
        assert_eq!(fitted(small.clone()), small);

        let large = json!({ "notes": "n".repeat(MAX_PARAMS_BYTES) });
        let summary = fitted(large);
        assert_eq!(summary["omitted"], "参数过长，未记录");
        assert!(summary["bytes"].as_u64().unwrap() > MAX_PARAMS_BYTES as u64);
        assert!(summary.get("notes").is_none());
    }
}
