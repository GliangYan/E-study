//! The HTTP surface of online sessions.
//!
//! Everything here is translation between the wire and [`OnlineService`]; no
//! rule lives in this file. The routes are nested under `/system`.
//!
//! | Method   | Path                            | Permission            | Does |
//! |----------|---------------------------------|-----------------------|------|
//! | `GET`    | `/system/online/sessions`       | `system:online:view`  | One page of live sessions, newest first; `?username=` for one user's. |
//! | `DELETE` | `/system/online/sessions/{id}`  | `system:online:logout`| Ends the session. |
//!
//! Each handler says what it is in the interface document; the refusals
//! every operation gives are added to all of them at once, in
//! [`crate::routes::docs`].

use std::sync::Arc;

use axum::{
    extract::{Extension, Path, Query, State},
    http::Method,
    response::Response,
};
use serde::Deserialize;

use crate::{
    audit::middleware::Subject,
    auth::{extract::CurrentUser, session::is_session_id},
    error::RefusalDetail,
    online::{
        domain::{Ended, SessionView},
        service::OnlineService,
    },
    response::{Api, ApiEnvelope},
    routes::Routes,
    shared::pagination::{PageRequest, PageResponse, Paging},
    state::AppState,
};

/// The routes, from the API prefix. [`Routes`] applies the guards and writes
/// the routes down as they are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .guarded(
            Method::GET,
            "/system/online/sessions",
            "system:online:view",
            list,
        )
        .written(
            Method::DELETE,
            "/system/online/sessions/{id}",
            "system:online:logout",
            "online",
            "force_logout",
            end,
        )
}

/// The query string of the list.
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct ListQuery {
    /// 只看这个用户的，登录名，不分大小写。不填：看得到的所有人的。
    #[serde(default)]
    #[param(nullable, example = "ada_lovelace")]
    username: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/system/online/sessions",
    operation_id = "list_sessions",
    tag = "online",
    summary = "一页在线会话",
    description = "最新的在前。数据范围为 SELF 的人只看得到自己的。",
    params(Paging, ListQuery),
    extensions(("x-required-permission" = json!("system:online:view"))),
    responses(
        (status = OK, description = "一页会话。", body = ApiEnvelope<PageResponse<SessionView>>),
    ),
)]
pub(crate) async fn list(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    page: PageRequest,
    Query(query): Query<ListQuery>,
) -> Response {
    api.result(
        OnlineService::new(state)
            .list(&user, query.username.as_deref(), &page)
            .await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/system/online/sessions/{id}",
    operation_id = "end_session",
    tag = "online",
    summary = "把一个会话下线",
    description = "那个浏览器手里的访问令牌立刻不能用，刷新 Cookie 也续不了。下线的是当前这个会话时，自己也被请了出去。",
    params(("id" = String, Path, description = "会话的编号")),
    extensions(("x-required-permission" = json!("system:online:logout"))),
    responses(
        (status = OK, description = "下线了。", body = ApiEnvelope<Ended>),
        (status = FORBIDDEN, description = "只有超级管理员能结束超级管理员的会话。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn end(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Extension(subject): Extension<Subject>,
) -> Response {
    // Named before anything else, so that a request that comes to nothing
    // is written down too, against what it asked for. Only a well-formed id
    // is worth naming: anything else is not a session and is not put in the
    // record.
    if is_session_id(&id) {
        subject.name(format!("session:{id}"));
    }
    api.result(OnlineService::new(state).force_logout(&user, &id).await)
}
