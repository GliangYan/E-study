"""Infrastructure endpoints: is this process alive and usable.
They are not business endpoints: no envelope, no internal token."""

from __future__ import annotations

from typing import Annotated

from fastapi import APIRouter, Depends, Request
from starlette.responses import Response

from app import __version__
from app.config import Settings
from app.core.observability import render
from app.core.security import get_settings

router = APIRouter(tags=["health"])


@router.get("/healthz")
async def healthz(settings: Annotated[Settings, Depends(get_settings)]) -> dict[str, str]:
    return {"status": "ok", "service": settings.app_name, "version": __version__}


@router.get("/readyz")
async def readyz(settings: Annotated[Settings, Depends(get_settings)]) -> dict[str, object]:
    # Read from the configuration alone, never by asking: this service is
    # ready with demos when no key is set, and a call from here would cost money.
    return {
        "status": "ok",
        "service": settings.app_name,
        "checks": {name: _check_of(answer) for name, answer in settings.models().items()},
    }


def _check_of(answer: str) -> dict[str, str]:
    if answer in ("demo", "off"):
        return {"status": answer}
    return {"status": "ok", "model": answer}


@router.get("/metrics")
async def metrics(request: Request) -> Response:
    return render(request.app.state.metrics)
