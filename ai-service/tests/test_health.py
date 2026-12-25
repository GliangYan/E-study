"""Health endpoints and metrics."""

from __future__ import annotations

from collections.abc import Iterator

import pytest
from fastapi.testclient import TestClient

from app import __version__
from app.config import Settings
from tests.conftest import app_with, make_settings


def test_healthz_returns_200(client: TestClient) -> None:
    response = client.get("/healthz")

    assert response.status_code == 200
    assert response.json() == {
        "status": "ok",
        "service": "estudy-ai-service",
        "version": __version__,
    }


def test_readyz_says_which_models_answer_without_asking_them(client: TestClient) -> None:
    # Read from the configuration alone: a provider that is down must not make
    # this service look unready, and a call here would cost money.
    response = client.get("/readyz")

    assert response.status_code == 200
    assert response.json() == {
        "status": "ok",
        "service": "estudy-ai-service",
        "checks": {
            "dialogue": {"status": "demo"},
            "illustration": {"status": "off"},
            "speech": {"status": "off"},
        },
    }


def test_readyz_names_the_models_once_there_is_a_key(client_with_a_key: TestClient) -> None:
    response = client_with_a_key.get("/readyz")

    assert response.json()["checks"] == {
        "dialogue": {"status": "ok", "model": "qwen3.7-flash"},
        "illustration": {"status": "ok", "model": "z-image-turbo"},
        "speech": {"status": "ok", "model": "qwen3-tts-flash"},
    }


@pytest.fixture
def client_with_a_key() -> Iterator[TestClient]:
    settings: Settings = make_settings(llm_api_key="test-only-llm")
    with app_with(settings) as test_client:
        yield test_client


def test_metrics_counts_requests_by_route_pattern(client: TestClient) -> None:
    client.get("/healthz")
    client.get("/healthz")

    text = client.get("/metrics").text

    assert 'ai_requests_total{method="GET",route="/healthz",status="200"} 2.0' in text
    assert 'ai_request_duration_seconds_count{method="GET",route="/healthz"} 2.0' in text


def test_metrics_include_process_statistics(client: TestClient) -> None:
    # Guards against a collector that is silently empty on this platform.
    text = client.get("/metrics").text

    assert "process_cpu_seconds_total" in text
    assert "process_resident_memory_bytes" in text
    assert "process_threads" in text
