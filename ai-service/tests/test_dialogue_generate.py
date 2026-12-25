"""Writing a dialogue: what the model is asked, how its answer is checked, and
what happens when it is not good enough.

No test here reaches a model. The writer is a stand-in that answers with text
prepared in the test, and the OpenAI-compatible one speaks to a fake transport.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import httpx2
import pytest

from app.core import provider
from app.core.http import client_options
from app.core.provider import (
    ModelRateLimited,
    ModelUnavailable,
    NotConfigured,
    TopicNotAllowed,
)
from app.dialogue.generate import (
    BadDialogue,
    DemoWriter,
    OpenAiCompatibleWriter,
    Written,
    generate_dialogue,
    writer_for,
)
from app.dialogue.prompt import PROMPT_VERSION, messages_for
from app.dialogue.rules import without_label
from app.dialogue.schema import DialogueRequest
from tests.conftest import VALID_TOKEN, app_with, make_settings, nobody

pytestmark = pytest.mark.anyio

# Synthetic values accepted by the configuration rules. No live services are used.
KEY = "test-only-llm"
HEADERS = {"X-Internal-Token": VALID_TOKEN}
BUNDLED = Path(__file__).resolve().parents[2] / "contracts" / "ai" / "scripted"


def bundled(name: str = "01-restaurant.json") -> dict[str, Any]:
    return json.loads((BUNDLED / name).read_text(encoding="utf-8"))


def answer_of(name: str = "01-restaurant.json") -> str:
    """What a model sends back for that dialogue: no ``meta``, that is ours to fill."""
    dialogue = bundled(name)
    return json.dumps(
        {"scenario": dialogue["scenario"], "turns": dialogue["turns"]}, ensure_ascii=False
    )


def with_three_options(text: str) -> str:
    broken = json.loads(text)
    broken["turns"][2]["options"].pop()
    return json.dumps(broken, ensure_ascii=False)


def request(**overrides: Any) -> DialogueRequest:
    values: dict[str, Any] = {"mode": "random", "category": "餐饮", "difficulty": "B1"}
    return DialogueRequest(**{**values, **overrides})


class FakeWriter:
    """Answers with the given texts, one per call, and remembers what it was asked."""

    name = "fake-model"
    demo = False

    def __init__(self, *texts: str) -> None:
        self.texts = list(texts)
        self.asked: list[list[dict[str, str]]] = []

    async def write(self, messages: list[dict[str, str]]) -> Written:
        self.asked.append(messages)
        return Written(self.texts[len(self.asked) - 1], input_tokens=7, output_tokens=11)


class Clock:
    """A stand-in for the clock a request is timed against."""

    def __init__(self) -> None:
        self.seconds = 1000.0

    def now(self) -> float:
        return self.seconds


def reverse(options: list[Any]) -> None:
    options.reverse()


def nothing(options: list[Any]) -> None:
    pass


# --- the orchestration -------------------------------------------------------


async def test_a_good_answer_becomes_a_dialogue_with_its_record() -> None:
    writer = FakeWriter(answer_of())

    dialogue = await generate_dialogue(request(), writer, shuffle=reverse)

    assert len(dialogue.turns) == 4
    assert dialogue.meta.model == "fake-model"
    assert dialogue.meta.prompt_version == PROMPT_VERSION
    assert dialogue.meta.demo is False
    assert (dialogue.meta.input_tokens, dialogue.meta.output_tokens) == (7, 11)
    assert dialogue.meta.retries == 0
    # The options are shuffled before anyone sees them: the right one is not
    # always in the same place.
    written = bundled()["turns"][0]["options"]
    assert [option.text for option in dialogue.turns[0].options] == [
        option["text"] for option in reversed(written)
    ]


async def test_the_model_is_told_the_difficulty_and_what_to_write() -> None:
    writer = FakeWriter(answer_of(), answer_of())

    await generate_dialogue(request(), writer, shuffle=nothing)
    await generate_dialogue(
        request(mode="given", topic="在药店买感冒药", category=None, difficulty="C1"),
        writer,
        shuffle=nothing,
    )

    system, user = writer.asked[0]
    assert system["role"] == "system"
    assert "JSON" in system["content"]
    assert "B1" in system["content"]
    assert "餐饮" in user["content"]

    system, user = writer.asked[1]
    assert "C1" in system["content"]
    assert "在药店买感冒药" in user["content"]
    # The shape the answer has to have is spelled out where the model can see it.
    for field in ("other_line", "other_line_zh", "options", "correct", "why", "hint"):
        assert field in system["content"]


async def test_an_answer_inside_a_code_fence_is_read() -> None:
    writer = FakeWriter(f"```json\n{answer_of()}\n```")

    dialogue = await generate_dialogue(request(), writer, shuffle=nothing)

    assert dialogue.scenario.title_zh == "餐厅点餐"


async def test_the_labels_a_model_copies_from_the_example_are_taken_off() -> None:
    # Seen with the first real key, on 2026-12-11: the example in the prompt
    # showed "中文：" in front of a reason and "中文提示：" in front of a hint,
    # and every reason and hint came back starting with them.
    labelled = json.loads(answer_of())
    for turn in labelled["turns"]:
        turn["hint"] = f"中文提示：{turn['hint']}"
        for option in turn["options"]:
            option["why"] = f"中文：{option['why']}"
        for expression in turn["expressions"]:
            expression["meaning"] = f"中文：{expression['meaning']}"
    writer = FakeWriter(json.dumps(labelled, ensure_ascii=False))

    dialogue = await generate_dialogue(request(), writer, shuffle=nothing)

    assert dialogue.meta.retries == 0
    plain = bundled()
    for number, turn in enumerate(dialogue.turns):
        assert turn.hint == plain["turns"][number]["hint"]
        for position, option in enumerate(turn.options):
            assert option.why == plain["turns"][number]["options"][position]["why"]
        for position, expression in enumerate(turn.expressions):
            assert expression.meaning == plain["turns"][number]["expressions"][position]["meaning"]


@pytest.mark.parametrize(
    ("given", "expected"),
    [
        ("中文：答非所问。", "答非所问。"),
        ("中文: 答非所问。", "答非所问。"),
        (" 中文：答非所问。", "答非所问。"),
        ("中文提示：先看对方问了什么。", "先看对方问了什么。"),
        ("答非所问。", "答非所问。"),
        # The word about the language, not a label in front of the sentence.
        ("中文里没有对应的说法。", "中文里没有对应的说法。"),
    ],
)
def test_only_a_label_is_taken_off(given: str, expected: str) -> None:
    assert without_label(given) == expected


async def test_the_example_shows_no_label_and_says_what_a_category_is() -> None:
    # A model copies what the example shows. With a label in it, the label came
    # back in every answer; with "类别" as the category, the category came back
    # as an English sentence and the answer had to be asked for again.
    writer = FakeWriter(answer_of())

    await generate_dialogue(request(), writer, shuffle=nothing)

    system = writer.asked[0][0]["content"]
    assert "中文：" not in system
    assert "中文提示" not in system
    assert '"类别"' not in system
    for category in ("餐饮", "出行", "面试", "职场"):
        assert category in system


async def test_a_bad_answer_is_asked_again_with_what_is_wrong() -> None:
    short = with_three_options(answer_of())
    writer = FakeWriter(short, answer_of())

    dialogue = await generate_dialogue(request(), writer, shuffle=nothing)

    assert dialogue.meta.retries == 1
    # What both attempts cost, not just the one that worked.
    assert (dialogue.meta.input_tokens, dialogue.meta.output_tokens) == (14, 22)
    assert len(writer.asked) == 2
    again = writer.asked[1]
    assert [message["role"] for message in again] == ["system", "user", "assistant", "user"]
    assert again[2]["content"] == short
    assert "选项" in again[3]["content"]


async def test_two_bad_answers_are_refused_and_the_reasons_are_kept() -> None:
    short = with_three_options(answer_of())
    writer = FakeWriter(short, short)

    with pytest.raises(BadDialogue) as caught:
        await generate_dialogue(request(), writer)

    assert any("选项" in problem for problem in caught.value.problems)
    assert len(writer.asked) == 2, "it is asked again once, not again and again"


@pytest.mark.parametrize("text", ["I would rather not.", '{"scenario": ', "[]", ""])
async def test_an_answer_that_is_not_a_json_object_is_refused(text: str) -> None:
    with pytest.raises(BadDialogue) as caught:
        await generate_dialogue(request(), FakeWriter(text, text))

    assert any("JSON" in problem for problem in caught.value.problems)


async def test_a_field_of_the_wrong_sort_is_named() -> None:
    wrong = json.loads(answer_of())
    wrong["turns"][0]["other_line"] = 42
    text = json.dumps(wrong)

    with pytest.raises(BadDialogue) as caught:
        await generate_dialogue(request(), FakeWriter(text, text))

    assert any("turns.0.other_line" in problem for problem in caught.value.problems)


async def test_a_refusal_is_not_an_error_to_retry() -> None:
    writer = FakeWriter('{"refused": true}')

    with pytest.raises(TopicNotAllowed):
        await generate_dialogue(request(), writer)

    assert len(writer.asked) == 1


async def test_a_model_that_cannot_be_reached_is_not_asked_twice() -> None:
    class Down(FakeWriter):
        async def write(self, messages: list[dict[str, str]]) -> Written:
            raise ModelUnavailable("connection refused")

    with pytest.raises(ModelUnavailable):
        await generate_dialogue(request(), Down())


async def test_the_demos_go_through_the_same_checks_and_stay_demos() -> None:
    dialogue = await generate_dialogue(
        request(category="面试"), DemoWriter.for_request(request(category="面试"))
    )

    assert dialogue.meta.demo is True
    assert dialogue.meta.model == "scripted"
    assert dialogue.scenario.category == "面试"
    for turn in dialogue.turns:
        assert sorted(option.correct for option in turn.options) == [False, False, False, True]


# --- the OpenAI-compatible writer ---------------------------------------------


class Transport:
    """Answers every request alike — with a model's answer, or with a
    provider's refusal — and remembers the requests."""

    def __init__(
        self, content: str = "", *, status: int = 200, error: dict[str, Any] | None = None
    ) -> None:
        self.status = status
        self.asked: list[httpx2.Request] = []
        if error is not None:
            self.answered: dict[str, Any] = {"error": error}
        else:
            self.answered = {
                "choices": [{"message": {"role": "assistant", "content": content}}],
                "usage": {"prompt_tokens": 120, "completion_tokens": 240},
            }

    def __call__(self, request: httpx2.Request) -> httpx2.Response:
        self.asked.append(request)
        return httpx2.Response(self.status, json=self.answered, request=request)

    def body(self, index: int) -> dict[str, Any]:
        return json.loads(self.asked[index].content)


