"""Talking to a model provider: the ways it can let us down, and how what it
answers becomes one of them.

Every kind of request — a dialogue, a picture, a line of speech — goes through
here, so that the backend has one vocabulary of failures for all three:

- ``NotConfigured`` — there is no key, or the key or the model's name is wrong.
- ``TopicNotAllowed`` — the provider or the model declined the content.
- ``ModelRateLimited`` — the provider says to come back later.
- ``ModelUnavailable`` — anything else: unreachable, too slow, an answer that
  holds nothing usable.

Neither what we ask nor what we are answered is logged beyond a refusal's own
words, and those have the key scratched out first.
"""

from __future__ import annotations

import time
from typing import Any

import httpx2

from app.core.logging import get_logger

logger = get_logger(__name__)

# What a provider is allowed to say back before it is cut off for the log.
DETAIL_LIMIT = 300


class ProviderFailure(Exception):
    """Any of the four below: lets a caller handle them with one ``except``."""


class NotConfigured(ProviderFailure):
    """No key, a wrong key, or a model nobody knows by that name."""


class TopicNotAllowed(ProviderFailure):
    """The content was declined, by the provider or by the model."""


class ModelRateLimited(ProviderFailure):
    """The provider is throttling; worth asking again in a while."""


class ModelUnavailable(ProviderFailure):
    """The provider could not be reached, did not answer in time, or answered
    with nothing usable."""


def _now() -> float:
    return time.monotonic()


class Budget:
    """The time one request of ours may still take.

    A request may need more than one call — asking, then fetching a file — and
    each call asks with what is left. So the whole request stays inside the
    one timeout however many calls it makes.
    """

    def __init__(self, seconds: float) -> None:
        self.until = _now() + seconds

    def left(self) -> float:
        return max(self.until - _now(), 0.0)


async def post(
    client: httpx2.AsyncClient,
    url: str,
    *,
    budget: Budget,
    body: dict[str, Any],
    api_key: str | None = None,
) -> httpx2.Response:
    """One call to a provider. Nothing of ours goes along but the key, when
    there is one, and the time that is left."""
    if budget.left() <= 0:
        raise ModelUnavailable("there was no time left to ask")
    headers = {"Authorization": f"Bearer {api_key}"} if api_key else {}
    try:
        return await client.post(url, json=body, headers=headers, timeout=budget.left())
    except httpx2.TimeoutException as error:
        raise ModelUnavailable("the model did not answer in time") from error
    except httpx2.HTTPError as error:
        raise ModelUnavailable("the model service could not be reached") from error


async def fetch(client: httpx2.AsyncClient, url: str, *, budget: Budget, limit: int) -> bytes:
    """A file the provider put somewhere for us to collect.

    The address comes from the provider's answer, so it is followed only where
    that is safe: over https, with no key of ours attached, and never reading
    in more than ``limit`` bytes. The voice model names its file over plain
    http; the same address serves it over https, so that is where it is asked.
    """
    if url.startswith("http://"):
        url = "https://" + url[len("http://") :]
    if not url.startswith("https://"):
        raise ModelUnavailable("the provider named no address a file may be fetched from")
    if budget.left() <= 0:
        raise ModelUnavailable("there was no time left to fetch the file")
    try:
        async with client.stream("GET", url, timeout=budget.left()) as response:
            if response.is_error:
                raise ModelUnavailable(f"the file could not be fetched ({response.status_code})")
            data = bytearray()
            async for chunk in response.aiter_bytes():
                data += chunk
                if len(data) > limit:
                    raise ModelUnavailable("the file is larger than it could ever be")
    except httpx2.TimeoutException as error:
        raise ModelUnavailable("the file did not arrive in time") from error
    except httpx2.HTTPError as error:
        raise ModelUnavailable("the file could not be fetched") from error
    return bytes(data)


def failure_of(status: int, detail: str, *, api_key: str | None = None) -> Exception:
    """The failure a provider's refusal amounts to, whoever the provider is.

    A provider's message can quote the key that was sent: it is scratched out
    here, and never gets further than the log.
    """
    if api_key:
        detail = detail.replace(api_key, "***")
    logger.warning(
        "the model service refused a request",
        status=status,
        detail=detail[:DETAIL_LIMIT],
    )
    words = detail.casefold()
    # First, because a provider's throttling codes are named after quotas.
    if status == 429 or "throttl" in words or "rate limit" in words or "rate-limit" in words:
        return ModelRateLimited("the provider is throttling")
    if status in (401, 402, 403) or any(
        sign in words for sign in ("arrearage", "invalid_api_key", "invalidapikey")
    ):
        return NotConfigured("the key was refused, or the account cannot pay")
    if status == 404 or (
        "model" in words and "not" in words and ("exist" in words or "found" in words)
    ):
        return NotConfigured("no model goes by that name")
    # Spelled either way by different providers: with or without the underscores.
    declined = (
        "data_inspection",
        "datainspection",
        "ip_infringement",
        "ipinfringement",
        "content_filter",
        "inappropriate",
        "sensitive",
    )
    if any(sign in words for sign in declined):
        return TopicNotAllowed("the provider declined the content")
    return ModelUnavailable("the model service could not serve the request")


def detail_of(response: httpx2.Response) -> str:
    """What a provider said when it refused: its code and message, or as much
    of the body as fits."""
    try:
        data = response.json()
    except ValueError:
        return response.text[:DETAIL_LIMIT]
    error = data.get("error", data) if isinstance(data, dict) else {}
    if not isinstance(error, dict):
        return str(error)[:DETAIL_LIMIT]
    return " ".join(
        str(error.get(part)) for part in ("code", "type", "message") if error.get(part)
    )[:DETAIL_LIMIT]
