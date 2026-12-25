//! MySQL connection options and pools.

use std::time::Duration;

use sqlx::{
    MySqlPool,
    mysql::{MySqlConnectOptions, MySqlPoolOptions},
};

use crate::config::DbConfig;

/// Fail loudly on anything that would silently truncate data or hide a bug.
const STRICT_SQL_MODE: &str = "STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION";

pub fn connect_options(config: &DbConfig) -> MySqlConnectOptions {
    MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .username(&config.user)
        .password(config.password.expose())
        .database(&config.name)
        .charset("utf8mb4")
    // Time zone and collation defaults are left to sqlx, which assumes UTC.
}

pub fn pool_options(config: &DbConfig) -> MySqlPoolOptions {
    MySqlPoolOptions::new()
        .max_connections(config.max_connections)
        .acquire_timeout(Duration::from_secs(config.acquire_timeout_secs))
        // Set the strict mode on every connection: the service must not depend
        // on how one particular MySQL server happens to be configured.
        .after_connect(|connection, _metadata| {
            Box::pin(async move {
                sqlx::query(&format!("SET SESSION sql_mode = '{STRICT_SQL_MODE}'"))
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
}

/// Open a pool and prove it works by taking one connection.
pub async fn connect(config: &DbConfig) -> Result<MySqlPool, sqlx::Error> {
    pool_options(config)
        .connect_with(connect_options(config))
        .await
}

/// A pool that first connects on use. For tests that point at nothing on purpose.
pub fn connect_lazy(config: &DbConfig) -> MySqlPool {
    pool_options(config).connect_lazy_with(connect_options(config))
}

/// Whether the database refused a row because a unique key already has it.
/// Callers turn this into "that name is taken", and must do so before
/// treating any database error as a failure.
pub fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(
        error
            .as_database_error()
            .map(sqlx::error::DatabaseError::kind),
        Some(sqlx::error::ErrorKind::UniqueViolation)
    )
}