def answering(answered: dict[str, Any]) -> Transport:
    """A transport that answers with this JSON, whatever shape it has."""
    transport = Transport()
    transport.answered = answered
    return transport


def a_writer(transport: Any, timeout: float = 5.0, **options: Any) -> OpenAiCompatibleWriter:
    client = httpx2.AsyncClient(
        transport=httpx2.MockTransport(transport), base_url="https://model.test/v1"
    )
    return OpenAiCompatibleWriter(
        client, model="qwen-test", api_key=KEY, timeout=timeout, **options
    )


async def test_the_writer_sends_an_openai_compatible_request() -> None:
    transport = Transport(answer_of())

    written = await a_writer(transport).write(messages_for(request()))

    sent = transport.asked[0]
    assert str(sent.url) == "https://model.test/v1/chat/completions"
    assert sent.headers["authorization"] == f"Bearer {KEY}"
    assert transport.body(0) == {
        "model": "qwen-test",
        "messages": messages_for(request()),
        "temperature": 0.8,
        "response_format": {"type": "json_object"},
        "enable_thinking": False,
    }
    # Its own timeout, never the client's longest one — less the moments
    # already spent on the way here.
    assert sent.extensions["timeout"]["read"] == pytest.approx(5.0, abs=0.1)
    assert (written.input_tokens, written.output_tokens) == (120, 240)
    assert json.loads(written.text)["scenario"]["title_zh"] == "餐厅点餐"


