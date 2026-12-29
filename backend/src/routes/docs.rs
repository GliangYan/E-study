//! The interface document: what the router serves, written down beside the
//! handlers, and read by people at `/api/docs/` and by programs at
//! `/api/docs/openapi.json`.
//!
//! Neither asks for a login. The document says what the guards are; it does
//! not get anybody past one. Whether it is served at all is
//! `[server].docs_enabled`: on where developers work, off in production
//! unless an operator says otherwise.
//!
//! The page is Swagger UI, with its files inside the binary. Nothing in it
//! is fetched from anybody else's server, and it has no script of its own
//! inline, so the content policy that lets it run is no wider for scripts
//! than `script-src 'self'`.
//!
//! Nothing here is written by hand twice. Each handler describes itself
//! with `#[utoipa::path]`; what every operation answers, and which token
//! lets a request through, is added to all of them at once by
//! [`EveryOperation`]. What a route table entry needs is what its
//! operation says (see [`super::Route`] and [`REQUIRED_PERMISSION`]), and
//! a test reads both and holds them to each other.
//!
//! The shapes in the document are the types that make the answers: there
//! is no type in this file that exists only to be described.

use std::sync::Arc;

use axum::{
    Router,
    extract::{Extension, Path},
    http::{StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use utoipa::{
    Modify, OpenApi, PartialSchema, ToSchema,
    openapi::{
        Components, Content, OpenApi as Document, PathItem, Ref, RefOr, ResponseBuilder,
        path::{Operation, ParameterIn},
        schema::{ObjectBuilder, Schema, SchemaType, Type},
        security::{
            ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityRequirement, SecurityScheme,
        },
    },
};
use utoipa_swagger_ui::{Config, serve};

use super::health;
use crate::{
    audit,
    audit::domain::{LoginLogView, OperationLogView},
    auth,
    auth::{
        captcha::Captcha,
        domain::{Profile, RegisteredUser},
        handler::TokenPair,
    },
    config,
    error::RefusalDetail,
    listening::{self, domain::*},
    media, online,
    online::domain::{Ended, SessionView},
    permission,
    permission::domain::{MenuNode, PermissionKind, PermissionNode},
    practice,
    practice::domain::{
        Attempt, AttemptView, HistoryItem, Level, OptionView, Played, PracticeSessionView,
        ReviewView, ScenarioView, SessionStatus, Source, StartSession, Suggestion, Summary,
        TurnResult, TurnStatus, TurnView,
    },
    practice::scoring::Rating,
    response::ApiEnvelope,
    role,
    role::domain::{DataScope, RoleView},
    shared::pagination::PageResponse,
    state::AppState,
    user,
    user::domain::{UserStatus, UserView},
    vocab,
    vocab::domain::{
        Form, Meaning, VocabAddMine, VocabCreateDictionary, VocabCreateDictionaryView, VocabDayRow,
        VocabDayView, VocabDialogue, VocabDictionariesView, VocabDictionaryProgress,
        VocabDictionaryView, VocabFirstTry, VocabMine, VocabOverviewView, VocabPatchMine,
        VocabResultRequest, VocabResultView, VocabStatsView, VocabStudyView, VocabTaskView,
        VocabTotals, VocabWordBrief, VocabWordListView, VocabWordView,
    },
};

/// Where the page is, and the document behind it.
pub const DOCS: &str = "/api/docs";
pub const DOCUMENT: &str = "/api/docs/openapi.json";
const PAGE: &str = "/api/docs/";
const ASSETS: &str = "/api/docs/{*rest}";

/// The content policy of the page: its own scripts, its own styles, and
/// nothing from anybody else. Styles may be inline because Swagger UI sets
/// them one element at a time; scripts may not, and none needs to.
pub const PAGE_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data:; font-src 'self'; connect-src 'self'; object-src 'none'; \
    base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

/// Whether `path` is of the page, which needs [`PAGE_POLICY`] to run. The
/// document is JSON, and keeps the policy of every other answer.
pub fn is_page(path: &str) -> bool {
    path != DOCUMENT && (path == DOCS || path.starts_with(PAGE))
}

/// The page: Swagger UI, started by its own `swagger-initializer.js`, which
/// the library fills in with where the document is.
const PAGE_HTML: &str = r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>E study 接口文档</title>
  <link rel="icon" href="/api/docs/favicon-32x32.png" sizes="32x32">
  <link rel="stylesheet" href="/api/docs/swagger-ui.css">
</head>
<body>
  <div id="swagger-ui"></div>
  <script src="/api/docs/swagger-ui-bundle.js"></script>
  <script src="/api/docs/swagger-ui-standalone-preset.js"></script>
  <script src="/api/docs/swagger-initializer.js"></script>
</body>
</html>
"#;

/// The document, and the page that reads it. They are not in the route
/// table: they document it, and are not part of what it documents.
pub(super) fn router(state: &Arc<AppState>) -> Router<Arc<AppState>> {
    let shown = written(&state.config.auth.refresh_cookie_name);
    let config = Arc::new(Config::from(DOCUMENT));
    Router::new()
        .route(DOCS, get(|| async { Redirect::temporary(PAGE) }))
        .route(PAGE, get(|| async { html(PAGE_HTML) }))
        .route(
            DOCUMENT,
            get(move || {
                let shown = shown.clone();
                async move { ([(CONTENT_TYPE, "application/json")], shown) }
            }),
        )
        .route(ASSETS, get(asset))
        .layer(Extension(config))
}

/// The document as bytes, as the service serves it.
fn written(refresh_cookie: &str) -> Vec<u8> {
    let name = refresh_cookie.to_owned();
    on_a_large_stack(move || {
        serde_json::to_vec(&document(&name)).expect("the interface document serializes")
    })
}

/// `contracts/openapi.json`, as `make openapi` writes it: the document with
/// the name the defaults give the refresh cookie, indented so that a change
/// in it reads as a change, and ending in a newline.
///
/// The frontend's types are generated from that file. A test holds the file
/// to what the handlers say, so that a handler cannot change without the
/// types following.
pub fn snapshot() -> String {
    let document = openapi_document(config::DEFAULT_REFRESH_COOKIE_NAME);
    let mut text =
        serde_json::to_string_pretty(&document).expect("the interface document serializes");
    text.push('\n');
    text
}

/// The document as JSON. It needs nothing but the handlers and the name the
/// refresh cookie goes by: no state, no database.
pub fn openapi_document(refresh_cookie: &str) -> serde_json::Value {
    let name = refresh_cookie.to_owned();
    on_a_large_stack(move || {
        serde_json::to_value(document(&name)).expect("the interface document serializes")
    })
}

/// Far more than the document needs, and still a small thread.
const DOCUMENT_STACK: usize = 8 << 20;

/// Runs `work` on a thread of its own, with far more stack than the main
/// one.
///
/// The document is one expression nested as deep as the API is long. A
/// debug build of it needs a few hundred kilobytes of stack today, and
/// grows with every operation; a release build about sixty. So it is always
/// built here, and never on the stack of whoever asked for it.
fn on_a_large_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(DOCUMENT_STACK)
        .spawn(work)
        .expect("the thread that writes the interface document can be started")
        .join()
        .expect("writing the interface document does not panic")
}

/// The document: the routes beside their handlers, what every operation
/// answers, and the two ways in.
fn document(refresh_cookie: &str) -> Document {
    let mut document = ApiDoc::openapi();
    // The cookie goes by the name this installation gives it.
    document
        .components
        .get_or_insert_with(Components::default)
        .add_security_scheme(
            REFRESH_COOKIE,
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(refresh_cookie))),
        );
    document
}

