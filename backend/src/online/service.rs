//! Who is signed in, and what an administrator may do about it.
//!
//! Whoever may see sessions sees one scope of them, as with users: all of
//! them, or their own.
//!
//! - A session that is not the asker's to see is not found, as far as they
//!   are told.
//! - To end the session of a super administrator, be one. Whoever may end
//!   sessions must not be able to put one off the air.
//! - Ending a session ends that one and no other: its access token and its
//!   refresh token are no good from the next request on, and the user's
//!   other sessions go on.

use std::sync::Arc;

use crate::{
    auth::{
        extract::CurrentUser,
        session::{Session, SessionStore, SessionsOf, is_session_id},
    },
    error::{AppError, AppResult},
    online::domain::{Ended, SessionView},
    permission::seed,
    role::{
        domain::{Audience, DataScope},
        repository as role,
    },
    shared::pagination::{PageRequest, PageResponse},
    state::AppState,
    user::repository as user,
};

pub struct OnlineService {
    state: Arc<AppState>,
    sessions: SessionStore,
}

impl OnlineService {
    pub fn new(state: Arc<AppState>) -> Self {
        Self {
            sessions: SessionStore::from_state(&state),
            state,
        }
    }

    /// One page of live sessions, the newest first: everybody's, or one
    /// user's when asked for by name.
    pub async fn list(
        &self,
        actor: &CurrentUser,
        username: Option<&str>,
        page: &PageRequest,
    ) -> AppResult<PageResponse<SessionView>> {
        let scope = actor.permissions.data_scope.audience(actor.user_id);
        let of = match username.map(str::trim).filter(|name| !name.is_empty()) {
            None => match scope {
                Audience::Everyone => SessionsOf::Everyone,
                Audience::Only(id) => SessionsOf::User(id),
            },
            // Asked for somebody by name. The name is read as it is at
            // login, without regard to case; and somebody the asker may not
            // see has no sessions, as far as they are told.
            Some(name) => {
                let named = user::find_by_username(&self.state.db, name).await?;
                let within_scope = match scope {
                    Audience::Everyone => true,
                    Audience::Only(id) => named.as_ref().is_some_and(|user| user.id == id),
                };
                if !within_scope {
                    return Ok(PageResponse::new(Vec::new(), 0, page));
                }
                match named {
                    Some(user) => SessionsOf::User(user.id),
                    None => return Ok(PageResponse::new(Vec::new(), 0, page)),
                }
            }
        };

        let (sessions, total) = self.sessions.list(of, page).await?;
        let items = sessions
            .iter()
            .map(|session| SessionView::of(session, session.id == actor.session_id))
            .collect();
        Ok(PageResponse::new(items, total, page))
    }

    /// End the session, whoever it belongs to.
    pub async fn force_logout(&self, actor: &CurrentUser, session_id: &str) -> AppResult<Ended> {
        let found = self.find_for(actor, session_id).await?;
        // Found a moment ago, and gone by now: expired, logged out, or ended
        // by somebody else first. There is nothing left to end.
        if !self.sessions.evict(session_id).await? {
            return Err(gone());
        }
        Ok(Ended {
            session_id: found.id,
            user_id: found.user_id,
            username: found.username,
        })
    }

    /// The session, if there is one and it is the asker's to act on.
    async fn find_for(&self, actor: &CurrentUser, session_id: &str) -> AppResult<Session> {
        if !is_session_id(session_id) {
            return Err(gone());
        }
        let found = self.sessions.find(session_id).await?.ok_or_else(gone)?;
        if actor.permissions.data_scope == DataScope::SelfOnly && found.user_id != actor.user_id {
            return Err(gone());
        }
        if !actor.permissions.is_superuser
            && role::holds(&self.state.db, found.user_id, seed::SUPER_ADMIN_ROLE).await?
        {
            return Err(AppError::Forbidden);
        }
        Ok(found)
    }
}

fn gone() -> AppError {
    AppError::not_found("会话不存在或已下线")
}