async def test_a_provider_that_rejects_json_mode_is_asked_again_without_it() -> None:
    class NoJsonMode(Transport):
        def __call__(self, request: httpx2.Request) -> httpx2.Response:
            self.asked.append(request)
            if "response_format" in request.content.decode():
                return httpx2.Response(
                    400,
                    json={"error": {"message": "unknown parameter: response_format"}},
                    request=request,
                )
            return httpx2.Response(
                200, json={"choices": [{"message": {"content": answer_of()}}]}, request=request
            )

    transport = NoJsonMode()

    written = await a_writer(transport).write(messages_for(request()))

    assert len(transport.asked) == 2
    assert "response_format" not in transport.body(1)
    assert "enable_thinking" in transport.body(1), "only what was unwelcome is dropped"
    assert json.loads(written.text)["turns"]


async def test_an_answer_split_into_parts_is_joined() -> None:
    class InParts(Transport):
        def __call__(self, request: httpx2.Request) -> httpx2.Response:
            self.asked.append(request)
            parts = [
                {"type": "text", "text": part} for part in (answer_of()[:50], answer_of()[50:])
            ]
            return httpx2.Response(
                200, json={"choices": [{"message": {"content": parts}}]}, request=request
            )

    written = await a_writer(InParts()).write(messages_for(request()))

    assert json.loads(written.text)["scenario"]["title_zh"] == "餐厅点餐"


