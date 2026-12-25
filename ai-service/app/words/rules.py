"""What makes an answer about a word fit to keep, whoever wrote it.

A prompt tells a model what to write; these rules are what "right" means once
it has. Every problem names the field and the rule, in words the model can act
on when it is asked to try again — and never quotes the word or the sentence,
because problems are logged and the word is a learner's own.
"""

from __future__ import annotations

import re
from typing import Any

from app.dialogue.rules import text_problems
from app.words.schema import WordDetail, WordRequest

MIN_WORDS = 6
MAX_WORDS = 16
MAX_MEANINGS = 3

# How long each field may be, in characters: what a column on the other side keeps.
LIMITS = {"sentence_en": 300, "sentence_zh": 300, "zh": 200}

# A word of a sentence: letters, with the apostrophes (both kinds, U+2019
# included) and hyphens inside them.
_WORD = re.compile(r"[^\W\d_]+(?:['\u2019\-][^\W\d_]+)*")
_VOWELS = frozenset("aeiou")
# A part of speech the way a dictionary writes it: `n.`, `vt.`, `phr.`.
_POS = re.compile(r"[A-Za-z][A-Za-z. /]{0,15}")
# What a model puts in front of a field written in Chinese when it copies the
# example it was shown: the name of the language, and a colon.
_LABEL = re.compile(r"^\s*(?:它的中文翻译|中文翻译|中文|翻译)\s*[:：]\s*")


def without_label(text: str) -> str:
    """``text`` without the label a model may have put in front of it."""
    return _LABEL.sub("", text, count=1)


def unlabelled(answer: dict[str, Any]) -> dict[str, Any]:
    """The model's answer with the labels taken off its fields written in
    Chinese: the translation, and every meaning."""
    if isinstance(answer.get("sentence_zh"), str):
        answer["sentence_zh"] = without_label(answer["sentence_zh"])
    for meaning in _meanings_in(answer.get("meaning")):
        if isinstance(meaning.get("zh"), str):
            meaning["zh"] = without_label(meaning["zh"])
    return answer


def _meanings_in(value: object) -> list[dict[str, Any]]:
    return [item for item in value if isinstance(item, dict)] if isinstance(value, list) else []


def words_in(sentence: str) -> list[str]:
    return _WORD.findall(sentence)


def forms_of(token: str) -> frozenset[str]:
    """The spellings that are still ``token``: itself, and what the regular
    endings make of it. What is not a word gets no forms at all."""
    token = token.casefold()
    if not token:
        return frozenset()
    forms = {token} | {token + ending for ending in ("s", "es", "ed", "ing", "er", "est", "ly")}
    if token.endswith("e"):
        # A final e is dropped before -ing, and stays in the comparative.
        forms |= {token[:-1] + "ing", token + "r", token + "st"}
    if token.endswith("y") and len(token) > 1 and token[-2] not in _VOWELS:
        stem = token[:-1]
        forms |= {stem + ending for ending in ("ies", "ied", "ier", "iest")}
    if len(token) > 2 and token[-1] not in _VOWELS and token[-2] in _VOWELS:
        # A short vowel before a final consonant is kept by doubling it.
        forms |= {token + token[-1] + ending for ending in ("ed", "ing")}
    return frozenset(forms)


def uses(word: str, sentence: str) -> bool:
    """Whether the sentence has the word in it, as given or in one of its
    regular forms. A phrase has to come whole.

    This is a guard, not a parser: it cannot tell "Mrs" from a plural of "Mr".
    So a word written with a dot, the way an abbreviation is (`Mr.`, `etc.`),
    counts only as itself.
    """
    parts = word.split()
    wanted = [part.strip(".").casefold() for part in parts]
    said = [token.casefold() for token in words_in(sentence)]
    if not wanted or not wanted[-1]:
        return False
    last = forms_of(wanted[-1])
    if parts[-1].endswith("."):
        last = frozenset({wanted[-1]})
    return any(
        said[at : at + len(wanted)][:-1] == wanted[:-1] and said[at + len(wanted) - 1] in last
        for at in range(len(said) - len(wanted) + 1)
    )


def problems_of(detail: WordDetail, request: WordRequest) -> list[str]:
    """Everything wrong with ``detail`` as an answer about ``request``; empty
    when it can be kept."""
    problems: list[str] = []
    problems += text_problems("sentence_en", detail.sentence_en, "en", LIMITS["sentence_en"])
    problems += text_problems("sentence_zh", detail.sentence_zh, "zh", LIMITS["sentence_zh"])

    count = len(words_in(detail.sentence_en))
    if not MIN_WORDS <= count <= MAX_WORDS:
        problems.append(f"sentence_en：要有 {MIN_WORDS} 到 {MAX_WORDS} 个词，现在是 {count} 个。")
    if not uses(request.word, detail.sentence_en):
        problems.append(
            "sentence_en：例句里要有这个词本身，或者它加了 -s、-es、-ed、-ing 的形式，"
            "不能换成别的词，也不能用不规则变化。"
        )

    if request.meaning is None and detail.meaning is None:
        problems.append(f"meaning：没有给释义。请给 1 到 {MAX_MEANINGS} 条，带词性。")
    for number, meaning in enumerate(detail.meaning or [], start=1):
        at = f"meaning[{number}]"
        problems += text_problems(f"{at}.zh", meaning.zh, "zh", LIMITS["zh"])
        if meaning.pos and _POS.fullmatch(meaning.pos) is None:
            problems.append(f"{at}.pos：词性照词典的写法（n.、vt.），没有就留空。")

    return problems
