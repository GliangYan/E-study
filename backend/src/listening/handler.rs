use super::{domain::*, service};
use crate::{
    auth::extract::CurrentUser,
    response::{Api, ApiEnvelope},
    routes::Routes,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::Method,
    response::Response,
};
use std::sync::Arc;

const VIEW: &str = crate::permission::seed::PRACTICE_LISTENING;

pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .guarded(Method::GET, "/listening", VIEW, home)
        .guarded(Method::POST, "/listening/sessions", VIEW, start)
        .guarded(Method::GET, "/listening/sessions/{id}", VIEW, one)
        .guarded(Method::POST, "/listening/sessions/{id}", VIEW, advance)
}

#[utoipa::path(
    get,
    path="/api/v1/listening",
    operation_id="listening_home",
    description="返回当前用户每局练习的进度和得分。",
    tag="listening",
    summary="我的听力记录",
    extensions(("x-required-permission"=json!(VIEW))),
    responses((status=OK, description="我的情景听力", body=ApiEnvelope<ListeningHome>))
)]
pub(crate) async fn home(api: Api, user: CurrentUser, State(s): State<Arc<AppState>>) -> Response {
    api.result(super::repository::home(&s.db, user.user_id).await)
}

#[utoipa::path(
    post,
    path="/api/v1/listening/sessions",
    operation_id="listening_start",
    description="根据个人历史记录创建错项复习。",
    tag="listening",
    summary="复习听力错项",
    request_body=ListeningStart,
    extensions(("x-required-permission"=json!(VIEW))),
    responses((status=CREATED, description="首项", body=ApiEnvelope<ListeningSession>))
)]
pub(crate) async fn start(
    api: Api,
    user: CurrentUser,
    State(s): State<Arc<AppState>>,
    Json(r): Json<ListeningStart>,
) -> Response {
    api.created(service::review(&s.db, user.user_id, r).await)
}

#[utoipa::path(
    get,
    path="/api/v1/listening/sessions/{id}",
    operation_id="listening_one",
    description="只返回当前项目和本人已作答的明细。",
    tag="listening",
    summary="恢复个人听力进度",
    params(("id"=String, Path, description="练习编号")),
    extensions(("x-required-permission"=json!(VIEW))),
    responses((status=OK, description="当前进度", body=ApiEnvelope<ListeningSession>))
)]
pub(crate) async fn one(
    api: Api,
    user: CurrentUser,
    State(s): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    api.result(service::session(&s.db, user.user_id, &id, None).await)
}

#[utoipa::path(
    post,
    path="/api/v1/listening/sessions/{id}",
    operation_id="listening_advance",
    description="按步骤和会话版本串行处理，重复提交返回最新进度。",
    tag="listening",
    summary="确认听完、提交选择或进入下一项",
    params(("id"=String, Path, description="练习编号")),
    request_body=ListeningMove,
    extensions(("x-required-permission"=json!(VIEW))),
    responses((status=OK, description="提交后的进度，版本过期则返回最新进度", body=ApiEnvelope<ListeningSession>))
)]
pub(crate) async fn advance(
    api: Api,
    user: CurrentUser,
    State(s): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(m): Json<ListeningMove>,
) -> Response {
    api.result(service::session(&s.db, user.user_id, &id, Some(m)).await)
}

pub fn patient_routes(state: Arc<AppState>) -> Routes {
    Routes::new(state).guarded(Method::POST, "/listening/generate", VIEW, generate)
}

#[utoipa::path(
    post,path="/api/v1/listening/generate",operation_id="listening_generate",
    description="根据我的角色随机生成六段单人语音，全部缓存后创建练习。",
    tag="listening",summary="随机生成一局听力",request_body=ListeningBrief,
    extensions(("x-required-permission"=json!(VIEW))),
    responses((status=CREATED,description="首项",body=ApiEnvelope<ListeningSession>))
)]
pub(crate) async fn generate(
    api: Api,
    user: CurrentUser,
    State(s): State<Arc<AppState>>,
    Json(r): Json<ListeningBrief>,
) -> Response {
    api.created(super::generate::start(&s, user.user_id, r).await)
}
