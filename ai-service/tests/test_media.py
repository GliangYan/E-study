"""Illustrations and speech: what is asked of Bailian, what comes back, and
what happens when it cannot be done.

No test reaches a model or a file store. One transport answers for both, by
what was asked of it, and remembers every request — the fetching of a file
included."""

from __future__ import annotations

import base64
import json
from pathlib import Path
from typing import Any

import httpx2
import pytest

from app.config import Settings
from app.core.provider import (
    ModelRateLimited,
    ModelUnavailable,
    NotConfigured,
    TopicNotAllowed,
)
from app.dialogue.schema import (
    IllustrationKind,
    IllustrationRequest,
    Scenario,
    Speaker,
    SpeechRequest,
)
from app.media.generate import FILE_LIMIT, illustrate, speak
from app.media.prompts import LIMIT, STYLE, portrait_prompt, scene_prompt
from tests.conftest import VALID_TOKEN, app_with, make_settings

pytestmark = pytest.mark.anyio

KEY = "test-only-llm"
HEADERS = {"X-Internal-Token": VALID_TOKEN}
KEYED: dict[str, Any] = {"llm_api_key": KEY}

GENERATION = "/services/aigc/multimodal-generation/generation"
BAILIAN = "https://dashscope.aliyuncs.com/api/v1"
PICTURE_AT = "https://files.test/pictures/one.png"
AUDIO_AT = "https://files.test/audio/one.wav"

# What the files begin with, and a little after it: enough to tell them apart.
PNG = b"\x89PNG\r\n\x1a\n" + bytes(64)
WAV = b"RIFF" + (36).to_bytes(4, "little") + b"WAVEfmt " + bytes(24)

SAMPLE = Path(__file__).resolve().parents[2] / "contracts" / "ai" / "illustration-request.json"


def the_scenario() -> Scenario:
    return Scenario.model_validate(json.loads(SAMPLE.read_text(encoding="utf-8"))["scenario"])


def a_scene() -> IllustrationRequest:
    return IllustrationRequest(kind=IllustrationKind.SCENE, scenario=the_scenario())


def a_portrait() -> IllustrationRequest:
    return IllustrationRequest(kind=IllustrationKind.PORTRAIT, scenario=the_scenario())


def keyed(**overrides: Any) -> Settings:
    return make_settings(**{**KEYED, **overrides})


def picture_at(address: str) -> dict[str, Any]:
    """What the image model answers: where the picture was put."""
    return {
        "output": {
            "choices": [{"finish_reason": "stop", "message": {"content": [{"image": address}]}}]
        },
        "usage": {"image_count": 1},
        "request_id": "req-picture",
    }


def audio_at(address: str) -> dict[str, Any]:
    """What the voice model answers: where the audio was put."""
    return {
        "output": {
            "audio": {"id": "audio-1", "url": address, "expires_at": 1_900_000_000},
            "finish_reason": "stop",
        },
        "usage": {"characters": 37},
        "request_id": "req-audio",
    }


def a_refusal(code: str, message: str) -> dict[str, Any]:
    return {"code": code, "message": message, "request_id": "req-refused"}


class Bailian:
    """Answers as Bailian does — with an address to fetch a file from, or with
    a refusal — and remembers every request."""

    def __init__(
        self,
        answered: dict[str, Any] | None = None,
        *,
        status: int = 200,
        file: bytes | None = None,
        file_status: int = 200,
    ) -> None:
        self.answered = picture_at(PICTURE_AT) if answered is None else answered
        self.status = status
        self.file = PNG if file is None else file
        self.file_status = file_status
        self.asked: list[httpx2.Request] = []

    def __call__(self, request: httpx2.Request) -> httpx2.Response:
        self.asked.append(request)
        if request.url.path.endswith(GENERATION):
            return httpx2.Response(self.status, json=self.answered, request=request)
        return httpx2.Response(self.file_status, content=self.file, request=request)

    def body(self) -> dict[str, Any]:
        """What was asked of the model, the first time it was asked."""
        return json.loads(self.asked[0].content)

    @property
    def fetches(self) -> list[httpx2.Request]:
        return self.asked[1:]


def a_client(bailian: Any) -> httpx2.AsyncClient:
    return httpx2.AsyncClient(
        transport=httpx2.MockTransport(bailian), base_url="https://unused.test"
    )


# --- the prompts ----------------------------------------------------------------


