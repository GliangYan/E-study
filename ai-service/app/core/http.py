"""The one HTTP client through which this process reaches a model provider.

It carries the proxy the configuration names, when it names one, and a timeout
that no request is allowed to exceed. Each caller asks with the timeout of its
own kind of request, which is never longer.
"""

from __future__ import annotations

from typing import Annotated, Any

import httpx2
from fastapi import Depends, Request

from app.config import Settings


def get_http(request: Request) -> httpx2.AsyncClient:
    client: httpx2.AsyncClient = request.app.state.http
    return client


HttpClient = Annotated[httpx2.AsyncClient, Depends(get_http)]


def client_options(settings: Settings) -> dict[str, Any]:
    longest = max(
        settings.llm_timeout_seconds, settings.image_timeout_seconds, settings.tts_timeout_seconds
    )
    options: dict[str, Any] = {"timeout": httpx2.Timeout(longest)}
    if settings.https_proxy:
        options["proxy"] = settings.https_proxy
    return options


def build_client(
    settings: Settings, transport: httpx2.AsyncBaseTransport | None = None
) -> httpx2.AsyncClient:
    return httpx2.AsyncClient(transport=transport, **client_options(settings))
