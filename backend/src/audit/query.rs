//! Reading the two logs.
//!
//! Whoever may read them reads one scope of them, as with users and with
//! sessions: everybody's, or their own. The scope is a condition in the
//! query, in the open, and it holds when a name is asked for too: the rows
//! of somebody the reader may not see are not there, as far as they can tell.

use sqlx::MySqlPool;

use super::{
    domain::{LoginFilter, LoginLogView, OperationFilter, OperationLogView},
    repository,
};
use crate::{
    auth::extract::CurrentUser,
    error::AppResult,
    role::domain::Audience,
    shared::pagination::{PageRequest, PageResponse},
    state::AppState,
};

pub struct LogReader {
    db: MySqlPool,
}

impl LogReader {
    pub fn new(state: &AppState) -> Self {
        Self {
            db: state.db.clone(),
        }
    }

    /// One page of login attempts, the latest first.
    pub async fn login_logs(
        &self,
        actor: &CurrentUser,
        filter: LoginFilter,
        page: &PageRequest,
    ) -> AppResult<PageResponse<LoginLogView>> {
        // The login log knows a user by the name that was typed at it, so
        // that it keeps the attempts refused before the name was looked up
        // as well: those on the user's own account are theirs to see.
        let scope = match actor.permissions.data_scope.audience(actor.user_id) {
            Audience::Everyone => None,
            Audience::Only(_) => Some(actor.username.as_str()),
        };
        let (rows, total) = repository::page_login_logs(&self.db, scope, &filter, page).await?;
        Ok(PageResponse::new(rows, total, page))
    }

    /// One page of writes, the latest first.
    pub async fn operation_logs(
        &self,
        actor: &CurrentUser,
        filter: OperationFilter,
        page: &PageRequest,
    ) -> AppResult<PageResponse<OperationLogView>> {
        let scope = match actor.permissions.data_scope.audience(actor.user_id) {
            Audience::Everyone => None,
            Audience::Only(id) => Some(id),
        };
        let (rows, total) = repository::page_operation_logs(&self.db, scope, &filter, page).await?;
        Ok(PageResponse::new(rows, total, page))
    }
}
