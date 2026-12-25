//! The HTTP surface of authentication, and of the user's own account.
//!
//! Everything here is translation between the wire and [`AuthService`]; no
//! rule lives in this file. The routes are nested under the API prefix.
//!
//! | Method | Path             | Needs                           | Does |
//! |--------|------------------|---------------------------------|------|
//! | `POST` | `/auth/register` |                                 | Creates an account. |
//! | `POST` | `/auth/login`    |                                 | Answers an access token, and sets the refresh cookie. |
//! | `POST` | `/auth/refresh`  | the refresh cookie, a JSON body | Answers new tokens, and rotates the cookie. |
//! | `POST` | `/auth/logout`   | a login, a JSON body            | Ends the session, and clears the cookie. |
//! | `GET`  | `/auth/captcha`  |                                 | Answers a captcha to put in front of a login. |
//! | `GET`  | `/auth/me`       | a login                         | Who is logged in, and what they may do. |
//! | `PUT`  | `/me/profile`    | a login                         | Display name and email. |
//! | `POST` | `/me/password`   | a login, even on an initial password | Changes the password. |
//!
//! The refresh and the logout read a body they do not use. That it has to be
//! JSON is the point: a cross-site form, which is how a forged request is
//! made, cannot send one without a preflight that the browser checks first.
//!
//! Each handler says what it is in the interface document; the refusals
//! every operation gives are added to all of them at once, in
//! [`crate::routes::docs`].

use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderValue, Method, header},
    response::Response,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auth::{
        captcha::Captcha,
        cookie::{RefreshCookie, RefreshToken},
        domain::{LoginInput, LoginResult, Profile, RegisterInput, RegisteredUser},
        extract::{Caller, CurrentUser, SignedIn},
        service::AuthService,
    },
    error::{AppError, AppResult, RefusalDetail},
    response::{Api, ApiEnvelope},
    routes::{Routes, docs::Nothing},
    state::AppState,
};

/// The routes, from the API prefix. [`crate::routes::Routes`] writes the
/// paths down as they are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .open(Method::POST, "/auth/register", register)
        .open(Method::POST, "/auth/login", login)
        .cookie(Method::POST, "/auth/refresh", refresh)
        .signed_in(Method::POST, "/auth/logout", logout)
        .open(Method::GET, "/auth/captcha", captcha)
        .signed_in(Method::GET, "/auth/me", me)
        .signed_in(Method::PUT, "/me/profile", update_profile)
        .signed_in(Method::POST, "/me/password", change_password)
}

// The request bodies. None of them derives `Debug`: several hold a password,
// and a request is exactly what a debug line would print.

/// The body of a registration.
#[derive(Deserialize, ToSchema)]
pub(crate) struct RegisterRequest {
    /// 3 到 32 位，以字母开头，只含字母、数字和下划线；不分大小写唯一。
    #[schema(example = "ada_lovelace")]
    username: String,
    /// 8 到 64 位；不能与用户名相同；不能是常见密码。
    #[schema(format = Password)]
    password: String,
    /// 不填就用用户名。
    #[serde(default)]
    #[schema(nullable)]
    display_name: Option<String>,
}

/// The body of a login.
#[derive(Deserialize, ToSchema)]
pub(crate) struct LoginRequest {
    #[schema(example = "ada_lovelace")]
    username: String,
    #[schema(format = Password)]
    password: String,
    /// 账号连续失败几次后，两个都要带上。
    #[serde(default)]
    #[schema(nullable)]
    captcha_id: Option<String>,
    #[serde(default)]
    #[schema(nullable, example = "ABCD")]
    captcha_code: Option<String>,
}

