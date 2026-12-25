//! User administration: who an administrator can see, and what they can do
//! to them.
//!
//! The rules are about super administrators, and they come from one thought:
//! whoever holds `system:user:update` must not be able to make themselves one,
//! or to switch off the last one and lock everybody out.
//!
//! - To change a super administrator at all, or to make one, you have to be
//!   one.
//! - The last switched-on super administrator cannot be switched off,
//!   deleted, or stripped of the role.
//! - Nobody switches off or deletes themselves, and the built-in
//!   administrator is never deleted.
//!
//! Whoever may see users sees one scope of them: their own row, or all.

use std::sync::Arc;

use crate::{
    auth::{
        domain::{Password, Username, display_name as default_display_name},
        extract::CurrentUser,
        session::SessionStore,
    },
    error::{AppError, AppResult},
    permission::{seed, service::PermissionService},
    role::{
        domain::{DataScope, Role},
        repository as role,
    },
    shared::pagination::{PageRequest, PageResponse},
    state::AppState,
    user::{
        domain::{
            NewUser, ProfileUpdate, User, UserFilter, UserStatus, UserView, deleted_username,
        },
        repository as user,
    },
};

pub struct UserService {
    state: Arc<AppState>,
    sessions: SessionStore,
    permissions: PermissionService,
}

impl UserService {
    pub fn new(state: Arc<AppState>) -> Self {
        Self {
            sessions: SessionStore::from_state(&state),
            permissions: PermissionService::from_state(&state),
            state,
        }
    }

    /// One page of users, newest first, within what `actor` may see.
    pub async fn list(
        &self,
        actor: &CurrentUser,
        filter: UserFilter,
        page: &PageRequest,
    ) -> AppResult<PageResponse<UserView>> {
        let audience = actor.permissions.data_scope.audience(actor.user_id);
        let (rows, total) = user::page(&self.state.db, audience, &filter, page).await?;
        Ok(PageResponse::new(self.with_roles(rows).await?, total, page))
    }

    pub async fn get(&self, actor: &CurrentUser, id: i64) -> AppResult<UserView> {
        let found = self.find_target(actor, id).await?;
        self.view_of(found).await
    }

    /// Create an account. It starts on the password given here, which its
    /// owner has to change before they use it for anything.
    pub async fn create(
        &self,
        actor: &CurrentUser,
        username: &str,
        password: &str,
        display_name: Option<&str>,
        email: Option<&str>,
        role_ids: &[i64],
    ) -> AppResult<UserView> {
        let username = Username::parse(username)?;
        let password = Password::parse(password, username.as_str())?;
        let display_name = default_display_name(display_name, username.as_str())?;
        let email = checked_email(email)?;
        let role_ids = self.roles(actor, role_ids).await?;
        let password_hash = self.state.password.hash(password.expose())?;

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        let new_user = NewUser {
            username: username.as_str(),
            password_hash: &password_hash,
            display_name: &display_name,
            email: email.as_deref(),
            must_change_password: true,
            is_builtin_admin: false,
        };
        // The unique key decides who gets a name.
        let id = match user::insert(&mut tx, &new_user).await {
            Ok(id) => id,
            Err(error) if crate::infra::db::is_unique_violation(&error) => {
                return Err(AppError::validation("username", "这个用户名已被使用"));
            }
            Err(error) => return Err(AppError::upstream(error)),
        };
        let role_ids: Vec<i64> = role_ids.iter().map(|role| role.id).collect();
        user::grant_roles(&mut tx, id, &role_ids)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        self.view(id).await
    }

    /// Change the display name and the email.
    ///
    /// `email` says whether it changes: `None` leaves what is there.
    pub async fn update(
        &self,
        actor: &CurrentUser,
        id: i64,
        display_name: &str,
        email: Option<Option<&str>>,
    ) -> AppResult<UserView> {
        let target = self.find_target(actor, id).await?;
        self.may_change(actor, &target).await?;
        let display_name =
            ProfileUpdate::parse(display_name, None).map(|update| update.display_name)?;
        let email = match email {
            None => target.email.clone(),
            Some(None) => None,
            // The rules of the address are the user's own; here the field
            // keeps the name the request gives it.
            Some(Some(given)) => match ProfileUpdate::parse("x", Some(given)) {
                Ok(update) => update.email,
                Err(AppError::Validation { message, .. }) => {
                    return Err(AppError::validation("email", message));
                }
                Err(error) => return Err(error),
            },
        };

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        user::update_fields(&mut tx, target.id, &display_name, email.as_deref())
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;
        self.view(target.id).await
    }

