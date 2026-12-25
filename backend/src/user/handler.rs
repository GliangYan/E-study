//! The HTTP surface of user administration.
//!
//! Everything here is translation between the wire and [`UserService`]; no
//! rule lives in this file. The routes are nested under `/system`.
//!
//! | Method   | Path                          | Permission            | Does |
//! |----------|-------------------------------|-----------------------|------|
//! | `GET`    | `/system/users`               | `system:user:view`    | One page of users. |
//! | `POST`   | `/system/users`               | `system:user:create`  | Creates an account. |
//! | `GET`    | `/system/users/{id}`          | `system:user:view`    | One user. |
//! | `PUT`    | `/system/users/{id}`          | `system:user:update`  | Display name and email. |
//! | `PUT`    | `/system/users/{id}/roles`    | `system:user:update`  | The user's roles, all of them. |
//! | `DELETE` | `/system/users/{id}`          | `system:user:delete`  | Deletes the user. |
//! | `PUT`    | `/system/users/{id}/password` | `system:user:update`  | Sets a new password. |
//! | `PUT`    | `/system/users/{id}/status`   | `system:user:update`  | Switches the user on or off. |
//!
//! Every change is written down, and a creation carries a password: none of
//! the request types derives `Debug`.
//!
//! Each handler says what it is in the interface document; the refusals
//! every operation gives are added to all of them at once, in
//! [`crate::routes::docs`].

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::Method,
    response::Response,
};
use serde::{Deserialize, Deserializer};
use utoipa::ToSchema;

use crate::{
    auth::extract::CurrentUser,
    error::{AppError, RefusalDetail},
    response::{Api, ApiEnvelope},
    routes::{Routes, docs::Nothing},
    shared::pagination::{PageRequest, PageResponse, Paging},
    state::AppState,
    user::{
        domain::{UserFilter, UserStatus, UserView},
        service::UserService,
    },
};

const VIEW: &str = "system:user:view";
const UPDATE: &str = "system:user:update";

/// The routes, from the API prefix. [`Routes`] applies the guards and writes
/// the routes down as they are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .guarded(Method::GET, "/system/users", VIEW, list)
        .written(
            Method::POST,
            "/system/users",
            "system:user:create",
            "user",
            "create",
            create,
        )
        .guarded(Method::GET, "/system/users/{id}", VIEW, one)
        .written(
            Method::PUT,
            "/system/users/{id}",
            UPDATE,
            "user",
            "update",
            update,
        )
        .written(
            Method::DELETE,
            "/system/users/{id}",
            "system:user:delete",
            "user",
            "delete",
            remove,
        )
        .written(
            Method::PUT,
            "/system/users/{id}/roles",
            UPDATE,
            "user",
            "change_roles",
            set_roles,
        )
        .written(
            Method::PUT,
            "/system/users/{id}/password",
            UPDATE,
            "user",
            "reset_password",
            reset_password,
        )
        .written(
            Method::PUT,
            "/system/users/{id}/status",
            UPDATE,
            "user",
            "change_status",
            set_status,
        )
}

/// The query string of the list.
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct UserListQuery {
    /// 用户名的一部分，不分大小写。
    #[serde(default)]
    #[param(nullable, example = "ada")]
    username: Option<String>,
    /// `active`、`disabled` 或 `deleted`。不填：除了已删除的全部。
    #[serde(default)]
    #[param(nullable, example = "active")]
    status: Option<String>,
}

impl UserListQuery {
    fn into_filter(self) -> Result<UserFilter, AppError> {
        let status = match self.status.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(value) => Some(UserStatus::parse(value).ok_or_else(|| {
                AppError::validation("status", "状态只能是 active、disabled 或 deleted")
            })?),
        };
        Ok(UserFilter {
            username: self.username,
            status,
        })
    }
}

/// The body that creates a user.
#[derive(Deserialize, ToSchema)]
pub(crate) struct CreateUser {
    /// 和注册是同一套规则。
    #[schema(example = "ada_lovelace")]
    username: String,
    /// 这个账号一开始的密码。第一次登录必须改掉。
    #[schema(format = Password)]
    password: String,
    /// 不填就用用户名。
    #[serde(default)]
    #[schema(nullable)]
    display_name: Option<String>,
    #[serde(default)]
    #[schema(nullable)]
    email: Option<String>,
    /// 给哪些角色。空列表或者不填：没有角色。让某人成为超级管理员，自己得先是。
    #[serde(default)]
    #[schema(required = false, example = json!([3, 7]))]
    role_ids: Vec<i64>,
}

