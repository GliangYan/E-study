"""Application factory: ``uvicorn app.main:create_app --factory``."""

from __future__ import annotations

from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from typing import cast

import asyncmy
import structlog
from fastapi import FastAPI, Request
from fastapi.exceptions import RequestValidationError
from langgraph.checkpoint.mysql.asyncmy import AsyncMySaver
from starlette.exceptions import HTTPException as StarletteHTTPException
from starlette.responses import JSONResponse, Response

from app import __version__
from app.api import health, internal
from app.compiler.workflow import Workflow
from app.config import Settings, SettingsError
from app.core.errors import ApiError, describe_status, request_id_of
from app.core.http import build_client
from app.core.logging import configure_logging
from app.core.observability import MetricsMiddleware, create_metrics
from app.core.request_id import RequestIdMiddleware

logger = structlog.get_logger(__name__)


def create_app(settings: Settings | None = None) -> FastAPI:
    settings = settings if settings is not None else Settings.load()
    configure_logging(settings)
    metrics = create_metrics()

    @asynccontextmanager
    async def lifespan(app: FastAPI) -> AsyncIterator[None]:
        # The one client through which a model provider is reached. A test may
        # have put a transport here before the app started.
        app.state.http = build_client(
            settings, transport=getattr(app.state, "http_transport", None)
        )
        logger.info(
            "service started", version=__version__, env=settings.env, models=settings.models()
        )
        # SQLx applies the schema. Lazy pool leaves non-compiler endpoints independent.
        async with asyncmy.create_pool(
            host=settings.db_host,
            port=settings.db_port,
            unix_socket=settings.db_socket,
            user=settings.db_user,
            password=settings.db_password.get_secret_value(),
            db=settings.db_name,
            minsize=0,
            maxsize=4,
            autocommit=True,
            charset="utf8mb4",
            pool_recycle=600,
            connect_timeout=5,
        ) as pool:
            # The adapter accepts an async context manager from acquire() at runtime.
            app.state.compiler_graph = Workflow(AsyncMySaver(pool))  # type: ignore[arg-type]
            try:
                yield
            finally:
                await app.state.http.aclose()
        logger.info("service stopped")

    # No public API docs: the only client is the Rust backend, and the contract
    # between the two lives in `contracts/`.
    app = FastAPI(
        title=settings.app_name,
        version=__version__,
        docs_url=None,
        redoc_url=None,
        openapi_url=None,
        lifespan=lifespan,
    )
    app.state.settings = settings
    app.state.metrics = metrics

    app.include_router(health.router)
    app.include_router(internal.router)

    # Error responses: everything leaves in the standard envelope.
    app.add_exception_handler(ApiError, _on_api_error)
    app.add_exception_handler(StarletteHTTPException, _on_http_error)
    app.add_exception_handler(RequestValidationError, _on_validation_error)
    app.add_exception_handler(Exception, _on_unexpected_error)

    # Added middlewares wrap the existing stack, so the last one added is the
    # outermost: the request id has to exist before anything else runs.
    app.add_middleware(MetricsMiddleware, metrics=metrics)
    app.add_middleware(RequestIdMiddleware)
    return app


async def _on_api_error(request: Request, error: Exception) -> JSONResponse:
    # Starlette routes only `ApiError` here; the wide type is what its
    # `add_exception_handler` signature demands.
    return cast(ApiError, error).response(request_id_of(request))


async def _on_http_error(request: Request, error: Exception) -> JSONResponse:
    http_error = cast(StarletteHTTPException, error)
    code, message = describe_status(http_error.status_code)
    data: object = None
    # Starlette's own explanation ("Method Not Allowed") helps the client
    # developer, but a server-side failure must stay in the log.
    if http_error.status_code < 500 and http_error.detail:
        data = {"detail": http_error.detail}
    return JSONResponse(
        status_code=http_error.status_code,
        content={
            "code": code,
            "message": message,
            "data": data,
            "request_id": request_id_of(request),
        },
    )


async def _on_validation_error(request: Request, error: Exception) -> JSONResponse:
    errors = [
        {
            "field": ".".join(str(part) for part in item["loc"][1:]) or str(item["loc"][0]),
            "message": item["msg"],
        }
        for item in cast(RequestValidationError, error).errors()
    ]
    return JSONResponse(
        status_code=422,
        content={
            "code": "VALIDATION_ERROR",
            "message": "请求参数未通过校验",
            "data": {"errors": errors},
            "request_id": request_id_of(request),
        },
    )


async def _on_unexpected_error(request: Request, error: Exception) -> Response:
    logger.exception("unhandled error", request_id=request_id_of(request))
    return JSONResponse(
        status_code=500,
        content={
            "code": "INTERNAL_ERROR",
            "message": "服务内部出错了，请稍后再试",
            "data": None,
            "request_id": request_id_of(request),
        },
    )


def main() -> None:
    """Run the service with uvicorn."""
    import uvicorn

    try:
        settings = Settings.load()
    except SettingsError as error:
        # `SettingsError` already lists every problem.
        raise SystemExit(str(error)) from error

    configure_logging(settings)
    uvicorn.run(
        "app.main:create_app",
        factory=True,
        host=settings.host,
        port=settings.port,
        log_config=None,  # logging is configured above
        access_log=False,  # the request-id middleware writes access lines
    )


if __name__ == "__main__":
    main()