impl LoginRequest {
    fn into_input(self) -> LoginInput {
        LoginInput {
            username: self.username,
            password: self.password,
            captcha_id: self.captcha_id,
            captcha_code: self.captcha_code,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct UpdateProfileRequest {
    /// 1 到 64 个字符。
    #[schema(example = "Ada Lovelace")]
    display_name: String,
    /// 不填或留空：没有邮箱。
    #[serde(default)]
    #[schema(nullable)]
    email: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct ChangePasswordRequest {
    #[schema(format = Password)]
    old_password: String,
    /// 和注册时是同一套规则，并且不能和原密码相同。
    #[schema(format = Password)]
    new_password: String,
}

/// The answer to a login and to a refresh. The refresh token is not in it:
/// it travels in the cookie and nowhere else.
#[derive(Serialize, ToSchema)]
pub(crate) struct TokenPair {
    /// 放在 `Authorization: Bearer …` 里。
    access_token: String,
    /// 总是 `Bearer`。
    #[schema(value_type = String, example = "Bearer")]
    token_type: &'static str,
    /// 访问令牌还有多少秒过期。
    expires_in: i64,
    user: Profile,
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/register",
    operation_id = "register",
    tag = "auth",
    summary = "注册",
    description = "建一个账号，初始角色是学习者。安装时可以在配置里关掉自助注册。",
    request_body = RegisterRequest,
    responses(
        (status = CREATED, description = "账号建好了。", body = ApiEnvelope<RegisteredUser>),
        (status = FORBIDDEN, description = "`REGISTRATION_DISABLED`：本系统未开放自助注册。", body = ApiEnvelope<RefusalDetail>),
        (status = TOO_MANY_REQUESTS, description = "`RATE_LIMITED`：这个地址注册得太频繁。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn register(
    api: Api,
    State(state): State<Arc<AppState>>,
    Caller(client): Caller,
    Json(request): Json<RegisterRequest>,
) -> Response {
    let input = RegisterInput {
        username: request.username,
        password: request.password,
        display_name: request.display_name,
    };
    api.created(AuthService::new(state).register(input, &client).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    operation_id = "login",
    tag = "auth",
    summary = "登录",
    description = "密码对了给一对令牌：访问令牌在响应里，刷新令牌在 `HttpOnly` 的 Cookie 里。",
    request_body = LoginRequest,
    responses(
        (status = OK, description = "登录成功。", body = ApiEnvelope<TokenPair>),
        (status = BAD_REQUEST, description = "`INVALID_CAPTCHA`：验证码不对。", body = ApiEnvelope<RefusalDetail>),
        (status = UNAUTHORIZED, description = "`INVALID_CREDENTIALS`：用户名或密码不正确。两者是同一句话，从这里试不出哪些用户名存在。", body = ApiEnvelope<RefusalDetail>),
        (status = FORBIDDEN, description = "`ACCOUNT_DISABLED`：账号被停用了。", body = ApiEnvelope<RefusalDetail>),
        (status = PRECONDITION_REQUIRED, description = "`CAPTCHA_REQUIRED`：这个账号失败次数多了，要带上验证码。", body = ApiEnvelope<RefusalDetail>),
        (status = LOCKED, description = "`ACCOUNT_LOCKED`：失败太多次，锁住了。`data.retry_after_secs` 说还要等多久。", body = ApiEnvelope<RefusalDetail>),
        (status = TOO_MANY_REQUESTS, description = "`RATE_LIMITED`：这个地址登录得太频繁。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn login(
    api: Api,
    State(state): State<Arc<AppState>>,
    Caller(client): Caller,
    Json(request): Json<LoginRequest>,
) -> Response {
    let cookie = RefreshCookie::from_config(&state.config.auth);
    let result = AuthService::new(state)
        .login(request.into_input(), &client)
        .await;
    tokens(api, &cookie, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/refresh",
    operation_id = "refresh",
    tag = "auth",
    summary = "续期",
    description = "用刷新 Cookie 换一对新令牌，旧的刷新令牌同时作废；同一个刷新令牌用到第二次，整个会话作废。\n\n\
        请求体不被读取，但必须是 JSON（`{}` 就行）：跨站的表单发不出 JSON，伪造的请求就到不了这里。",
    security(("refreshCookie" = [])),
    request_body = Object,
    responses(
        (status = OK, description = "新的一对令牌。", body = ApiEnvelope<TokenPair>),
        (status = UNAUTHORIZED, description = "`REFRESH_TOKEN_INVALID`：Cookie 没有、过期、不认识，或者已经用过。浏览器被要求丢掉它。", body = ApiEnvelope<RefusalDetail>),
        (status = TOO_MANY_REQUESTS, description = "`RATE_LIMITED`：续期太频繁。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn refresh(
    api: Api,
    State(state): State<Arc<AppState>>,
    Caller(client): Caller,
    RefreshToken(presented): RefreshToken,
    _body: Json<serde_json::Value>,
) -> Response {
    let cookie = RefreshCookie::from_config(&state.config.auth);
    let result = match presented {
        Some(value) => AuthService::new(state).refresh(&value, &client).await,
        // No cookie is one more way of not having a refresh token.
        None => Err(AppError::refresh_token_invalid()),
    };
    tokens(api, &cookie, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    operation_id = "logout",
    tag = "auth",
    summary = "登出",
    description = "结束当前会话。手里还没过期的访问令牌立刻不能用。\n\n\
        请求体不被读取，但必须是 JSON（`{}` 就行），理由和续期一样。",
    security(("bearer" = [])),
    request_body = Object,
    responses((status = OK, description = "会话结束了。浏览器被要求丢掉刷新 Cookie。", body = ApiEnvelope<Nothing>)),
)]
pub(crate) async fn logout(
    api: Api,
    State(state): State<Arc<AppState>>,
    SignedIn(user): SignedIn,
    _body: Json<serde_json::Value>,
) -> Response {
    let cookie = RefreshCookie::from_config(&state.config.auth);
    let mut response = api.result(AuthService::new(state).logout(&user).await);
    // The browser drops the cookie whatever came of the session: a token
    // the server may not have ended is still one the browser need not keep.
    response
        .headers_mut()
        .append(header::SET_COOKIE, cookie.clear());
    response
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/captcha",
    operation_id = "captcha",
    tag = "auth",
    summary = "取一个验证码",
    description = "登录失败几次后，登录要带上它。一张验证码只能回答一次。",
    responses(
        (status = OK, description = "一张 SVG 图片和它的编号。", body = ApiEnvelope<Captcha>),
        (status = TOO_MANY_REQUESTS, description = "`RATE_LIMITED`：这个地址要得太频繁。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn captcha(
    api: Api,
    State(state): State<Arc<AppState>>,
    Caller(client): Caller,
) -> Response {
    let mut response = api.result(AuthService::new(state).captcha(&client).await);
    // A captcha is good for one answer. A cached one is an answer already
    // spent.
    not_cacheable(&mut response);
    response
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/me",
    operation_id = "me",
    tag = "me",
    summary = "我是谁",
    description = "当前登录的用户、角色、此刻的权限和侧边栏。还没改初始密码的账号也能调。",
    security(("bearer" = [])),
    responses((status = OK, description = "用户，和此刻的权限。", body = ApiEnvelope<Profile>)),
)]
pub(crate) async fn me(
    api: Api,
    State(state): State<Arc<AppState>>,
    SignedIn(user): SignedIn,
) -> Response {
    // Fresh on every call: what a user may do may have changed since.
    let mut response = api.result(AuthService::new(state).profile(user.user_id).await);
    not_cacheable(&mut response);
    response
}

#[utoipa::path(
    put,
    path = "/api/v1/me/profile",
    operation_id = "update_profile",
    tag = "me",
    summary = "改自己的资料",
    description = "显示名和邮箱。登录名和角色不在这里改。还没改掉初始密码的账号改不了，先去改密码。",
    security(("bearer" = [])),
    request_body = UpdateProfileRequest,
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<Profile>),
        (status = FORBIDDEN, description = "`PASSWORD_CHANGE_REQUIRED`：还在用初始密码，先去 `POST /me/password` 改掉。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn update_profile(
    api: Api,
    State(state): State<Arc<AppState>>,
    user: CurrentUser,
    Json(request): Json<UpdateProfileRequest>,
) -> Response {
    api.result(
        AuthService::new(state)
            .update_profile(
                user.user_id,
                &request.display_name,
                request.email.as_deref(),
            )
            .await,
    )
}

/// Change the password. [`SignedIn`], not [`CurrentUser`]: a user on an
/// initial password is held out of everything else until they have been
/// here.
#[utoipa::path(
    post,
    path = "/api/v1/me/password",
    operation_id = "change_password",
    tag = "me",
    summary = "改密码",
    description = "改完以后，这个用户在其他设备上的会话全部失效，当前这个保留。还没改初始密码的账号也能调：这正是让它改的地方。\n\n\
        原密码输错和登录输错算在一起：错太多次，账号一样会被锁。",
    security(("bearer" = [])),
    request_body = ChangePasswordRequest,
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<Nothing>),
        (status = LOCKED, description = "`ACCOUNT_LOCKED`：原密码错太多次。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn change_password(
    api: Api,
    State(state): State<Arc<AppState>>,
    SignedIn(user): SignedIn,
    Json(request): Json<ChangePasswordRequest>,
) -> Response {
    api.result(
        AuthService::new(state)
            .change_password(&user, &request.old_password, &request.new_password)
            .await,
    )
}

/// The answer to a login or a refresh, whichever way it went.
fn tokens(api: Api, cookie: &RefreshCookie, result: AppResult<LoginResult>) -> Response {
    let LoginResult { tokens, user } = match result {
        Ok(result) => result,
        Err(error) if refuses_the_token(&error) => {
            let mut response = api.error(error);
            // A refresh token that was refused is of no use to anybody: have
            // the browser drop it now. A request that merely came too soon
            // keeps its token, which will do a minute from now.
            response
                .headers_mut()
                .append(header::SET_COOKIE, cookie.clear());
            return response;
        }
        Err(error) => return api.error(error),
    };

    let mut response = api.ok(TokenPair {
        access_token: tokens.access_token,
        token_type: tokens.token_type,
        expires_in: tokens.expires_in,
        user,
    });
    not_cacheable(&mut response);
    response
        .headers_mut()
        .append(header::SET_COOKIE, cookie.set(&tokens.refresh_cookie));
    response
}

/// Whether a refusal means that the refresh token itself is no good, as
/// opposed to the request having come too soon.
fn refuses_the_token(error: &AppError) -> bool {
    matches!(
        error,
        AppError::Rejected {
            code: "REFRESH_TOKEN_INVALID",
            ..
        }
    )
}

/// Nothing that holds a token, or an answer good for one use only, is for a
/// cache to keep.
fn not_cacheable(response: &mut Response) {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
}