    /// The user holds exactly these roles afterwards, and nothing else.
    pub async fn set_roles(
        &self,
        actor: &CurrentUser,
        id: i64,
        role_ids: &[i64],
    ) -> AppResult<UserView> {
        let target = self.find_target(actor, id).await?;
        self.may_change(actor, &target).await?;
        let roles = self.roles(actor, role_ids).await?;

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        // Taking the role off a super administrator is the one way the last
        // one can be lost by changing roles.
        if !roles.iter().any(|role| role.code == seed::SUPER_ADMIN_ROLE) {
            self.keep_one_super_administrator(&mut tx, &target, "摘掉")
                .await?;
        }
        // The user's own row after them, in the order in which disabling a
        // user and deleting one hold these rows: one change to a user at a
        // time, each made on what the one before it left. Gone in the
        // meantime, the user is not found, as above.
        if !user::lock_row(&mut tx, target.id)
            .await
            .map_err(AppError::upstream)?
        {
            return Err(AppError::not_found("用户不存在"));
        }
        let ids: Vec<i64> = roles.iter().map(|role| role.id).collect();
        user::replace_roles(&mut tx, target.id, &ids)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.permissions.invalidate_all().await?;
        self.view(target.id).await
    }

    /// Set a new password for the user. They have to change it, and every
    /// session they had is ended: nobody who was logged in as them stays
    /// logged in.
    pub async fn reset_password(
        &self,
        actor: &CurrentUser,
        id: i64,
        new_password: &str,
    ) -> AppResult<()> {
        let target = self.find_target(actor, id).await?;
        self.may_change(actor, &target).await?;
        let password = match Password::parse(new_password, &target.username) {
            Ok(password) => password,
            // The request names this field `new_password`.
            Err(AppError::Validation { message, .. }) => {
                return Err(AppError::validation("new_password", message));
            }
            Err(error) => return Err(error),
        };
        let password_hash = self.state.password.hash(password.expose())?;

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        user::set_password(&mut tx, target.id, &password_hash, true)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        // The database has it. Only now the sessions go.
        self.sessions.revoke_all(target.id).await?;
        Ok(())
    }

    /// Switch the user on or off.
    pub async fn set_status(
        &self,
        actor: &CurrentUser,
        id: i64,
        status: UserStatus,
    ) -> AppResult<UserView> {
        if status == UserStatus::Deleted {
            return Err(AppError::validation(
                "status",
                "状态只能是 active 或 disabled",
            ));
        }
        let target = self.find_target(actor, id).await?;
        self.may_change(actor, &target).await?;
        let switching_off = status == UserStatus::Disabled && target.status != UserStatus::Disabled;
        if switching_off && actor.user_id == target.id {
            return Err(AppError::conflict("不能停用自己"));
        }

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        if switching_off {
            self.keep_one_super_administrator(&mut tx, &target, "停用")
                .await?;
        }
        user::set_status(&mut tx, target.id, status)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        if status == UserStatus::Disabled {
            self.sessions.revoke_all(target.id).await?;
        }
        self.view(target.id).await
    }

    /// Delete the user. The row stays for the logs, under a name that says
    /// what it is; the name it had is free again.
    pub async fn delete(&self, actor: &CurrentUser, id: i64) -> AppResult<()> {
        let target = self.find_target(actor, id).await?;
        self.may_change(actor, &target).await?;
        if actor.user_id == target.id {
            return Err(AppError::conflict("不能删除自己"));
        }
        if target.is_builtin_admin {
            return Err(AppError::conflict("内置管理员不能删除"));
        }

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        self.keep_one_super_administrator(&mut tx, &target, "删除")
            .await?;
        let name_after = deleted_username(target.id, &target.username);
        user::soft_delete(&mut tx, target.id, &name_after)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        self.sessions.revoke_all(target.id).await?;
        self.permissions.invalidate_all().await?;
        Ok(())
    }

