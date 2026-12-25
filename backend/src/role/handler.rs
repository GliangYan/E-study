//! The HTTP surface of role administration.
//!
//! Everything here is translation between the wire and [`RoleService`]; no
//! rule lives in this file. The routes are nested under `/system`.
//!
//! | Method   | Path                              | Permission            | Does |
//! |----------|-----------------------------------|-----------------------|------|
//! | `GET`    | `/system/roles`                   | `system:role:view`    | Every role, with what it grants. |
//! | `POST`   | `/system/roles`                   | `system:role:create`  | Creates a role. |
//! | `GET`    | `/system/roles/{id}`              | `system:role:view`    | One role. |
//! | `PUT`    | `/system/roles/{id}`              | `system:role:update`  | Name, description, data scope, on or off. |
//! | `PUT`    | `/system/roles/{id}/permissions`  | `system:role:update`  | What the role grants, all of it. |
//! | `DELETE` | `/system/roles/{id}`              | `system:role:delete`  | Deletes the role. |
//!
//! Each handler says what it is in the interface document; the refusals
//! every operation gives are added to all of them at once, in
//! [`crate::routes::docs`].

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::Method,
    response::Response,
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    auth::extract::CurrentUser,
    error::{AppError, RefusalDetail},
    response::{Api, ApiEnvelope},
    role::{
        domain::{DataScope, RoleView},
        service::RoleService,
    },
    routes::{Routes, docs::Nothing},
    state::AppState,
};

const VIEW: &str = "system:role:view";
const UPDATE: &str = "system:role:update";

/// The routes, from the API prefix. [`Routes`] applies the guards and writes
/// the routes down as they are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .guarded(Method::GET, "/system/roles", VIEW, list)
        .written(
            Method::POST,
            "/system/roles",
            "system:role:create",
            "role",
            "create",
            create,
        )
        .guarded(Method::GET, "/system/roles/{id}", VIEW, one)
        .written(
            Method::PUT,
            "/system/roles/{id}",
            UPDATE,
            "role",
            "update",
            update,
        )
        .written(
            Method::PUT,
            "/system/roles/{id}/permissions",
            UPDATE,
            "role",
            "set_permissions",
            set_permissions,
        )
        .written(
            Method::DELETE,
            "/system/roles/{id}",
            "system:role:delete",
            "role",
            "delete",
            remove,
        )
}

// The request bodies.

/// The body that creates a role.
#[derive(Deserialize, ToSchema)]
pub(crate) struct CreateRole {
    /// 1 到 32 个字符。
    #[schema(example = "内容运营")]
    name: String,
    /// 3 到 32 位，以小写字母开头，只含小写字母、数字和下划线。建好以后不能改。
    #[schema(example = "content_operator")]
    code: String,
    /// 最多 255 个字符。不填：没有。
    #[serde(default)]
    #[schema(required = false, example = "管理题库和剧情")]
    description: String,
    /// `ALL` 或 `SELF`。不填是 `SELF`：新角色看不到没告诉它的东西。
    #[serde(default = "own_scope")]
    #[schema(required = false, example = "SELF")]
    data_scope: String,
    /// 这个角色授予的权限，每一条都要存在并且是启用的。空列表或不填：没有权限。
    #[serde(default)]
    #[schema(required = false, example = json!(["system:user:view"]))]
    permission_codes: Vec<String>,
}

/// `SELF` when left out: a new role sees nothing it is not told to.
fn own_scope() -> String {
    DataScope::SelfOnly.as_str().to_owned()
}

/// The body that changes a role. Its code is not among what changes.
#[derive(Deserialize, ToSchema)]
pub(crate) struct UpdateRole {
    #[schema(example = "内容运营")]
    name: String,
    /// 最多 255 个字符。不填：没有。
    #[serde(default)]
    #[schema(required = false, example = "管理题库和剧情")]
    description: String,
    /// `ALL` 或 `SELF`。超级管理员的数据范围不能改。
    #[schema(example = "SELF")]
    data_scope: String,
    /// 内置的角色不能停用。
    enabled: bool,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct SetPermissions {
    /// 之后这个角色恰好授予这些权限。超级管理员拥有全部权限，不在这里分配。
    #[schema(example = json!(["system:user:view"]))]
    permission_codes: Vec<String>,
}

/// The scope asked for, or the field it was wrong in.
fn scope_of(value: &str) -> Result<DataScope, AppError> {
    DataScope::parse(value.trim())
        .ok_or_else(|| AppError::validation("data_scope", "数据范围只能是 ALL 或 SELF"))
}

fn codes_of(request: &SetPermissions) -> Vec<&str> {
    request
        .permission_codes
        .iter()
        .map(String::as_str)
        .collect()
}

#[utoipa::path(
    get,
    path = "/api/v1/system/roles",
    operation_id = "list_roles",
    tag = "role",
    summary = "全部角色",
    description = "不分页：角色不多。每个角色带上它此刻授予的权限。",
    extensions(("x-required-permission" = json!(VIEW))),
    responses((status = OK, description = "全部角色。", body = ApiEnvelope<Vec<RoleView>>)),
)]
pub(crate) async fn list(api: Api, State(state): State<Arc<AppState>>) -> Response {
    api.result(RoleService::new(state).list().await)
}

