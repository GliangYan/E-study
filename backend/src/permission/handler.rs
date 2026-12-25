//! The HTTP surface of permission administration.
//!
//! Everything here is translation between the wire and [`PermissionAdmin`];
//! no rule lives in this file. The routes are nested under `/system`.
//!
//! | Method   | Path                       | Permission                  | Does |
//! |----------|----------------------------|-----------------------------|------|
//! | `GET`    | `/system/permissions`      | `system:permission:view`    | The whole tree. |
//! | `POST`   | `/system/permissions`      | `system:permission:create`  | Creates a permission. |
//! | `PUT`    | `/system/permissions/{id}` | `system:permission:update`  | Name, route, place in the tree, on or off. |
//! | `DELETE` | `/system/permissions/{id}` | `system:permission:delete`  | Deletes the permission. |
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
use serde::{Deserialize, Deserializer};
use utoipa::ToSchema;

use crate::{
    error::{AppError, RefusalDetail},
    permission::{
        domain::{PermissionKind, PermissionNode},
        manage::{PermissionAdmin, PermissionForm},
    },
    response::{Api, ApiEnvelope},
    routes::{Routes, docs::Nothing},
    state::AppState,
};

const VIEW: &str = "system:permission:view";

/// The routes, from the API prefix. [`Routes`] applies the guards and writes
/// the routes down as they are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .guarded(Method::GET, "/system/permissions", VIEW, tree)
        .written(
            Method::POST,
            "/system/permissions",
            "system:permission:create",
            "permission",
            "create",
            create,
        )
        .written(
            Method::PUT,
            "/system/permissions/{id}",
            "system:permission:update",
            "permission",
            "update",
            update,
        )
        .written(
            Method::DELETE,
            "/system/permissions/{id}",
            "system:permission:delete",
            "permission",
            "delete",
            remove,
        )
}

// The request bodies.

/// The body that creates a permission.
#[derive(Deserialize, ToSchema)]
pub(crate) struct CreatePermission {
    /// 不填：根节点。填了就必须存在。
    #[serde(default)]
    #[schema(nullable)]
    parent_id: Option<i64>,
    /// 1 到 32 个字符。
    #[schema(example = "用户管理")]
    name: String,
    /// `模块:资源:动作`，各段以小写字母开头，总长不超过 64。建好以后不能改。
    #[schema(example = "system:user:view")]
    code: String,
    /// `menu`、`button` 或 `api`。
    #[schema(example = "menu")]
    kind: String,
    /// 只有菜单有：页面的路径，以 `/` 开头，最多 128 个字符。按钮和接口留空。
    #[serde(default)]
    #[schema(required = false, example = "/system/users")]
    path: String,
    /// 菜单的图标名，最多 32 个字符。不填：没有。
    #[serde(default)]
    #[schema(nullable)]
    icon: Option<String>,
    /// 同一个上级下面的顺序，小的在前。不填：0。
    #[serde(default)]
    #[schema(required = false)]
    sort_order: i32,
}

/// The whole of the permission as it is to be from now on; what the request
/// leaves out is cleared, except where it sits. Its code and what it stands
/// for are not among what changes.
#[derive(Deserialize, ToSchema)]
pub(crate) struct UpdatePermission {
    /// 不填：留在原处。`null`：变成根节点。填了就必须存在，并且不能是它自己或它的下级。
    #[serde(default, deserialize_with = "keep_or_clear")]
    #[schema(value_type = Option<i64>, nullable)]
    parent_id: Option<Option<i64>>,
    #[schema(example = "用户管理")]
    name: String,
    #[serde(default)]
    #[schema(required = false, example = "/system/users")]
    path: String,
    #[serde(default)]
    #[schema(nullable)]
    icon: Option<String>,
    #[serde(default)]
    #[schema(required = false)]
    sort_order: i32,
    /// 不填：启用。守卫着管理接口本身的权限不能停用。
    #[serde(default = "switched_on")]
    #[schema(required = false)]
    enabled: bool,
}

/// For a field where leaving it out and sending `null` mean different things.
fn keep_or_clear<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn switched_on() -> bool {
    true
}

fn kind_of(value: &str) -> Result<PermissionKind, AppError> {
    PermissionKind::parse(value.trim())
        .ok_or_else(|| AppError::validation("kind", "类型只能是 menu、button 或 api"))
}

#[utoipa::path(
    get,
    path = "/api/v1/system/permissions",
    operation_id = "permission_tree",
    tag = "permission",
    summary = "整棵权限树",
    description = "不分页。停用的也在里面，否则没人能把它重新打开。",
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "根节点，每个带着它的下级。", body = ApiEnvelope<Vec<PermissionNode>>),
    ),
)]
pub(crate) async fn tree(api: Api, State(state): State<Arc<AppState>>) -> Response {
    api.result(PermissionAdmin::new(state).tree().await)
}

#[utoipa::path(
    post,
    path = "/api/v1/system/permissions",
    operation_id = "create_permission",
    tag = "permission",
    summary = "建一个权限",
    description = "权限码建好以后不能改，已经被用过的不能再用。",
    request_body = CreatePermission,
    extensions(("x-required-permission" = json!("system:permission:create"))),
    responses(
        (status = CREATED, description = "权限建好了。", body = ApiEnvelope<PermissionNode>),
    ),
)]
pub(crate) async fn create(
    api: Api,
    State(state): State<Arc<AppState>>,
    Json(request): Json<CreatePermission>,
) -> Response {
    let kind = match kind_of(&request.kind) {
        Ok(kind) => kind,
        Err(error) => return api.error(error),
    };
    let form = PermissionForm {
        name: &request.name,
        path: &request.path,
        icon: request.icon.as_deref(),
        sort_order: request.sort_order,
    };
    api.created(
        PermissionAdmin::new(state)
            .create(request.parent_id, &request.code, kind, form)
            .await,
    )
}

#[utoipa::path(
    put,
    path = "/api/v1/system/permissions/{id}",
    operation_id = "update_permission",
    tag = "permission",
    summary = "改一个权限",
    description = "名称、路由、图标、位置、启用与否；留在请求外面的都被清掉，位置除外。权限码不能改。",
    params(("id" = i64, Path, description = "权限的编号")),
    request_body = UpdatePermission,
    extensions(("x-required-permission" = json!("system:permission:update"))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<PermissionNode>),
        (status = CONFLICT, description = "这个权限守卫着管理接口本身，不能停用。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn update(
    api: Api,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(request): Json<UpdatePermission>,
) -> Response {
    let form = PermissionForm {
        name: &request.name,
        path: &request.path,
        icon: request.icon.as_deref(),
        sort_order: request.sort_order,
    };
    api.result(
        PermissionAdmin::new(state)
            .update(id, request.parent_id, form, request.enabled)
            .await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/system/permissions/{id}",
    operation_id = "delete_permission",
    tag = "permission",
    summary = "删除权限",
    description = "还有下级、或者有角色在用的权限不能删，先处理它们。守卫着管理接口本身的权限也不能删：删了它，除了超级管理员谁也管不了任何东西。",
    params(("id" = i64, Path, description = "权限的编号")),
    extensions(("x-required-permission" = json!("system:permission:delete"))),
    responses(
        (status = OK, description = "删掉了。", body = ApiEnvelope<Nothing>),
        (status = CONFLICT, description = "它守卫着管理接口本身；它还有下级；有角色在使用它。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn remove(
    api: Api,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Response {
    api.result(PermissionAdmin::new(state).delete(id).await)
}
