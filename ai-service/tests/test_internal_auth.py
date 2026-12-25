"""The internal token gate and the response envelope."""

from __future__ import annotations

from fastapi.testclient import TestClient

from app import __version__
from tests.conftest import VALID_TOKEN


def test_ping_rejects_a_missing_token(client: TestClient) -> None:
    response = client.get("/internal/v1/ping")

    assert response.status_code == 401
    body = response.json()
    assert body["code"] == "UNAUTHORIZED"
    assert body["data"] is None


def test_ping_rejects_a_wrong_token(client: TestClient) -> None:
    response = client.get("/internal/v1/ping", headers={"X-Internal-Token": "x" * len(VALID_TOKEN)})

    assert response.status_code == 401


def test_ping_accepts_the_valid_token(client: TestClient) -> None:
    response = client.get("/internal/v1/ping", headers={"X-Internal-Token": VALID_TOKEN})

    assert response.status_code == 200
    body = response.json()
    assert body["code"] == "OK"
    assert body["message"] == "ok"
    assert body["data"] == {"service": "estudy-ai-service", "version": __version__}
    assert body["request_id"] == response.headers["x-request-id"]


def test_request_id_is_propagated(client: TestClient) -> None:
    response = client.get("/no/such/route", headers={"X-Request-ID": "req-abc-123"})

    assert response.status_code == 404
    assert response.headers["x-request-id"] == "req-abc-123"
    assert response.json()["request_id"] == "req-abc-123"


def test_an_unsafe_or_oversized_request_id_is_replaced(client: TestClient) -> None:
    oversized = "x" * 129

    response = client.get("/healthz", headers={"X-Request-ID": oversized})

    assert response.headers["x-request-id"] != oversized
    assert response.headers["x-request-id"]


def test_unknown_route_returns_the_envelope(client: TestClient) -> None:
    response = client.get("/no/such/route")

    body = response.json()
    assert response.status_code == 404
    assert body["code"] == "NOT_FOUND"
    assert set(body) == {"code", "message", "data", "request_id"}


def test_wrong_method_returns_the_envelope(client: TestClient) -> None:
    response = client.post("/healthz")

    assert response.status_code == 405
    assert response.json()["code"] == "METHOD_NOT_ALLOWED"


def test_a_request_id_is_generated_when_the_caller_sends_none(client: TestClient) -> None:
    response = client.get("/healthz")

    assert response.headers["x-request-id"]
