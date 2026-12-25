"""Getting one dialogue written, and making sure it is fit to play.

The orchestration is the same whoever writes: the model is asked, its answer is
read and checked against ``rules.py``, and if it falls short it is asked again —
once — with what is wrong. Two short answers are a failure, not a dialogue: a
player must never be handed half a scene.

The failures are the four a provider can have (``app.core.provider``), and
one more that is the model's own fault:

- ``BadDialogue`` — the model answered, twice, with what cannot be used.

Neither the prompt nor an answer is ever logged: they hold what the player
typed, and a provider's error message can echo a key.
"""

from __future__ import annotations

import json
import random
import time
from collections.abc import Callable
from typing import Any, NamedTuple, Protocol

import httpx2
from pydantic import ValidationError

from app.config import Settings
from app.core.logging import get_logger
from app.core.provider import (
    Budget,
    ModelUnavailable,
    TopicNotAllowed,
    detail_of,
    failure_of,
    post,
)
from app.dialogue import prompt as prompt_
from app.dialogue.prompt import PROMPT_VERSION, again, messages_for
from app.dialogue.rules import problems_of, unlabelled
from app.dialogue.schema import Dialogue, DialogueRequest, GenerationMeta, Mode
from app.dialogue.scripted import BUNDLED, dialogue_for

logger = get_logger(__name__)

# The first attempt and one more. Beyond that, tokens are spent on a model that
# is not getting it.
ATTEMPTS = 2


class Written(NamedTuple):
    text: str
    input_tokens: int
    output_tokens: int


class DialogueWriter(Protocol):
    """Whoever answers the prompt with the JSON of a dialogue."""

    name: str
    demo: bool

    async def write(self, messages: list[prompt_.Message]) -> Written: ...


class BadDialogue(Exception):
    """Two answers, neither fit to play."""

    def __init__(self, problems: list[str]) -> None:
        super().__init__("the model's answer could not be used")
        self.problems = problems


class NotAnObject(ValueError):
    """The answer is not a JSON object at all."""


def object_in(text: str) -> dict[str, Any]:
    """The JSON object in what the model wrote: fenced, wrapped in prose, or bare."""
    stripped = text.strip()
    if stripped.startswith("```"):
        stripped = stripped.removeprefix("```json").removeprefix("```").strip()
        if stripped.endswith("```"):
            stripped = stripped[:-3].rstrip()

    def parse(candidate: str) -> dict[str, Any]:
        try:
            value = json.loads(candidate)
        except json.JSONDecodeError as error:
            raise NotAnObject(
                "回答不是一个 JSON 对象：只能有这一个 JSON 对象，前后不要有别的内容。"
            ) from error
        if not isinstance(value, dict):
            raise NotAnObject("回答必须是一个 JSON 对象，不是数组，也不是别的。")
        return value

    try:
        return parse(stripped)
    except NotAnObject:
        # Prose around the object is forgiven: the object itself is what matters.
        start, end = stripped.find("{"), stripped.rfind("}")
        if start < 0 or end <= start:
            raise
        return parse(stripped[start : end + 1])


def _record(writer: DialogueWriter) -> dict[str, Any]:
    """The record that goes with an answer while it is still being checked. The
    answer never carries one: who wrote it and what it cost are ours to say."""
    return {
        "model": writer.name,
        "prompt_version": PROMPT_VERSION,
        "elapsed_ms": 0,
        "input_tokens": 0,
        "output_tokens": 0,
        "retries": 0,
        "demo": writer.demo,
    }


def _named(errors: ValidationError) -> list[str]:
    return [
        f"{'.'.join(str(part) for part in item['loc'])}：{item['msg']}" for item in errors.errors()
    ]


async def generate_dialogue(
    request: DialogueRequest,
    writer: DialogueWriter,
    *,
    shuffle: Callable[[list[Any]], None] = random.shuffle,
) -> Dialogue:
    """A dialogue fit to play, or one of the failures. The options come back in
    a random order, so that the right one is not always in the same place."""
    started = time.monotonic()
    messages = messages_for(request)
    tokens_in = tokens_out = 0
    problems: list[str] = []

    for attempt in range(ATTEMPTS):
        written = await writer.write(messages)
        tokens_in += written.input_tokens
        tokens_out += written.output_tokens

        try:
            answer = unlabelled(object_in(written.text))
        except NotAnObject as error:
            problems = [str(error)]
        else:
            if answer.get("refused") is True:
                raise TopicNotAllowed("the topic was declined")
            try:
                dialogue = Dialogue.model_validate(
                    {
                        **answer,
                        "meta": _record(writer),
                    }
                )
            except ValidationError as error:
                problems = _named(error)
            else:
                problems = problems_of(dialogue, request)
                if not problems:
                    for turn in dialogue.turns:
                        shuffle(turn.options)
                    return dialogue.model_copy(
                        update={
                            # What the dialogue cost, not what the model said about itself.
                            "meta": GenerationMeta(
                                **{
                                    **_record(writer),
                                    "elapsed_ms": round((time.monotonic() - started) * 1000),
                                    "input_tokens": tokens_in,
                                    "output_tokens": tokens_out,
                                    "retries": attempt,
                                }
                            )
                        }
                    )

        logger.warning(
            "a dialogue answer could not be used", attempt=attempt + 1, problems=problems[:6]
        )
        messages = again(messages, written.text, problems)

    raise BadDialogue(problems)


