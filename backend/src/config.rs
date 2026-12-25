//! Configuration: where values come from and what counts as valid.
//!
//! Values are merged from three layers, later layers win:
//!
//! 1. `config/default.toml` (compiled into the binary)
//! 2. `config/<APP_ENV>.toml` (compiled into the binary: `test.toml` and
//!    `production.toml`)
//! 3. environment variables named `ESTUDY_<section>__<key>`
//!
//! The repository's `.env` is loaded first and never overrides a variable that
//! is already set. Secrets come from the environment only.
//!
//! Every rule lives in [`Config::validate`], which reports **all** problems at
//! once: an operator should not have to fix them one restart at a time.

use std::{
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;

use crate::shared::rules;

/// Default configuration, compiled into the binary.
const DEFAULT_TOML: &str = include_str!("../config/default.toml");
/// Overrides for `APP_ENV=test`, compiled into the binary.
const TEST_TOML: &str = include_str!("../config/test.toml");
/// Overrides for `APP_ENV=production`, compiled into the binary.
const PRODUCTION_TOML: &str = include_str!("../config/production.toml");

const ENV_PREFIX: &str = "ESTUDY";
const ENV_SEPARATOR: &str = "__";

const JWT_SECRET_MIN_LEN: usize = 32;
const INTERNAL_TOKEN_MIN_LEN: usize = 32;
const PASSWORD_MIN_LEN: usize = 8;

/// The weakest password hashing accepted in production, as recommended by
/// OWASP (19 MiB of memory, 2 passes). Development and test may go lower so
/// that they stay fast.
const ARGON2_MIN_MEMORY_KIB: u32 = 19 * 1024;
const ARGON2_MIN_ITERATIONS: u32 = 2;
/// The largest parallelism Argon2 allows.
const ARGON2_MAX_PARALLELISM: u32 = 255;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AppEnv {
    #[default]
    Development,
    Test,
    Production,
}

impl AppEnv {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Test => "test",
            Self::Production => "production",
        }
    }

    fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "development" | "dev" => Ok(Self::Development),
            "test" | "testing" => Ok(Self::Test),
            "production" | "prod" => Ok(Self::Production),
            other => Err(ConfigError::Invalid(vec![ConfigProblem::new(
                "APP_ENV",
                format!("无法识别的值 `{other}`，可选 development、test、production"),
            )])),
        }
    }
}

impl fmt::Display for AppEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A configuration value that must never be printed.
///
/// `Debug` shows only the length and `Display` shows `[REDACTED]`, so a struct
/// holding secrets can still be logged safely.
#[derive(Clone, Deserialize)]
#[serde(from = "String")]
pub struct Secret(String);

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl Secret {
    /// The underlying value. Call this only where the secret is actually used.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secret({} chars)", self.0.len())
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// True when the value is an obvious stand-in for a real secret.
pub fn is_placeholder_secret(value: &str) -> bool {
    let normalized: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();

    if normalized.is_empty() || normalized.starts_with("your") {
        return true;
    }
    if ["changeme", "changeit", "placeholder", "todo", "generate"]
        .iter()
        .any(|marker| normalized.contains(marker))
    {
        return true;
    }
    matches!(
        normalized.as_str(),
        "secret" | "password" | "example" | "test"
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigProblem {
    /// Where to fix it, written as the environment variable an operator would set.
    pub key: String,
    pub reason: String,
}

impl ConfigProblem {
    fn new(key: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            reason: reason.into(),
        }
    }
}

#[derive(Debug)]
pub enum ConfigError {
    /// The values could not be read or parsed.
    Load(config::ConfigError),
    /// The values were read but break a rule; lists every problem at once.
    Invalid(Vec<ConfigProblem>),
}

impl std::error::Error for ConfigError {}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(source) => write!(f, "配置无法读取：{source}"),
            Self::Invalid(problems) => {
                f.write_str("配置不合法：")?;
                for problem in problems {
                    write!(f, "\n  - {}: {}", problem.key, problem.reason)?;
                }
                Ok(())
            }
        }
    }
}

impl ConfigError {
    /// The individual problems, when the configuration was readable.
    pub fn problems(&self) -> &[ConfigProblem] {
        match self {
            Self::Load(_) => &[],
            Self::Invalid(problems) => problems,
        }
    }
}

// Every section struct has `deny_unknown_fields`: a typo in a key
// (`ESTUDY_DATABASE__PASSWORLD`) becomes a startup error instead of a silently
// ignored value. `Config` itself must not, because the repository scripts keep
// their own `ESTUDY_*` variables in the same `.env`; those are checked
// explicitly by `unknown_sections`.
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub app: AppConfig,
    pub server: ServerConfig,
    pub log: LogConfig,
    pub database: DbConfig,
    pub migration: DbConfig,
    pub redis: RedisConfig,
    pub auth: AuthConfig,
    pub ai: AiConfig,
    pub practice: PracticeConfig,
    pub vocab: VocabConfig,
    pub storage: StorageConfig,
    /// Which environment layer was applied. Set by the loader, not configurable.
    #[serde(skip)]
    pub env: AppEnv,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppConfig {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub request_timeout_secs: u64,
    pub body_limit_bytes: usize,
    /// Whether a reverse proxy in front of this service sets
    /// `X-Forwarded-For` truthfully. Off by default: the header is otherwise
    /// whatever the client sent.
    pub trust_forwarded_for: bool,
    /// Whether the interface document is served, at `/api/docs` and
    /// `/api/docs/openapi.json`, to anybody who asks. On for development;
    /// production keeps it to itself unless told otherwise.
    pub docs_enabled: bool,
}

