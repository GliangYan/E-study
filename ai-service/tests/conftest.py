"""Fixtures shared by all tests."""

from __future__ import annotations

import os
from collections.abc import Iterator
from typing import Any

import httpx2
import pytest
from fastapi.testclient import TestClient

from app.config import Settings
from app.main import create_app

VALID_TOKEN = "unit-test-internal-token-0123456789abcdef"


@pytest.fixture
def anyio_backend() -> str:
    # The asynchronous tests run on asyncio, the loop the service runs on.
    return "asyncio"


@pytest.fixture(autouse=True)
def hermetic_environment(monkeypatch: pytest.MonkeyPatch) -> None:
    """Keep the developer's real environment out of the tests: a variable set
    in the shell or in `.env` must not change what a test proves."""
    for name in list(os.environ):
        if name.startswith(("AI_", "ESTUDY_")):
            monkeypatch.delenv(name, raising=False)
    # `Settings.load()` would otherwise find the repository's real `.env`.
    monkeypatch.setenv("ESTUDY_ENV_FILE", os.devnull)


def make_settings(**overrides: object) -> Settings:
    values: dict[str, object] = {"internal_token": VALID_TOKEN, **overrides}
    return Settings(_env_file=None, **values)  # type: ignore[arg-type]


@pytest.fixture
def settings() -> Settings:
    return make_settings()


@pytest.fixture
def client(settings: Settings) -> Iterator[TestClient]:
    with TestClient(create_app(settings)) as test_client:
        yield test_client


def nobody(request: httpx2.Request) -> httpx2.Response:
    # A test that reaches this has asked a model without preparing a stand-in for it.
    raise AssertionError("no provider was prepared for this test")


def app_with(settings: Settings, transport: Any = nobody) -> TestClient:
    """A client whose app reaches a model provider through this transport and
    no other. Use it inside a ``with``."""
    app = create_app(settings)
    app.state.http_transport = httpx2.MockTransport(transport)
    return TestClient(app)
