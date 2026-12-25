//! Behaviour of the HTTP surface itself: health, unknown routes, request IDs.

#[allow(dead_code)]
mod common;

use axum::http::{StatusCode, header};
use common::*;

#[tokio::test]
async fn healthz_returns_200_even_when_dependencies_are_down() {
    let response = get(app_with_dead_dependencies().await, "/healthz").await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["service"], "estudy-backend");
}

#[tokio::test]
async fn readyz_reports_which_dependency_is_down() {
    let response = get(app_with_dead_dependencies().await, "/readyz").await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = json_body(response).await;
    assert_eq!(body["status"], "degraded");
    assert_eq!(body["checks"]["mysql"], "fail");
    assert_eq!(body["checks"]["redis"], "fail");
    assert_eq!(body["checks"]["ai"], "fail");
    // It names the dependency but explains nothing about it.
    let text = body.to_string();
    assert!(!text.contains("127.0.0.1"), "{text}");
    assert!(!text.contains("port"), "{text}");
}

#[tokio::test]
async fn readyz_returns_200_when_dependencies_are_up() {
    let ai = fake_ai::FakeAi::start().await;
    let state = state_with(|config| config.ai.base_url = ai.base_url.clone()).await;
    let response = get(estudy_backend::routes::build_router(state), "/readyz").await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["checks"]["mysql"], "ok");
    assert_eq!(body["checks"]["redis"], "ok");
    assert_eq!(body["checks"]["ai"], "ok");
    assert_eq!(ai.calls().len(), 1);
    assert_eq!(ai.calls()[0].path, "/readyz");
    assert!(ai.calls()[0].token.is_none());
}

#[tokio::test]
async fn ai_readiness_requires_a_successful_valid_answer_and_a_short_deadline() {
    use fake_ai::{Answer, FakeAi};
    use std::time::{Duration, Instant};
    let ai = FakeAi::start().await;
    let state = state_with(|config| config.ai.base_url = ai.base_url.clone()).await;
    let app = estudy_backend::routes::build_router(state);
    for answer in [
        Answer::refusal(StatusCode::SERVICE_UNAVAILABLE, "NOT_READY"),
        Answer::file("application/json", br#"{"status":"degraded"}"#.to_vec()),
        Answer::file("text/html", b"not a service".to_vec()),
        Answer::file("application/json", br#"{"status":"ok"}"#.to_vec())
            .delayed(Duration::from_secs(4)),
    ] {
        ai.readiness(answer);
        let started = Instant::now();
        let response = get(app.clone(), "/readyz").await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = json_body(response).await;
        assert_eq!(body["checks"]["ai"], "fail");
        assert_eq!(body["checks"]["mysql"], "ok");
        assert_eq!(body["checks"]["redis"], "ok");
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}

#[tokio::test]
async fn unknown_route_returns_envelope_404() {
    let response = get(test_app().await, "/no/such/route").await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = json_body(response).await;
    assert_eq!(body["code"], "NOT_FOUND");
    assert_ne!(body["message"], "");
    assert_ne!(body["request_id"], "");
    assert!(body["data"].is_null());
}

#[tokio::test]
async fn method_not_allowed_returns_envelope_405() {
    let app = test_app().await;
    let request = axum::extract::Request::builder()
        .method("POST")
        .uri("/healthz")
        .body(axum::body::Body::empty())
        .unwrap();

    let response = send(app, request).await;

    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    let body = json_body(response).await;
    assert_eq!(body["code"], "METHOD_NOT_ALLOWED");
}

#[tokio::test]
async fn request_id_is_propagated() {
    let app = test_app().await;
    let request = axum::extract::Request::builder()
        .uri("/no/such/route")
        .header("x-request-id", "req-abc-123")
        .body(axum::body::Body::empty())
        .unwrap();

    let response = send(app, request).await;

    let header = response
        .headers()
        .get("x-request-id")
        .expect("the response carries the request id header")
        .to_str()
        .unwrap();
    assert_eq!(header, "req-abc-123");
    let body = json_body(response).await;
    assert_eq!(body["request_id"], "req-abc-123");
}

#[tokio::test]
async fn a_request_id_is_generated_when_the_caller_sends_none() {
    let response = get(test_app().await, "/api/v1/nothing").await;

    let header = response
        .headers()
        .get("x-request-id")
        .expect("every response carries a request id")
        .to_str()
        .unwrap()
        .to_owned();
    assert!(!header.is_empty());
    let body = json_body(response).await;
    assert_eq!(body["request_id"], header);
}

#[tokio::test]
async fn api_responses_carry_the_security_headers() {
    let response = get(test_app().await, "/api/v1/nothing").await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let headers = response.headers();
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(
        headers[header::CONTENT_SECURITY_POLICY],
        "default-src 'none'; frame-ancestors 'none'"
    );
}

#[tokio::test]
async fn metrics_without_a_recorder_answers_in_the_envelope() {
    // The interface document says this answer is the envelope like every
    // other failure. It is the request-id layer that makes it so: the
    // handler itself answers with a line of text.
    let response = get(test_app().await, "/metrics").await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = json_body(response).await;
    assert_eq!(body["code"], "UPSTREAM_UNAVAILABLE");
    // A failure of the server explains nothing in the body.
    assert!(body["data"].is_null(), "{body}");
}

#[tokio::test]
async fn metrics_include_process_statistics() {
    // Process metrics come from a separate crate. If it were built against a
    // different version of the `metrics` library than the exporter, its output
    // would go to a recorder that does not exist, without any error anywhere.
    let observability = estudy_backend::observability::init(&test_config()).expect("observability");
    estudy_backend::observability::sample_process_metrics();
    let rendered = observability.metrics.render();
    for name in [
        "process_resident_memory_bytes",
        "process_open_fds",
        "process_threads",
    ] {
        assert!(
            rendered.contains(name),
            "{name} is missing from:\n{rendered}"
        );
    }
}
