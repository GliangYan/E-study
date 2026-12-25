//! Registration, login, refresh, logout and password change.
//!
//! The order of the checks in [`AuthService::login`] is the security design,
//! and it is deliberate:
//!
//! 1. the address is within its rate limit;
//! 2. the account is not locked;
//! 3. a captcha is answered if the account has failed a few times;
//! 4. the password is right, and only then may the answer say anything
//!    about the account, such as that it is disabled.
//!
//! An unknown username costs the same work as a wrong password, and gets the
//! same answer.

use std::sync::Arc;

use crate::{
    audit::domain::{LoginLog, LoginReason},
    auth::{
        captcha::{Captcha, CaptchaStore},
        domain::{
            AuthTokens, ClientInfo, LoginInput, LoginResult, Password, Principal, Profile,
            RegisterInput, RegisteredUser, SESSION_OVER, Username, display_name,
        },
        lockout::{CAPTCHA, LOGIN, LoginGuard, REFRESH, REGISTER},
        session::{RefreshGrant, RotateOutcome, SessionStore},
    },
    error::{AppError, AppResult},
    infra::jwt::Claims,
    permission::{
        domain::{PermissionKind, menu_tree},
        repository as permission, seed,
        service::PermissionService,
    },
    role::repository as role,
    state::AppState,
    user::{
        domain::{NewUser, ProfileUpdate, User},
        repository as user,
    },
};

/// How long after its last sighting a session's activity is written down.
/// Every request reads the session; most need not write it.
const TOUCH_INTERVAL_MILLIS: i64 = 60_000;

pub struct AuthService {
    state: Arc<AppState>,
    sessions: SessionStore,
    guard: LoginGuard,
    captchas: CaptchaStore,
    permissions: PermissionService,
}

impl AuthService {
    pub fn new(state: Arc<AppState>) -> Self {
        let config = &state.config.auth;
        let prefix = state.config.redis.key_prefix.as_str();
        Self {
            sessions: SessionStore::new(
                state.redis.clone(),
                prefix,
                config.refresh_token_ttl(),
                i64::from(config.max_sessions_per_user),
            ),
            guard: LoginGuard::new(state.redis.clone(), prefix, config),
            captchas: CaptchaStore::new(state.redis.clone(), prefix, config.captcha_ttl_secs),
            permissions: PermissionService::from_state(&state),
            state,
        }
    }

    pub fn sessions(&self) -> &SessionStore {
        &self.sessions
    }

    pub fn captchas(&self) -> &CaptchaStore {
        &self.captchas
    }

    /// Create an account. It starts as a learner.
    pub async fn register(
        &self,
        input: RegisterInput,
        client: &ClientInfo,
    ) -> AppResult<RegisteredUser> {
        let config = &self.state.config.auth;
        if !config.registration_enabled {
            return Err(AppError::registration_disabled());
        }
        if let Some(retry_after) = self
            .admit(REGISTER, client, config.register_rate_limit_per_minute)
            .await?
        {
            return Err(AppError::rate_limited_retry(retry_after));
        }

        let username = Username::parse(&input.username)?;
        let password = Password::parse(&input.password, username.as_str())?;
        let display_name = display_name(input.display_name.as_deref(), username.as_str())?;
        let learner = role::find_by_code(&self.state.db, seed::LEARNER_ROLE)
            .await?
            .ok_or_else(|| {
                AppError::bug("the learner role is missing; was the seed migration applied?")
            })?;
        let password_hash = self.state.password.hash(password.expose())?;

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        let new_user = NewUser {
            username: username.as_str(),
            password_hash: &password_hash,
            display_name: &display_name,
            email: None,
            must_change_password: false,
            is_builtin_admin: false,
        };
        // The unique key decides who gets a name. Two requests racing for the
        // same one are settled here, not by a look-before-you-leap check.
        let id = match user::insert(&mut tx, &new_user).await {
            Ok(id) => id,
            Err(error) if crate::infra::db::is_unique_violation(&error) => {
                return Err(AppError::validation("username", "这个用户名已被使用"));
            }
            Err(error) => return Err(AppError::upstream(error)),
        };
        user::grant_roles(&mut tx, id, &[learner.id])
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        Ok(RegisteredUser {
            id,
            username: username.as_str().to_owned(),
            display_name,
        })
    }

