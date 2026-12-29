"""Endpoints the Rust backend calls. Every one of them requires the internal
token: this service holds model keys and must never be reachable without it.

Each failure leaves with one of the codes the backend knows, and a message
that says nothing about keys, models or providers: the reasons are in the log.
Two of them answer with a file rather than with the envelope — and say so in
the content type when they cannot. The one for a word has no demo to fall back
on: with no key it says so, and the word simply has no sentence."""

from __future__ import annotations

from typing import Annotated

from fastapi import APIRouter, Depends, Request, Response
from starlette.responses import JSONResponse

from app import __version__
from app.compiler import service as compiler
from app.compiler.workflow import Turn, Workflow
from app.config import Settings
from app.core.errors import ApiError, envelope, request_id_of
from app.core.http import HttpClient
from app.core.logging import get_logger
from app.core.provider import (
    ModelRateLimited,
    NotConfigured,
    ProviderFailure,
    TopicNotAllowed,
)
from app.core.security import InternalAuth, get_settings
from app.dialogue.generate import BadDialogue, generate_dialogue, writer_for
from app.dialogue.listening import Brief, write_task, writer_for_listening
from app.dialogue.schema import DialogueRequest, IllustrationRequest, SpeechRequest
from app.media.generate import illustrate, speak
from app.words.generate import BadWord, generate_word, writer_for_word
from app.words.schema import WordRequest

logger = get_logger(__name__)

router = APIRouter(prefix="/internal/v1", tags=["internal"])


@router.get("/ping")
async def ping(
    _: InternalAuth,
    request: Request,
    settings: Annotated[Settings, Depends(get_settings)],
) -> JSONResponse:
    """Lets the backend verify that the AI service is up and that both sides
    hold the same internal token."""
    return envelope(request_id_of(request), {"service": settings.app_name, "version": __version__})


@router.post("/dialogue")
async def dialogue(
    _: InternalAuth,
    request: Request,
    body: DialogueRequest,
    settings: Annotated[Settings, Depends(get_settings)],
    http: HttpClient,
) -> JSONResponse:
    """A complete dialogue for one practice session."""
    try:
        dialogue = await generate_dialogue(body, writer_for(body, settings, http))
    except ProviderFailure as error:
        raise refusal_of(error, "dialogue") from error
    except BadDialogue as error:
        logger.error(
            "a model wrote what cannot be used", model="dialogue", problems=error.problems[:6]
        )
        raise ApiError(502, "MODEL_ERROR", "模型这次写得不对，再试一次", log=False) from error
    return envelope(request_id_of(request), dialogue.model_dump(mode="json"))


@router.post("/illustration")
async def illustration(
    _: InternalAuth,
    body: IllustrationRequest,
    settings: Annotated[Settings, Depends(get_settings)],
    http: HttpClient,
) -> Response:
    """The picture itself, as PNG — or the envelope saying why there is none."""
    try:
        picture = await illustrate(body, settings, http)
    except ProviderFailure as error:
        raise refusal_of(error, "illustration") from error
    return Response(picture, media_type="image/png")


@router.post("/speech")
async def speech(
    _: InternalAuth,
    body: SpeechRequest,
    settings: Annotated[Settings, Depends(get_settings)],
    http: HttpClient,
) -> Response:
    """The line read aloud, as WAV — or the envelope saying why it is not."""
    try:
        audio = await speak(body, settings, http)
    except ProviderFailure as error:
        raise refusal_of(error, "speech") from error
    return Response(audio, media_type="audio/wav")


@router.post("/word")
async def word(
    _: InternalAuth,
    request: Request,
    body: WordRequest,
    settings: Annotated[Settings, Depends(get_settings)],
    http: HttpClient,
) -> JSONResponse:
    """An example sentence for a word — and its meanings when none is given."""
    try:
        detail = await generate_word(body, writer_for_word(settings, http))
    except ProviderFailure as error:
        raise refusal_of(error, "word") from error
    except BadWord as error:
        logger.error("a model wrote what cannot be used", model="word", problems=error.problems[:6])
        raise ApiError(502, "MODEL_ERROR", "模型这次写得不对，再试一次", log=False) from error
    return envelope(request_id_of(request), detail.model_dump(mode="json"))


def refusal_of(error: ProviderFailure, model: str) -> ApiError:
    """The answer the backend gets when a model cannot do what was asked.

    The reason goes to the log, under the name of the model that gave it. The
    message is the same whichever model it was: none of the three is shown to
    a player for being unable to answer.
    """
    if isinstance(error, TopicNotAllowed):
        logger.warning("a model declined the content", model=model, reason=str(error))
        return ApiError(422, "TOPIC_NOT_ALLOWED", "这个主题暂时不支持，换一个试试", log=False)
    if isinstance(error, NotConfigured):
        logger.error("a model is not configured", model=model, reason=str(error))
        return ApiError(503, "NOT_CONFIGURED", "还没有配置模型，或者密钥、模型名不对", log=False)
    if isinstance(error, ModelRateLimited):
        logger.warning("a model is throttling", model=model, reason=str(error))
        return ApiError(429, "MODEL_RATE_LIMITED", "模型正忙，请稍后再试", log=False)
    logger.warning("a model is unavailable", model=model, reason=str(error))
    return ApiError(503, "MODEL_UNAVAILABLE", "模型暂时不可用，请稍后再试", log=False)


@router.post("/compiler")
async def english_compiler(
    _: InternalAuth,
    request: Request,
    body: compiler.Request,
    settings: Annotated[Settings, Depends(get_settings)],
    http: HttpClient,
) -> JSONResponse:
    try:
        result = await compiler.run(body, settings, http)
    except ProviderFailure as error:
        raise refusal_of(error, "compiler") from error
    return envelope(request_id_of(request), result)


@router.post("/compiler/graph")
async def compiler_step(_: InternalAuth, request: Request, body: Turn) -> JSONResponse:
    workflow: Workflow = request.app.state.compiler_graph
    return envelope(request_id_of(request), await workflow.step(body))


@router.post("/listening")
async def listening(
    _: InternalAuth,
    request: Request,
    body: Brief,
    settings: Annotated[Settings, Depends(get_settings)],
    http: HttpClient,
) -> JSONResponse:
    try:
        task = await write_task(body, writer_for_listening(settings, http))
    except ProviderFailure as error:
        raise refusal_of(error, "listening") from error
    return envelope(request_id_of(request), task.model_dump(mode="json"))
