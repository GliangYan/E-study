//! The HTTP surface of the log queries.
//!
//! Everything here is translation between the wire and [`LogReader`]; no
//! rule lives in this file. The routes are nested under `/system`.
//!
//! | Method | Path                     | Permission        | Does |
//! |--------|--------------------------|-------------------|------|
//! | `GET`  | `/system/logs/login`     | `system:log:view` | One page of login attempts, latest first. |
//! | `GET`  | `/system/logs/operation` | `system:log:view` | One page of writes, latest first. |
//!
//! Both are narrowed by `username`, by `result` (`success` or `failure`) and
//! in time, by `from` and `to` as RFC 3339 moments, both ends counting. The
//! writes also by `module`. A filter left out narrows nothing.
//!
//! Each handler says what it is in the interface document; the refusals
//! every operation gives are added to all of them at once, in
//! [`crate::routes::docs`].

use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::Method,
    response::Response,
};
use serde::Deserialize;

use crate::{
    audit::{
        domain::{
            LoginFilter, LoginLogView, OperationFilter, OperationLogView, Outcome, TimeRange,
        },
        query::LogReader,
    },
    auth::extract::CurrentUser,
    error::AppResult,
    response::{Api, ApiEnvelope},
    routes::Routes,
    shared::pagination::{PageRequest, PageResponse, Paging},
    state::AppState,
};

/// The routes, from the API prefix. [`Routes`] applies the guards and writes
/// the routes down as they are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    const VIEW: &str = "system:log:view";
    Routes::new(state)
        .guarded(Method::GET, "/system/logs/login", VIEW, login_logs)
        .guarded(Method::GET, "/system/logs/operation", VIEW, operation_logs)
}

/// The query string of the list of logins.
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct LoginListQuery {
    /// 只看这个登录名。不填：谁都行。
    #[serde(default)]
    #[param(nullable, example = "ada_lovelace")]
    username: Option<String>,
    /// `success` 或 `failure`。
    #[serde(default)]
    #[param(nullable, example = "failure")]
    result: Option<String>,
    /// 从这一刻起，RFC 3339，这一刻本身也算。
    #[serde(default)]
    #[param(nullable, example = "2026-12-01T00:00:00+08:00")]
    from: Option<String>,
    /// 到这一刻为止，RFC 3339，这一刻本身也算。
    #[serde(default)]
    #[param(nullable, example = "2026-12-11T23:59:59+08:00")]
    to: Option<String>,
}

/// The query string of the list of writes: the same, and a module.
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct OperationListQuery {
    /// 只看这个登录名。不填：谁都行。
    #[serde(default)]
    #[param(nullable, example = "ada_lovelace")]
    username: Option<String>,
    /// 只看这个模块，比如 `user` 或 `role`。
    #[serde(default)]
    #[param(nullable, example = "role")]
    module: Option<String>,
    /// `success` 或 `failure`。
    #[serde(default)]
    #[param(nullable, example = "success")]
    result: Option<String>,
    /// 从这一刻起，RFC 3339，这一刻本身也算。
    #[serde(default)]
    #[param(nullable, example = "2026-12-01T00:00:00+08:00")]
    from: Option<String>,
    /// 到这一刻为止，RFC 3339，这一刻本身也算。
    #[serde(default)]
    #[param(nullable, example = "2026-12-11T23:59:59+08:00")]
    to: Option<String>,
}

impl LoginListQuery {
    fn filter(&self) -> AppResult<LoginFilter> {
        Ok(LoginFilter {
            username: said(&self.username),
            outcome: outcome(&self.result)?,
            time: TimeRange::parse(self.from.as_deref(), self.to.as_deref())?,
        })
    }
}

impl OperationListQuery {
    fn filter(&self) -> AppResult<OperationFilter> {
        Ok(OperationFilter {
            username: said(&self.username),
            module: said(&self.module),
            outcome: outcome(&self.result)?,
            time: TimeRange::parse(self.from.as_deref(), self.to.as_deref())?,
        })
    }
}

/// A value that says nothing is the same as none.
fn said(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn outcome(result: &Option<String>) -> AppResult<Option<Outcome>> {
    Outcome::parse(result.as_deref())
}

#[utoipa::path(
    get,
    path = "/api/v1/system/logs/login",
    operation_id = "login_logs",
    tag = "log",
    summary = "一页登录日志",
    description = "最新的在前：登录成功的、失败的，包括还没对上账号的失败。数据范围为 SELF 的人只看得到自己用户名下的。",
    params(Paging, LoginListQuery),
    extensions(("x-required-permission" = json!("system:log:view"))),
    responses(
        (status = OK, description = "一页登录记录。", body = ApiEnvelope<PageResponse<LoginLogView>>),
    ),
)]
pub(crate) async fn login_logs(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    page: PageRequest,
    Query(query): Query<LoginListQuery>,
) -> Response {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => return api.error(error),
    };
    api.result(
        LogReader::new(&state)
            .login_logs(&user, filter, &page)
            .await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/system/logs/operation",
    operation_id = "operation_logs",
    tag = "log",
    summary = "一页操作日志",
    description = "最新的先行：每一次管理操作，成功的和失败的。参数里的密码都换成了 `***`。数据范围为 SELF 的人只看得到自己的。",
    params(Paging, OperationListQuery),
    extensions(("x-required-permission" = json!("system:log:view"))),
    responses(
        (status = OK, description = "一页操作记录。", body = ApiEnvelope<PageResponse<OperationLogView>>),
    ),
)]
pub(crate) async fn operation_logs(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    page: PageRequest,
    Query(query): Query<OperationListQuery>,
) -> Response {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => return api.error(error),
    };
    api.result(
        LogReader::new(&state)
            .operation_logs(&user, filter, &page)
            .await,
    )
}
