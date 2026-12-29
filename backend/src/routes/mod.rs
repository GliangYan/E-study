//! The HTTP surface: router assembly and the `serve` command.

pub mod docs;
mod health;
mod table;

use std::{net::SocketAddr, str::FromStr, sync::Arc, time::Duration};

use anyhow::Context;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{Method, StatusCode},
    middleware,
};
use tokio::signal;
use tower_http::timeout::TimeoutLayer;

use crate::{
    audit, auth, bootstrap_data,
    config::Config,
    infra::migrate,
    media,
    middleware::{
        metrics::record_request_metrics, request_id::request_id, security_headers::security_headers,
    },
    observability, online, permission,
    permission::service::PermissionService,
    practice, role,
    state::AppState,
    user, vocab,
};

pub use table::{Guard, Route, Routes};

/// Every endpoint of the application lives under this prefix.
pub const API_PREFIX: &str = "/api/v1";

/// What is under [`API_PREFIX`] and answers as soon as its work is done.
/// Routes guarded by a permission build their layers from the state, so the
/// registration takes it.
fn api(state: &Arc<AppState>) -> Routes {
    auth::handler::routes(state.clone())
        .merge(user::handler::routes(state.clone()))
        .merge(role::handler::routes(state.clone()))
        .merge(permission::handler::routes(state.clone()))
        .merge(online::handler::routes(state.clone()))
        .merge(audit::handler::routes(state.clone()))
        .merge(practice::handler::routes(state.clone()))
        .merge(crate::listening::handler::routes(state.clone()))
        .merge(vocab::handler::routes(state.clone()))
        .under(API_PREFIX)
}

/// What is under [`API_PREFIX`] and waits for a model: starting a session.
fn patient(state: &Arc<AppState>) -> Routes {
    practice::handler::patient_routes(state.clone())
        .merge(crate::listening::handler::patient_routes(state.clone()))
        .merge(crate::compiler::routes(state.clone()))
        .under(API_PREFIX)
}

/// What is served at the root of the service, outside the API.
fn root(state: &Arc<AppState>) -> Routes {
    Routes::new(state.clone())
        .open(Method::GET, "/healthz", health::healthz)
        .open(Method::GET, "/readyz", health::readyz)
        .open(Method::GET, "/metrics", health::metrics)
        .merge(media::handler::routes(state.clone()))
}

/// Every route the router serves, as it was registered: what the interface
/// document is checked against.
pub fn served_routes(state: &Arc<AppState>) -> Vec<Route> {
    root(state)
        .merge(api(state))
        .merge(patient(state))
        .into_table()
}

/// Layers are listed outermost first.
///
/// 1. `request_id`: ID, access log, and the envelope for framework errors.
/// 2. `security_headers`
/// 3. `TimeoutLayer`: bounded handling time; answers 408 on expiry.
/// 4. `DefaultBodyLimit`: bounded request bodies; answers 413 above the limit.
/// 5. `record_request_metrics`: innermost, so it sees the matched route pattern.
///
/// 3 to 5 are put on in [`bounded`], once per group of routes, because the
/// limit of 3 is not the same for all of them: every request may take
/// `[server].request_timeout_secs`, except starting a practice session,
/// which waits for a model and may take `[practice].start_timeout_secs`.
/// 1 and 2 go around both groups together.
///
/// The interface document ([`docs`]) is merged in only where
/// `[server].docs_enabled` says so. It is not part of what the document
/// describes, so it is not in the route table either.
pub fn build_router(state: Arc<AppState>) -> Router {
    let server = &state.config.server;
    let mut everyday = root(&state).merge(api(&state)).into_router();
    if server.docs_enabled {
        everyday = everyday.merge(docs::router(&state));
    }
    let everyday = bounded(everyday, server.body_limit_bytes, server.request_timeout());
    let patient = bounded(
        patient(&state).into_router(),
        server.body_limit_bytes,
        state.config.practice.start_timeout(),
    );
    everyday
        .merge(patient)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_headers,
        ))
        .layer(middleware::from_fn(request_id))
        .with_state(state)
}

/// The three layers every route wears, inside the two that all of them
/// share. Outermost first: the time limit, the body limit, the metrics —
/// which is innermost so that it sees the matched route pattern.
fn bounded(
    router: Router<Arc<AppState>>,
    body_limit: usize,
    limit: Duration,
) -> Router<Arc<AppState>> {
    router
        .layer(middleware::from_fn(record_request_metrics))
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            limit,
        ))
}

/// `estudy-backend serve`: run the HTTP service until asked to stop.
pub async fn serve() -> anyhow::Result<()> {
    let config = Arc::new(Config::load().context("reading configuration")?);
    let observability = observability::init(&config)?;

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        env = %config.env,
        "starting service"
    );

    let state = Arc::new(AppState::connect(config.clone(), Some(observability.metrics)).await?);
    tokio::spawn(observability::collect_process_metrics_forever(
        std::time::Duration::from_secs(15),
    ));
    migrate::verify(&state.db, &migrate::MIGRATOR).await?;
    vocab::typewords::install(&state.db).await?;
    let seeded = bootstrap_data::run(&state.db, &config.auth, &state.password).await?;
    if let Some(username) = &seeded.admin_username {
        tracing::info!(
            %username,
            "created the initial administrator; it must change its password at first login"
        );
    }
    tracing::info!(database = %config.database.describe(), "dependencies ready");
    // Roles and permissions may have arrived with a migration. Nothing
    // cached before this start describes the database as it is now.
    PermissionService::from_state(&state)
        .invalidate_all()
        .await?;
    tracing::debug!("permission cache invalidated");

    let addr = SocketAddr::from_str(&format!("{}:{}", config.server.host, config.server.port))
        .with_context(|| {
            format!(
                "invalid listen address {}:{}",
                config.server.host, config.server.port
            )
        })?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("cannot listen on {addr}: is the port already in use?"))?;
    tracing::info!(%addr, "listening");
    tracing::debug!(?config, "effective configuration (secrets redacted)");

    // `with_connect_info` gives handlers the peer address, which the login
    // log and the rate limits are keyed on.
    let app = build_router(state.clone());
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    // The log writer works in batches; give it a moment to finish them.
    if state.audit.flush().await.is_err() {
        tracing::warn!("the log writer had already stopped; its last records may be lost");
    }
    tracing::info!("stopped");
    Ok(())
}

/// Stop on Ctrl-C (a developer's terminal) or SIGTERM (a supervisor).
async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("installing the Ctrl-C handler must not fail");
    };
    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("installing the SIGTERM handler must not fail")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
