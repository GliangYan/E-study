//! Role administration.
//!
//! The rules are about the built-in roles, and they come from the code
//! relying on them:
//!
//! - A built-in role cannot be deleted and cannot be switched off.
//!   Registration gives every new user `learner`, and the super
//!   administrator is whoever holds `super_admin`.
//! - A code never changes: it is what the program finds a role by.
//! - The super administrator's role has every permission by definition.
//!   Nothing is linked to it, and its data scope stays.
//! - The built-in roles are changed by super administrators only. Every
//!   registered user is a learner, so what that role grants is not for
//!   anybody with `system:role:update` to decide.
//! - A role that somebody holds is not deleted from under them.

use std::sync::Arc;

use crate::{
    auth::extract::CurrentUser,
    error::{AppError, AppResult},
    permission::{repository as permission, seed, service::PermissionService},
    role::{
        domain::{DESCRIPTION_MAX_LEN, DataScope, NAME_MAX_LEN, RoleView, is_valid_role_code},
        repository as role,
    },
    state::AppState,
};

pub struct RoleService {
    state: Arc<AppState>,
    permissions: PermissionService,
}

impl RoleService {
    pub fn new(state: Arc<AppState>) -> Self {
        Self {
            permissions: PermissionService::from_state(&state),
            state,
        }
    }

    /// Every role, with what each of them grants.
    pub async fn list(&self) -> AppResult<Vec<RoleView>> {
        let roles = role::all(&self.state.db).await?;
        let ids: Vec<i64> = roles.iter().map(|role| role.id).collect();
        let mut granted = role::permission_codes_of(&self.state.db, &ids).await?;
        Ok(roles
            .into_iter()
            .map(|role| {
                let mut view = RoleView::from(role);
                view.permissions = granted.remove(&view.id).unwrap_or_default();
                view
            })
            .collect())
    }

    pub async fn get(&self, id: i64) -> AppResult<RoleView> {
        self.find(id).await
    }

    pub async fn create(
        &self,
        name: &str,
        code: &str,
        description: &str,
        data_scope: DataScope,
        permission_codes: &[&str],
    ) -> AppResult<RoleView> {
        let name = checked_name(name)?;
        let description = checked_description(description)?;
        if !is_valid_role_code(code.trim()) {
            return Err(AppError::validation(
                "code",
                "角色码须为 3 到 32 位，以小写字母开头，只含小写字母、数字和下划线",
            ));
        }
        let code = code.trim();
        // The three the program knows by name are never made twice.
        if [
            seed::SUPER_ADMIN_ROLE,
            seed::CONTENT_ADMIN_ROLE,
            seed::LEARNER_ROLE,
        ]
        .contains(&code)
        {
            return Err(AppError::validation("code", "这个角色码已被使用"));
        }
        let permission_ids = self.permission_ids(permission_codes).await?;

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        let id = match role::insert(&mut tx, &name, code, &description, data_scope).await {
            Ok(id) => id,
            Err(error) if crate::infra::db::is_unique_violation(&error) => {
                return Err(AppError::validation("code", "这个角色码已被使用"));
            }
            Err(error) => return Err(AppError::upstream(error)),
        };
        role::replace_permissions(&mut tx, id, &permission_ids)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        self.find(id).await
    }

    /// Change everything about a role but its code.
    pub async fn update(
        &self,
        actor: &CurrentUser,
        id: i64,
        name: &str,
        description: &str,
        data_scope: DataScope,
        enabled: bool,
    ) -> AppResult<RoleView> {
        let found = self.find(id).await?;
        self.may_change(actor, &found)?;
        let name = checked_name(name)?;
        let description = checked_description(description)?;
        if found.is_builtin && !enabled {
            return Err(AppError::conflict("内置角色不能停用"));
        }
        if found.code == seed::SUPER_ADMIN_ROLE && data_scope != found.data_scope {
            return Err(AppError::conflict("超级管理员的数据范围不能改"));
        }

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        role::update(&mut tx, found.id, &name, &description, data_scope, enabled)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        self.find(found.id).await
    }

    /// The role grants exactly these permissions afterwards.
    pub async fn set_permissions(
        &self,
        actor: &CurrentUser,
        id: i64,
        codes: &[&str],
    ) -> AppResult<RoleView> {
        let found = self.find(id).await?;
        self.may_change(actor, &found)?;
        if found.code == seed::SUPER_ADMIN_ROLE {
            return Err(AppError::conflict("超级管理员拥有全部权限，不需要分配"));
        }
        let permission_ids = self.permission_ids(codes).await?;

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        // One change to the role at a time, each made on what the one before
        // it left. Gone in the meantime, it is not found, as above.
        if !role::lock_row(&mut tx, found.id)
            .await
            .map_err(AppError::upstream)?
        {
            return Err(AppError::not_found("角色不存在"));
        }
        role::replace_permissions(&mut tx, found.id, &permission_ids)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        self.find(found.id).await
    }

    pub async fn delete(&self, actor: &CurrentUser, id: i64) -> AppResult<()> {
        let found = self.find(id).await?;
        self.may_change(actor, &found)?;
        if found.is_builtin {
            return Err(AppError::conflict("内置角色不能删除"));
        }
        let holders = role::holders(&self.state.db, found.id).await?;
        if holders > 0 {
            return Err(AppError::conflict(format!(
                "有 {holders} 个用户持有这个角色，先取消分配"
            )));
        }

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        role::delete(&mut tx, found.id)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        Ok(())
    }

    async fn find(&self, id: i64) -> AppResult<RoleView> {
        let found = role::find_by_id(&self.state.db, id)
            .await?
            .ok_or_else(|| AppError::not_found("角色不存在"))?;
        let mut view = RoleView::from(found);
        view.permissions = role::permission_codes_of(&self.state.db, &[view.id])
            .await?
            .remove(&view.id)
            .unwrap_or_default();
        Ok(view)
    }

    /// The built-in roles are the super administrator's to change.
    fn may_change(&self, actor: &CurrentUser, role: &RoleView) -> AppResult<()> {
        if role.is_builtin && !actor.permissions.is_superuser {
            return Err(AppError::Forbidden);
        }
        Ok(())
    }

    /// The ids of the permissions named by `codes`, checked: each exists and
    /// is switched on. All of them or none: half a list is not what was
    /// asked for.
    async fn permission_ids(&self, codes: &[&str]) -> AppResult<Vec<i64>> {
        let mut wanted: Vec<&str> = codes.iter().map(|code| code.trim()).collect();
        wanted.sort_unstable();
        wanted.dedup();
        let found = permission::enabled_by_codes(&self.state.db, &wanted).await?;
        if found.len() != wanted.len() {
            return Err(AppError::validation(
                "permission_codes",
                "有不存在或已停用的权限",
            ));
        }
        Ok(found.into_iter().map(|permission| permission.id).collect())
    }
}

fn checked_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX_LEN {
        return Err(AppError::validation(
            "name",
            format!("名称须为 1 到 {NAME_MAX_LEN} 个字符"),
        ));
    }
    Ok(name.to_owned())
}

fn checked_description(description: &str) -> AppResult<String> {
    let description = description.trim();
    if description.chars().count() > DESCRIPTION_MAX_LEN {
        return Err(AppError::validation(
            "description",
            format!("说明不能超过 {DESCRIPTION_MAX_LEN} 个字符"),
        ));
    }
    Ok(description.to_owned())
}