def test_the_scene_prompt_draws_the_place_and_the_person_in_one_style() -> None:
    scenario = the_scenario()
    prompt = scene_prompt(scenario)

    assert "Italian restaurant on a Friday evening" in prompt
    assert scenario.other_look_en.rstrip(".") in prompt
    assert scenario.other_role in prompt
    assert STYLE in prompt
    assert len(prompt) <= LIMIT


def test_the_scene_prompt_keeps_everyone_else_from_looking_like_the_staff() -> None:
    # Seen with the first real key, on 2026-12-11: in a restaurant the customer
    # at the table was drawn in the same white shirt and dark apron as the
    # waitress, so the scene showed two of the staff and no guest.
    prompt = scene_prompt(the_scenario())

    assert "dressed differently" in prompt
    # The portrait is of the one person; nobody else is in it to be told apart.
    assert "dressed differently" not in portrait_prompt(the_scenario())


def test_the_portrait_prompt_draws_the_same_person_as_the_scene_does() -> None:
    scenario = the_scenario()
    prompt = portrait_prompt(scenario)

    assert scenario.other_look_en.rstrip(".") in prompt
    assert scenario.other_role in prompt
    assert STYLE in prompt
    # It is a picture of the person; what the player is trying to do is not in it.
    assert scenario.goal_en not in prompt
    assert len(prompt) <= LIMIT


def test_no_prompt_grows_past_what_the_provider_reads() -> None:
    # The longest scenario the rules let through.
    longest = the_scenario().model_copy(
        update={
            "other_role": "r" * 80,
            "other_look_en": "h" * 240,
            "setting_en": "A sentence about the room and the people standing in it. " * 15,
        }
    )

    for prompt in (scene_prompt(longest), portrait_prompt(longest)):
        assert len(prompt) <= LIMIT


# --- illustrations ---------------------------------------------------------------


async def test_without_a_key_there_are_no_pictures_and_nobody_is_asked() -> None:
    bailian = Bailian()

    with pytest.raises(NotConfigured):
        await illustrate(a_portrait(), make_settings(), a_client(bailian))

    assert bailian.asked == []


async def test_pictures_switched_off_are_not_configured() -> None:
    bailian = Bailian()

    with pytest.raises(NotConfigured):
        await illustrate(a_portrait(), keyed(image_provider="none"), a_client(bailian))

    assert bailian.asked == []


async def test_the_place_is_asked_for_as_a_wide_picture_and_then_fetched() -> None:
    bailian = Bailian()

    data = await illustrate(a_scene(), keyed(), a_client(bailian))

    asked, fetched = bailian.asked
    assert (asked.method, str(asked.url)) == ("POST", BAILIAN + GENERATION)
    assert asked.headers["authorization"] == f"Bearer {KEY}"
    assert bailian.body() == {
        "model": "z-image-turbo",
        "input": {
            "messages": [{"role": "user", "content": [{"text": scene_prompt(the_scenario())}]}]
        },
        "parameters": {"prompt_extend": False, "size": "1280*720"},
    }
    # The picture is fetched from where the provider put it, without our key.
    assert (fetched.method, str(fetched.url)) == ("GET", PICTURE_AT)
    assert "authorization" not in fetched.headers
    assert data == PNG


async def test_the_person_is_asked_for_as_an_upright_picture() -> None:
    bailian = Bailian()

    await illustrate(a_portrait(), keyed(), a_client(bailian))

    body = bailian.body()
    assert body["parameters"]["size"] == "864*1152"
    assert body["input"]["messages"][0]["content"][0]["text"] == portrait_prompt(the_scenario())


async def test_the_model_in_the_configuration_is_the_one_asked() -> None:
    bailian = Bailian()

    await illustrate(a_scene(), keyed(image_model="qwen-image-3.0"), a_client(bailian))

    assert bailian.body()["model"] == "qwen-image-3.0"


@pytest.mark.parametrize(
    "answered",
    [
        {},
        {"output": "another service's shape"},
        {"output": {"choices": []}},
        {"output": {"choices": [{"message": {"content": [{"text": "no picture"}]}}]}},
        {"output": {"choices": [{"message": {"content": [{"image": 42}]}}]}},
    ],
)
async def test_an_answer_without_a_picture_is_an_unavailable_model(
    answered: dict[str, Any],
) -> None:
    with pytest.raises(ModelUnavailable):
        await illustrate(a_scene(), keyed(), a_client(Bailian(answered)))


@pytest.mark.parametrize(
    "file", [b"", b"GIF89a" + bytes(20), b"<html>the address has expired</html>"]
)
async def test_what_is_fetched_has_to_be_a_png(file: bytes) -> None:
    with pytest.raises(ModelUnavailable):
        await illustrate(a_scene(), keyed(), a_client(Bailian(file=file)))