async fn asset(
    Path(rest): Path<String>,
    Extension(config): Extension<Arc<Config<'static>>>,
) -> Response {
    match serve(&rest, config) {
        // Only the files that are inside the binary answer: anything else
        // under the page's path is not there.
        Ok(Some(file)) => {
            ([(CONTENT_TYPE, file.content_type)], file.bytes.into_owned()).into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::error!(%error, "a file of the interface document page could not be read");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn html(body: &'static str) -> Response {
    ([(CONTENT_TYPE, "text/html; charset=utf-8")], body).into_response()
}

/// The name of the way in: the access token, in `Authorization: Bearer`.
///
/// A handler writes this name again, as the literal `security(("bearer" =
/// []))`: the attribute takes a literal and nothing else. The tests in
/// `tests/openapi.rs` read both sides and hold them to each other.
const BEARER: &str = "bearer";
/// The other way in: the refresh cookie, on the one route that takes it.
/// Named the same way in the handlers, for the same reason.
const REFRESH_COOKIE: &str = "refreshCookie";
/// Where a guarded operation says which permission it takes. The value is
/// an expression inside `json!(…)`: the attribute wants that shape, and
/// takes what is inside of it as it is.
pub const REQUIRED_PERMISSION: &str = "x-required-permission";

/// The `data` of a success that carries none: JSON `null`.
pub(crate) struct Nothing;

impl PartialSchema for Nothing {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(SchemaType::from_iter([Type::Null]))
            .description(Some("没有内容：`null`"))
            .build()
            .into()
    }
}

impl ToSchema for Nothing {}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "E study API",
        description = "E study 后端的接口。每个响应都是同一个包：`{ code, message, data, request_id }`，成功时 `code` 是 `\"OK\"`。\
            登录后把访问令牌放在 `Authorization: Bearer …` 里；需要权限的接口在文档里写明了是哪一条。"
    ),
    paths(
        health::healthz,
        health::readyz,
        health::metrics,
        media::handler::image,
        media::handler::audio,
        auth::handler::register,
        auth::handler::login,
        auth::handler::refresh,
        auth::handler::logout,
        auth::handler::captcha,
        auth::handler::me,
        auth::handler::update_profile,
        auth::handler::change_password,
        user::handler::list,
        user::handler::one,
        user::handler::create,
        user::handler::update,
        user::handler::set_roles,
        user::handler::remove,
        user::handler::reset_password,
        user::handler::set_status,
        role::handler::list,
        role::handler::one,
        role::handler::create,
        role::handler::update,
        role::handler::set_permissions,
        role::handler::remove,
        permission::handler::tree,
        permission::handler::create,
        permission::handler::update,
        permission::handler::remove,
        online::handler::list,
        online::handler::end,
        listening::handler::generate, listening::handler::home, listening::handler::start, listening::handler::one, listening::handler::advance,
        practice::handler::suggestions,
        practice::handler::start,
        practice::handler::history,
        practice::handler::one,
        practice::handler::attempt,
        practice::handler::hint,
        practice::handler::reveal,
        practice::handler::abandon,
        practice::handler::review,
        crate::compiler::command,
        crate::compiler::flow::begin,crate::compiler::flow::history,crate::compiler::flow::show,crate::compiler::flow::resume,crate::compiler::flow::branch,crate::compiler::flow::events,
        vocab::handler::catalogue,
        vocab::handler::create,
        vocab::handler::words,
        vocab::handler::add,
        vocab::handler::update,
        vocab::handler::remove,
        vocab::handler::delete,
        vocab::voice::read,vocab::handler::study,
        vocab::handler::word,
        vocab::handler::result,vocab::elapsed::update,
        vocab::handler::overview,
        vocab::handler::statistics,
        vocab::handler::days,
        vocab::handler::day,
        audit::handler::login_logs,
        audit::handler::operation_logs,
    ),
    components(schemas(
        Nothing,
        RefusalDetail,
        ApiEnvelope<RefusalDetail>,
        health::Liveness,
        health::Readiness,
        RegisteredUser,
        Captcha,
        Profile,
        MenuNode,
        DataScope,
        auth::handler::RegisterRequest,
        auth::handler::LoginRequest,
        auth::handler::TokenPair,
        auth::handler::UpdateProfileRequest,
        auth::handler::ChangePasswordRequest,
        user::handler::CreateUser,
        user::handler::UpdateUser,
        user::handler::SetRoles,
        user::handler::ResetPassword,
        user::handler::SetStatus,
        UserView,
        UserStatus,
        role::handler::CreateRole,
        role::handler::UpdateRole,
        role::handler::SetPermissions,
        RoleView,
        permission::handler::CreatePermission,
        permission::handler::UpdatePermission,
        PermissionNode,
        PermissionKind,
        SessionView,
        Ended,
        LoginLogView,
        OperationLogView,
        ListeningBrief,ListeningHome,ListeningSession,ListeningCard,ListeningRecord,ListeningScene,ListeningOption,ListeningPrompt,ListeningLine,ListeningField,ListeningAnswer,ListeningStart,ListeningMove,ListeningAction,ApiEnvelope<ListeningHome>,ApiEnvelope<ListeningSession>,
        StartSession,
        Attempt,
        Suggestion,
        PracticeSessionView,
        ScenarioView,
        Level,
        Source,
        SessionStatus,
        Summary,
        Rating,
        TurnView,
        OptionView,
        TurnStatus,
        TurnResult,
        AttemptView,
        Played,
        ReviewView,
        Form, Meaning,
        VocabDictionaryView,
        VocabMine,
        VocabDictionariesView,
        VocabWordListView,
        VocabCreateDictionary,
        VocabCreateDictionaryView,
        VocabAddMine,
        VocabPatchMine,
        VocabTaskView,
        crate::compiler::flow::CreateFlow,crate::compiler::flow::ResumeFlow,crate::compiler::flow::ForkFlow,crate::compiler::CompilerSettings,crate::compiler::CompilerCommand,crate::compiler::Workbook,ApiEnvelope<crate::compiler::Workbook>,
        vocab::elapsed::Elapsed,ApiEnvelope<vocab::elapsed::Elapsed>,
        vocab::voice::Clip,ApiEnvelope<vocab::voice::Clip>,vocab::voice::Reading, vocab::typewords::Extra, vocab::typewords::Pair, vocab::domain::MemoryEvent,VocabWordBrief,
        VocabFirstTry,
        VocabStudyView,
        VocabResultRequest,
        VocabResultView,
        VocabWordView,
        VocabTotals,
        VocabDialogue,
        VocabDictionaryProgress,
        VocabOverviewView,
        VocabStatsView,
        VocabDayView,
        VocabDayRow,
        ApiEnvelope<RegisteredUser>,
        ApiEnvelope<TokenPair>,
        ApiEnvelope<Captcha>,
        ApiEnvelope<Profile>,
        ApiEnvelope<Nothing>,
        ApiEnvelope<UserView>,
        ApiEnvelope<RoleView>,
        ApiEnvelope<PermissionNode>,
        ApiEnvelope<Ended>,
        ApiEnvelope<PageResponse<UserView>>,
        ApiEnvelope<PageResponse<SessionView>>,
        ApiEnvelope<PageResponse<LoginLogView>>,
        ApiEnvelope<PageResponse<OperationLogView>>,
        ApiEnvelope<Vec<RoleView>>,
        ApiEnvelope<Vec<PermissionNode>>,
        HistoryItem,
        ApiEnvelope<Vec<HistoryItem>>,
        ApiEnvelope<Vec<Suggestion>>,
        ApiEnvelope<PracticeSessionView>,
        ApiEnvelope<AttemptView>,
        ApiEnvelope<Played>,
        ApiEnvelope<ReviewView>,
        ApiEnvelope<VocabDictionariesView>,
        ApiEnvelope<VocabDictionaryView>,
        ApiEnvelope<VocabCreateDictionaryView>,
        ApiEnvelope<PageResponse<VocabWordListView>>,
        ApiEnvelope<VocabStudyView>,
        ApiEnvelope<VocabWordView>,
        ApiEnvelope<VocabResultView>,
        ApiEnvelope<VocabOverviewView>,
        ApiEnvelope<VocabStatsView>,
        ApiEnvelope<Vec<VocabDayView>>,
        ApiEnvelope<Vec<VocabDayRow>>,
    )),
    modifiers(&EveryOperation),
    tags(
        (name = "health", description = "探针与指标：给运维和监控系统用的，不在 `/api/v1` 下，也不套响应包。"),
        (name = "media", description = "插画与朗读的文件：不用登录，不在 `/api/v1` 下，响应是文件本身。"),
        (name = "auth", description = "注册、登录、续期、登出、验证码。"),
        (name = "me", description = "自己的账号：我是谁、改资料、改密码。"),
        (name = "user", description = "用户管理。"),
        (name = "role", description = "角色管理。"),
        (name = "permission", description = "权限的管理：菜单、按钮、接口。"),
        (name = "online", description = "在线会话：谁登录着，把谁请下线。"),
        (name = "listening", description = "情景听力与复习"),
        (name = "practice", description = "情景对话：开始一局、逐轮作答、提示、看答案、回顾。都是玩家自己的局。"),
        (name = "vocab", description = "单词学习：词典、今日任务、学习、统计。"),
        (name = "log", description = "登录日志与操作日志的查询。"),
    )
)]
struct ApiDoc;