impl ServerConfig {
    pub fn request_timeout(&self) -> Duration {
        Duration::from_secs(self.request_timeout_secs)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    Json,
    Console,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogConfig {
    pub level: String,
    pub format: LogFormat,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DbConfig {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub user: String,
    pub password: Secret,
    pub max_connections: u32,
    pub acquire_timeout_secs: u64,
}

impl DbConfig {
    /// `user@host:port/name`. Never includes the password.
    pub fn describe(&self) -> String {
        format!("{}@{}:{}/{}", self.user, self.host, self.port, self.name)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedisConfig {
    pub host: String,
    pub port: u16,
    pub password: Secret,
    pub key_prefix: String,
    pub connection_timeout_ms: u64,
}

impl RedisConfig {
    pub fn connection_timeout(&self) -> Duration {
        Duration::from_millis(self.connection_timeout_ms)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthConfig {
    pub jwt_secret: Secret,
    pub access_token_ttl_secs: i64,
    pub refresh_token_ttl_secs: i64,
    pub max_sessions_per_user: u32,
    /// Whether `/auth/register` creates accounts. Turn off for installations
    /// whose administrators create every account.
    pub registration_enabled: bool,
    /// Failed logins on one account before it is locked.
    pub max_failed_attempts: u32,
    /// How long a lock lasts.
    pub lockout_secs: i64,
    /// Failed logins on one account before a captcha is required.
    pub captcha_after_failures: u32,
    /// How long an issued captcha may be used.
    pub captcha_ttl_secs: i64,
    /// Captchas one address may ask for per minute.
    pub captcha_rate_limit_per_minute: u32,
    /// Login attempts one address may make per minute.
    pub login_rate_limit_per_minute: u32,
    /// Registrations one address may make per minute.
    pub register_rate_limit_per_minute: u32,
    /// Token renewals one address may make per minute. One client renews
    /// about once per access token, so this is generous.
    pub refresh_rate_limit_per_minute: u32,
    /// The account created when the database has no users yet.
    pub admin_username: String,
    /// Its initial password. Only read on that first start; empty means "do
    /// not create it", and the service then refuses to start with empty user
    /// table and says why.
    pub admin_initial_password: Secret,
    /// Name of the cookie that carries the refresh token.
    pub refresh_cookie_name: String,
    /// Whether that cookie is sent over HTTPS only. Must be on in production.
    pub cookie_secure: bool,
    /// Argon2 cost for password hashing.
    pub argon2_memory_kib: u32,
    pub argon2_iterations: u32,
    pub argon2_parallelism: u32,
}

/// The name the refresh cookie goes by unless a configuration says
/// otherwise. `default.toml` names the same one, and a test holds the two
/// together. For what is written from the defaults alone, where there is no
/// whole configuration to read it from: the snapshot of the interface
/// document.
pub const DEFAULT_REFRESH_COOKIE_NAME: &str = "estudy_refresh";

impl AuthConfig {
    pub fn access_token_ttl(&self) -> Duration {
        Duration::from_secs(self.access_token_ttl_secs.unsigned_abs())
    }

    pub fn refresh_token_ttl(&self) -> Duration {
        Duration::from_secs(self.refresh_token_ttl_secs.unsigned_abs())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiConfig {
    pub base_url: String,
    pub internal_token: Secret,
    pub dialogue_timeout_secs: u64,
    pub illustration_timeout_secs: u64,
    pub speech_timeout_secs: u64,
}

impl AiConfig {
    /// How long each kind of call may take. Each is longer than the AI
    /// service's own limit for it, so that the service gives up first and
    /// says why.
    pub fn dialogue_timeout(&self) -> Duration {
        Duration::from_secs(self.dialogue_timeout_secs)
    }

    pub fn illustration_timeout(&self) -> Duration {
        Duration::from_secs(self.illustration_timeout_secs)
    }

    pub fn speech_timeout(&self) -> Duration {
        Duration::from_secs(self.speech_timeout_secs)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PracticeConfig {
    /// How many sessions a player may start in a day. Only what a model wrote
    /// is counted. `0`: as many as they like.
    pub daily_session_limit: u32,
    /// How long starting a session may take. It waits for the AI service to
    /// write the dialogue and then to draw two pictures, and so must be
    /// allowed longer than the two together.
    pub start_timeout_secs: u64,
    /// How long a request for a turn waits for its lines to be read aloud.
    pub speech_wait_secs: u64,
}

impl PracticeConfig {
    pub fn start_timeout(&self) -> Duration {
        Duration::from_secs(self.start_timeout_secs)
    }

    pub fn speech_wait(&self) -> Duration {
        Duration::from_secs(self.speech_wait_secs)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VocabConfig {
    /// How many new words one task holds unless the user set another goal for
    /// the dictionary. Shown as "每日目标".
    pub per_day_default: u32,
    /// How many due reviews one task may hold, as a multiple of the daily
    /// goal.
    pub review_cap_multiple: u32,
    /// The longest one word may count towards the time studied, so that a tab
    /// left open does not read as hours of work.
    pub max_word_ms: i64,
    /// How many words a dictionary a user builds may hold.
    pub custom_dictionary_max_words: usize,
    /// How long a call for a word's example sentence may take.
    pub detail_timeout_secs: u64,
    /// How many times the model may be asked for one word's sentence and
    /// meaning before the word is left as it is.
    pub detail_max_attempts: u8,
}

impl VocabConfig {
    pub fn detail_timeout(&self) -> Duration {
        Duration::from_secs(self.detail_timeout_secs)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageConfig {
    pub data_dir: String,
}

impl StorageConfig {
    /// The data directory with a leading `~` expanded.
    pub fn data_dir(&self) -> PathBuf {
        expand_home(&self.data_dir)
    }
}

impl Config {
    /// Load the configuration selected by `APP_ENV` (default: development).
    pub fn load() -> Result<Self, ConfigError> {
        let env =
            std::env::var("APP_ENV").unwrap_or_else(|_| AppEnv::Development.as_str().to_string());
        Self::load_for(AppEnv::parse(&env)?)
    }

    /// Load the configuration for one environment: the compiled-in files, then
    /// `.env`, then environment variables.
    pub fn load_for(env: AppEnv) -> Result<Self, ConfigError> {
        load_dotenv();
        let settings = layered(env)
            .add_source(
                config::Environment::with_prefix(ENV_PREFIX)
                    // Without this the crate would reuse the key separator
                    // after the prefix and look for `ESTUDY__DATABASE__...`.
                    .prefix_separator("_")
                    .separator(ENV_SEPARATOR)
                    .ignore_empty(false),
            )
            .build()
            .map_err(ConfigError::Load)?;
        Self::from_settings(settings, env)
    }

    /// The compiled-in configuration for one environment, without `.env` or
    /// environment variables. Tests use it as a known-good starting point.
    pub fn baked(env: AppEnv) -> Result<Self, ConfigError> {
        let settings = layered(env).build().map_err(ConfigError::Load)?;
        Self::from_settings(settings, env)
    }

    pub fn from_settings(settings: config::Config, env: AppEnv) -> Result<Self, ConfigError> {
        let unknown = unknown_sections(&settings);
        if !unknown.is_empty() {
            return Err(ConfigError::Invalid(unknown));
        }
        let mut config: Self = settings.try_deserialize().map_err(ConfigError::Load)?;
        config.env = env;
        let problems = config.validate();
        if problems.is_empty() {
            Ok(config)
        } else {
            Err(ConfigError::Invalid(problems))
        }
    }

    /// Check every rule and return all violations.
    pub fn validate(&self) -> Vec<ConfigProblem> {
        let mut problems = Vec::new();

        if self.app.name.trim().is_empty() {
            problems.push(problem("app", "name", "不能为空"));
        }

        let server = &self.server;
        if server.host.trim().is_empty() {
            problems.push(problem("server", "host", "不能为空"));
        }
        if server.port == 0 {
            problems.push(problem("server", "port", "必须在 1 到 65535 之间"));
        }
        if server.request_timeout_secs == 0 {
            problems.push(problem("server", "request_timeout_secs", "必须大于 0"));
        }
        if server.body_limit_bytes < 1024 {
            problems.push(problem("server", "body_limit_bytes", "不能小于 1024 字节"));
        }

        if let Err(error) = tracing_subscriber::EnvFilter::try_new(&self.log.level) {
            problems.push(problem(
                "log",
                "level",
                format!("不是合法的日志级别：{error}"),
            ));
        }

        for (section, db) in [("database", &self.database), ("migration", &self.migration)] {
            if db.host.trim().is_empty() {
                problems.push(problem(section, "host", "不能为空"));
            }
            if db.port == 0 {
                problems.push(problem(section, "port", "必须在 1 到 65535 之间"));
            }
            if db.name.trim().is_empty() {
                problems.push(problem(section, "name", "不能为空"));
            }
            if db.user.trim().is_empty() {
                problems.push(problem(section, "user", "请填写数据库账号"));
            }
            check_secret(
                &mut problems,
                section,
                "password",
                &db.password,
                PASSWORD_MIN_LEN,
            );
        }
        if self.database.max_connections == 0 {
            problems.push(problem("database", "max_connections", "必须大于 0"));
        }

        let redis = &self.redis;
        if redis.host.trim().is_empty() {
            problems.push(problem("redis", "host", "不能为空"));
        }
        if redis.port == 0 {
            problems.push(problem("redis", "port", "必须在 1 到 65535 之间"));
        }
        if !redis.key_prefix.ends_with(':') {
            problems.push(problem("redis", "key_prefix", "必须以冒号结尾"));
        }
        check_secret(
            &mut problems,
            "redis",
            "password",
            &redis.password,
            PASSWORD_MIN_LEN,
        );

        let auth = &self.auth;
        check_secret(
            &mut problems,
            "auth",
            "jwt_secret",
            &auth.jwt_secret,
            JWT_SECRET_MIN_LEN,
        );
        if auth.access_token_ttl_secs <= 0
            || auth.refresh_token_ttl_secs <= 0
            || auth.access_token_ttl_secs >= auth.refresh_token_ttl_secs
        {
            problems.push(problem(
                "auth",
                "access_token_ttl_secs",
                "访问令牌的有效期必须大于 0，并且短于刷新令牌的有效期",
            ));
        }
        if auth.max_sessions_per_user == 0 {
            problems.push(problem("auth", "max_sessions_per_user", "必须大于 0"));
        }
        if self.env == AppEnv::Production && auth.jwt_secret.expose().starts_with("test-only-") {
            problems.push(problem(
                "auth",
                "jwt_secret",
                "production 环境不能使用测试密钥",
            ));
        }

        for (key, value) in [
            ("max_failed_attempts", auth.max_failed_attempts),
            ("captcha_after_failures", auth.captcha_after_failures),
            (
                "captcha_rate_limit_per_minute",
                auth.captcha_rate_limit_per_minute,
            ),
            (
                "login_rate_limit_per_minute",
                auth.login_rate_limit_per_minute,
            ),
            (
                "register_rate_limit_per_minute",
                auth.register_rate_limit_per_minute,
            ),
            (
                "refresh_rate_limit_per_minute",
                auth.refresh_rate_limit_per_minute,
            ),
        ] {
            if value == 0 {
                problems.push(problem("auth", key, "必须大于 0"));
            }
        }
        if auth.lockout_secs <= 0 {
            problems.push(problem("auth", "lockout_secs", "必须大于 0"));
        }
        if auth.captcha_ttl_secs <= 0 {
            problems.push(problem("auth", "captcha_ttl_secs", "必须大于 0"));
        }
        // At or above the lock threshold a captcha could never be shown.
        if auth.captcha_after_failures >= auth.max_failed_attempts {
            problems.push(problem(
                "auth",
                "captcha_after_failures",
                "必须小于 max_failed_attempts，否则验证码永远用不上",
            ));
        }

        if !rules::is_valid_username(&auth.admin_username) {
            problems.push(problem(
                "auth",
                "admin_username",
                "必须是 3 到 32 位，以字母开头，只含字母、数字和下划线",
            ));
        }
        check_admin_password(&mut problems, auth);
        if !is_cookie_name(&auth.refresh_cookie_name) {
            problems.push(problem(
                "auth",
                "refresh_cookie_name",
                "长度须在 1 到 64 之间，只能含字母、数字、_、- 和 .",
            ));
        }
        if self.env == AppEnv::Production && !auth.cookie_secure {
            problems.push(problem(
                "auth",
                "cookie_secure",
                "production 环境必须开启：刷新 Cookie 只能通过 HTTPS 发送",
            ));
        }

        // Argon2 needs at least 8 KiB of memory per lane.
        if auth.argon2_parallelism == 0 || auth.argon2_parallelism > ARGON2_MAX_PARALLELISM {
            problems.push(problem(
                "auth",
                "argon2_parallelism",
                format!("必须在 1 到 {ARGON2_MAX_PARALLELISM} 之间"),
            ));
        }
        if auth.argon2_iterations == 0 {
            problems.push(problem("auth", "argon2_iterations", "必须大于 0"));
        }
        if auth.argon2_memory_kib < 8u32.saturating_mul(auth.argon2_parallelism.max(1)) {
            problems.push(problem(
                "auth",
                "argon2_memory_kib",
                "至少要是 argon2_parallelism 的 8 倍",
            ));
        }
        if self.env == AppEnv::Production {
            if auth.argon2_memory_kib < ARGON2_MIN_MEMORY_KIB {
                problems.push(problem(
                    "auth",
                    "argon2_memory_kib",
                    format!("production 环境不能低于 {ARGON2_MIN_MEMORY_KIB}"),
                ));
            }
            if auth.argon2_iterations < ARGON2_MIN_ITERATIONS {
                problems.push(problem(
                    "auth",
                    "argon2_iterations",
                    format!("production 环境不能低于 {ARGON2_MIN_ITERATIONS}"),
                ));
            }
        }

        let ai = &self.ai;
        if !(ai.base_url.starts_with("http://") || ai.base_url.starts_with("https://")) {
            problems.push(problem("ai", "base_url", "必须以 http:// 或 https:// 开头"));
        }
        check_secret(
            &mut problems,
            "ai",
            "internal_token",
            &ai.internal_token,
            INTERNAL_TOKEN_MIN_LEN,
        );
        for (key, secs) in [
            ("dialogue_timeout_secs", ai.dialogue_timeout_secs),
            ("illustration_timeout_secs", ai.illustration_timeout_secs),
            ("speech_timeout_secs", ai.speech_timeout_secs),
        ] {
            if secs == 0 {
                problems.push(problem("ai", key, "必须大于 0"));
            }
        }

        // Starting a session waits for the dialogue and then for the pictures.
        // Under a limit shorter than the two, the player would be cut off
        // just before what they waited for is kept.
        let practice = &self.practice;
        let longest_start = ai
            .dialogue_timeout_secs
            .saturating_add(ai.illustration_timeout_secs);
        if practice.start_timeout_secs <= longest_start {
            problems.push(problem(
                "practice",
                "start_timeout_secs",
                format!(
                    "必须大于 ai 的 dialogue_timeout_secs 与 illustration_timeout_secs 之和（现在是 {longest_start}）"
                ),
            ));
        }
        if practice.speech_wait_secs == 0 {
            problems.push(problem("practice", "speech_wait_secs", "必须大于 0"));
        }

        let vocab = &self.vocab;
        if !(1..=100).contains(&vocab.per_day_default) {
            problems.push(problem("vocab", "per_day_default", "必须在 1 到 100 之间"));
        }
        if vocab.review_cap_multiple == 0 {
            problems.push(problem("vocab", "review_cap_multiple", "必须大于 0"));
        }
        for (key, value) in [
            ("max_word_ms", vocab.max_word_ms),
            (
                "custom_dictionary_max_words",
                i64::try_from(vocab.custom_dictionary_max_words).unwrap_or(i64::MAX),
            ),
            (
                "detail_timeout_secs",
                i64::try_from(vocab.detail_timeout_secs).unwrap_or(i64::MAX),
            ),
            ("detail_max_attempts", i64::from(vocab.detail_max_attempts)),
        ] {
            if value <= 0 {
                problems.push(problem("vocab", key, "必须大于 0"));
            }
        }

        if self.storage.data_dir.trim().is_empty() {
            problems.push(problem("storage", "data_dir", "不能为空"));
        }

        problems
    }
}

/// The top-level keys this service understands.
const SECTIONS: &[&str] = &[
    "app",
    "server",
    "log",
    "database",
    "migration",
    "redis",
    "auth",
    "ai",
    "practice",
    "vocab",
    "storage",
];

/// Top-level keys that come from the repository scripts' `ESTUDY_*` variables
/// and live in the same `.env`.
const SCRIPT_OWNED_KEYS: &[&str] = &[
    "mysql_basedir",
    "mysql_root_password",
    "mysql_port",
    "data_dir",
];

/// Every section struct rejects unknown fields, which catches typos inside a
/// section. The top level cannot do the same (the scripts' keys would fail
/// too), so unknown top-level keys are reported here: one typo'd section name
/// would otherwise make the whole section fall back to its defaults.
fn unknown_sections(settings: &config::Config) -> Vec<ConfigProblem> {
    let config::ValueKind::Table(top_level) = &settings.cache.kind else {
        return Vec::new();
    };
    top_level
        .keys()
        .filter(|key| {
            !SECTIONS.contains(&key.as_str()) && !SCRIPT_OWNED_KEYS.contains(&key.as_str())
        })
        .map(|key| {
            let variable = format!(
                "{ENV_PREFIX}_{}",
                key.to_uppercase().replace('.', ENV_SEPARATOR)
            );
            ConfigProblem::new(variable, "不是本服务认识的配置项，请检查拼写")
        })
        .collect()
}

/// The compiled-in files for one environment, as the first layers of a builder.
fn layered(env: AppEnv) -> config::ConfigBuilder<config::builder::DefaultState> {
    let builder = config::Config::builder().add_source(config::File::from_str(
        DEFAULT_TOML,
        config::FileFormat::Toml,
    ));
    match env {
        AppEnv::Test => {
            builder.add_source(config::File::from_str(TEST_TOML, config::FileFormat::Toml))
        }
        AppEnv::Production => builder.add_source(config::File::from_str(
            PRODUCTION_TOML,
            config::FileFormat::Toml,
        )),
        AppEnv::Development => builder,
    }
}

/// The initial administrator's password, when one is given. It obeys the same
/// rules as any user's password, except that the list of common passwords is
/// checked when the account is actually created.
fn check_admin_password(problems: &mut Vec<ConfigProblem>, auth: &AuthConfig) {
    const KEY: &str = "admin_initial_password";
    let password = auth.admin_initial_password.expose();
    let reason = if password.is_empty() {
        return;
    } else if is_placeholder_secret(password) {
        "是占位值，必须换成真实的密码".to_owned()
    } else {
        match rules::check_password(password, &auth.admin_username) {
            // The same rules as for any account.
            Err(reason) => reason.to_owned(),
            Ok(()) => return,
        }
    };
    problems.push(problem("auth", KEY, reason));
}

/// The characters a cookie name may contain (RFC 6265 token, narrowed to
/// what is easy to type and to read).
fn is_cookie_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn check_secret(
    problems: &mut Vec<ConfigProblem>,
    section: &str,
    key: &str,
    secret: &Secret,
    min_len: usize,
) {
    let reason = if secret.is_empty() {
        Some("没有设置".to_string())
    } else if is_placeholder_secret(secret.expose()) {
        Some("是占位值，必须换成真实的密钥".to_string())
    } else if secret.len() < min_len {
        Some(format!("太短，至少需要 {min_len} 个字符"))
    } else {
        None
    };
    if let Some(reason) = reason {
        problems.push(problem(section, key, reason));
    }
}

/// The environment variable an operator would set for `section.key`.
fn env_key(section: &str, key: &str) -> String {
    format!(
        "{ENV_PREFIX}_{}__{}",
        section.to_uppercase(),
        key.to_uppercase()
    )
}

fn problem(section: &str, key: &str, reason: impl Into<String>) -> ConfigProblem {
    ConfigProblem::new(env_key(section, key), reason)
}

fn load_dotenv() {
    if let Ok(path) = std::env::var("ESTUDY_ENV_FILE") {
        let _ = dotenvy::from_path(&path);
        return;
    }
    if let Some(dir) = find_dotenv_dir() {
        let _ = dotenvy::from_path(dir.join(".env"));
    }
}

/// Walk up from the current directory to the nearest `.env`.
fn find_dotenv_dir() -> Option<PathBuf> {
    std::env::current_dir()
        .ok()?
        .ancestors()
        .find(|dir| dir.join(".env").is_file())
        .map(Path::to_path_buf)
}

fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => match std::env::var_os("HOME") {
            Some(home) => Path::new(&home).join(rest),
            None => PathBuf::from(path),
        },
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Secrets that satisfy every rule, as TOML, with `auth_body` as the
    /// content of the `[auth]` table.
    fn valid_toml(auth_body: &str) -> String {
        format!(
            "[database]\npassword = \"db-password-0123456789\"\n\
             [migration]\npassword = \"ddl-password-0123456789\"\n\
             [redis]\npassword = \"redis-password-0123456789\"\n\
             [auth]\n{auth_body}\n\
             [ai]\ninternal_token = \"abcdef0123456789abcdef0123456789abcdef\"\n"
        )
    }

    /// The valid baseline with one jwt secret.
    fn valid(jwt_secret: &str) -> String {
        valid_toml(&format!("jwt_secret = \"{jwt_secret}\""))
    }

    const VALID_JWT_LINE: &str = "jwt_secret = \"0123456789abcdef0123456789abcdef0123456789\"";

    /// The compiled-in defaults plus one TOML snippet on top.
    fn config_from(overrides: &str, env: AppEnv) -> Result<Config, ConfigError> {
        let settings = layered(AppEnv::Development)
            .add_source(config::File::from_str(overrides, config::FileFormat::Toml))
            .build()
            .expect("static TOML snippets are well formed");
        Config::from_settings(settings, env)
    }

    fn problem_keys(error: &ConfigError) -> Vec<String> {
        match error {
            ConfigError::Load(error) => {
                panic!("expected validation problems, got a load error: {error}")
            }
            ConfigError::Invalid(problems) => problems.iter().map(|p| p.key.clone()).collect(),
        }
    }

    #[test]
    fn rejects_missing_secrets_and_lists_every_problem() {
        let error = config_from("", AppEnv::Development).unwrap_err();
        let keys = problem_keys(&error);
        for key in [
            "ESTUDY_DATABASE__PASSWORD",
            "ESTUDY_MIGRATION__PASSWORD",
            "ESTUDY_REDIS__PASSWORD",
            "ESTUDY_AUTH__JWT_SECRET",
            "ESTUDY_AI__INTERNAL_TOKEN",
        ] {
            assert!(
                keys.contains(&key.to_string()),
                "expected {key} in {keys:?}"
            );
        }
        assert_eq!(
            keys.len(),
            5,
            "every problem at once, and nothing else: {keys:?}"
        );
    }

    #[test]
    fn rejects_short_jwt_secret() {
        let error = config_from(&valid("only-sixteen-char"), AppEnv::Development).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("ESTUDY_AUTH__JWT_SECRET"), "{text}");
        assert!(text.contains("32"), "{text}");
    }

    #[test]
    fn rejects_placeholder_secret() {
        for placeholder in ["changeme", "change-me-change-me-change-me-change-me"] {
            let error = config_from(&valid(placeholder), AppEnv::Development).unwrap_err();
            let text = error.to_string();
            assert!(text.contains("ESTUDY_AUTH__JWT_SECRET"), "{text}");
            assert!(text.contains("占位值"), "{text}");
        }
    }

    #[test]
    fn rejects_test_secret_in_production() {
        let error = build(
            AppEnv::Production,
            "[auth]\njwt_secret = \"test-only-jwt-secret-0123456789abcdef0123456789abcdef\"",
            AppEnv::Production,
        )
        .unwrap_err();
        assert_eq!(
            problem_keys(&error),
            vec!["ESTUDY_AUTH__JWT_SECRET".to_string()]
        );
    }

    #[test]
    fn the_same_test_secret_is_fine_outside_production() {
        config_from(
            &valid("test-only-jwt-secret-0123456789abcdef0123456789abcdef"),
            AppEnv::Test,
        )
        .expect("test secrets are allowed in test");
    }

    #[test]
    fn rejects_unknown_key_inside_a_section() {
        let error = config_from(
            &valid_toml(&format!("{VALID_JWT_LINE}\npasswword = 1")),
            AppEnv::Development,
        )
        .unwrap_err();
        let text = error.to_string();
        assert!(matches!(error, ConfigError::Load(_)), "{text}");
        assert!(text.contains("passwword"), "name the offending key: {text}");
    }

    #[test]
    fn rejects_unknown_section_from_the_environment() {
        // `ESTUDY_DATABSE__PASSWORD` is a typo: nothing may quietly fall back
        // to a default because of one wrong letter in a section name.
        let settings = layered(AppEnv::Development)
            .add_source(
                config::Environment::with_prefix("ESTUDY")
                    .prefix_separator("_")
                    .separator("__")
                    .source(Some(
                        [("ESTUDY_DATABSE__PASSWORD".to_owned(), "x".to_owned())]
                            .into_iter()
                            .collect(),
                    )),
            )
            .build()
            .unwrap();
        let error = Config::from_settings(settings, AppEnv::Development).unwrap_err();
        // Reported by section: one unknown section, however many keys sit under it.
        assert_eq!(problem_keys(&error), vec!["ESTUDY_DATABSE".to_string()]);
    }

    #[test]
    fn script_owned_variables_do_not_count_as_unknown_sections() {
        let settings = layered(AppEnv::Test)
            .add_source(
                config::Environment::with_prefix("ESTUDY")
                    .prefix_separator("_")
                    .separator("__")
                    .source(Some(
                        [
                            ("ESTUDY_MYSQL_BASEDIR".to_owned(), "/opt/mysql".to_owned()),
                            ("ESTUDY_MYSQL_ROOT_PASSWORD".to_owned(), "x".to_owned()),
                            ("ESTUDY_DATA_DIR".to_owned(), "/tmp/estudy".to_owned()),
                        ]
                        .into_iter()
                        .collect(),
                    )),
            )
            .build()
            .unwrap();
        // They are ignored, so the only problems left are the missing passwords.
        let error = Config::from_settings(settings, AppEnv::Test).unwrap_err();
        assert_eq!(
            problem_keys(&error),
            vec![
                "ESTUDY_DATABASE__PASSWORD".to_string(),
                "ESTUDY_MIGRATION__PASSWORD".to_string(),
                "ESTUDY_REDIS__PASSWORD".to_string(),
            ]
        );
    }

    #[test]
    fn rejects_access_token_that_outlives_the_refresh_token() {
        let error = config_from(
            &valid_toml(&format!(
                "{VALID_JWT_LINE}\naccess_token_ttl_secs = 99999999"
            )),
            AppEnv::Development,
        )
        .unwrap_err();
        assert_eq!(
            problem_keys(&error),
            vec!["ESTUDY_AUTH__ACCESS_TOKEN_TTL_SECS".to_string()]
        );
    }

    #[test]
    fn accepts_complete_input() {
        let config = config_from(
            &valid("0123456789abcdef0123456789abcdef0123456789"),
            AppEnv::Development,
        )
        .expect("valid config");
        assert_eq!(config.server.port, 8000);
        assert_eq!(config.database.name, "estudy");
        assert_eq!(config.env, AppEnv::Development);
    }

    #[test]
    fn baked_config_fails_closed_without_the_environment() {
        // The compiled-in files carry no passwords on purpose. Without the
        // environment the service must refuse to start.
        let error = Config::baked(AppEnv::Test).unwrap_err();
        assert_eq!(
            problem_keys(&error),
            vec![
                "ESTUDY_DATABASE__PASSWORD".to_string(),
                "ESTUDY_MIGRATION__PASSWORD".to_string(),
                "ESTUDY_REDIS__PASSWORD".to_string(),
            ]
        );
    }

    #[test]
    fn environment_variables_map_onto_sections() {
        // `ESTUDY_<section>__<key>` must reach `<section>.<key>`, with a single
        // underscore after the prefix. A regression here would make every
        // secret look missing at startup.
        let source = config::Environment::with_prefix("ESTUDY_TEST_ENV_MAP")
            .prefix_separator("_")
            .separator("__")
            .ignore_empty(false)
            .source(Some(
                [
                    (
                        "ESTUDY_TEST_ENV_MAP_DATABASE__PASSWORD".to_owned(),
                        "x".to_owned(),
                    ),
                    ("ESTUDY_TEST_ENV_MAP_UNRELATED".to_owned(), "y".to_owned()),
                    ("SOMETHING_ELSE".to_owned(), "z".to_owned()),
                ]
                .into_iter()
                .collect(),
            ));
        use config::Source;
        let collected = source
            .collect()
            .expect("the environment source never fails");
        assert!(collected.contains_key("database.password"));
        assert!(collected.contains_key("unrelated"));
        assert!(!collected.contains_key("something_else"));
    }

    #[test]
    fn placeholder_detection() {
        for placeholder in [
            "",
            "changeme",
            "CHANGE-ME",
            "__GENERATE__",
            "your-secret-here",
            "todo",
        ] {
            assert!(is_placeholder_secret(placeholder), "{placeholder:?}");
        }
        for real in [
            "0123456789abcdef0123456789abcdef",
            "test-only-0123456789-_-0123456789",
            "test-only-jwt-secret-0123456789abcdef0123456789abcdef",
        ] {
            assert!(!is_placeholder_secret(real), "{real:?}");
        }
    }

    /// The compiled-in layers of `layers`, then every secret an environment
    /// needs, then `overrides` (a TOML fragment with its own `[section]`
    /// lines), validated as `validate_as`.
    fn build(layers: AppEnv, overrides: &str, validate_as: AppEnv) -> Result<Config, ConfigError> {
        let settings = layered(layers)
            .add_source(config::File::from_str(
                &valid("0123456789abcdef0123456789abcdef0123456789"),
                config::FileFormat::Toml,
            ))
            .add_source(config::File::from_str(overrides, config::FileFormat::Toml))
            .build()
            .expect("static TOML snippets are well formed");
        Config::from_settings(settings, validate_as)
    }

    /// `overrides`, a `[auth]` fragment, on top of the development defaults.
    fn auth_with(overrides: &str) -> String {
        format!("[auth]\n{VALID_JWT_LINE}\n{overrides}")
    }

    const VALID_ADMIN_PASSWORD: &str = "initial-password-9f3a";

    #[test]
    fn rejects_placeholder_admin_password() {
        for bad in ["changeme", "your-password-here", "__GENERATE__", "password"] {
            let error = build(
                AppEnv::Development,
                &auth_with(&format!(
                    "admin_username = \"someone\"\nadmin_initial_password = \"{bad}\""
                )),
                AppEnv::Development,
            )
            .unwrap_err();
            assert!(
                problem_keys(&error).contains(&"ESTUDY_AUTH__ADMIN_INITIAL_PASSWORD".to_string()),
                "{bad:?} was accepted"
            );
        }
    }

    #[test]
    fn rejects_an_admin_password_that_breaks_the_password_rule() {
        for (bad, why) in [
            ("short", "too short"),
            (&"x".repeat(65), "too long"),
            ("admin", "the same as the username"),
            ("password123", "on the common list"),
            ("onlyletters", "letters and nothing else"),
        ] {
            let error = build(
                AppEnv::Development,
                &auth_with(&format!(
                    "admin_username = \"admin\"\nadmin_initial_password = \"{bad}\""
                )),
                AppEnv::Development,
            )
            .unwrap_err();
            assert!(
                problem_keys(&error).contains(&"ESTUDY_AUTH__ADMIN_INITIAL_PASSWORD".to_string()),
                "{why} was accepted"
            );
        }
    }

    #[test]
    fn accepts_a_sound_admin_password_and_no_password_at_all() {
        for password in [VALID_ADMIN_PASSWORD, ""] {
            build(
                AppEnv::Development,
                &auth_with(&format!(
                    "admin_username = \"admin\"\nadmin_initial_password = \"{password}\""
                )),
                AppEnv::Development,
            )
            .expect("valid");
        }
    }

    #[test]
    fn rejects_a_malformed_admin_username() {
        for bad in ["", "ab", "1admin", "has space", "has-dash", &"a".repeat(33)] {
            let error = build(
                AppEnv::Development,
                &auth_with(&format!("admin_username = \"{bad}\"")),
                AppEnv::Development,
            )
            .unwrap_err();
            assert!(
                problem_keys(&error).contains(&"ESTUDY_AUTH__ADMIN_USERNAME".to_string()),
                "{bad:?} was accepted"
            );
        }
    }

    #[test]
    fn rejects_an_unsafe_cookie_in_production() {
        // The defaults are right for local HTTP; production must say so
        // explicitly before the refresh cookie may travel without TLS.
        let error = build(
            AppEnv::Production,
            &auth_with("cookie_secure = false"),
            AppEnv::Production,
        )
        .unwrap_err();
        assert_eq!(
            problem_keys(&error),
            vec!["ESTUDY_AUTH__COOKIE_SECURE".to_string()]
        );
    }

    #[test]
    fn production_defaults_are_safe_once_secrets_are_set() {
        let config = build(AppEnv::Production, "", AppEnv::Production)
            .expect("the compiled-in production layer must be valid");
        assert!(
            config.auth.cookie_secure,
            "production.toml must secure the cookie"
        );
        assert!(!config.server.trust_forwarded_for);
        assert!(
            !config.server.docs_enabled,
            "production.toml must keep the interface document to itself"
        );
    }

    #[test]
    fn rejects_weak_hashing_parameters_in_production() {
        for (key, value) in [("argon2_memory_kib", "8192"), ("argon2_iterations", "1")] {
            let error = build(
                AppEnv::Production,
                &auth_with(&format!("{key} = {value}")),
                AppEnv::Production,
            )
            .unwrap_err();
            let expected = format!("ESTUDY_AUTH__{}", key.to_uppercase());
            assert!(problem_keys(&error).contains(&expected), "{key}");
        }
    }

    #[test]
    fn rejects_hashing_parameters_argon2_cannot_run() {
        let error = build(
            AppEnv::Development,
            &auth_with("argon2_memory_kib = 8\nargon2_parallelism = 2"),
            AppEnv::Development,
        )
        .unwrap_err();
        assert_eq!(
            problem_keys(&error),
            vec!["ESTUDY_AUTH__ARGON2_MEMORY_KIB".to_string()]
        );
    }

    #[test]
    fn test_parameters_are_weaker_than_production() {
        // Hashing is the slowest thing the auth tests do. The test layer is
        // allowed to be cheaper; production answers with its own floor.
        let test = build(AppEnv::Test, "", AppEnv::Test).expect("valid");
        let production = build(AppEnv::Production, "", AppEnv::Production).expect("valid");
        assert!(test.auth.argon2_memory_kib < production.auth.argon2_memory_kib);
        assert!(test.auth.argon2_iterations < production.auth.argon2_iterations);
        assert_eq!(production.auth.argon2_memory_kib, 19 * 1024);
        assert_eq!(production.auth.argon2_iterations, 2);
    }

    #[test]
    fn rejects_protection_thresholds_that_do_nothing() {
        for (key, value) in [
            ("max_failed_attempts", "0"),
            ("lockout_secs", "0"),
            ("captcha_after_failures", "0"),
            // At the lock threshold a captcha could never be shown.
            ("captcha_after_failures", "5"),
            ("captcha_ttl_secs", "0"),
            ("captcha_rate_limit_per_minute", "0"),
            ("login_rate_limit_per_minute", "0"),
            ("register_rate_limit_per_minute", "0"),
            ("refresh_rate_limit_per_minute", "0"),
        ] {
            let error = build(
                AppEnv::Development,
                &auth_with(&format!("{key} = {value}")),
                AppEnv::Development,
            )
            .unwrap_err();
            let expected = format!("ESTUDY_AUTH__{}", key.to_uppercase());
            assert!(problem_keys(&error).contains(&expected), "{key} = {value}");
        }
    }

    #[test]
    fn rejects_a_cookie_name_a_browser_would_refuse() {
        for bad in ["", "has space", "a;b"] {
            let error = build(
                AppEnv::Development,
                &auth_with(&format!("refresh_cookie_name = \"{bad}\"")),
                AppEnv::Development,
            )
            .unwrap_err();
            assert_eq!(
                problem_keys(&error),
                vec!["ESTUDY_AUTH__REFRESH_COOKIE_NAME".to_string()]
            );
        }
    }

    #[test]
    fn environment_variables_reach_the_new_keys() {
        // Every new setting must arrive from the environment under the name
        // the operator reads in `.env.example`, with its type intact.
        let source = config::Environment::with_prefix("ESTUDY")
            .prefix_separator("_")
            .separator("__")
            .ignore_empty(false)
            .source(Some(
                [
                    ("ESTUDY_AUTH__REGISTRATION_ENABLED", "false"),
                    ("ESTUDY_AUTH__ADMIN_USERNAME", "root_op"),
                    ("ESTUDY_AUTH__ADMIN_INITIAL_PASSWORD", VALID_ADMIN_PASSWORD),
                    ("ESTUDY_AUTH__COOKIE_SECURE", "true"),
                    ("ESTUDY_AUTH__REFRESH_COOKIE_NAME", "sid_refresh"),
                    ("ESTUDY_AUTH__MAX_FAILED_ATTEMPTS", "7"),
                    ("ESTUDY_AUTH__LOCKOUT_SECS", "600"),
                    ("ESTUDY_AUTH__CAPTCHA_AFTER_FAILURES", "2"),
                    ("ESTUDY_AUTH__CAPTCHA_TTL_SECS", "120"),
                    ("ESTUDY_AUTH__CAPTCHA_RATE_LIMIT_PER_MINUTE", "6"),
                    ("ESTUDY_AUTH__LOGIN_RATE_LIMIT_PER_MINUTE", "3"),
                    ("ESTUDY_AUTH__REGISTER_RATE_LIMIT_PER_MINUTE", "4"),
                    ("ESTUDY_AUTH__REFRESH_RATE_LIMIT_PER_MINUTE", "40"),
                    ("ESTUDY_AUTH__ARGON2_MEMORY_KIB", "4096"),
                    ("ESTUDY_AUTH__ARGON2_ITERATIONS", "3"),
                    ("ESTUDY_AUTH__ARGON2_PARALLELISM", "2"),
                    ("ESTUDY_SERVER__TRUST_FORWARDED_FOR", "true"),
                    ("ESTUDY_SERVER__DOCS_ENABLED", "false"),
                    ("ESTUDY_PRACTICE__DAILY_SESSION_LIMIT", "5"),
                    ("ESTUDY_PRACTICE__START_TIMEOUT_SECS", "240"),
                    ("ESTUDY_PRACTICE__SPEECH_WAIT_SECS", "4"),
                    ("ESTUDY_VOCAB__PER_DAY_DEFAULT", "35"),
                    ("ESTUDY_VOCAB__REVIEW_CAP_MULTIPLE", "2"),
                    ("ESTUDY_VOCAB__MAX_WORD_MS", "90000"),
                    ("ESTUDY_VOCAB__CUSTOM_DICTIONARY_MAX_WORDS", "500"),
                    ("ESTUDY_VOCAB__DETAIL_TIMEOUT_SECS", "20"),
                    ("ESTUDY_VOCAB__DETAIL_MAX_ATTEMPTS", "2"),
                ]
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
            ));
        let settings = layered(AppEnv::Development)
            .add_source(config::File::from_str(
                &valid("0123456789abcdef0123456789abcdef0123456789"),
                config::FileFormat::Toml,
            ))
            .add_source(source)
            .build()
            .unwrap();
        let config = Config::from_settings(settings, AppEnv::Development).expect("valid");
        let auth = &config.auth;
        assert!(!auth.registration_enabled);
        assert_eq!(auth.admin_username, "root_op");
        assert_eq!(auth.admin_initial_password.expose(), VALID_ADMIN_PASSWORD);
        assert!(auth.cookie_secure);
        assert_eq!(auth.refresh_cookie_name, "sid_refresh");
        assert_eq!(auth.max_failed_attempts, 7);
        assert_eq!(auth.lockout_secs, 600);
        assert_eq!(auth.captcha_after_failures, 2);
        assert_eq!(auth.captcha_ttl_secs, 120);
        assert_eq!(auth.captcha_rate_limit_per_minute, 6);
        assert_eq!(auth.login_rate_limit_per_minute, 3);
        assert_eq!(auth.register_rate_limit_per_minute, 4);
        assert_eq!(auth.refresh_rate_limit_per_minute, 40);
        assert_eq!(
            (
                auth.argon2_memory_kib,
                auth.argon2_iterations,
                auth.argon2_parallelism
            ),
            (4096, 3, 2)
        );
        assert!(config.server.trust_forwarded_for);
        assert!(!config.server.docs_enabled);
        let practice = &config.practice;
        assert_eq!(practice.daily_session_limit, 5);
        assert_eq!(practice.start_timeout_secs, 240);
        assert_eq!(practice.speech_wait_secs, 4);
        assert_eq!(practice.start_timeout(), Duration::from_secs(240));
        assert_eq!(practice.speech_wait(), Duration::from_secs(4));
        let vocab = &config.vocab;
        assert_eq!(vocab.per_day_default, 35);
        assert_eq!(vocab.review_cap_multiple, 2);
        assert_eq!(vocab.max_word_ms, 90_000);
        assert_eq!(vocab.custom_dictionary_max_words, 500);
        assert_eq!(vocab.detail_timeout_secs, 20);
        assert_eq!(vocab.detail_max_attempts, 2);
        assert_eq!(vocab.detail_timeout(), Duration::from_secs(20));
    }

    #[test]
    fn the_vocab_defaults_are_what_the_design_says() {
        // Every environment keeps them: neither layer says anything about
        // vocabulary study, so what is compiled in is what runs.
        for env in [AppEnv::Development, AppEnv::Test, AppEnv::Production] {
            let config = build(env, "", env).expect("valid");
            let vocab = &config.vocab;
            assert_eq!(vocab.per_day_default, 20, "{env}");
            assert_eq!(vocab.review_cap_multiple, 3, "{env}");
            assert_eq!(vocab.max_word_ms, 120_000, "{env}");
            assert_eq!(vocab.custom_dictionary_max_words, 2000, "{env}");
            assert_eq!(vocab.detail_timeout_secs, 30, "{env}");
            assert_eq!(vocab.detail_max_attempts, 3, "{env}");
            assert_eq!(vocab.detail_timeout(), Duration::from_secs(30), "{env}");
        }
    }

    #[test]
    fn vocab_settings_outside_their_rules_are_refused() {
        for (key, value) in [
            ("per_day_default", "0"),
            ("per_day_default", "101"),
            ("review_cap_multiple", "0"),
            ("max_word_ms", "0"),
            ("max_word_ms", "-1"),
            ("custom_dictionary_max_words", "0"),
            ("detail_timeout_secs", "0"),
            ("detail_max_attempts", "0"),
        ] {
            let error = build(
                AppEnv::Development,
                &format!("[vocab]\n{key} = {value}"),
                AppEnv::Development,
            )
            .unwrap_err();
            let expected = format!("ESTUDY_VOCAB__{}", key.to_uppercase());
            assert_eq!(problem_keys(&error), vec![expected], "{key} = {value}");
        }
        // The edges of the daily goal are inside the rule.
        for per_day in ["1", "100"] {
            build(
                AppEnv::Development,
                &format!("[vocab]\nper_day_default = {per_day}"),
                AppEnv::Development,
            )
            .expect("a daily goal of one or of a hundred is allowed");
        }
    }

    #[test]
    fn the_defaults_are_twenty_sessions_and_time_enough_to_start_one() {
        let config = config_from(
            &valid("0123456789abcdef0123456789abcdef0123456789"),
            AppEnv::Development,
        )
        .expect("valid");
        assert_eq!(config.practice.daily_session_limit, 20);
        assert_eq!(config.practice.start_timeout_secs, 200);
        assert_eq!(config.practice.speech_wait_secs, 10);
    }

    #[test]
    fn starting_a_session_may_not_be_cut_off_before_what_it_waits_for() {
        let ai = &config_from(
            &valid("0123456789abcdef0123456789abcdef0123456789"),
            AppEnv::Development,
        )
        .expect("valid")
        .ai;
        let longest = ai.dialogue_timeout_secs + ai.illustration_timeout_secs;
        for start_timeout_secs in [1, longest] {
            let error = build(
                AppEnv::Development,
                &format!(
                    "[practice]
start_timeout_secs = {start_timeout_secs}"
                ),
                AppEnv::Development,
            )
            .unwrap_err();
            assert!(
                problem_keys(&error).contains(&"ESTUDY_PRACTICE__START_TIMEOUT_SECS".to_owned()),
                "{start_timeout_secs} was accepted"
            );
        }
        build(
            AppEnv::Development,
            &format!(
                "[practice]
start_timeout_secs = {}",
                longest + 1
            ),
            AppEnv::Development,
        )
        .expect("a second more than the two calls may take is enough");
    }

    #[test]
    fn a_turn_always_waits_a_little_for_its_lines() {
        let error = build(
            AppEnv::Development,
            "[practice]
speech_wait_secs = 0",
            AppEnv::Development,
        )
        .unwrap_err();
        assert_eq!(
            problem_keys(&error),
            vec!["ESTUDY_PRACTICE__SPEECH_WAIT_SECS".to_owned()]
        );
    }

    #[test]
    fn the_document_is_served_where_developers_work() {
        // The compiled-in layers alone, which is what an operator gets who
        // sets nothing but the secrets.
        let development = config_from(
            &valid("0123456789abcdef0123456789abcdef0123456789"),
            AppEnv::Development,
        )
        .expect("valid");
        let test = config_from(
            &valid("0123456789abcdef0123456789abcdef0123456789"),
            AppEnv::Test,
        )
        .expect("valid");
        assert!(development.server.docs_enabled);
        assert!(test.server.docs_enabled);
    }

    #[test]
    fn the_default_cookie_name_is_the_one_the_file_names() {
        // The interface document's snapshot is written from the constant
        // alone; it must still name the cookie a real installation sends.
        let config = config_from(
            &valid("0123456789abcdef0123456789abcdef0123456789"),
            AppEnv::Development,
        )
        .expect("valid");
        assert_eq!(config.auth.refresh_cookie_name, DEFAULT_REFRESH_COOKIE_NAME);
    }

    #[test]
    fn secret_debug_and_display_do_not_leak() {
        let config = config_from(
            &valid("0123456789abcdef0123456789abcdef0123456789"),
            AppEnv::Development,
        )
        .unwrap();
        let jwt = config.auth.jwt_secret.expose();
        for rendered in [
            format!("{:?}", config.auth.jwt_secret),
            format!("{}", config.auth.jwt_secret),
            format!("{:?}", config),
        ] {
            assert!(!rendered.contains(jwt), "secret leaked through {rendered}");
        }
    }
}