async def test_an_address_the_model_names_over_http_is_collected_over_https() -> None:
    # The voice model names the file it made over plain http — seen with the
    # first real key, on 2026-12-11 — where the picture model names it over
    # https. The same address serves it over https, so that is where it is
    # asked for: nothing travels without TLS.
    bailian = Bailian(picture_at("http://files.test/pictures/one.png?Signature=here"))

    data = await illustrate(a_scene(), keyed(), a_client(bailian))

    assert [str(fetched.url) for fetched in bailian.fetches] == [
        "https://files.test/pictures/one.png?Signature=here"
    ]
    assert data == PNG


@pytest.mark.parametrize(
    "address",
    ["ftp://files.test/one.png", "file:///etc/passwd", "//files.test/one.png", "one.png"],
)
async def test_an_address_that_is_not_http_at_all_is_never_fetched(address: str) -> None:
    bailian = Bailian(picture_at(address))

    with pytest.raises(ModelUnavailable):
        await illustrate(a_scene(), keyed(), a_client(bailian))

    assert len(bailian.asked) == 1, "the model was asked; the address was not followed"


async def test_a_picture_that_cannot_be_fetched_is_an_unavailable_model() -> None:
    bailian = Bailian(file_status=404)

    with pytest.raises(ModelUnavailable):
        await illustrate(a_scene(), keyed(), a_client(bailian))


async def test_a_picture_larger_than_any_picture_should_be_is_refused() -> None:
    bailian = Bailian(file=PNG + bytes(FILE_LIMIT))

    with pytest.raises(ModelUnavailable):
        await illustrate(a_scene(), keyed(), a_client(bailian))


@pytest.mark.parametrize(
    ("status", "answer", "expected"),
    [
        (
            400,
            a_refusal("DataInspectionFailed", "Output data may contain inappropriate content."),
            TopicNotAllowed,
        ),
        (
            400,
            a_refusal("DataInspectionFailed", "Input text may contain inappropriate content."),
            TopicNotAllowed,
        ),
        (
            400,
            a_refusal("IPInfringementSuspect", "The prompt names a protected character."),
            TopicNotAllowed,
        ),
        (429, a_refusal("Throttling.RateQuota", "Requests rate-limit exceeded."), ModelRateLimited),
        (
            429,
            a_refusal("Throttling.AllocationQuota", "Requests allocation quota exceeded."),
            ModelRateLimited,
        ),
        (401, a_refusal("InvalidApiKey", "The API key is invalid."), NotConfigured),
        (
            400,
            a_refusal(
                "Arrearage", "Access denied, please make sure your account is in good standing."
            ),
            NotConfigured,
        ),
        (400, a_refusal("InvalidParameter", "Model not exist!"), NotConfigured),
        (400, a_refusal("InvalidParameter", "Size is not valid."), ModelUnavailable),
        (500, a_refusal("InternalError", "Something went wrong."), ModelUnavailable),
    ],
)
async def test_what_bailian_answers_becomes_one_of_our_failures(
    status: int, answer: dict[str, Any], expected: type[Exception]
) -> None:
    bailian = Bailian(answer, status=status)

    with pytest.raises(expected):
        await illustrate(a_scene(), keyed(), a_client(bailian))

    assert len(bailian.asked) == 1


async def test_an_answer_that_carries_an_error_is_a_failure_however_it_is_marked() -> None:
    # A refusal that arrives with the status of a success is still a refusal.
    bailian = Bailian(a_refusal("DataInspectionFailed", "inappropriate content"), status=200)

    with pytest.raises(TopicNotAllowed):
        await illustrate(a_scene(), keyed(), a_client(bailian))


# --- speech ----------------------------------------------------------------------


async def test_without_a_key_there_is_no_voice_and_nobody_is_asked() -> None:
    bailian = Bailian()

    with pytest.raises(NotConfigured):
        await speak(
            SpeechRequest(text="Good evening!", speaker=Speaker.OTHER_MALE),
            make_settings(),
            a_client(bailian),
        )

    assert bailian.asked == []


async def test_speech_switched_off_is_not_configured() -> None:
    bailian = Bailian()

    with pytest.raises(NotConfigured):
        await speak(
            SpeechRequest(text="Good evening!", speaker=Speaker.PLAYER),
            keyed(tts_provider="none"),
            a_client(bailian),
        )

    assert bailian.asked == []


