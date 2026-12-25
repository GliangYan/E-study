"""What the Rust backend and this service say to each other, and the rules
every dialogue has to follow — written by a model or bundled as a demo.

The samples under `contracts/ai/` are the contract. This service has to read
the requests and to produce responses equal to the samples; the Rust backend
reads the same files on its side."""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from pydantic import ValidationError

from app.dialogue.rules import problems_of
from app.dialogue.schema import (
    Dialogue,
    DialogueRequest,
    IllustrationRequest,
    SpeechRequest,
)
from app.dialogue.scripted import CATEGORIES, dialogue_for
from app.words.schema import WordDetail, WordRequest

CONTRACTS = Path(__file__).resolve().parents[2] / "contracts" / "ai"


def sample(name: str) -> object:
    return json.loads((CONTRACTS / name).read_text(encoding="utf-8"))


def four_turns(category: str = "餐饮") -> DialogueRequest:
    return DialogueRequest(
        mode="random", category=category, difficulty="B1", min_turns=4, max_turns=4
    )


def a_dialogue() -> Dialogue:
    return dialogue_for("餐饮")


def first_wrong(raw: dict[str, object]) -> dict[str, object]:
    # Found by what it is, not by where it sits: the correct option moves around.
    options = raw["turns"][0]["options"]
    return next(option for option in options if not option["correct"])


def the_right_one(raw: dict[str, object]) -> dict[str, object]:
    options = raw["turns"][0]["options"]
    return next(option for option in options if option["correct"])


def request_samples() -> list[tuple[str, type]]:
    return [
        ("dialogue-request.json", DialogueRequest),
        ("illustration-request.json", IllustrationRequest),
        ("speech-request.json", SpeechRequest),
        ("word-request.json", WordRequest),
    ]


@pytest.mark.parametrize(("name", "model"), request_samples())
def test_the_request_samples_are_requests_this_service_accepts(name: str, model: type) -> None:
    parsed = model.model_validate(sample(name))

    assert parsed.model_dump(mode="json") == sample(name)


def test_every_bundled_dialogue_is_a_response_the_backend_can_read() -> None:
    # Each one is a sample response: it has to round-trip through the model
    # without a single difference, or the two sides have drifted apart.
    for path in sorted((CONTRACTS / "scripted").glob("*.json")):
        raw = json.loads(path.read_text(encoding="utf-8"))

        assert Dialogue.model_validate(raw).model_dump(mode="json") == raw, path.name


def test_a_word_answer_is_a_response_the_backend_can_read() -> None:
    # A sample of what the service answers for a word: it has to round-trip
    # through the model without a single difference, like a bundled dialogue.
    raw = sample("word-answer.json")

    assert WordDetail.model_validate(raw).model_dump(mode="json") == raw


def test_a_word_of_a_pasted_list_is_asked_without_a_meaning() -> None:
    # `null` is how "no meaning" is said; it stays in what is sent.
    request = WordRequest(word="brunch", meaning=None)

    assert request.model_dump(mode="json") == {"word": "brunch", "meaning": None}


def test_an_answer_that_carries_a_meaning_reads_the_same() -> None:
    meaning = [{"pos": "n.", "zh": "早午餐"}]
    raw = {**sample("word-answer.json"), "meaning": meaning}

    assert WordDetail.model_validate(raw).model_dump(mode="json") == raw


def test_a_meaning_needs_its_chinese_and_nothing_more() -> None:
    for meaning in ([], [{"pos": "n."}], [{"pos": "n.", "zh": ""}], [{"zh": "早午餐", "note": 1}]):
        with pytest.raises(ValidationError):
            WordRequest(word="brunch", meaning=meaning)


def test_a_word_is_letters_and_the_marks_of_english_spelling() -> None:
    for word in ("Mr.", "half-time", "ice cream", "don\u2019t", "caf\u00e9"):
        assert WordRequest(word=word).word == word

    # Not a digit, not a mark of punctuation, and not a line of instructions'
    # worth of length.
    for word in ("abc123", "ice_cream", "cat&dog", "a" * 41, "   "):
        with pytest.raises(ValidationError):
            WordRequest(word=word)


def test_a_dialogue_that_breaks_no_rule_has_no_problems() -> None:
    assert problems_of(a_dialogue(), four_turns()) == []


