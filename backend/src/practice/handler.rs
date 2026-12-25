//! The HTTP surface of practice sessions.
//!
//! Everything here is translation between the wire and [`PracticeService`];
//! no rule lives in this file.
//!
//! | Method | Path                                         | Permission               | Does |
//! |--------|----------------------------------------------|--------------------------|------|
//! | `GET`  | `/practice/scenarios/suggestions`            | `practice:dialogue:view` | A few things to practise. |
//! | `POST` | `/practice/sessions`                         | `practice:dialogue:view` | Starts a session. |
//! | `GET`  | `/practice/sessions/{id}`                    | `practice:dialogue:view` | The session, with the turn being played. |
//! | `POST` | `/practice/sessions/{id}/turns/{n}/attempts` | `practice:dialogue:view` | Chooses an option. |
//! | `POST` | `/practice/sessions/{id}/turns/{n}/hint`    | `practice:dialogue:view` | Takes the hint. |
//! | `POST` | `/practice/sessions/{id}/turns/{n}/reveal`  | `practice:dialogue:view` | Gives the turn up, and sees its answer. |
//! | `POST` | `/practice/sessions/{id}/abandon`           | `practice:dialogue:view` | Gives the session up. |
//! | `GET`  | `/practice/sessions/{id}/review`            | `practice:dialogue:view` | Every turn of a finished session. |
//!
//! Starting a session waits for the AI service, and for longer than any
//! other request may: its route is served apart, under a limit of its own
//! ([`crate::routes::build_router`]).
//!
//! A session is its player's alone. Asked for by anybody else, every one of
//! these answers 404; the interface document says so once for all.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::Method,
    response::Response,
};

use crate::{
    auth::extract::CurrentUser,
    error::{AppError, RefusalDetail},
    practice::{
        domain::{
            Attempt, AttemptView, HistoryItem, Played, PracticeSessionView, ReviewView,
            StartSession, Suggestion,
        },
        service::PracticeService,
    },
    response::{Api, ApiEnvelope},
    routes::Routes,
    state::AppState,
};

const VIEW: &str = "practice:dialogue:view";

/// The routes that answer as soon as their work is done. From the API
/// prefix; [`Routes`] applies the guard and writes the routes down as they
/// are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .guarded(
            Method::GET,
            "/practice/scenarios/suggestions",
            VIEW,
            suggestions,
        )
        .guarded(Method::GET, "/practice/history/{page}", VIEW, history)
        .guarded(Method::GET, "/practice/sessions/{id}", VIEW, one)
        .guarded(
            Method::POST,
            "/practice/sessions/{id}/turns/{n}/attempts",
            VIEW,
            attempt,
        )
        .guarded(
            Method::POST,
            "/practice/sessions/{id}/turns/{n}/hint",
            VIEW,
            hint,
        )
        .guarded(
            Method::POST,
            "/practice/sessions/{id}/turns/{n}/reveal",
            VIEW,
            reveal,
        )
        .guarded(
            Method::POST,
            "/practice/sessions/{id}/abandon",
            VIEW,
            abandon,
        )
        .guarded(Method::GET, "/practice/sessions/{id}/review", VIEW, review)
}

/// The one route that waits for a model: it gets a limit of its own where
/// the router is built.
pub fn patient_routes(state: Arc<AppState>) -> Routes {
    Routes::new(state).guarded(Method::POST, "/practice/sessions", VIEW, start)
}

