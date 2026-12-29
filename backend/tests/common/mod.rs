//! Shared helpers for integration tests: configured applications, the
//! sandbox database, requests, and the AI service that stands in for the
//! real one.
//!
//! The tests use the real local MySQL and Redis started by `make infra-up`
//! (`estudy_test` and `estudy_sandbox` databases, credentials from `.env`).

use std::{net::SocketAddr, sync::Arc};

use std::net::IpAddr;

use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, Request},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::Response,
};
use estudy_backend::{
    auth::{
        domain::{ClientInfo, LoginInput, LoginResult, RegisterInput},
        service::AuthService,
        session::SessionStore,
    },
    config::{AppEnv, Config},
    infra::{db, migrate},
    permission::service::PermissionService,
    routes::build_router,
    shared::random,
    state::AppState,
};
use sqlx::MySqlPool;
use tower::ServiceExt;

pub mod fake_ai;
pub mod vocab;

/// `estudy_sandbox` is one database shared by every test that creates tables
/// in it, so those tests take turns.
pub static SANDBOX_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One logger per test binary. A second call is harmless.
pub fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_test_writer()
        .try_init();
}

/// The test configuration: compiled-in test defaults plus the repository's `.env`.
pub fn test_config() -> Arc<Config> {
    Arc::new(
        Config::load_for(AppEnv::Test)
            .expect("the test configuration must be valid; run `make setup` first"),
    )
}

/// An application wired to the real local MySQL (`estudy_test`) and Redis.
pub async fn test_app() -> Router {
    init_tracing();
    let state = AppState::lazy(test_config()).await.expect("state");
    build_router(Arc::new(state))
}

/// An application whose MySQL and Redis point at ports nobody listens on.
pub async fn app_with_dead_dependencies() -> Router {
    init_tracing();
    let mut config = (*test_config()).clone();
    config.database.port = dead_port();
    config.database.acquire_timeout_secs = 1;
    config.redis.port = dead_port();
    config.redis.connection_timeout_ms = 500;
    config.ai.base_url = format!("http://127.0.0.1:{}", dead_port());
    let state = AppState::lazy(Arc::new(config)).await.expect("state");
    build_router(Arc::new(state))
}

/// A pool with the DDL-only account on `estudy_sandbox`, where tests may
/// create and drop anything. Hold [`SANDBOX_LOCK`] while using it.
pub async fn sandbox_pool() -> MySqlPool {
    let mut config = Config::load_for(AppEnv::Test)
        .expect("the test configuration must be valid; run `make setup` first");
    config.migration.name = "estudy_sandbox".to_owned();
    config.migration.max_connections = 2;
    db::connect(&config.migration)
        .await
        .expect("the sandbox database must be reachable; run `make infra-up`")
}

/// Drop every table in the sandbox, leaving it as if nothing had run.
pub async fn reset_sandbox(pool: &MySqlPool) {
    let tables: Vec<String> =
        sqlx::query_scalar("SHOW FULL TABLES WHERE Table_type = 'BASE TABLE'")
            .fetch_all(pool)
            .await
            .expect("listing tables");
    for table in tables {
        sqlx::query(&format!("DROP TABLE `{table}`"))
            .execute(pool)
            .await
            .expect("dropping a sandbox table");
    }
}

/// Bring the sandbox to the schema this binary was built with.
pub async fn migrate_sandbox(pool: &MySqlPool) {
    migrate::MIGRATOR
        .run(pool)
        .await
        .expect("the built-in migrations");
}

/// The state the business modules run on: the real `estudy_test` and Redis.
pub async fn business_state() -> Arc<AppState> {
    init_tracing();
    Arc::new(AppState::lazy(test_config()).await.expect("state"))
}

/// The same, with `edit` applied to the configuration first.
pub async fn state_with(edit: impl FnOnce(&mut Config)) -> Arc<AppState> {
    init_tracing();
    let mut config = (*test_config()).clone();
    edit(&mut config);
    Arc::new(AppState::lazy(Arc::new(config)).await.expect("state"))
}