@pytest.mark.parametrize(
    ("name", "change", "complaint"),
    [
        ("too_few_turns", lambda d: d["turns"].pop(), "轮数"),
        ("too_many_turns", lambda d: d["turns"].append(d["turns"][0]), "轮数"),
        ("three_options", lambda d: d["turns"][0]["options"].pop(), "4 个选项"),
        (
            "five_options",
            lambda d: d["turns"][0]["options"].append(d["turns"][0]["options"][0]),
            "4 个选项",
        ),
        ("two_correct", lambda d: first_wrong(d).update(correct=True), "恰好一个"),
        ("none_correct", lambda d: the_right_one(d).update(correct=False), "恰好一个"),
        (
            "the_same_option_twice",
            lambda d: d["turns"][0]["options"][1].update(
                text=d["turns"][0]["options"][2]["text"].upper()
            ),
            "互不相同",
        ),
        (
            "chinese_in_the_english",
            lambda d: d["turns"][0].update(other_line="Good morning 早上好"),
            "汉字",
        ),
        (
            "no_chinese_in_the_translation",
            lambda d: d["turns"][0].update(other_line_zh="Good morning"),
            "中文",
        ),
        ("an_email", lambda d: d["turns"][1].update(hint="Write to me@example.com"), "邮箱"),
        ("a_phone_number", lambda d: d["turns"][1].update(hint="Call me on 13800138000."), "电话"),
        (
            "a_link",
            lambda d: d["scenario"].update(setting_en="See www.example.com for details."),
            "网址",
        ),
        ("an_empty_hint", lambda d: d["turns"][2].update(hint="  "), "hint"),
        ("too_long_a_line", lambda d: d["turns"][0].update(other_line="word " * 400), "other_line"),
        (
            "chinese_in_the_look",
            lambda d: d["scenario"].update(other_look_en="一个短发的年轻人"),
            "汉字",
        ),
        ("an_empty_look", lambda d: d["scenario"].update(other_look_en=" "), "other_look_en"),
        (
            "too_long_a_look",
            lambda d: d["scenario"].update(other_look_en="hair " * 60),
            "other_look_en",
        ),
    ],
)
def test_a_broken_dialogue_is_named_and_refused(name: str, change: object, complaint: str) -> None:
    raw = a_dialogue().model_dump(mode="json")
    change(raw)  # type: ignore[operator]
    dialogue = Dialogue.model_validate(raw)

    problems = problems_of(dialogue, four_turns())

    assert problems, name
    # The model is told what is wrong, so that it can mend it: the field and the rule.
    assert any(complaint in problem for problem in problems), problems


def test_the_turn_count_is_judged_against_what_was_asked() -> None:
    dialogue = a_dialogue()

    def asking(min_turns: int, max_turns: int) -> DialogueRequest:
        return DialogueRequest(
            mode="random",
            category="餐饮",
            difficulty="B1",
            min_turns=min_turns,
            max_turns=max_turns,
        )

    assert problems_of(dialogue, asking(5, 8))
    assert problems_of(dialogue, asking(2, 3))
    assert not problems_of(dialogue, asking(4, 8))


def test_the_other_person_is_a_woman_or_a_man_and_nothing_else() -> None:
    # The gender picks the voice, so it cannot be left to free text.
    raw = a_dialogue().model_dump(mode="json")

    for gender in ("female", "male"):
        raw["scenario"]["other_gender"] = gender
        assert not problems_of(Dialogue.model_validate(raw), four_turns())

    raw["scenario"]["other_gender"] = "a waiter"
    with pytest.raises(ValidationError):
        Dialogue.model_validate(raw)


@pytest.mark.parametrize("speaker", ["player", "other_female", "other_male"])
def test_a_speech_request_names_whose_voice_is_needed(speaker: str) -> None:
    request = SpeechRequest(text="Good evening!", speaker=speaker)

    assert request.speaker == speaker


def test_a_line_too_long_for_the_voice_model_does_not_parse() -> None:
    # The provider reads 600 characters at most; better to refuse it here.
    with pytest.raises(ValidationError):
        SpeechRequest(text="word " * 150, speaker="player")


def test_a_speech_request_without_a_voice_of_its_own_does_not_parse() -> None:
    with pytest.raises(ValidationError):
        SpeechRequest(text="Good evening!", speaker="other")


def test_fields_outside_their_bounds_do_not_even_parse() -> None:
    raw = a_dialogue().model_dump(mode="json")
    raw["turns"][0]["other_line"] = ""

    with pytest.raises(ValidationError):
        Dialogue.model_validate(raw)


def test_the_demos_cover_the_categories_and_break_no_rule() -> None:
    assert len(CATEGORIES) >= 4

    for category in CATEGORIES:
        dialogue = dialogue_for(category)

        assert dialogue.scenario.category == category
        assert dialogue.meta.demo is True
        assert dialogue.meta.model == "scripted"
        assert not problems_of(dialogue, four_turns(category)), category


def test_a_demo_always_shows_exactly_one_way_forward_in_every_turn() -> None:
    for category in CATEGORIES:
        for turn in dialogue_for(category).turns:
            assert sorted(option.correct for option in turn.options) == [False, False, False, True]
            assert turn.expressions


def test_an_unknown_category_gets_a_demo_rather_than_an_error() -> None:
    # The Rust backend picks the category; its list and this one may drift apart.
    dialogue = dialogue_for("a category nobody bundled")

    assert dialogue.scenario.category == CATEGORIES[0]