    pub async fn login(&self, input: LoginInput, client: &ClientInfo) -> AppResult<LoginResult> {
        let config = &self.state.config.auth;
        if let Some(retry_after) = self
            .admit(LOGIN, client, config.login_rate_limit_per_minute)
            .await?
        {
            self.log_login(&input.username, None, LoginReason::RateLimited, client);
            return Err(AppError::rate_limited_retry(retry_after));
        }
        if let Some(retry_after) = self.guard.lock_remaining(&input.username).await? {
            self.log_login(&input.username, None, LoginReason::Locked, client);
            return Err(AppError::account_locked(retry_after));
        }
        if self.guard.failures(&input.username).await? >= i64::from(config.captcha_after_failures) {
            let captcha_id = input
                .captcha_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty());
            let captcha_code = input
                .captcha_code
                .as_deref()
                .filter(|code| !code.trim().is_empty());
            let (Some(captcha_id), Some(captcha_code)) = (captcha_id, captcha_code) else {
                return Err(AppError::captcha_required());
            };
            if !self.captchas.verify(captcha_id, captcha_code).await? {
                self.log_login(&input.username, None, LoginReason::Captcha, client);
                return Err(AppError::invalid_captcha());
            }
        }

        let existing = user::find_by_username(&self.state.db, &input.username).await?;
        let Some(found) = existing else {
            // The same work as a real check, so that the clock says nothing.
            self.state.password.verify_absent_user(&input.password);
            let (_, retry_after) = self.guard.record_failure(&input.username).await?;
            self.log_login(&input.username, None, LoginReason::UnknownUser, client);
            return Err(self.failure_answer(retry_after));
        };
        if !self
            .state
            .password
            .verify(&input.password, &found.password_hash)
        {
            let (_, retry_after) = self.guard.record_failure(&input.username).await?;
            self.log_login(
                &input.username,
                Some(found.id),
                LoginReason::WrongPassword,
                client,
            );
            return Err(self.failure_answer(retry_after));
        }