/// A password that satisfies every rule, and that no test logs in with by
/// accident.
pub const SOUND_PASSWORD: &str = "Test-only-127";

/// A request id no other test uses.
pub fn random_request_id() -> String {
    format!("req-{}", random::hex(8))
}

/// A username no other run has used. Usernames start with a letter.
pub fn unique_username(prefix: &str) -> String {
    format!("{}{}", prefix.to_ascii_lowercase(), random::hex(8))
}

/// A client nobody else in this test run is using. The address is random so
/// that the per-address rate limits of one test never trip another.
pub fn any_client() -> ClientInfo {
    // 10.x.y.z: a private range, one of 16 million addresses.
    let [_, a, b, c] = random::secret::<4>();
    ClientInfo {
        ip: Some(IpAddr::from([10, a, b, c])),
        user_agent: "estudy-test/1.0".to_owned(),
    }
}

/// A registered user who is logged in.
#[derive(Debug, Clone)]
pub struct Actor {
    pub id: i64,
    pub username: String,
    pub token: String,
    /// The session the token belongs to.
    pub session_id: String,
}

/// Register a user, which starts as a learner, and log in.
pub async fn new_user(state: &Arc<AppState>) -> Actor {
    let service = AuthService::new(state.clone());
    let client = any_client();
    let username = unique_username("actor");
    let registered = service
        .register(
            RegisterInput {
                username: username.clone(),
                password: SOUND_PASSWORD.to_owned(),
                display_name: None,
            },
            &client,
        )
        .await
        .expect("register");
    let login = service
        .login(
            LoginInput {
                username: username.clone(),
                password: SOUND_PASSWORD.to_owned(),
                captcha_id: None,
                captcha_code: None,
            },
            &client,
        )
        .await
        .expect("log in");
    Actor {
        id: registered.id,
        session_id: session_id_of(&login.tokens.refresh_cookie).to_owned(),
        username,
        token: login.tokens.access_token,
    }
}

/// The session a refresh cookie belongs to: everything before the dot.
pub fn session_id_of(refresh_cookie: &str) -> &str {
    refresh_cookie
        .split('.')
        .next()
        .filter(|id| !id.is_empty())
        .expect("a cookie value is `<session id>.<secret>`")
}

/// Another session for `username`, opened from `client`, who knows the
/// password every test user has.
pub async fn open_session(
    state: &Arc<AppState>,
    username: &str,
    client: &ClientInfo,
) -> LoginResult {
    AuthService::new(state.clone())
        .login(
            LoginInput {
                username: username.to_owned(),
                password: SOUND_PASSWORD.to_owned(),
                captcha_id: None,
                captcha_code: None,
            },
            client,
        )
        .await
        .expect("open a session")
}

/// The session an access token was issued for.
pub fn session_id_in(state: &AppState, token: &str) -> String {
    state
        .jwt
        .verify(token)
        .expect("a token signed in this run")
        .sid
}

/// End every session the user has open, the way the application does.
pub async fn end_sessions(state: &AppState, user_id: i64) {
    SessionStore::from_state(state)
        .revoke_all(user_id)
        .await
        .expect("end the sessions");
}

/// A role of the test's own that grants exactly `codes`.
pub async fn role_granting(state: &AppState, codes: &[&str], data_scope: &str) -> i64 {
    let code = unique_username("role");
    let created = sqlx::query(
        "INSERT INTO `sys_role` (`name`, `code`, `description`, `data_scope`, `is_builtin`, `enabled`)
         VALUES (?, ?, '', ?, 0, 1)",
    )
    .bind(&code)
    .bind(&code)
    .bind(data_scope)
    .execute(&state.db)
    .await
    .expect("create the role")
    .last_insert_id();
    let role_id = i64::try_from(created).expect("an auto-increment id fits in i64");
    for code in codes {
        sqlx::query(
            "INSERT INTO `sys_role_permission` (`role_id`, `permission_id`)
             SELECT ?, `id` FROM `sys_permission` WHERE `code` = ?",
        )
        .bind(role_id)
        .bind(code)
        .execute(&state.db)
        .await
        .expect("grant a permission");
    }
    role_id
}

