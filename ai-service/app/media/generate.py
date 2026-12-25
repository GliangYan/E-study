"""A picture of the place and of whoever the player talks to, and a voice for
every line — all asked of Aliyun Bailian's own API.

Bailian answers with an address rather than with the file, and keeps the
address working for a day. The file is fetched at once and handed over as
bytes: the backend keeps it under a name of its own and never sees the address.
"""

from __future__ import annotations

import base64
import binascii
from typing import Any

import httpx2

from app.config import Settings
from app.core.provider import (
    Budget,
    ModelUnavailable,
    NotConfigured,
    detail_of,
    failure_of,
    fetch,
    post,
)
from app.dialogue.schema import (
    IllustrationKind,
    IllustrationRequest,
    Speaker,
    SpeechRequest,
)
from app.media.prompts import portrait_prompt, scene_prompt

# Where Bailian's synchronous image and speech models are asked.
GENERATION = "/services/aigc/multimodal-generation/generation"

# From the provider's own list: a wide scene to sit behind everything, and an
# upright portrait.
SIZES = {"scene": "1280*720", "portrait": "864*1152"}

# What the two kinds of file begin with.
PNG = b"\x89PNG\r\n\x1a\n"
WAVE = b"RIFF"

# More than any picture or line of speech could be: what exceeds it is not one.
FILE_LIMIT = 12 * 1024 * 1024


async def illustrate(
    request: IllustrationRequest, settings: Settings, client: httpx2.AsyncClient
) -> bytes:
    """A PNG of the place or of the person, or one of the provider's failures."""
    key = _key_for(settings, settings.image_provider)
    budget = Budget(settings.image_timeout_seconds)
    kind = request.kind
    prompt = (
        scene_prompt(request.scenario)
        if kind is IllustrationKind.SCENE
        else portrait_prompt(request.scenario)
    )
    answer = await _ask(
        client,
        settings,
        key,
        budget,
        {
            "model": settings.image_model,
            "input": {"messages": [{"role": "user", "content": [{"text": prompt}]}]},
            "parameters": {"prompt_extend": False, "size": SIZES[kind.value]},
        },
    )
    address = _picture_address_in(answer)
    data = await fetch(client, address, budget=budget, limit=FILE_LIMIT)
    if not data.startswith(PNG):
        raise ModelUnavailable("what was fetched is not a PNG picture")
    return data


async def speak(request: SpeechRequest, settings: Settings, client: httpx2.AsyncClient) -> bytes:
    """The line read aloud, as WAV, or one of the provider's failures."""
    key = _key_for(settings, settings.tts_provider)
    budget = Budget(settings.tts_timeout_seconds)
    answer = await _ask(
        client,
        settings,
        key,
        budget,
        {
            "model": settings.tts_model,
            "input": {
                "text": request.text,
                "voice": _voice_for(request.speaker, settings),
                # Every line is English by the rules; saying so reads better than guessing.
                "language_type": "English",
            },
        },
    )
    data = await _audio_in(answer, client, budget, settings)
    if data[0:4] != WAVE or data[8:12] != b"WAVE":
        raise ModelUnavailable("what came back is not a WAV audio file")
    return data


def _key_for(settings: Settings, provider: str) -> str:
    """The key to ask with — or why there is nothing to ask."""
    if provider == "none":
        raise NotConfigured("it is switched off in the configuration")
    key = settings.media_key
    if key is None:
        raise NotConfigured("no key is set")
    return key


def _voice_for(speaker: Speaker, settings: Settings) -> str:
    if speaker is Speaker.OTHER_FEMALE:
        return settings.tts_voice_other_female
    if speaker is Speaker.OTHER_MALE:
        return settings.tts_voice_other_male
    return settings.tts_voice_player


async def _ask(
    client: httpx2.AsyncClient,
    settings: Settings,
    key: str,
    budget: Budget,
    body: dict[str, Any],
) -> dict[str, Any]:
    """Ask once, and read the answer as an object — or raise the failure it is."""
    response = await post(
        client,
        settings.dashscope_base_url.rstrip("/") + GENERATION,
        budget=budget,
        body=body,
        api_key=key,
    )
    if response.is_error:
        raise failure_of(response.status_code, detail_of(response), api_key=key)
    try:
        answer = response.json()
    except ValueError as error:
        raise ModelUnavailable(
            "the model service answered with something that is not JSON"
        ) from error
    if not isinstance(answer, dict):
        raise ModelUnavailable("the model service answered in a shape of its own")
    # A refusal can arrive wearing the status of a success. Then it has a code
    # of its own, and no output.
    if "code" in answer and "output" not in answer:
        raise failure_of(400, detail_of(response), api_key=key)
    return answer


def _picture_address_in(answer: dict[str, Any]) -> str:
    # Read step by step: an answer in a shape of its own is the provider's
    # failure to report, not a crash here.
    output = answer.get("output")
    choices = output.get("choices") if isinstance(output, dict) else None
    first = choices[0] if isinstance(choices, list) and choices else None
    message = first.get("message") if isinstance(first, dict) else None
    content = message.get("content") if isinstance(message, dict) else None
    for part in content if isinstance(content, list) else []:
        address = part.get("image") if isinstance(part, dict) else None
        if isinstance(address, str) and address:
            return address
    raise ModelUnavailable("the model's answer held no picture")


async def _audio_in(
    answer: dict[str, Any], client: httpx2.AsyncClient, budget: Budget, settings: Settings
) -> bytes:
    output = answer.get("output")
    audio = output.get("audio") if isinstance(output, dict) else None
    if not isinstance(audio, dict):
        raise ModelUnavailable("the model's answer held no audio")
    # The audio is either put somewhere to be fetched, or sent along inline.
    address = audio.get("url")
    if isinstance(address, str) and address:
        return await fetch(client, address, budget=budget, limit=FILE_LIMIT)
    inline = audio.get("data")
    if isinstance(inline, str) and inline:
        try:
            return base64.b64decode(inline, validate=True)
        except binascii.Error as error:
            raise ModelUnavailable("the audio sent along could not be read") from error
    raise ModelUnavailable("the model's answer held no audio")