        // The password is right. From here on an answer may describe the
        // account: whoever asks has proven they know its password.
        if !found.can_login() {
            self.log_login(
                &input.username,
                Some(found.id),
                LoginReason::Disabled,
                client,
            );
            return Err(AppError::account_disabled());
        }
        self.guard.record_success(&input.username).await?;
        let result = self.open_session(&found, client).await?;
        self.log_login(&input.username, Some(found.id), LoginReason::Ok, client);
        Ok(result)
    }

    /// Trade the refresh cookie for a new pair of tokens.
    pub async fn refresh(&self, cookie_value: &str, client: &ClientInfo) -> AppResult<LoginResult> {
        let (session_id, secret) = cookie_value
            .split_once('.')
            .ok_or_else(AppError::refresh_token_invalid)?;
        if let Some(retry_after) = self
            .admit(
                REFRESH,
                client,
                self.state.config.auth.refresh_rate_limit_per_minute,
            )
            .await?
        {
            return Err(AppError::rate_limited_retry(retry_after));
        }

        let grant = match self.sessions.rotate(session_id, secret, client).await? {
            RotateOutcome::Rotated(grant) => grant,
            // One answer for all three: which one applied is not said.
            RotateOutcome::Missing | RotateOutcome::Reused | RotateOutcome::Mismatch => {
                return Err(AppError::refresh_token_invalid());
            }
        };
        match user::find_by_id(&self.state.db, grant.user_id).await? {
            Some(found) if found.can_login() => self.tokens_for(&found, &grant).await,
            // The account was disabled or deleted while the session lived.
            // The session follows it out.
            _ => {
                self.sessions.revoke_all(grant.user_id).await?;
                Err(AppError::refresh_token_invalid())
            }
        }
    }

    /// End the session behind the access token. The token may not have
    /// expired; it stops working all the same.
    pub async fn logout(&self, principal: &Principal) -> AppResult<()> {
        self.sessions
            .revoke(&principal.session_id, principal.user_id)
            .await
    }

    /// Change the password. Every other session of the user ends; this one
    /// stays, so the device where the password was changed stays logged in.
    ///
    /// Whoever holds an access token can ask here whether a password is the
    /// right one. A wrong old password is therefore counted like a wrong
    /// password at the door, and the same lock closes: otherwise this would
    /// be a way to guess a password that no lock watches.
    pub async fn change_password(
        &self,
        principal: &Principal,
        old_password: &str,
        new_password: &str,
    ) -> AppResult<()> {
        let found = user::find_by_id(&self.state.db, principal.user_id)
            .await?
            .ok_or_else(|| AppError::unauthorized(SESSION_OVER))?;
        if let Some(retry_after) = self.guard.lock_remaining(&found.username).await? {
            return Err(AppError::account_locked(retry_after));
        }
        if !self
            .state
            .password
            .verify(old_password, &found.password_hash)
        {
            let (_, retry_after) = self.guard.record_failure(&found.username).await?;
            return Err(match retry_after {
                Some(secs) => AppError::account_locked(secs),
                None => AppError::validation("old_password", "原密码不正确"),
            });
        }
        let password = match Password::parse(new_password, &found.username) {
            Ok(password) => password,
            // The request names this field `new_password`.
            Err(AppError::Validation { message, .. }) => {
                return Err(AppError::validation("new_password", message));
            }
            Err(error) => return Err(error),
        };
        if password.expose() == old_password {
            return Err(AppError::validation(
                "new_password",
                "新密码不能与原密码相同",
            ));
        }
        let password_hash = self.state.password.hash(password.expose())?;

        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        user::set_password(&mut tx, found.id, &password_hash, false)
            .await
            .map_err(AppError::upstream)?;
        tx.commit().await.map_err(AppError::upstream)?;

        // The database has it. Only now the sessions go.
        self.sessions
            .revoke_all_except(found.id, &principal.session_id)
            .await?;
        self.sessions
            .password_changed(&principal.session_id)
            .await?;
        self.guard.record_success(&found.username).await?;
        Ok(())
    }

    /// Establish who is behind an access token: its signature was valid, and
    /// the session it names is alive. Used on every protected request.
    pub async fn principal(&self, claims: &Claims) -> AppResult<Principal> {
        let user_id = claims
            .sub
            .parse::<i64>()
            .map_err(|_| AppError::unauthorized(SESSION_OVER))?;
        let session = self
            .sessions
            .find(&claims.sid)
            .await?
            .ok_or_else(|| AppError::unauthorized(SESSION_OVER))?;
        if session.user_id != user_id {
            return Err(AppError::unauthorized(SESSION_OVER));
        }

        // Activity is recorded, but not on every request: that would be one
        // write per request for the sake of a timestamp.
        let now = chrono::Utc::now().timestamp_millis();
        if now.saturating_sub(session.last_seen_at) >= TOUCH_INTERVAL_MILLIS {
            let _ = self.sessions.touch(&session.id, now).await;
        }

        Ok(Principal {
            user_id,
            username: session.username,
            session_id: session.id,
            must_change_password: session.must_change_password,
        })
    }

    /// A captcha for the login form. One address may only ask so often: each
    /// captcha asked for is a key that lives for minutes.
    pub async fn captcha(&self, client: &ClientInfo) -> AppResult<Captcha> {
        if let Some(retry_after) = self
            .admit(
                CAPTCHA,
                client,
                self.state.config.auth.captcha_rate_limit_per_minute,
            )
            .await?
        {
            return Err(AppError::rate_limited_retry(retry_after));
        }
        self.captchas.issue().await
    }

    /// The user's profile: who they are and, right now, what they may do.
    pub async fn profile(&self, user_id: i64) -> AppResult<Profile> {
        let found = user::find_by_id(&self.state.db, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("用户不存在"))?;
        self.profile_of(&found).await
    }

    /// Change what the user shows of themselves. The login name is not among
    /// it, and neither is anything an administrator decides.
    pub async fn update_profile(
        &self,
        user_id: i64,
        display_name: &str,
        email: Option<&str>,
    ) -> AppResult<Profile> {
        let update = ProfileUpdate::parse(display_name, email)?;
        user::update_profile(&self.state.db, user_id, &update).await?;
        self.profile(user_id).await
    }

    /// The answer to a wrong password, or to a lock that has just closed.
    fn failure_answer(&self, retry_after: Option<i64>) -> AppError {
        match retry_after {
            Some(secs) => AppError::account_locked(secs),
            None => AppError::invalid_credentials(),
        }
    }

    /// Count the attempt against its address. `None` when it is admitted.
    async fn admit(
        &self,
        action: &str,
        client: &ClientInfo,
        limit_per_minute: u32,
    ) -> AppResult<Option<i64>> {
        // Without an address there is nothing to count by. The server always
        // knows its peer; only a caller inside the process does not.
        let Some(ip) = client.ip else {
            return Ok(None);
        };
        self.guard
            .admit(action, &ip, i64::from(limit_per_minute))
            .await
    }

    fn log_login(
        &self,
        username: &str,
        user_id: Option<i64>,
        reason: LoginReason,
        client: &ClientInfo,
    ) {
        self.state.audit.login(LoginLog::new(
            username,
            user_id,
            reason,
            client.ip,
            &client.user_agent,
        ));
    }

    /// A fresh session with its tokens.
    async fn open_session(&self, user: &User, client: &ClientInfo) -> AppResult<LoginResult> {
        let grant = self
            .sessions
            .create(user.id, &user.username, user.must_change_password, client)
            .await?;
        self.tokens_for(user, &grant).await
    }

    /// An access token for the session, next to the user's current profile.
    async fn tokens_for(&self, user: &User, grant: &RefreshGrant) -> AppResult<LoginResult> {
        let now = chrono::Utc::now().timestamp();
        let ttl = self.state.config.auth.access_token_ttl_secs;
        let access_token = self.state.jwt.sign(&Claims {
            sub: user.id.to_string(),
            sid: grant.session_id.clone(),
            jti: uuid::Uuid::now_v7().to_string(),
            iat: now,
            exp: now + ttl,
        })?;
        Ok(LoginResult {
            tokens: AuthTokens {
                access_token,
                expires_in: ttl,
                token_type: "Bearer",
                refresh_cookie: grant.cookie_value.clone(),
            },
            user: self.profile_of(user).await?,
        })
    }

    /// The profile: roles, the permissions they grant, and the sidebar.
    /// The profile: roles, what they grant, and the sidebar. The grants come
    /// from the same place the guard on every protected route reads them, so
    /// what `/auth/me` says is exactly what is enforced.
    async fn profile_of(&self, user: &User) -> AppResult<Profile> {
        let grants = self.permissions.resolve(user.id).await?;
        let menus = permission::enabled_of_kind(&self.state.db, PermissionKind::Menu).await?;

        Ok(Profile {
            id: user.id,
            username: user.username.clone(),
            display_name: user.display_name.clone(),
            email: user.email.clone(),
            must_change_password: user.must_change_password,
            roles: grants.roles,
            permissions: grants.permissions.sorted_codes(),
            is_superuser: grants.permissions.is_superuser,
            data_scope: grants.permissions.data_scope,
            menus: menu_tree(&menus, &grants.permissions),
        })
    }
}
