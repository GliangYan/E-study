"""The one error type handlers raise, and the envelope every response uses.

Same contract as the Rust backend:

    { "code": "OK", "message": "ok", "data": ..., "request_id": "..." }

A success has ``code: "OK"``. Everything else has a stable machine-readable
``code``, an HTTP status that tells the truth, and a message that is safe to
show. Internal details go to the log only.
"""

from __future__ import annotations

import logging
from typing import Any

from fastapi import responses
from starlette.requests import Request

logger = logging.getLogger(__name__)

CODE_OK = "OK"
HEADER_REQUEST_ID = "x-request-id"

# What Starlette's own errors mean, in the same vocabulary as the Rust backend.
_STATUS_CODES: dict[int, tuple[str, str]] = {
    400: ("VALIDATION_ERROR", "请求参数有误"),
    401: ("UNAUTHORIZED", "请先登录"),
    403: ("FORBIDDEN", "没有权限执行此操作"),
    404: ("NOT_FOUND", "请求的资源不存在"),
    405: ("METHOD_NOT_ALLOWED", "该接口不支持这种请求方法"),
    408: ("REQUEST_TIMEOUT", "请求处理超时，请稍后重试"),
    409: ("CONFLICT", "请求与当前状态冲突"),
    413: ("PAYLOAD_TOO_LARGE", "请求内容过大"),
    415: ("UNSUPPORTED_MEDIA_TYPE", "请求的内容格式不受支持"),
    422: ("VALIDATION_ERROR", "请求参数未通过校验"),
    429: ("RATE_LIMITED", "请求过于频繁，请稍后再试"),
    502: ("UPSTREAM_UNAVAILABLE", "依赖的服务暂时不可用，请稍后再试"),
    503: ("UPSTREAM_UNAVAILABLE", "依赖的服务暂时不可用，请稍后再试"),
    504: ("UPSTREAM_UNAVAILABLE", "依赖的服务暂时不可用，请稍后再试"),
}


def describe_status(status_code: int) -> tuple[str, str]:
    """The envelope ``code`` and user-facing message for an HTTP status."""
    if status_code in _STATUS_CODES:
        return _STATUS_CODES[status_code]
    if status_code >= 500:
        return ("INTERNAL_ERROR", "服务内部出错了，请稍后再试")
    return ("ERROR", "请求未能完成")


def envelope(
    request_id: str,
    data: Any = None,
    *,
    code: str = CODE_OK,
    message: str = "ok",
) -> responses.JSONResponse:
    return responses.JSONResponse(
        status_code=200,
        content={"code": code, "message": message, "data": data, "request_id": request_id},
    )


class ApiError(Exception):
    """An error that is already in its final, user-safe shape.

    ``log`` decides whether the cause is worth an error line: authentication
    failures are expected noise and are logged at a lower level.
    """

    def __init__(
        self,
        status_code: int,
        code: str,
        message: str,
        *,
        data: Any = None,
        log: bool = True,
    ) -> None:
        super().__init__(message)
        self.status_code = status_code
        self.code = code
        self.message = message
        self.data = data
        self.log = log

    def response(self, request_id: str) -> responses.JSONResponse:
        if self.log:
            logger.error("request failed", extra={"code": self.code, "request_id": request_id})
        else:
            logger.info("request rejected", extra={"code": self.code, "request_id": request_id})
        return responses.JSONResponse(
            status_code=self.status_code,
            content={
                "code": self.code,
                "message": self.message,
                "data": self.data,
                "request_id": request_id,
            },
        )


def request_id_of(request: Request) -> str:
    """The id the request-id middleware attached, or ``""`` if there is none."""
    return getattr(request.state, "request_id", "")