/// What every operation answers, and what lets a request through to it:
/// decided once here instead of once per handler.
struct EveryOperation;

impl Modify for EveryOperation {
    fn modify(&self, openapi: &mut Document) {
        for item in openapi.paths.paths.values_mut() {
            for operation in operations(item) {
                // A guarded operation says which permission it takes; the
                // token is what carries the permission.
                let permission = required_permission(operation).is_some();
                if permission {
                    operation.security =
                        Some(vec![SecurityRequirement::new(BEARER, Vec::<String>::new())]);
                }
                if asks_for_a_login(operation) {
                    refuse(
                        operation,
                        "401",
                        "没有登录，或者登录已经失效（`UNAUTHORIZED`）；续期时是 `REFRESH_TOKEN_INVALID`。",
                    );
                }
                if permission {
                    refuse(
                        operation,
                        "403",
                        "登录了，但权限不够（`FORBIDDEN`），或者还没改掉初始密码（`PASSWORD_CHANGE_REQUIRED`）。",
                    );
                }
                if takes_an_id(operation) {
                    refuse(
                        operation,
                        "404",
                        "没有这个东西，或者它不在你的数据范围里（`NOT_FOUND`）。",
                    );
                }
                if takes_input(operation) {
                    refuse(
                        operation,
                        "400",
                        "请求读不懂，或者字段不对（`VALIDATION_ERROR`）：`data.field` 说是哪一个。",
                    );
                }
                // Every request is bounded in time, and one with a body in size.
                refuse(
                    operation,
                    "408",
                    "处理超时了（`REQUEST_TIMEOUT`）。稍后重试。",
                );
                if operation.request_body.is_some() {
                    refuse(operation, "413", "请求体太大了（`PAYLOAD_TOO_LARGE`）。");
                    refuse(
                        operation,
                        "415",
                        "请求体得是 JSON（`UNSUPPORTED_MEDIA_TYPE`）。",
                    );
                }
                refuse(
                    operation,
                    "500",
                    "服务内部出错了（`INTERNAL_ERROR`）。带上 `request_id` 来问。",
                );
            }
        }
        openapi
            .components
            .get_or_insert_with(Components::default)
            .add_security_scheme(
                BEARER,
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("JWT")
                        .description(Some(
                            "登录或续期得到的访问令牌，放在 `Authorization: Bearer <令牌>` 里。",
                        ))
                        .build(),
                ),
            );
    }
}

