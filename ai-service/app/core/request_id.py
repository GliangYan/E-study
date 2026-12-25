"""Gives every request an ID and writes one access-log line per request.

The ID is returned in the ``X-Request-ID`` header and in the ``request_id``
field of every response body, and it is bound to the logging context for the
whole request, so one reported ID leads to exactly the related log lines.
"""

from __future__ import annotations

import time
import uuid
from collections.abc import Awaitable, Callable, MutableMapping
from typing import Any

import structlog
from starlette.datastructures import Headers, MutableHeaders

from app.core.errors import HEADER_REQUEST_ID

MAX_INCOMING_ID_LEN = 128

Scope = MutableMapping[str, Any]
Message = MutableMapping[str, Any]
Receive = Callable[[], Awaitable[Message]]
Send = Callable[[Message], Awaitable[None]]


def _acceptable(value: str) -> bool:
    """A caller-supplied ID is kept only when it is short, printable ASCII.

    It ends up in log files, so newlines and other control characters must
    never get in.
    """
    return 1 <= len(value) <= MAX_INCOMING_ID_LEN and all(
        0x21 <= ord(character) <= 0x7E for character in value
    )


class RequestIdMiddleware:
    def __init__(self, app: Callable[..., Awaitable[Any]]) -> None:
        self.app = app

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return

        incoming = Headers(scope=scope).get(HEADER_REQUEST_ID, "").strip()
        request_id = incoming if _acceptable(incoming) else uuid.uuid4().hex
        scope.setdefault("state", {})["request_id"] = request_id
        structlog.contextvars.clear_contextvars()
        structlog.contextvars.bind_contextvars(request_id=request_id)

        status = {"code": 0}
        started = time.perf_counter()

        async def send_wrapper(message: Message) -> None:
            if message["type"] == "http.response.start":
                MutableHeaders(scope=message).append(HEADER_REQUEST_ID, request_id)
                status["code"] = message["status"]
            await send(message)

        try:
            await self.app(scope, receive, send_wrapper)
        finally:
            structlog.get_logger(__name__).info(
                "request completed",
                method=scope.get("method"),
                path=scope.get("path"),
                status=status["code"],
                duration_ms=round((time.perf_counter() - started) * 1000, 1),
            )
            structlog.contextvars.clear_contextvars()
