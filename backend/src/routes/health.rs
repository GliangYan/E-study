//! Infrastructure endpoints: is this process alive, is it usable, what has it done.
//!
//! They are deliberately not part of `/api/v1`: no envelope, no authentication,
//! because probes and scrapers must reach them whatever state the API is in.
//!
//! Each handler says what it is in the interface document
//! ([`super::docs`]), where it stands out as answering without the envelope.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json,
    extract::State,
    http::{StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde::Serialize;

use crate::{error::RefusalDetail, response::ApiEnvelope, state::AppState};

#[derive(Serialize, utoipa::ToSchema)]
pub struct Liveness {
    pub status: &'static str,
    pub service: String,
    pub version: &'static str,
}

/// "The process is up." Never touches a dependency: a liveness probe that
/// fails because MySQL is down gets the process restarted, which fixes nothing.
#[utoipa::path(
    get,
    path = "/healthz",
    operation_id = "healthz",
    tag = "health",
    summary = "活着吗",
    description = "进程在就答 200。不看 MySQL 和 Redis：因为它们连不上就判死，只会让进程被重启，而重启解决不了什么。",
    responses((status = OK, description = "进程在。", body = Liveness)),
)]
pub async fn healthz(State(state): State<Arc<AppState>>) -> Json<Liveness> {
    Json(Liveness {
        status: "ok",
        service: state.config.app.name.clone(),
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct Readiness {
    pub status: &'static str,
    /// Dependency name to `"ok"` or `"fail"`. Details stay in the server log.
    #[schema(value_type = BTreeMap<String, String>, example = json!({ "mysql": "ok", "redis": "ok", "ai": "ok" }))]
    pub checks: BTreeMap<&'static str, &'static str>,
}

/// "This process can serve traffic right now."
#[utoipa::path(
    get,
    path = "/readyz",
    operation_id = "readyz",
    tag = "health",
    summary = "能接流量吗",
    description = "MySQL、Redis 和 AI 服务都就绪才返回 200。只探测本机 AI 服务，不调用云端模型；未配置密钥时演示模式也算就绪。失败原因只写进日志。",
    responses(
        (status = OK, description = "可以接流量。", body = Readiness),
        (status = SERVICE_UNAVAILABLE, description = "有依赖连不上。", body = Readiness),
    ),
)]
pub async fn readyz(State(state): State<Arc<AppState>>) -> Response {
    let (mysql, redis, ai) =
        tokio::join!(state.check_mysql(), state.check_redis(), state.ai.ready());
    let mysql = report("mysql", mysql);
    let redis = report("redis", redis);
    let ai = report("ai", ai);
    let ready = mysql && redis && ai;
    let checks = BTreeMap::from([
        ("mysql", word(mysql)),
        ("redis", word(redis)),
        ("ai", word(ai)),
    ]);
    (
        if ready {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(Readiness {
            status: if ready { "ok" } else { "degraded" },
            checks,
        }),
    )
        .into_response()
}

/// Logs why a dependency is down. The response only says that it is down.
fn report(name: &'static str, result: Result<(), String>) -> bool {
    match result {
        Ok(()) => true,
        Err(reason) => {
            tracing::warn!(dependency = name, reason, "readiness check failed");
            false
        }
    }
}

fn word(ok: bool) -> &'static str {
    if ok { "ok" } else { "fail" }
}

#[utoipa::path(
    get,
    path = "/metrics",
    operation_id = "metrics",
    tag = "health",
    summary = "Prometheus 指标",
    description = "Prometheus 的文本格式。没装指标记录器时答 503。",
    responses(
        (status = OK, description = "指标。", body = str, content_type = "text/plain"),
        // The handler answers with a line of text, and the request-id layer
        // wraps every failure in the envelope, this one included. A failure
        // of the server explains nothing in the body.
        (status = SERVICE_UNAVAILABLE, description = "这个进程没有装指标记录器（`UPSTREAM_UNAVAILABLE`）。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub async fn metrics(State(state): State<Arc<AppState>>) -> Response {
    match &state.metrics {
        Some(handle) => (
            [(CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
            handle.render(),
        )
            .into_response(),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            "metrics recorder is not installed",
        )
            .into_response(),
    }
}