/// The operations of one path, whichever methods they are on.
fn operations(item: &mut PathItem) -> impl Iterator<Item = &mut Operation> {
    [
        &mut item.get,
        &mut item.put,
        &mut item.post,
        &mut item.delete,
        &mut item.options,
        &mut item.head,
        &mut item.patch,
        &mut item.trace,
    ]
    .into_iter()
    .filter_map(|operation| operation.as_mut())
}

/// The permission a guarded operation says it takes.
fn required_permission(operation: &Operation) -> Option<&str> {
    operation
        .extensions
        .as_ref()?
        .get(REQUIRED_PERMISSION)?
        .as_str()
}

fn asks_for_a_login(operation: &Operation) -> bool {
    operation
        .security
        .as_ref()
        .is_some_and(|ways| !ways.is_empty())
}

/// An operation reached through the id of a thing may find no such thing.
fn takes_an_id(operation: &Operation) -> bool {
    operation.parameters.iter().flatten().any(|parameter| {
        matches!(parameter, RefOr::T(parameter) if parameter.parameter_in == ParameterIn::Path)
    })
}

fn takes_input(operation: &Operation) -> bool {
    operation.request_body.is_some() || operation.parameters.iter().flatten().any(|parameter| {
        matches!(parameter, RefOr::T(parameter) if parameter.parameter_in != ParameterIn::Path)
    })
}

