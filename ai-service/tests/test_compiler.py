"""The model's output is untrusted, including partial batches."""

import pytest

from app.compiler.service import Batch, Request, validate, validate_batch


def request(**changes):
    return Request.model_validate(
        {
            "operation": "generate",
            "mode": "compile",
            "words": ["effect"],
            "level": "cet4",
            "difficulty": "normal",
            **changes,
        }
    )


def exercise(**changes):
    return {
        "word": "effect",
        "mode": "compile",
        "instruction": "填入 effect",
        "sentence": "It had an ___ on costs.",
        "translation": "它影响了成本。",
        "solution": "It had an effect on costs.",
        "blanks": [["effect"]],
        "choices": [],
        "errors": [],
        "points": ["搭配"],
        "hints": ["名词", "冠词之后", "effect"],
        "explanation": "对成本有影响",
        **changes,
    }


def test_must_belong_to_selected_book():
    with pytest.raises(ValueError):
        validate(request(), {"items": [exercise(word="other")]})
    with pytest.raises(ValueError):
        validate(request(), {"items": [exercise(solution="A completely unrelated sentence.")]})


def test_good_items_survive_and_hints_are_redacted():
    result = validate_batch(request(words=["effect", "miss"]), {"items": [exercise(), {}]})
    assert isinstance(result, Batch)
    assert len(result.items) == 1
    assert "effect" not in "".join(result.items[0].hints) + result.items[0].instruction


def test_debug_cannot_change_subject_to_justify_grammar_error():
    item = exercise(
        mode="debug",
        sentence="The effect is small.",
        solution="The effects are small.",
        faults=[
            {
                "code": "SUBJECT_VERB_AGREEMENT",
                "original": "effect is",
                "replacement": "effects are",
                "message": "主谓一致",
            }
        ],
    )
    for k in ("blanks", "choices", "errors"):
        del item[k]
    with pytest.raises(ValueError):
        validate(request(mode="debug"), {"items": [item]})


def test_inconsistent_grade_rejected():
    with pytest.raises(ValueError):
        validate(
            request(operation="grade", answer="text", tests=["Grammar"]),
            {"status": "passed", "feedback": "OK", "checks": [], "diagnostics": []},
        )
