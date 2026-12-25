//! Redis client construction.
//!
//! The password travels inside the connection info, never in a URL, so it needs
//! no escaping and cannot leak through URL parsing or logging.

use std::time::Duration;

use redis::{
    AsyncConnectionConfig, Client, ConnectionAddr, IntoConnectionInfo, RedisConnectionInfo,
    aio::ConnectionManager,
};

use crate::{config::RedisConfig, error::AppError};

pub fn client(config: &RedisConfig) -> Result<Client, AppError> {
    let info = ConnectionAddr::Tcp(config.host.clone(), config.port)
        .into_connection_info()
        .map_err(AppError::internal)?
        .set_redis_settings(RedisConnectionInfo::default().set_password(config.password.expose()));
    Client::open(info).map_err(AppError::internal)
}

/// `host:port`, for logs and startup messages. Never includes the password.
pub fn describe(config: &RedisConfig) -> String {
    format!("{}:{}", config.host, config.port)
}

/// One multiplexed connection that reconnects by itself. This is what the
/// service shares between all requests. Connects (and authenticates) now.
pub async fn connect_manager(
    client: &Client,
    config: &RedisConfig,
) -> Result<ConnectionManager, redis::RedisError> {
    ConnectionManager::new_with_config(client.clone(), manager_config(config)).await
}

/// The same, for callers that must not touch the network yet: the connection
/// is made on first use. Needs a Tokio runtime, because the manager keeps a
/// background task.
pub fn lazy_manager(
    client: Client,
    config: &RedisConfig,
) -> Result<ConnectionManager, redis::RedisError> {
    ConnectionManager::new_lazy_with_config(client, manager_config(config))
}

fn manager_config(config: &RedisConfig) -> redis::aio::ConnectionManagerConfig {
    let timeout = config.connection_timeout();
    // The library's own response timeout (500 ms) is too tight for a loaded
    // machine: a slow answer would be mistaken for a dead connection.
    redis::aio::ConnectionManagerConfig::new()
        .set_connection_timeout(Some(timeout))
        .set_response_timeout(Some(timeout))
}

/// Open one authenticated connection. Each call is a real round trip, which is
/// exactly what a startup check should measure.
pub async fn open_connection(
    client: &Client,
    timeout: Duration,
) -> Result<redis::aio::MultiplexedConnection, redis::RedisError> {
    let config = AsyncConnectionConfig::new().set_connection_timeout(Some(timeout));
    client
        .get_multiplexed_async_connection_with_config(&config)
        .await
}

/// `PING` on a fresh connection.
pub async fn ping(client: &Client, timeout: Duration) -> Result<(), redis::RedisError> {
    let mut connection = open_connection(client, timeout).await?;
    redis::cmd("PING")
        .query_async::<String>(&mut connection)
        .await
        .map(|_| ())
}