/// What the code that changes grants owes the cache, from the next request on.
pub async fn announce_change(state: &AppState) {
    PermissionService::from_state(state)
        .invalidate_all()
        .await
        .expect("announce the change");
}

/// An administrator's change, complete: the rows, then the announcement.
pub async fn give_role(state: &AppState, user_id: i64, role_id: i64) {
    sqlx::query("INSERT INTO `sys_user_role` (`user_id`, `role_id`) VALUES (?, ?)")
        .bind(user_id)
        .bind(role_id)
        .execute(&state.db)
        .await
        .expect("give the role");
    announce_change(state).await;
}

pub async fn take_role(state: &AppState, user_id: i64, role_id: i64) {
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ? AND `role_id` = ?")
        .bind(user_id)
        .bind(role_id)
        .execute(&state.db)
        .await
        .expect("take the role");
    announce_change(state).await;
}

/// The super administrator, and nothing else.
pub async fn super_administrator(state: &Arc<AppState>) -> Actor {
    let actor = new_user(state).await;
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(actor.id)
        .execute(&state.db)
        .await
        .expect("drop the learner role");
    let role: i64 = sqlx::query_scalar("SELECT `id` FROM `sys_role` WHERE `code` = 'super_admin'")
        .fetch_one(&state.db)
        .await
        .expect("the super administrator role exists");
    give_role(state, actor.id, role).await;
    actor
}

/// A user who holds exactly `codes`, on top of being a learner.
pub async fn user_with(state: &Arc<AppState>, codes: &[&str]) -> (Actor, i64) {
    let actor = new_user(state).await;
    let role = role_granting(state, codes, "SELF").await;
    give_role(state, actor.id, role).await;
    (actor, role)
}

/// Remove a role the test made, with its grants. The users who held it have
/// to be gone already.
pub async fn remove_role(state: &AppState, role_id: i64) {
    for statement in [
        "DELETE FROM `sys_role_permission` WHERE `role_id` = ?",
        "DELETE FROM `sys_role` WHERE `id` = ?",
    ] {
        sqlx::query(statement)
            .bind(role_id)
            .execute(&state.db)
            .await
            .expect("remove the role");
    }
}

/// Every permission the seed defines.
pub fn seeded_codes() -> Vec<&'static str> {
    estudy_backend::permission::seed::SYSTEM_PERMISSIONS.to_vec()
}

