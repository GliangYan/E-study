//! Shared dependencies handed to every handler.

use std::{sync::Arc, time::Duration};

use chrono::{DateTime, Utc};
use metrics_exporter_prometheus::PrometheusHandle;
use sqlx::MySqlPool;

use crate::{
    audit::writer::LogWriter,
    config::Config,
    error::AppError,
    infra::{self, ai::AiClient, jwt::Jwt, password::PasswordHasher, redis},
    media::MediaStore,
    practice::speech::SpeechQueue,
};

/// How long a readiness check waits before calling a dependency down.
const CHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// Everything a handler needs. Cheap to clone; share it as `Arc<AppState>`.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: MySqlPool,
    /// One multiplexed connection to Redis that reconnects by itself. Every
    /// session, lock, captcha and permission cache goes through it.
    pub redis: ::redis::aio::ConnectionManager,
    pub jwt: Jwt,
    pub password: PasswordHasher,
    /// The login log and the operation log, written after the fact.
    pub audit: LogWriter,
    /// The AI service, asked with the token both sides share.
    pub ai: AiClient,
    /// Pictures and spoken lines, kept on this machine.
    pub media: MediaStore,
    pub speech: SpeechQueue,
    pub metrics: Option<PrometheusHandle>,
    pub started_at: DateTime<Utc>,
}

impl AppState {
    /// Connect to MySQL and Redis and fail fast when either is unreachable.
    /// This is what `serve` uses: a service that starts without its data is
    /// worse than one that refuses to start.
    pub async fn connect(
        config: Arc<Config>,
        metrics: Option<PrometheusHandle>,
    ) -> Result<Self, AppError> {
        let target = config.database.describe();
        let db = infra::db::connect(&config.database)
            .await
            .map_err(|error| {
                AppError::internal(std::io::Error::other(format!(
                    "cannot connect to MySQL at {target}: {error}"
                )))
            })?;

        // One plain attempt first, so a missing Redis is reported at once
        // instead of after the connection manager's retries.
        let client = redis::client(&config.redis)?;
        redis::ping(&client, config.redis.connection_timeout())
            .await
            .map_err(|error| {
                let address = redis::describe(&config.redis);
                AppError::internal(std::io::Error::other(format!(
                    "cannot connect to Redis at {address}: {error}"
                )))
            })?;
        let redis = redis::connect_manager(&client, &config.redis)
            .await
            .map_err(|error| {
                AppError::internal(std::io::Error::other(format!(
                    "cannot open the shared Redis connection: {error}"
                )))
            })?;

        let state = Self::with_dependencies(config, db, redis, metrics)?;
        state
            .check_redis()
            .await
            .map_err(|reason| AppError::bug(format!("Redis is not ready: {reason}")))?;
        Ok(state)
    }

    /// The same state without touching the network: pools connect on first
    /// use. For tests, including tests that point at nothing on purpose.
    /// Must be called inside a Tokio runtime: the Redis connection manager
    /// keeps a background task.
    pub async fn lazy(config: Arc<Config>) -> Result<Self, AppError> {
        let client = redis::client(&config.redis)?;
        let redis = redis::lazy_manager(client, &config.redis).map_err(AppError::internal)?;
        let db = infra::db::connect_lazy(&config.database);
        Self::with_dependencies(config, db, redis, None)
    }

    fn with_dependencies(
        config: Arc<Config>,
        db: MySqlPool,
        redis: ::redis::aio::ConnectionManager,
        metrics: Option<PrometheusHandle>,
    ) -> Result<Self, AppError> {
        let auth = &config.auth;
        let audit = LogWriter::start(db.clone());
        let jwt = Jwt::new(auth.jwt_secret.expose())?;
        let password = PasswordHasher::new(
            auth.argon2_memory_kib,
            auth.argon2_iterations,
            auth.argon2_parallelism,
        )?;
        // How long a call for a word's sentence may take is the vocabulary
        // study's to say, not the AI service's.
        let ai = AiClient::new(&config.ai)?.waiting_for_words(config.vocab.detail_timeout());
        let media = MediaStore::new(config.storage.data_dir());
        Ok(Self {
            config,
            db,
            redis,
            jwt,
            password,
            audit,
            ai,
            media,
            speech: SpeechQueue::default(),
            metrics,
            started_at: Utc::now(),
        })
    }

    /// The error text is for the server log only; it never reaches a response.
    pub async fn check_mysql(&self) -> Result<(), String> {
        tokio::time::timeout(CHECK_TIMEOUT, sqlx::query("SELECT 1").execute(&self.db))
            .await
            .map_err(|_| "timed out".to_owned())?
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    /// `PING` over the shared connection, which is the connection every
    /// request uses: if this fails, so would they. The error text is for the
    /// server log only; it never reaches a response.
    pub async fn check_redis(&self) -> Result<(), String> {
        let mut connection = self.redis.clone();
        tokio::time::timeout(
            CHECK_TIMEOUT,
            ::redis::cmd("PING").query_async::<String>(&mut connection),
        )
        .await
        .map_err(|_| "timed out".to_owned())?
        .map(|_| ())
        .map_err(|error| error.to_string())
    }
}
