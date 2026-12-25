"""Getting a sentence written for a word, and making sure it is fit to keep.

The orchestration is the same whoever writes: the model is asked, its answer
is read and checked against ``rules.py``, and if it falls short it is asked
again — once — with what is wrong. Two bad answers are a failure, not a
sentence: a learner must never be handed one that misses the word.

The failures are the four a provider can have (``app.core.provider``), and
one more that is the model's own fault:

- ``BadWord`` — the model answered, twice, with what cannot be used.

Neither the prompt nor an answer is ever logged: they hold a word a user's
list brought in, and a provider's error message can echo a key.
"""

from __future__ import annotations

import time
from typing import Any, Protocol

import httpx2
from pydantic import ValidationError

from app.config import Settings
from app.core.logging import get_logger
from app.core.provider import NotConfigured, TopicNotAllowed
from app.dialogue.generate import NotAnObject, OpenAiCompatibleWriter, Written, object_in
from app.dialogue.prompt import Message, again
from app.dialogue.schema import GenerationMeta
from app.words.prompt import PROMPT_VERSION, messages_for
from app.words.rules import MAX_MEANINGS, problems_of, unlabelled
from app.words.schema import WordDetail, WordRequest

logger = get_logger(__name__)

# The first attempt and one more. Beyond that, tokens are spent on a model that
# is not getting it.
ATTEMPTS = 2

# Less time than the backend waits for a word (thirty seconds), so that this
# side gives up first and says why.
TIMEOUT_SECONDS = 25.0


class WordWriter(Protocol):
    """Whoever answers the prompt with the JSON of a sentence."""

    name: str
    demo: bool

    async def write(self, messages: list[Message]) -> Written: ...


class BadWord(Exception):
    """Two answers, neither fit to keep."""

    def __init__(self, problems: list[str]) -> None:
        super().__init__("the model's answer could not be used")
        self.problems = problems


def _record(writer: WordWriter) -> dict[str, Any]:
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


async def generate_word(request: WordRequest, writer: WordWriter) -> WordDetail:
    """A sentence fit to keep, or one of the failures."""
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
                raise TopicNotAllowed("the word was declined")
            try:
                detail = WordDetail.model_validate({**answer, "meta": _record(writer)})
            except ValidationError as error:
                problems = _named(error)
            else:
                problems = problems_of(detail, request)
                if not problems:
                    # The dictionary's meaning stands when there is one; what
                    # the model adds unasked is dropped.
                    if request.meaning is not None:
                        detail = detail.model_copy(update={"meaning": None})
                    elif detail.meaning is not None:
                        # More than asked for: the first ones are the ones
                        # worth learning.
                        detail = detail.model_copy(
                            update={"meaning": detail.meaning[:MAX_MEANINGS]}
                        )
                    return detail.model_copy(
                        update={
                            # What the sentence cost, not what the model said about itself.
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
            "a word answer could not be used", attempt=attempt + 1, problems=problems[:6]
        )
        messages = again(messages, written.text, problems)

    raise BadWord(problems)


# --- Who writes ---------------------------------------------------------------


def writer_for_word(settings: Settings, client: httpx2.AsyncClient) -> WordWriter:
    """Who answers a request about a word, by the configuration.

    With no key there is nobody to ask — and, unlike a dialogue, no demo to
    answer in the model's place: a word's sentence is written by a model or
    is not there at all.
    """
    key = settings.llm_api_key.get_secret_value() if settings.llm_api_key is not None else None
    if settings.llm_provider == "scripted" or (settings.llm_provider == "openai" and key is None):
        raise NotConfigured("no model is configured to write a sentence")
    return OpenAiCompatibleWriter(
        client,
        base_url=settings.llm_base_url,
        model=settings.llm_model,
        api_key=key,
        timeout=min(settings.llm_timeout_seconds, TIMEOUT_SECONDS),
    )