/// What a learner who also holds `more` is seen to hold: every permission the
/// migrations give a learner, and `more`, sorted the way the profile sorts
/// them. Built from the seed constants, so that a module added later is in
/// every list that asks this way, and nobody has to write it in by hand.
pub fn holding(more: &[&'static str]) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = estudy_backend::permission::seed::PRACTICE_PERMISSIONS
        .iter()
        .chain(estudy_backend::permission::seed::VOCAB_PERMISSIONS)
        .copied()
        .collect();
    codes.extend_from_slice(more);
    codes.sort_unstable();
    codes
}

/// Remove what a test left of its users and roles: their sessions too, which
/// live in Redis long after the rows are gone.
pub async fn clean_up(state: &AppState, actors: &[&Actor], roles: &[i64]) {
    for actor in actors {
        delete_test_user(state, &actor.username).await;
        sqlx::query("DELETE FROM `sys_operation_log` WHERE `username` = ?")
            .bind(&actor.username)
            .execute(&state.db)
            .await
            .expect("cleaning up operation logs");
    }
    for role in roles {
        remove_role(state, *role).await;
    }
}

/// Remove every key under the prefix of `state`'s Redis. For a test that gave
/// itself a prefix of its own: what its cache wrote outlives `clean_up`, and
/// the version counter never expires.
pub async fn forget_own_keys(state: &AppState) {
    use redis::AsyncCommands;

    let pattern = format!("{}*", state.config.redis.key_prefix);
    // The scan holds its connection until it is done with.
    let keys = {
        let mut redis = state.redis.clone();
        let mut found = redis
            .scan_match::<&str, String>(&pattern)
            .await
            .expect("look for the keys of this test");
        let mut keys = Vec::new();
        while let Some(key) = found.next_item().await {
            keys.push(key.expect("read the name of a key"));
        }
        keys
    };
    if !keys.is_empty() {
        let mut redis = state.redis.clone();
        let (): () = redis
            .del(&keys)
            .await
            .expect("remove the keys of this test");
    }
}

/// The operation logs written for `username`, oldest first.
pub async fn operation_logs(state: &AppState, username: &str) -> Vec<OperationRow> {
    sqlx::query_as(
        "SELECT `module`, `action`, `target`, `params`, `success`, `error_message`, `duration_ms`, `ip`, `request_id`
         FROM `sys_operation_log` WHERE `username` = ? ORDER BY `id`",
    )
    .bind(username)
    .fetch_all(&state.db)
    .await
    .expect("operation logs")
}

/// One row of `sys_operation_log`, as the tests read it.
pub type OperationRow = (
    String,
    String,
    String,
    Option<serde_json::Value>,
    bool,
    String,
    i64,
    Option<String>,
    String,
);

/// A request from an address no other call in this test run uses, carrying
/// `body` as JSON, and a bearer token when `token` is given.
pub fn json_request(
    method: Method,
    uri: &str,
    body: Option<&serde_json::Value>,
    token: Option<&str>,
) -> Request<Body> {
    let ip = any_client().ip.expect("an address");
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::USER_AGENT, "estudy-test/http")
        .extension(ConnectInfo(SocketAddr::new(ip, 40000)))
        .body(Body::empty())
        .expect("request");
    if let Some(body) = body {
        *request.body_mut() = Body::from(body.to_string());
        request.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
    }
    if let Some(token) = token {
        request.headers_mut().insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().expect("header"),
        );
    }
    request
}

/// Send a request and give its status, headers and JSON envelope.
pub async fn call(
    app: &Router,
    request: Request<Body>,
) -> (StatusCode, HeaderMap, serde_json::Value) {
    let response = send(app.clone(), request).await;
    let status = response.status();
    let headers = response.headers().clone();
    (status, headers, json_body(response).await)
}

/// Send several requests at once — each a method, an address, a JSON body
/// and whose token it is carried on — and give what answered each one. They
/// are on their way together, so each waits on the database where it must.
pub async fn answered_at_once(
    state: &Arc<AppState>,
    requests: Vec<(Method, String, serde_json::Value, String)>,
) -> Vec<(StatusCode, serde_json::Value)> {
    let mut asked = tokio::task::JoinSet::new();
    for (method, uri, body, token) in requests {
        let state = state.clone();
        asked.spawn(async move {
            call(
                &build_router(state),
                json_request(method, &uri, Some(&body), Some(&token)),
            )
            .await
        });
    }
    let mut answers = Vec::new();
    while let Some(answer) = asked.join_next().await {
        let (status, _, body) = answer.expect("the request was answered");
        answers.push((status, body));
    }
    answers
}

/// Remove the login attempts a test made on a name nobody has: there is no
/// user row to take them away with.
pub async fn forget_login_attempts(db: &MySqlPool, username: &str) {
    sqlx::query("DELETE FROM `sys_login_log` WHERE `username` = ?")
        .bind(username)
        .execute(db)
        .await
        .expect("cleaning up login logs");
}