async def test_an_answer_that_comes_without_a_usage_count_counts_nothing() -> None:
    def no_usage(request: httpx2.Request) -> httpx2.Response:
        return httpx2.Response(
            200, json={"choices": [{"message": {"content": answer_of()}}]}, request=request
        )

    written = await a_writer(no_usage).write(messages_for(request()))

    assert (written.input_tokens, written.output_tokens) == (0, 0)


@pytest.mark.parametrize(
    "answered",
    [
        {"choices": [{"message": {"content": None}}]},
        {"choices": [{"message": {}}]},
        {"choices": []},
        {"choices": ["not a message"]},
        {"choices": "not a list"},
        {"choices": [{"message": {"content": 42}}]},
        {"output": "another service's shape"},
    ],
)
async def test_an_answer_with_no_text_in_it_is_an_unavailable_model(
    answered: dict[str, Any],
) -> None:
    # Whatever odd shape a provider answers in, it is their failure, not a crash here.
    with pytest.raises(ModelUnavailable):
        await a_writer(answering(answered)).write(messages_for(request()))


@pytest.mark.parametrize(
    ("status", "error", "expected"),
    [
        (401, {"message": "Invalid API-key provided.", "code": "invalid_api_key"}, NotConfigured),
        (403, {"message": "Access denied.", "code": "AccessDenied"}, NotConfigured),
        (
            404,
            {"message": "Model not exist, please check model name.", "code": "model_not_found"},
            NotConfigured,
        ),
        (400, {"message": "Model not exist.", "code": "invalid_parameter_error"}, NotConfigured),
        (
            429,
            {"message": "Requests rate-limit exceeded.", "code": "Throttling.RateQuota"},
            ModelRateLimited,
        ),
        (
            400,
            {
                "message": "Output data may contain inappropriate content.",
                "code": "data_inspection_failed",
            },
            TopicNotAllowed,
        ),
        (
            503,
            {"message": "The server is overloaded.", "code": "service_unavailable"},
            ModelUnavailable,
        ),
        (
            400,
            {
                "message": "<1111> The parameter `temperature` is not valid",
                "type": "invalid_request_error",
                "param": "temperature",
            },
            ModelUnavailable,
        ),
    ],
)
async def test_what_a_provider_answers_is_translated_into_one_of_our_failures(
    status: int, error: dict[str, Any], expected: type[Exception]
) -> None:
    writer = a_writer(Transport(status=status, error=error))

    with pytest.raises(expected) as caught:
        await writer.write(messages_for(request()))

    # The provider's words stay in the log; what is raised may travel further.
    assert KEY not in str(caught.value)


@pytest.mark.parametrize(
    "raised",
    [
        httpx2.ReadTimeout("too slow"),
        httpx2.ConnectError("refused"),
        httpx2.RemoteProtocolError("garbage"),
    ],
)
async def test_a_transport_that_fails_is_an_unavailable_model(raised: Exception) -> None:
    def handle(request: httpx2.Request) -> httpx2.Response:
        raise raised

    with pytest.raises(ModelUnavailable):
        await a_writer(handle).write(messages_for(request()))


