"""What makes a dialogue fit to play, whoever wrote it.

A prompt tells a model what to write; these rules are what "right" means once
it has. Every problem names the field and the rule, in words the model can act
on when it is asked to try again.
"""

from __future__ import annotations

import re
from typing import Any

from app.dialogue.schema import OPTIONS_PER_TURN, Dialogue, DialogueRequest

# The longest each field may be, in characters. The model's schema has its own
# bounds; these are the ones that are checked here, so that a problem is named
# instead of a refusal to parse.
LIMITS = {
    "setting_en": 600,
    "goal_en": 200,
    "other_look_en": 240,
    "other_line": 300,
    "other_line_zh": 300,
    "text": 200,
    "why": 300,
    "hint": 300,
}
MAX_EXPRESSIONS = 3

_CJK = re.compile(r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]")
_EMAIL = re.compile(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+")
_PHONE = re.compile(
    r"(?<!\d)(?:\+?\d{1,3}[ -]?)?(?:\(\d{2,4}\)[ -]?)?\d{3}(?:[ -]?\d{2,4}){1,2}(?!\d)"
)
_URL = re.compile(r"https?://|www\.", re.IGNORECASE)
# What a model puts in front of a field written in Chinese when it copies the
# example it was shown: the name of the language, and a colon.
_LABEL = re.compile(r"^\s*(?:中文提示|中文)\s*[:：]\s*")

# "en": English only. "zh": Chinese only. "any": either.
Language = str


def without_label(text: str) -> str:
    """``text`` without the label a model may have put in front of it. The word
    about the language on its own is left alone: only a label goes."""
    return _LABEL.sub("", text, count=1)


def unlabelled(answer: dict[str, Any]) -> dict[str, Any]:
    """The model's answer with the labels taken off its fields written in
    Chinese: every "why", "hint" and "meaning". The sentence is what was asked
    for; what stands in front of it is for nobody to read."""
    for turn in _objects_in(answer.get("turns")):
        _unlabel(_objects_in(turn.get("options")), "why")
        _unlabel([turn], "hint")
        _unlabel(_objects_in(turn.get("expressions")), "meaning")
    return answer


def _objects_in(value: object) -> list[dict[str, Any]]:
    return [item for item in value if isinstance(item, dict)] if isinstance(value, list) else []


def _unlabel(items: list[dict[str, Any]], field: str) -> None:
    for item in items:
        if isinstance(item.get(field), str):
            item[field] = without_label(item[field])


def problems_of(dialogue: Dialogue, request: DialogueRequest) -> list[str]:
    """Everything wrong with ``dialogue`` as an answer to ``request``; empty when
    it can be played."""
    problems: list[str] = []

    count = len(dialogue.turns)
    if not request.min_turns <= count <= request.max_turns:
        problems.append(
            f"轮数：要求 {request.min_turns} 到 {request.max_turns} 轮，现在是 {count} 轮。"
        )

    scenario = dialogue.scenario
    problems += text_problems("scenario.title_zh", scenario.title_zh, "zh", 40)
    problems += text_problems("scenario.title_en", scenario.title_en, "en", 80)
    problems += text_problems("scenario.category", scenario.category, "zh", 20)
    problems += text_problems(
        "scenario.setting_en", scenario.setting_en, "en", LIMITS["setting_en"]
    )
    problems += text_problems("scenario.other_name", scenario.other_name, "en", 40)
    problems += text_problems("scenario.other_role", scenario.other_role, "en", 80)
    problems += text_problems(
        "scenario.other_look_en", scenario.other_look_en, "en", LIMITS["other_look_en"]
    )
    problems += text_problems("scenario.player_role", scenario.player_role, "en", 80)
    problems += text_problems("scenario.goal_en", scenario.goal_en, "en", LIMITS["goal_en"])

    for number, turn in enumerate(dialogue.turns, start=1):
        at = f"第 {number} 轮"
        problems += text_problems(f"{at} other_line", turn.other_line, "en", LIMITS["other_line"])
        problems += text_problems(
            f"{at} other_line_zh", turn.other_line_zh, "zh", LIMITS["other_line_zh"]
        )
        problems += text_problems(f"{at} hint", turn.hint, "zh", LIMITS["hint"])

        correct = [option for option in turn.options if option.correct]
        if len(turn.options) != OPTIONS_PER_TURN:
            problems.append(
                f"{at} 每轮应恰好有 {OPTIONS_PER_TURN} 个选项，现在是 {len(turn.options)} 个。"
            )
        if len(correct) != 1:
            problems.append(f"{at} 的选项里应恰好一个正确项，现在是 {len(correct)} 个。")

        seen: set[str] = set()
        for index, option in enumerate(turn.options):
            problems += text_problems(
                f"{at} 第 {index + 1} 个选项 text", option.text, "en", LIMITS["text"]
            )
            problems += text_problems(
                f"{at} 第 {index + 1} 个选项 why", option.why, "zh", LIMITS["why"]
            )
            key = " ".join(option.text.casefold().split())
            if key in seen:
                problems.append(f"{at} 的选项文字应互不相同。")
            seen.add(key)

        if len(turn.expressions) > MAX_EXPRESSIONS:
            problems.append(f"{at} 的 expressions 最多 {MAX_EXPRESSIONS} 个。")
        for expression in turn.expressions:
            problems += text_problems(f"{at} expressions text", expression.text, "en", 120)
            problems += text_problems(f"{at} expressions meaning", expression.meaning, "zh", 120)

    return problems


def text_problems(where: str, text: str, language: Language, limit: int) -> list[str]:
    problems: list[str] = []
    if not text.strip():
        problems.append(f"{where} 不能为空。")
        return problems
    if len(text) > limit:
        problems.append(f"{where} 太长：上限 {limit} 个字符，现在是 {len(text)} 个。")
    has_cjk = _CJK.search(text) is not None
    if language == "en" and has_cjk:
        problems.append(f"{where} 里出现了汉字，这一项应是英文。")
    if language == "zh" and not has_cjk:
        problems.append(f"{where} 里没有中文，这一项应是中文。")
    if _EMAIL.search(text):
        problems.append(f"{where} 里不能出现邮箱。")
    if _PHONE.search(text):
        problems.append(f"{where} 里不能出现电话号码。")
    if _URL.search(text):
        problems.append(f"{where} 里不能出现网址。")
    return problems