/// Remove a user the test created, together with its sessions, roles,
/// practice sessions, cards, tasks, dictionaries and logs. The sessions go first: they
/// outlive the row by days, and until then each one holds a place in the
/// index of every session.
pub async fn delete_test_user(state: &AppState, username: &str) {
    let user: Option<(i64,)> = sqlx::query_as("SELECT `id` FROM `sys_user` WHERE `username` = ?")
        .bind(username)
        .fetch_optional(&state.db)
        .await
        .expect("looking up the user");
    let Some((id,)) = user else {
        return;
    };
    end_sessions(state, id).await;
    // No foreign key takes a user's practice sessions along, nor the turns
    // in them; and the place they took in the player's day is in Redis.
    for statement in [
        "DELETE FROM `biz_practice_turn`
         WHERE `session_id` IN (SELECT `id` FROM `biz_practice_session` WHERE `user_id` = ?)",
        "DELETE FROM biz_listening_best WHERE user_id = ?",
        "DELETE FROM biz_listening_session WHERE user_id = ?",
        "DELETE FROM `biz_practice_session` WHERE `user_id` = ?",
    ] {
        sqlx::query(statement)
            .bind(id)
            .execute(&state.db)
            .await
            .expect("cleaning up practice sessions");
    }
    {
        use redis::AsyncCommands;

        let mut redis = state.redis.clone();
        let day = chrono::Local::now().date_naive();
        let (): () = redis
            .del(format!(
                "{}practice:daily:{id}:{day}",
                state.config.redis.key_prefix
            ))
            .await
            .expect("cleaning up the day's count of sessions");
        let (): () = redis
            .del(format!(
                "{}vocab:create:{id}",
                state.config.redis.key_prefix
            ))
            .await
            .expect("cleaning up the hour's count of dictionaries");
    }
    // Nor their cards, tasks and the record of studying, nor their
    // dictionaries: a dictionary they built goes with them, and with it the
    // word its list alone brought into the pool.
    for statement in [
        "DELETE FROM `biz_vocab_study` WHERE `user_id` = ?",
        "DELETE FROM `biz_vocab_task` WHERE `user_id` = ?",
        "DELETE FROM `biz_vocab_card` WHERE `user_id` = ?",
        "DELETE FROM `biz_vocab_daily` WHERE `user_id` = ?",
        "DELETE FROM `biz_vocab_my_dictionary` WHERE `user_id` = ?",
        "DELETE FROM `biz_vocab_dictionary_word`
         WHERE `dictionary_id` IN (SELECT `id` FROM `biz_vocab_dictionary` WHERE `owner_user_id` = ?)",
        "DELETE FROM `biz_vocab_dictionary` WHERE `owner_user_id` = ?",
    ] {
        sqlx::query(statement)
            .bind(id)
            .execute(&state.db)
            .await
            .expect("cleaning up dictionaries");
    }
    // A word a list brought in has no owner written down. It is known by
    // its number, and taken away by it: one statement over the whole table
    // would lock rows that another test is writing at this very moment.
    let orphans: Vec<i64> = sqlx::query_scalar(
        "SELECT w.`id` FROM `biz_vocab_word` w
         WHERE w.`source` = 'custom'
           AND NOT EXISTS (SELECT 1 FROM `biz_vocab_dictionary_word` dw WHERE dw.`word_id` = w.`id`)",
    )
    .fetch_all(&state.db)
    .await
    .expect("looking up the words nothing uses");
    if !orphans.is_empty() {
        let mut taken =
            sqlx::QueryBuilder::<sqlx::MySql>::new("DELETE FROM `biz_vocab_word` WHERE `id` IN (");
        let mut numbers = taken.separated(", ");
        for id in &orphans {
            numbers.push_bind(id);
        }
        numbers.push_unseparated(")");
        taken
            .build()
            .execute(&state.db)
            .await
            .expect("cleaning up words brought in by lists");
    }
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .expect("cleaning up roles");
    sqlx::query("DELETE FROM `sys_user` WHERE `id` = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .expect("cleaning up the user");
    forget_login_attempts(&state.db, username).await;
}

/// A TCP port that was free a moment ago and is closed again.
pub fn dead_port() -> u16 {
    std::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .expect("bind an ephemeral port")
        .local_addr()
        .expect("ephemeral port")
        .port()
}

pub async fn get(app: Router, uri: &str) -> Response {
    send(
        app,
        Request::builder().uri(uri).body(Body::empty()).unwrap(),
    )
    .await
}

pub async fn send(app: Router, request: Request<Body>) -> Response {
    app.oneshot(request)
        .await
        .expect("a router never fails to respond")
}

pub async fn json_body(response: Response) -> serde_json::Value {
    let text = text_body(response).await;
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("response is not JSON ({error}): {text}"))
}

pub async fn text_body(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body");
    String::from_utf8_lossy(&bytes).into_owned()
}
