"""Service-to-service authentication: the Rust backend proves itself with a
shared secret. Nothing else may call this service."""

from __future__ import annotations

import secrets
from typing import Annotated

from fastapi import Depends, Header, Request

from app.config import Settings
from app.core.errors import ApiError


def get_settings(request: Request) -> Settings:
    settings: Settings = request.app.state.settings
    return settings


async def require_internal_token(
    settings: Annotated[Settings, Depends(get_settings)],
    # Optional on purpose: a missing header must lead to our own 401 envelope,
    # not to the framework's 422.
    x_internal_token: Annotated[str | None, Header()] = None,
) -> None:
    expected = settings.internal_token.get_secret_value()
    supplied = x_internal_token or ""
    # Constant-time: the comparison must not reveal how much of it was right.
    if not secrets.compare_digest(supplied.encode(), expected.encode()):
        raise ApiError(401, "UNAUTHORIZED", "内部令牌缺失或不正确", log=False)


InternalAuth = Annotated[None, Depends(require_internal_token)]