/// The body that changes what an administrator may change.
#[derive(Deserialize, ToSchema)]
pub(crate) struct UpdateUser {
    /// 不填或 `null`：拒绝，显示名不能没有。
    #[serde(default)]
    #[schema(nullable)]
    display_name: Option<String>,
    /// 不填：不变。`null` 或空串：没有邮箱了。
    #[serde(default, deserialize_with = "keep_or_clear")]
    #[schema(value_type = Option<String>, nullable)]
    email: Option<Option<String>>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct SetRoles {
    /// 之后用户恰好持有这些角色。
    #[schema(example = json!([3, 7]))]
    role_ids: Vec<i64>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct ResetPassword {
    /// 和注册是同一套规则。改完用户要重新登录，并被要求再改一次。
    #[schema(format = Password)]
    new_password: String,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct SetStatus {
    /// `active` 或 `disabled`。
    #[schema(example = "active")]
    status: String,
}

/// For a field where leaving it out and sending `null` mean different things.
fn keep_or_clear<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[utoipa::path(
    get,
    path = "/api/v1/system/users",
    operation_id = "list_users",
    tag = "user",
    summary = "一页用户",
    description = "最新的在前。数据范围为 SELF 的人只看得到自己一行。",
    params(Paging, UserListQuery),
    extensions(("x-required-permission" = json!(VIEW))),
    responses((status = OK, description = "一页用户。", body = ApiEnvelope<PageResponse<UserView>>)),
)]
pub(crate) async fn list(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    page: PageRequest,
    Query(query): Query<UserListQuery>,
) -> Response {
    let service = UserService::new(state);
    api.result(match query.into_filter() {
        Ok(filter) => service.list(&user, filter, &page).await,
        Err(error) => Err(error),
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/system/users/{id}",
    operation_id = "get_user",
    tag = "user",
    summary = "一个用户",
    description = "数据范围为 SELF 的人问起别人，得到的回答是没有人（404）。已经删除的用户，对谁都是不存在。",
    params(("id" = i64, Path, description = "用户的编号")),
    extensions(("x-required-permission" = json!(VIEW))),
    responses((status = OK, description = "这个用户。", body = ApiEnvelope<UserView>)),
)]
pub(crate) async fn one(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Response {
    api.result(UserService::new(state).get(&user, id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/system/users",
    operation_id = "create_user",
    tag = "user",
    summary = "建一个用户",
    description = "管理员建的账号一开始用的是给的密码，第一次登录必须改掉。",
    request_body = CreateUser,
    extensions(("x-required-permission" = json!("system:user:create"))),
    responses(
        (status = CREATED, description = "账号建好了。", body = ApiEnvelope<UserView>),
        (status = FORBIDDEN, description = "要把人提成超级管理员，自己得先是。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn create(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Json(request): Json<CreateUser>,
) -> Response {
    api.created(
        UserService::new(state)
            .create(
                &user,
                &request.username,
                &request.password,
                request.display_name.as_deref(),
                request.email.as_deref(),
                &request.role_ids,
            )
            .await,
    )
}

#[utoipa::path(
    put,
    path = "/api/v1/system/users/{id}",
    operation_id = "update_user",
    tag = "user",
    summary = "改显示名和邮箱",
    description = "显示名和邮箱。邮箱不填：不变；`null` 或空串：没有邮箱了。",
    params(("id" = i64, Path, description = "用户的编号")),
    request_body = UpdateUser,
    extensions(("x-required-permission" = json!(UPDATE))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<UserView>),
        (status = FORBIDDEN, description = "改超级管理员，自己得先是。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn update(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(request): Json<UpdateUser>,
) -> Response {
    let Some(display_name) = request.display_name.as_deref() else {
        return api.error(AppError::validation("display_name", "请提供显示名"));
    };
    let email = request.email.as_ref().map(|given| given.as_deref());
    api.result(
        UserService::new(state)
            .update(&user, id, display_name, email)
            .await,
    )
}

#[utoipa::path(
    put,
    path = "/api/v1/system/users/{id}/roles",
    operation_id = "set_user_roles",
    tag = "user",
    summary = "设置用户的角色",
    description = "之后用户恰好持有这些角色。下一个请求起生效，不用重新登录。",
    params(("id" = i64, Path, description = "用户的编号")),
    request_body = SetRoles,
    extensions(("x-required-permission" = json!(UPDATE))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<UserView>),
        (status = FORBIDDEN, description = "改超级管理员的角色，或把人提成超级管理员，自己得先是。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "不能摘掉最后一个启用的超级管理员的角色。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn set_roles(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(request): Json<SetRoles>,
) -> Response {
    api.result(
        UserService::new(state)
            .set_roles(&user, id, &request.role_ids)
            .await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/system/users/{id}",
    operation_id = "delete_user",
    tag = "user",
    summary = "删除用户",
    description = "软删除：账号停用、用户名释放出来可以再用、会话全部结束。这一行为了日志留着。",
    params(("id" = i64, Path, description = "用户的编号")),
    extensions(("x-required-permission" = json!("system:user:delete"))),
    responses(
        (status = OK, description = "删掉了。", body = ApiEnvelope<Nothing>),
        (status = FORBIDDEN, description = "删超级管理员，自己得先是。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "不能删自己、内置的管理员，或者最后一个启用的超级管理员。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn remove(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Response {
    api.result(UserService::new(state).delete(&user, id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/system/users/{id}/password",
    operation_id = "reset_user_password",
    tag = "user",
    summary = "重置用户的密码",
    description = "这个用户的会话全部结束，下次登录被要求再改一次密码。",
    params(("id" = i64, Path, description = "用户的编号")),
    request_body = ResetPassword,
    extensions(("x-required-permission" = json!(UPDATE))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<Nothing>),
        (status = FORBIDDEN, description = "改超级管理员，自己得先是。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn reset_password(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(request): Json<ResetPassword>,
) -> Response {
    api.result(
        UserService::new(state)
            .reset_password(&user, id, &request.new_password)
            .await,
    )
}

#[utoipa::path(
    put,
    path = "/api/v1/system/users/{id}/status",
    operation_id = "set_user_status",
    tag = "user",
    summary = "启用或停用用户",
    description = "停用时会话全部结束，之后登不进。",
    params(("id" = i64, Path, description = "用户的编号")),
    request_body = SetStatus,
    extensions(("x-required-permission" = json!(UPDATE))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<UserView>),
        (status = FORBIDDEN, description = "改超级管理员，自己得先是。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "不能停用自己，或者最后一个启用的超级管理员。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn set_status(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(request): Json<SetStatus>,
) -> Response {
    // Deleted is not a state anybody is put into from here.
    let Some(status) =
        UserStatus::parse(request.status.trim()).filter(|status| *status != UserStatus::Deleted)
    else {
        return api.error(AppError::validation(
            "status",
            "状态只能是 active 或 disabled",
        ));
    };
    api.result(UserService::new(state).set_status(&user, id, status).await)
}
