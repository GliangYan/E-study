//! Keeping the catalogue of permissions: what there is to be granted.
//!
//! The rules are about what would break the guards on the routes:
//!
//! - A code never changes, and neither does what it stands for: a route is
//!   guarded by a code, not by a row.
//! - A page has a route; a button and a bare endpoint have none.
//! - Nothing is its own ancestor.
//! - What this build guards its own routes with ([`guards_this_build`]) is
//!   never deleted and never switched off: without it nobody but the super
//!   administrator could administer anything again.
//! - A permission that has children, or that a role is linked to, is not
//!   deleted from under them.

use std::sync::Arc;

use crate::{
    error::{AppError, AppResult},
    permission::{
        domain::{
            CODE_MAX_LEN, ICON_MAX_LEN, NAME_MAX_LEN, NewPermission, PATH_MAX_LEN, Permission,
            PermissionKind, PermissionNode, full_tree, guards_this_build, is_valid_permission_code,
        },
        repository as permission,
        service::PermissionService,
    },
    state::AppState,
};

pub struct PermissionAdmin {
    state: Arc<AppState>,
    permissions: PermissionService,
}

/// A permission as whoever creates or changes one describes it. Not its code,
/// which is decided once, nor what it stands for.
#[derive(Debug, Clone)]
pub struct PermissionForm<'a> {
    pub name: &'a str,
    /// Only a page has one; empty for a button or an endpoint.
    pub path: &'a str,
    /// Left out: none.
    pub icon: Option<&'a str>,
    pub sort_order: i32,
}

impl PermissionAdmin {
    pub fn new(state: Arc<AppState>) -> Self {
        Self {
            permissions: PermissionService::from_state(&state),
            state,
        }
    }

    /// The whole tree, switched off included.
    pub async fn tree(&self) -> AppResult<Vec<PermissionNode>> {
        Ok(full_tree(&permission::all(&self.state.db).await?))
    }

    pub async fn create(
        &self,
        parent_id: Option<i64>,
        code: &str,
        kind: PermissionKind,
        form: PermissionForm<'_>,
    ) -> AppResult<PermissionNode> {
        let code = code.trim();
        if !is_valid_permission_code(code) {
            return Err(AppError::validation(
                "code",
                format!(
                    "权限码的格式是 模块:资源:动作，各段以小写字母开头，总长不超过 {CODE_MAX_LEN}"
                ),
            ));
        }
        let Shaped { name, path, icon } = shaped(&form, kind)?;
        if let Some(parent) = parent_id
            && permission::find_by_id(&self.state.db, parent)
                .await?
                .is_none()
        {
            return Err(AppError::validation("parent_id", "上级权限不存在"));
        }
        let new = NewPermission {
            parent_id,
            name: &name,
            code,
            kind,
            path: &path,
            icon: &icon,
            sort_order: form.sort_order,
        };

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        let id = match permission::insert(&mut tx, &new).await {
            Ok(id) => id,
            Err(error) if crate::infra::db::is_unique_violation(&error) => {
                return Err(AppError::validation("code", "这个权限码已被使用"));
            }
            Err(error) => return Err(AppError::upstream(error)),
        };
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        self.node(id).await
    }

    /// Change where the permission sits, what it is called, whether it is
    /// on. Not its code, and not what it stands for. Everything in `form`
    /// replaces what was there: what the request leaves out is cleared.
    ///
    /// `parent` says whether it moves: `None` leaves it where it is.
    pub async fn update(
        &self,
        id: i64,
        parent: Option<Option<i64>>,
        form: PermissionForm<'_>,
        enabled: bool,
    ) -> AppResult<PermissionNode> {
        let found = permission::find_by_id(&self.state.db, id)
            .await?
            .ok_or_else(|| AppError::not_found("权限不存在"))?;
        if !enabled && guards_this_build(&found.code) {
            return Err(AppError::conflict("这个权限守卫着管理接口本身，不能停用"));
        }
        let Shaped { name, path, icon } = shaped(&form, found.kind)?;
        let parent_id = match parent {
            None => found.parent_id,
            Some(None) => None,
            Some(Some(parent)) => {
                if permission::find_by_id(&self.state.db, parent)
                    .await?
                    .is_none()
                {
                    return Err(AppError::validation("parent_id", "上级权限不存在"));
                }
                if self.would_circle(id, parent).await? {
                    return Err(AppError::validation(
                        "parent_id",
                        "不能把它放到它自己或它的下级下面",
                    ));
                }
                Some(parent)
            }
        };

        let changed = Permission {
            parent_id,
            name,
            path,
            icon,
            sort_order: form.sort_order,
            enabled,
            ..found
        };
        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        permission::update(&mut tx, &changed)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        self.node(id).await
    }