/// Say that `operation` may answer `status`, unless it has said so itself.
fn refuse(operation: &mut Operation, status: &str, description: &str) {
    operation
        .responses
        .responses
        .entry(status.to_owned())
        .or_insert_with(|| {
            RefOr::T(
                ResponseBuilder::new()
                    .description(description)
                    .content(
                        "application/json",
                        Content::new(Some(Ref::from_schema_name("ApiEnvelope_RefusalDetail"))),
                    )
                    .build(),
            )
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_page_gets_the_policy_of_the_page() {
        assert!(is_page(DOCS));
        assert!(is_page(PAGE));
        assert!(is_page("/api/docs/swagger-ui.css"));
        assert!(!is_page(DOCUMENT), "the document is JSON");
        assert!(!is_page("/api/v1/system/users"));
        assert!(!is_page("/api/documents"));
        assert!(!is_page("/api/doc"));
    }

    #[test]
    fn the_page_runs_no_inline_script() {
        for tag in PAGE_HTML.lines().filter(|line| line.contains("<script")) {
            assert!(tag.contains("src="), "a script of its own: {tag}");
            assert!(!tag.contains("http"), "from somewhere else: {tag}");
        }
        assert!(
            !PAGE_HTML.contains("onclick"),
            "no script from an attribute"
        );
        assert!(!PAGE_HTML.contains("http://") && !PAGE_HTML.contains("https://"));
    }

    #[test]
    fn the_policy_lets_the_page_run_and_nothing_else() {
        for needed in [
            "script-src 'self';",
            "style-src 'self' 'unsafe-inline';",
            "img-src 'self' data:;",
            "connect-src 'self';",
            "frame-ancestors 'none'",
        ] {
            assert!(
                PAGE_POLICY.contains(needed),
                "{needed} missing from {PAGE_POLICY}"
            );
        }
        assert!(
            !PAGE_POLICY.contains("unsafe-eval"),
            "nothing in the page evaluates code"
        );
        assert!(
            !PAGE_POLICY.contains("http://") && !PAGE_POLICY.contains("https://"),
            "nobody else's server"
        );
    }

    /// Distinct types must keep their own properties after schema registration.
    #[test]
    fn online_and_practice_sessions_have_distinct_schemas() {
        let written = serde_json::to_value(document(config::DEFAULT_REFRESH_COOKIE_NAME)).unwrap();
        let schemas = &written["components"]["schemas"];
        assert!(
            schemas["SessionView"]["properties"]
                .get("username")
                .is_some()
        );
        assert!(
            schemas["SessionView"]["properties"]
                .get("scenario")
                .is_none()
        );
        assert!(
            schemas["PracticeSessionView"]["properties"]
                .get("scenario")
                .is_some()
        );
        assert!(
            schemas["PracticeSessionView"]["properties"]
                .get("username")
                .is_none()
        );
    }
}