@pytest.mark.parametrize(
    ("speaker", "voice"),
    [
        (Speaker.OTHER_FEMALE, "Jennifer"),
        (Speaker.OTHER_MALE, "Aiden"),
        (Speaker.PLAYER, "Ethan"),
    ],
)
async def test_who_speaks_decides_the_voice(speaker: Speaker, voice: str) -> None:
    bailian = Bailian(audio_at(AUDIO_AT), file=WAV)

    await speak(SpeechRequest(text="Good evening!", speaker=speaker), keyed(), a_client(bailian))

    asked = bailian.asked[0]
    assert (asked.method, str(asked.url)) == ("POST", BAILIAN + GENERATION)
    assert asked.headers["authorization"] == f"Bearer {KEY}"
    assert bailian.body() == {
        "model": "qwen3-tts-flash",
        "input": {"text": "Good evening!", "voice": voice, "language_type": "English"},
    }


async def test_the_audio_is_fetched_and_returned_as_it_is() -> None:
    bailian = Bailian(audio_at(AUDIO_AT), file=WAV)

    data = await speak(
        SpeechRequest(text="Good evening!", speaker=Speaker.PLAYER), keyed(), a_client(bailian)
    )

    (fetched,) = bailian.fetches
    assert str(fetched.url) == AUDIO_AT
    assert "authorization" not in fetched.headers
    assert data == WAV


async def test_what_the_voice_model_really_answered_is_collected() -> None:
    # The first real answer (2026-12-11): the address over http, and an inline
    # copy of the audio that is there as a field but empty.
    answered = audio_at(
        "http://dashscope-result-bj.oss-cn-beijing.aliyuncs.com/prod/qwen3-tts/20261211"
        "/1633883853686846/req-audio.wav?Expires=1&OSSAccessKeyId=k&Signature=s"
    )
    answered["output"]["audio"]["data"] = ""
    bailian = Bailian(answered, file=WAV)

    data = await speak(
        SpeechRequest(text="Good evening!", speaker=Speaker.OTHER_MALE), keyed(), a_client(bailian)
    )

    assert data == WAV
    (fetched,) = bailian.fetches
    assert str(fetched.url) == (
        "https://dashscope-result-bj.oss-cn-beijing.aliyuncs.com/prod/qwen3-tts/20261211"
        "/1633883853686846/req-audio.wav?Expires=1&OSSAccessKeyId=k&Signature=s"
    )
    assert "authorization" not in fetched.headers


async def test_audio_sent_inline_is_taken_as_it_is_and_nothing_is_fetched() -> None:
    inline = {"output": {"audio": {"data": base64.b64encode(WAV).decode("ascii"), "url": None}}}
    bailian = Bailian(inline, file=b"must not be fetched")

    data = await speak(
        SpeechRequest(text="Good evening!", speaker=Speaker.PLAYER), keyed(), a_client(bailian)
    )

    assert data == WAV
    assert bailian.fetches == []


@pytest.mark.parametrize(
    "answered",
    [
        {},
        {"output": {"audio": "another service's shape"}},
        {"output": {"audio": {"url": None}}},
        {"output": {"audio": {"data": "bm90IGF1ZGlv"}}},  # base64, but not WAV
    ],
)
async def test_an_answer_without_usable_audio_is_an_unavailable_model(
    answered: dict[str, Any],
) -> None:
    with pytest.raises(ModelUnavailable):
        await speak(
            SpeechRequest(text="Good evening!", speaker=Speaker.PLAYER),
            keyed(),
            a_client(Bailian(answered)),
        )


async def test_what_is_fetched_has_to_be_a_wav() -> None:
    bailian = Bailian(audio_at(AUDIO_AT), file=b"ID3" + bytes(40))

    with pytest.raises(ModelUnavailable):
        await speak(
            SpeechRequest(text="Good evening!", speaker=Speaker.PLAYER), keyed(), a_client(bailian)
        )


async def test_a_refusal_of_the_voice_model_is_one_of_our_failures_too() -> None:
    bailian = Bailian(a_refusal("Throttling.RateQuota", "rate"), status=429)

    with pytest.raises(ModelRateLimited):
        await speak(
            SpeechRequest(text="Good evening!", speaker=Speaker.PLAYER), keyed(), a_client(bailian)
        )


# --- the endpoints ---------------------------------------------------------------


def the_request() -> dict[str, Any]:
    return json.loads(SAMPLE.read_text(encoding="utf-8"))