# --- Who writes ---------------------------------------------------------------


class DemoWriter:
    """Answers with a dialogue bundled with the service."""

    name = "scripted"
    demo = True

    def __init__(self, dialogue: Dialogue) -> None:
        self.dialogue = dialogue

    @classmethod
    def for_request(cls, request: DialogueRequest) -> DemoWriter:
        if request.mode is Mode.RANDOM:
            return cls(dialogue_for(request.category))
        # A topic that names a bundled scene gets that scene; any other gets the first.
        wanted = (request.topic or "").strip().casefold()
        for dialogue in BUNDLED:
            titles = (dialogue.scenario.title_zh, dialogue.scenario.title_en)
            if wanted in (title.strip().casefold() for title in titles):
                return cls(dialogue)
        return cls(BUNDLED[0])

    async def write(self, messages: list[prompt_.Message]) -> Written:
        payload = self.dialogue.model_dump(mode="json")
        payload.pop("meta")
        return Written(json.dumps(payload, ensure_ascii=False), input_tokens=0, output_tokens=0)


class OpenAiCompatibleWriter:
    """Any service that speaks the OpenAI chat format: Aliyun Bailian's
    compatible mode, DeepSeek, a local Ollama, others.

    Two things in the request are not everywhere welcome — asking for a JSON
    object, and switching thinking off — so a provider that rejects either is
    asked again without it. Everything else it rejects is a failure.
    """

    demo = False

    def __init__(
        self,
        client: httpx2.AsyncClient,
        *,
        model: str,
        timeout: float,
        base_url: str | None = None,
        api_key: str | None = None,
        max_tokens: int | None = None,
    ) -> None:
        self.client = client
        self.model = model
        self.name = model
        # The whole dialogue — two attempts, if it comes to that — has this long.
        self.budget = Budget(timeout)
        self.base_url = (base_url if base_url is not None else str(client.base_url)).rstrip("/")
        self.api_key = api_key
        self.max_tokens = max_tokens

    async def write(self, messages: list[prompt_.Message]) -> Written:
        body: dict[str, Any] = {
            "model": self.model,
            "messages": messages,
            "temperature": 0.8,
            "response_format": {"type": "json_object"},
            # Thinking costs time and tokens, and the answer is checked anyway.
            "enable_thinking": False,
        }
        if self.max_tokens is not None:
            body["max_tokens"] = self.max_tokens
            body["temperature"] = 0.25
        response = await self._post(body)
        if response.status_code == 400:
            detail = detail_of(response).casefold()
            unwelcome = [
                name
                for name in ("response_format", "enable_thinking")
                if name in detail and name in body
            ]
            if unwelcome:
                for name in unwelcome:
                    body.pop(name)
                response = await self._post(body)
        if response.is_error:
            raise failure_of(response.status_code, detail_of(response), api_key=self.api_key)
        return self._read(response)

    async def _post(self, body: dict[str, Any]) -> httpx2.Response:
        return await post(
            self.client,
            f"{self.base_url}/chat/completions",
            budget=self.budget,
            body=body,
            api_key=self.api_key,
        )

    def _read(self, response: httpx2.Response) -> Written:
        try:
            data = response.json()
        except ValueError as error:
            raise ModelUnavailable(
                "the model service answered with something that is not JSON"
            ) from error
        # Read step by step: a provider that answers in a shape of its own is
        # its failure to report, not a crash here.
        body = data if isinstance(data, dict) else {}
        choices = body.get("choices")
        first = choices[0] if isinstance(choices, list) and choices else None
        message = first.get("message") if isinstance(first, dict) else None
        content = message.get("content") if isinstance(message, dict) else None
        # Most answer with a string; some with a list of parts.
        if isinstance(content, list):
            text = "".join(part.get("text", "") for part in content if isinstance(part, dict))
        elif isinstance(content, str):
            text = content
        else:
            raise ModelUnavailable("the model's answer held no text")
        usage = body.get("usage")
        usage = usage if isinstance(usage, dict) else {}
        return Written(
            text, _count(usage.get("prompt_tokens")), _count(usage.get("completion_tokens"))
        )


def _count(value: object) -> int:
    return int(value) if isinstance(value, (int, float)) else 0


def writer_for(
    request: DialogueRequest, settings: Settings, client: httpx2.AsyncClient
) -> DialogueWriter:
    """Who answers this request, by the configuration.

    With no key there is nothing to ask, so a demo answers — and says so. That
    is deliberately not the fallback when a configured model fails: a player
    must not be handed a demo and told it is theirs.
    """
    key = settings.llm_api_key.get_secret_value() if settings.llm_api_key is not None else None
    if settings.llm_provider == "scripted" or (settings.llm_provider == "openai" and key is None):
        return DemoWriter.for_request(request)
    return OpenAiCompatibleWriter(
        client,
        base_url=settings.llm_base_url,
        model=settings.llm_model,
        api_key=key,
        timeout=settings.llm_timeout_seconds,
    )