    pub async fn delete(&self, id: i64) -> AppResult<()> {
        let found = permission::find_by_id(&self.state.db, id)
            .await?
            .ok_or_else(|| AppError::not_found("权限不存在"))?;
        if guards_this_build(&found.code) {
            return Err(AppError::conflict("这个权限守卫着管理接口本身，不能删除"));
        }
        let children = permission::children(&self.state.db, id).await?;
        if children > 0 {
            return Err(AppError::conflict(format!(
                "它还有 {children} 个下级权限，先删除或移走它们"
            )));
        }
        let using = permission::roles_using(&self.state.db, id).await?;
        if using > 0 {
            return Err(AppError::conflict(format!(
                "有 {using} 个角色在使用这个权限，先取消授予"
            )));
        }

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        permission::delete(&mut tx, id)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        Ok(())
    }

    /// Whether `id` put under `parent` would be its own ancestor: walk up
    /// from the parent, and see whether the permission is on the way.
    async fn would_circle(&self, id: i64, parent: i64) -> AppResult<bool> {
        let all = permission::all(&self.state.db).await?;
        let mut cursor = Some(parent);
        while let Some(current) = cursor {
            if current == id {
                return Ok(true);
            }
            cursor = all
                .iter()
                .find(|permission| permission.id == current)
                .and_then(|permission| permission.parent_id);
        }
        Ok(false)
    }

    /// One permission as it stands in the tree, children and all.
    async fn node(&self, id: i64) -> AppResult<PermissionNode> {
        fn within(nodes: &[PermissionNode], id: i64) -> Option<PermissionNode> {
            nodes.iter().find_map(|node| {
                if node.id == id {
                    Some(node.clone())
                } else {
                    within(&node.children, id)
                }
            })
        }
        let tree = self.tree().await?;
        within(&tree, id).ok_or_else(|| AppError::not_found("权限不存在"))
    }
}

/// A form checked and trimmed, ready to be written to the row.
struct Shaped {
    name: String,
    path: String,
    icon: String,
}

/// What every permission has to satisfy, whatever route brought it.
fn shaped(form: &PermissionForm<'_>, kind: PermissionKind) -> AppResult<Shaped> {
    let name = form.name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX_LEN {
        return Err(AppError::validation(
            "name",
            format!("名称须为 1 到 {NAME_MAX_LEN} 个字符"),
        ));
    }
    let path = form.path.trim();
    let icon = form.icon.unwrap_or_default().trim();
    if icon.chars().count() > ICON_MAX_LEN {
        return Err(AppError::validation(
            "icon",
            format!("图标名不能超过 {ICON_MAX_LEN} 个字符"),
        ));
    }
    if kind != PermissionKind::Menu {
        if !path.is_empty() {
            return Err(AppError::validation(
                "path",
                "只有菜单才有路由，按钮和接口没有",
            ));
        }
        return Ok(Shaped {
            name: name.to_owned(),
            path: String::new(),
            icon: String::new(),
        });
    }
    if !path.starts_with('/') {
        return Err(AppError::validation("path", "菜单的路由须以 / 开头"));
    }
    if path.chars().count() > PATH_MAX_LEN {
        return Err(AppError::validation(
            "path",
            format!("路由不能超过 {PATH_MAX_LEN} 个字符"),
        ));
    }
    Ok(Shaped {
        name: name.to_owned(),
        path: path.to_owned(),
        icon: icon.to_owned(),
    })
}