#[utoipa::path(
    get,
    path = "/api/v1/system/roles/{id}",
    operation_id = "get_role",
    tag = "role",
    summary = "一个角色",
    description = "带着它此刻授予的权限。",
    params(("id" = i64, Path, description = "角色的编号")),
    extensions(("x-required-permission" = json!(VIEW))),
    responses((status = OK, description = "这个角色。", body = ApiEnvelope<RoleView>)),
)]
pub(crate) async fn one(
    api: Api,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Response {
    api.result(RoleService::new(state).get(id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/system/roles",
    operation_id = "create_role",
    tag = "role",
    summary = "建一个角色",
    description = "角色码建好以后不能改，已经被用过的不能再用。",
    request_body = CreateRole,
    extensions(("x-required-permission" = json!("system:role:create"))),
    responses((status = CREATED, description = "角色建好了。", body = ApiEnvelope<RoleView>)),
)]
pub(crate) async fn create(
    api: Api,
    State(state): State<Arc<AppState>>,
    Json(request): Json<CreateRole>,
) -> Response {
    let scope = match scope_of(&request.data_scope) {
        Ok(scope) => scope,
        Err(error) => return api.error(error),
    };
    let codes = request
        .permission_codes
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    api.created(
        RoleService::new(state)
            .create(
                &request.name,
                &request.code,
                &request.description,
                scope,
                &codes,
            )
            .await,
    )
}

#[utoipa::path(
    put,
    path = "/api/v1/system/roles/{id}",
    operation_id = "update_role",
    tag = "role",
    summary = "改一个角色",
    description = "名称、说明、数据范围、启用与否。角色码不在这里改。",
    params(("id" = i64, Path, description = "角色的编号")),
    request_body = UpdateRole,
    extensions(("x-required-permission" = json!(UPDATE))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<RoleView>),
        (status = FORBIDDEN, description = "内置的角色只有超级管理员能改。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "内置的角色不能停用；超级管理员的数据范围不能改。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn update(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(request): Json<UpdateRole>,
) -> Response {
    let scope = match scope_of(&request.data_scope) {
        Ok(scope) => scope,
        Err(error) => return api.error(error),
    };
    api.result(
        RoleService::new(state)
            .update(
                &user,
                id,
                &request.name,
                &request.description,
                scope,
                request.enabled,
            )
            .await,
    )
}

#[utoipa::path(
    put,
    path = "/api/v1/system/roles/{id}/permissions",
    operation_id = "set_role_permissions",
    tag = "role",
    summary = "设置角色的权限",
    description = "之后这个角色恰好授予这些权限。持有它的用户下一个请求起生效，不用重新登录。",
    params(("id" = i64, Path, description = "角色的编号")),
    request_body = SetPermissions,
    extensions(("x-required-permission" = json!(UPDATE))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<RoleView>),
        (status = FORBIDDEN, description = "内置的角色只有超级管理员能改。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "超级管理员拥有全部权限，不需要分配。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn set_permissions(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(request): Json<SetPermissions>,
) -> Response {
    api.result(
        RoleService::new(state)
            .set_permissions(&user, id, &codes_of(&request))
            .await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/system/roles/{id}",
    operation_id = "delete_role",
    tag = "role",
    summary = "删除角色",
    description = "内置的角色不能删；还有用户持有的角色不能删，先取消分配。",
    params(("id" = i64, Path, description = "角色的编号")),
    extensions(("x-required-permission" = json!("system:role:delete"))),
    responses(
        (status = OK, description = "删掉了。", body = ApiEnvelope<Nothing>),
        (status = FORBIDDEN, description = "内置的角色只有超级管理员能改。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "内置的角色不能删；还有用户持有这个角色，先取消分配。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn remove(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Response {
    api.result(RoleService::new(state).delete(&user, id).await)
}