#[utoipa::path(
    get,
    path = "/api/v1/practice/scenarios/suggestions",
    operation_id = "practice_suggestions",
    tag = "practice",
    summary = "可以练的几个场景",
    description = "一份写死的清单：标题，和它属于哪一类。玩家可以直接点一个，也可以自己写一个。",
    extensions(("x-required-permission" = json!(VIEW))),
    responses((status = OK, description = "场景的清单。", body = ApiEnvelope<Vec<Suggestion>>)),
)]
pub(crate) async fn suggestions(api: Api) -> Response {
    api.ok(PracticeService::suggestions())
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions",
    operation_id = "start_session",
    tag = "practice",
    summary = "开始一局",
    description = "等 AI 服务写完对话（4 到 8 轮）、画完两张图才回答，可能要两三分钟，所以这一个接口的时限比别的长（默认 200 秒）。\
        主题留空就是随机：由后端挑一个类别。演示内容（还没配置模型时）和模型写的一局形状一样，只是 `demo` 为 `true`。\
        没能开始时什么都不留：这一局不计入当天的局数。",
    request_body = StartSession,
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = CREATED, description = "这一局开始了，带着正在玩的第一轮和它的朗读。", body = ApiEnvelope<PracticeSessionView>),
        (status = UNPROCESSABLE_ENTITY, description = "这个主题暂时不支持（`TOPIC_NOT_SUPPORTED`）：换一个试试。", body = ApiEnvelope<RefusalDetail>),
        (status = TOO_MANY_REQUESTS, description = "今天的局数用完了（`PRACTICE_LIMIT_REACHED`）。`data.retry_after_secs` 说还要等多久，`Retry-After` 响应头是同一件事。", body = ApiEnvelope<RefusalDetail>),
        (status = SERVICE_UNAVAILABLE, description = "AI 服务没能写出这一局（`AI_UNAVAILABLE`）：没有配置好、模型太忙、或者模型写得不对。稍后再试。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn start(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Json(request): Json<StartSession>,
) -> Response {
    api.created(
        PracticeService::new(state)
            .start(user.user_id, request.topic, &request.difficulty)
            .await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/practice/sessions/{id}",
    operation_id = "get_session",
    tag = "practice",
    summary = "一局现在的样子",
    description = "进行中的一局带着正在玩的那一轮：对方说了什么、四个选项、它们的朗读，不含答案。\
        第一次取某一轮时，后端会补齐这一轮的 5 段朗读，最多等 10 秒；没等到的朗读是 `null`，下次再取可能就有了。\
        结束的一局带着总结。",
    params(("id" = String, Path, description = "这一局的编号")),
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "这一局。", body = ApiEnvelope<PracticeSessionView>),
        (status = NOT_FOUND, description = "没有这一局，或者它不是你的。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn one(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    api.result(PracticeService::new(state).get(&user, &id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/turns/{n}/attempts",
    operation_id = "attempt_turn",
    tag = "practice",
    summary = "选一个选项",
    description = "选对了，或者三次都选错了，这一轮就结束：应答的 `turn.result` 里有得分，`turn.options` 里每个选项都带着对错和原因，还有值得学的表达。\
        选错了而且还有机会，这一轮继续：`turn.attempts` 里多了这一个，页面把剩下的选项再给玩家选。\
        下一轮用 `GET /practice/sessions/{id}` 取。",
    params(
        ("id" = String, Path, description = "这一局的编号"),
        ("n" = i64, Path, description = "第几轮，从 1 数起。只能是正在玩的那一轮"),
    ),
    request_body = Attempt,
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "这一次选择的结果。", body = ApiEnvelope<AttemptView>),
        (status = CONFLICT, description = "这一局已经结束（`SESSION_FINISHED`）；这一轮不是正在玩的那一轮（`TURN_NOT_CURRENT`）；这个选项已经选过了（`OPTION_ALREADY_TRIED`）。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn attempt(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path((id, turn_no)): Path<(String, i64)>,
    Json(request): Json<Attempt>,
) -> Response {
    // Left out is told apart from the first option, and named like any other
    // bad input.
    let Some(choice) = request.choice else {
        return api.error(AppError::validation("choice", "请选择一个选项"));
    };
    api.result(
        PracticeService::new(state)
            .attempt(&user, &id, turn_no, choice)
            .await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/turns/{n}/hint",
    operation_id = "take_hint",
    tag = "practice",
    summary = "取这一轮的提示",
    description = "取过一次之后再取，得到的还是同一个提示，这一轮也只因此减一次分（结束的时候减 2）。",
    params(
        ("id" = String, Path, description = "这一局的编号"),
        ("n" = i64, Path, description = "第几轮，从 1 数起。只能是正在玩的那一轮"),
    ),
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "提示，在 `turn.hint` 里。", body = ApiEnvelope<Played>),
        (status = CONFLICT, description = "这一局已经结束（`SESSION_FINISHED`），或者这一轮不是正在玩的那一轮（`TURN_NOT_CURRENT`）。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn hint(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path((id, turn_no)): Path<(String, i64)>,
) -> Response {
    api.result(PracticeService::new(state).hint(&user, &id, turn_no).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/turns/{n}/reveal",
    operation_id = "reveal_turn",
    tag = "practice",
    summary = "看这一轮的答案",
    description = "这一轮到此结束，得 0 分。应答的 `turn` 里每个选项都带着对错和原因。",
    params(
        ("id" = String, Path, description = "这一局的编号"),
        ("n" = i64, Path, description = "第几轮，从 1 数起。只能是正在玩的那一轮"),
    ),
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "答案，在 `turn.options` 里：`correct` 为 `true` 的那一个。", body = ApiEnvelope<Played>),
        (status = CONFLICT, description = "这一局已经结束（`SESSION_FINISHED`），或者这一轮不是正在玩的那一轮（`TURN_NOT_CURRENT`）。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn reveal(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path((id, turn_no)): Path<(String, i64)>,
) -> Response {
    api.result(
        PracticeService::new(state)
            .reveal(&user, &id, turn_no)
            .await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/abandon",
    operation_id = "abandon_session",
    tag = "practice",
    summary = "放弃这一局",
    description = "这一局到此为止：已经得到的分留着，但没有总结。放弃之后可以回顾。",
    params(("id" = String, Path, description = "这一局的编号")),
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "这一局，已经是放弃的了。", body = ApiEnvelope<PracticeSessionView>),
        (status = CONFLICT, description = "这一局已经结束了（`SESSION_FINISHED`）。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn abandon(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    api.result(PracticeService::new(state).abandon(&user, &id).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/practice/sessions/{id}/review",
    operation_id = "review_session",
    tag = "practice",
    summary = "回顾一局",
    description = "只有结束的一局（打完的，或者放弃的）能看。\
        玩过的每一轮带着答案、你的作答和得分；没玩到的轮只有对方的话和选项，没有答案。",
    params(("id" = String, Path, description = "这一局的编号")),
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "这一局，和它的每一轮。", body = ApiEnvelope<ReviewView>),
        (status = CONFLICT, description = "这一局还没有结束（`SESSION_NOT_FINISHED`）。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn review(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    api.result(PracticeService::new(state).review(&user, &id).await)
}

#[utoipa::path(
 get, path="/api/v1/practice/history/{page}", operation_id="practice_history",tag="practice",
 summary="我的对话记录",description="按结束时间倒序，每页 20 局，第 21 条表示还有下一页。",
 params(("page" = u32, Path, description="从 1 开始的页码")),
 extensions(("x-required-permission" = json!(VIEW))),
 responses((status=OK,description="已结束的练习。",body=ApiEnvelope<Vec<HistoryItem>>)),
)]
pub(crate) async fn history(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(page): Path<u32>,
) -> Response {
    api.result(super::repository::history(&state.db, user.user_id, page).await)
}