def test_the_illustration_endpoint_answers_with_the_picture_itself() -> None:
    with app_with(keyed(), Bailian()) as client:
        response = client.post("/internal/v1/illustration", headers=HEADERS, json=the_request())

    assert response.status_code == 200
    assert response.headers["content-type"] == "image/png"
    assert response.content == PNG
    assert response.headers["x-request-id"]


def test_the_speech_endpoint_answers_with_the_audio_itself() -> None:
    bailian = Bailian(audio_at(AUDIO_AT), file=WAV)

    with app_with(keyed(), bailian) as client:
        response = client.post(
            "/internal/v1/speech",
            headers=HEADERS,
            json={"text": "Good evening!", "speaker": "other_female"},
        )

    assert response.status_code == 200
    assert response.headers["content-type"] == "audio/wav"
    assert response.content == WAV


@pytest.mark.parametrize(
    ("path", "body"),
    [
        ("/internal/v1/illustration", {"kind": "scene", "scenario": the_request()["scenario"]}),
        ("/internal/v1/speech", {"text": "Good evening!", "speaker": "player"}),
    ],
)
def test_without_a_key_both_say_they_are_not_configured(path: str, body: dict[str, Any]) -> None:
    with app_with(make_settings()) as client:
        response = client.post(path, headers=HEADERS, json=body)

    assert response.status_code == 503
    assert response.json()["code"] == "NOT_CONFIGURED"
    assert response.headers["content-type"].startswith("application/json")


@pytest.mark.parametrize(
    ("answer", "status", "code"),
    [
        (a_refusal("DataInspectionFailed", "inappropriate"), 200, "TOPIC_NOT_ALLOWED"),
        (a_refusal("Throttling.RateQuota", "rate"), 429, "MODEL_RATE_LIMITED"),
        (a_refusal("InternalError", "down"), 500, "MODEL_UNAVAILABLE"),
        (a_refusal("InvalidApiKey", "wrong"), 401, "NOT_CONFIGURED"),
    ],
)
def test_when_the_picture_model_refuses_the_envelope_says_why(
    answer: dict[str, Any], status: int, code: str
) -> None:
    with app_with(keyed(), Bailian(answer, status=status)) as client:
        response = client.post("/internal/v1/illustration", headers=HEADERS, json=the_request())

    assert response.status_code == {"TOPIC_NOT_ALLOWED": 422, "MODEL_RATE_LIMITED": 429}.get(
        code, 503
    )
    body = response.json()
    assert (body["code"], body["data"]) == (code, None)
    assert set(body) == {"code", "message", "data", "request_id"}
    assert KEY not in response.text


def test_the_media_endpoints_need_the_internal_token() -> None:
    with app_with(keyed(), Bailian()) as client:
        for path, body in (
            ("/internal/v1/illustration", the_request()),
            ("/internal/v1/speech", {"text": "Good evening!", "speaker": "player"}),
        ):
            assert client.post(path, json=body).status_code == 401


@pytest.mark.parametrize(
    ("path", "body"),
    [
        ("/internal/v1/illustration", {}),
        ("/internal/v1/illustration", {"kind": "poster", "scenario": the_request()["scenario"]}),
        ("/internal/v1/illustration", {"kind": "scene", "scenario": {"title_zh": "只有标题"}}),
        ("/internal/v1/speech", {}),
        ("/internal/v1/speech", {"text": "", "speaker": "player"}),
        ("/internal/v1/speech", {"text": "word " * 200, "speaker": "player"}),
        ("/internal/v1/speech", {"text": "Hello.", "speaker": "other"}),
    ],
)
def test_a_media_request_that_breaks_the_contract_is_refused_with_the_envelope(
    path: str, body: dict[str, Any]
) -> None:
    with app_with(keyed(), Bailian()) as client:
        response = client.post(path, headers=HEADERS, json=body)

    assert response.status_code == 422
    assert response.json()["code"] == "VALIDATION_ERROR"


def test_no_secret_reaches_the_log_or_the_picture(capsys: pytest.CaptureFixture[str]) -> None:
    # Some providers answer a wrong key by quoting most of it back.
    bailian = Bailian(a_refusal("InvalidApiKey", f"Incorrect API key provided: {KEY}"), status=401)

    with app_with(keyed(), bailian) as client:
        response = client.post("/internal/v1/illustration", headers=HEADERS, json=the_request())

    assert response.status_code == 503
    written = capsys.readouterr().out
    assert "the model service refused a request" in written, "or nothing was checked"
    assert "***" in written
    assert KEY not in written
    assert VALID_TOKEN not in written
    assert KEY not in response.text