    /// The user `id`, if there is such a one for `actor` to act on.
    async fn find_target(&self, actor: &CurrentUser, id: i64) -> AppResult<User> {
        let found = user::find_by_id(&self.state.db, id).await?;
        let within_reach = actor.permissions.data_scope == DataScope::All || actor.user_id == id;
        match found {
            // A deleted user is gone. To a narrower scope, so is everybody else.
            Some(found) if !found.is_gone() && within_reach => Ok(found),
            _ => Err(AppError::not_found("用户不存在")),
        }
    }

    /// Only a super administrator may change one.
    async fn may_change(&self, actor: &CurrentUser, target: &User) -> AppResult<()> {
        if actor.permissions.is_superuser {
            return Ok(());
        }
        if role::holds(&self.state.db, target.id, seed::SUPER_ADMIN_ROLE).await? {
            return Err(AppError::Forbidden);
        }
        Ok(())
    }

    /// The roles asked for, checked: each exists and is switched on, and
    /// none is named twice. Making a super administrator is changing one.
    async fn roles(&self, actor: &CurrentUser, role_ids: &[i64]) -> AppResult<Vec<Role>> {
        let mut wanted = role_ids.to_vec();
        wanted.sort_unstable();
        wanted.dedup();
        let found = role::enabled_by_ids(&self.state.db, &wanted).await?;
        if found.len() != wanted.len() {
            return Err(AppError::validation("role_ids", "有不存在或已停用的角色"));
        }
        let makes_super_administrator =
            found.iter().any(|role| role.code == seed::SUPER_ADMIN_ROLE);
        if makes_super_administrator && !actor.permissions.is_superuser {
            return Err(AppError::Forbidden);
        }
        Ok(found)
    }

    /// Inside the transaction that would reduce them: if `target` is a
    /// switched-on super administrator, another one has to stay.
    async fn keep_one_super_administrator(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
        target: &User,
        verb: &str,
    ) -> AppResult<()> {
        if !target.can_login()
            || !role::holds(&self.state.db, target.id, seed::SUPER_ADMIN_ROLE).await?
        {
            return Ok(());
        }
        if role::other_super_administrators(tx, target.id).await? == 0 {
            return Err(AppError::conflict(format!("不能{verb}最后一个超级管理员")));
        }
        Ok(())
    }

    async fn view(&self, id: i64) -> AppResult<UserView> {
        let found = user::find_by_id(&self.state.db, id)
            .await?
            .ok_or_else(|| AppError::not_found("用户不存在"))?;
        self.view_of(found).await
    }

    async fn view_of(&self, user: User) -> AppResult<UserView> {
        let rows = vec![UserView {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            email: user.email,
            status: user.status,
            must_change_password: user.must_change_password,
            is_builtin_admin: user.is_builtin_admin,
            created_at: user.created_at,
            roles: Vec::new(),
        }];
        Ok(self.with_roles(rows).await?.remove(0))
    }

    /// The roles each user holds, put where the response shows them.
    async fn with_roles(&self, mut rows: Vec<UserView>) -> AppResult<Vec<UserView>> {
        let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
        let mut roles = user::roles_of(&self.state.db, &ids).await?;
        for row in &mut rows {
            row.roles = roles.remove(&row.id).unwrap_or_default();
        }
        Ok(rows)
    }
}

/// An address as an administrator gives it: optional, and checked for shape.
fn checked_email(email: Option<&str>) -> AppResult<Option<String>> {
    ProfileUpdate::parse("x", email)
        .map(|update| update.email)
        .map_err(|error| match error {
            // The rules are the user's own; the field keeps the name the
            // request gives it, which is the same here.
            AppError::Validation { message, .. } => AppError::validation("email", message),
            other => other,
        })
}