async def test_a_second_attempt_only_gets_the_time_that_is_left(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    clock = Clock()
    monkeypatch.setattr(provider, "_now", clock.now)

    class SlowFirstAnswer(Transport):
        def __call__(self, request: httpx2.Request) -> httpx2.Response:
            clock.seconds += 40  # this answer took forty seconds
            return super().__call__(request)

    transport = SlowFirstAnswer("I cannot write that.")

    with pytest.raises(BadDialogue):
        await generate_dialogue(request(), a_writer(transport, timeout=90.0))

    # The whole request is given ninety seconds, not ninety per attempt.
    assert transport.asked[0].extensions["timeout"]["read"] == pytest.approx(90.0, abs=0.1)
    assert transport.asked[1].extensions["timeout"]["read"] == pytest.approx(50.0, abs=0.1)


async def test_a_request_whose_time_is_up_is_not_asked_again(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    clock = Clock()
    monkeypatch.setattr(provider, "_now", clock.now)

    class TooSlow(Transport):
        def __call__(self, request: httpx2.Request) -> httpx2.Response:
            clock.seconds += 95
            return super().__call__(request)

    transport = TooSlow("I cannot write that.")

    with pytest.raises(ModelUnavailable):
        await generate_dialogue(request(), a_writer(transport, timeout=90.0))

    assert len(transport.asked) == 1


# --- which writer answers ------------------------------------------------------


def a_client(transport: Any = nobody, base_url: str = "https://unused.test") -> httpx2.AsyncClient:
    return httpx2.AsyncClient(transport=httpx2.MockTransport(transport), base_url=base_url)


def test_without_a_key_nobody_is_asked_and_a_demo_answers() -> None:
    writer = writer_for(request(), make_settings(), a_client())

    assert isinstance(writer, DemoWriter)
    assert writer.demo is True


def test_ollama_is_asked_even_without_a_key() -> None:
    writer = writer_for(request(), make_settings(llm_provider="ollama"), a_client())

    assert isinstance(writer, OpenAiCompatibleWriter)
    assert writer.api_key is None


def test_a_key_means_the_configured_model_is_asked_at_its_address() -> None:
    transport = Transport(answer_of())

    writer = writer_for(
        request(),
        make_settings(
            llm_api_key=KEY, llm_base_url="https://model.test/v1/", llm_model="qwen-test"
        ),
        a_client(transport),
    )

    assert writer.demo is False
    assert str(writer.base_url) == "https://model.test/v1"


def test_asking_for_the_demos_only_gets_the_demos_even_with_a_key() -> None:
    writer = writer_for(
        request(), make_settings(llm_provider="scripted", llm_api_key=KEY), a_client()
    )

    assert isinstance(writer, DemoWriter)


def test_a_topic_that_names_a_bundled_scene_gets_that_scene() -> None:
    named = DemoWriter.for_request(request(mode="given", topic=" A Job Interview ", category=None))
    other = DemoWriter.for_request(request(mode="given", topic="在太空站修飞船", category=None))

    assert named.dialogue.scenario.title_en == "A Job Interview"
    assert other.dialogue.scenario.title_zh == "餐厅点餐", "anything else gets the first demo"


def test_the_client_waits_no_longer_than_the_longest_request_and_goes_through_the_proxy() -> None:
    settings = make_settings(https_proxy="http://127.0.0.1:8080", llm_timeout_seconds=12.5)

    options = client_options(settings)

    assert options["timeout"].read == 60.0
    assert options["proxy"] == "http://127.0.0.1:8080"
    assert "proxy" not in client_options(make_settings())


def test_what_answers_each_kind_of_request_is_said_without_a_key() -> None:
    assert make_settings().models() == {"dialogue": "demo", "illustration": "off", "speech": "off"}

    # One key opens all three: they are all on Bailian by default.
    keyed = make_settings(llm_api_key=KEY).models()

    assert keyed == {
        "dialogue": "qwen3.7-flash",
        "illustration": "z-image-turbo",
        "speech": "qwen3-tts-flash",
    }
    assert KEY not in str(keyed)


def test_what_is_switched_off_is_said_to_be_off() -> None:
    muted = make_settings(llm_api_key=KEY, tts_provider="none", llm_provider="scripted")

    assert muted.models() == {"dialogue": "demo", "illustration": "z-image-turbo", "speech": "off"}


# --- the endpoint --------------------------------------------------------------


A_RANDOM_SCENE = {
    "mode": "random",
    "category": "出行",
    "difficulty": "B1",
    "min_turns": 4,
    "max_turns": 8,
}


def test_without_a_key_the_answer_is_a_demo_and_nobody_is_called() -> None:
    with app_with(make_settings()) as client:
        response = client.post("/internal/v1/dialogue", headers=HEADERS, json=A_RANDOM_SCENE)

    assert response.status_code == 200
    body = response.json()
    assert body["code"] == "OK"
    assert set(body["data"]) == {"scenario", "turns", "meta"}
    assert body["data"]["meta"]["demo"] is True
    assert body["data"]["scenario"]["category"] == "出行"
    assert body["request_id"] == response.headers["x-request-id"]


def test_with_a_key_the_model_writes_the_dialogue() -> None:
    settings = make_settings(llm_api_key=KEY)
    transport = Transport(answer_of("03-interview.json"))

    with app_with(settings, transport) as client:
        response = client.post(
            "/internal/v1/dialogue",
            headers=HEADERS,
            json={
                "mode": "given",
                "topic": "面试",
                "difficulty": "B1",
                "min_turns": 4,
                "max_turns": 6,
            },
        )

    assert response.status_code == 200
    meta = response.json()["data"]["meta"]
    assert meta["demo"] is False
    assert meta["model"] == settings.llm_model
    assert meta["prompt_version"] == PROMPT_VERSION
    assert (meta["input_tokens"], meta["output_tokens"]) == (120, 240)
    assert transport.asked[0].headers["authorization"] == f"Bearer {KEY}"


@pytest.mark.parametrize(
    ("status", "error", "code", "http_status"),
    [
        (
            401,
            {"message": "Invalid API-key provided.", "code": "invalid_api_key"},
            "NOT_CONFIGURED",
            503,
        ),
        (429, {"message": "rate", "code": "Throttling"}, "MODEL_RATE_LIMITED", 429),
        (503, {"message": "down", "code": "service_unavailable"}, "MODEL_UNAVAILABLE", 503),
        (
            400,
            {"message": "inappropriate", "code": "data_inspection_failed"},
            "TOPIC_NOT_ALLOWED",
            422,
        ),
    ],
)
def test_a_failing_model_is_reported_by_its_code(
    status: int, error: dict[str, Any], code: str, http_status: int
) -> None:
    with app_with(make_settings(llm_api_key=KEY), Transport(status=status, error=error)) as client:
        response = client.post("/internal/v1/dialogue", headers=HEADERS, json=A_RANDOM_SCENE)

    assert response.status_code == http_status
    body = response.json()
    assert body["code"] == code
    assert body["message"]
    assert body["data"] is None
    assert KEY not in response.text


def test_a_model_that_cannot_get_it_right_is_an_error_not_a_demo() -> None:
    # Falling back to the demos here would pass a model's failure off as content.
    with app_with(make_settings(llm_api_key=KEY), Transport("I cannot do that.")) as client:
        response = client.post("/internal/v1/dialogue", headers=HEADERS, json=A_RANDOM_SCENE)

    assert response.status_code == 502
    assert response.json()["code"] == "MODEL_ERROR"


def test_the_dialogue_endpoint_needs_the_internal_token() -> None:
    with app_with(make_settings()) as client:
        response = client.post("/internal/v1/dialogue", json=A_RANDOM_SCENE)

    assert response.status_code == 401


@pytest.mark.parametrize(
    "body",
    [
        {},
        {"mode": "given", "difficulty": "B1"},
        {"mode": "random", "category": "餐饮", "difficulty": "X9"},
        {**A_RANDOM_SCENE, "min_turns": 9},
        {**A_RANDOM_SCENE, "category": None},
    ],
)
def test_a_request_that_breaks_the_contract_is_refused_with_the_envelope(
    body: dict[str, Any],
) -> None:
    with app_with(make_settings()) as client:
        response = client.post("/internal/v1/dialogue", headers=HEADERS, json=body)

    assert response.status_code == 422
    assert response.json()["code"] == "VALIDATION_ERROR"
    assert set(response.json()) == {"code", "message", "data", "request_id"}


def test_no_secret_reaches_the_log_or_the_response(capsys: pytest.CaptureFixture[str]) -> None:
    # Some providers answer a wrong key by quoting most of it back.
    transport = Transport(status=401, error={"message": f"Incorrect API key provided: {KEY}"})

    # The service writes its log to stdout; what it wrote is read back here.
    with app_with(make_settings(llm_api_key=KEY, log_level="DEBUG"), transport) as client:
        response = client.post("/internal/v1/dialogue", headers=HEADERS, json=A_RANDOM_SCENE)

    assert response.status_code == 503
    written = capsys.readouterr().out
    assert "the model service refused a request" in written, "or nothing was checked"
    assert "***" in written, "the key is scratched out where the provider quoted it"
    assert KEY not in written
    assert VALID_TOKEN not in written
    assert KEY not in response.text
