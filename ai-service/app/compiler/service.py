from __future__ import annotations

import json
import logging
import re
from typing import Annotated, Literal

import httpx2
from pydantic import BaseModel, ConfigDict, Field, StringConstraints, ValidationError

from app.compiler import prompt
from app.config import Settings
from app.core.provider import NotConfigured
from app.dialogue.generate import NotAnObject, OpenAiCompatibleWriter, object_in

Text = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=900)]
Mode = Literal["compile", "debug", "refactor", "unit"]
Code = Annotated[str, Field(pattern="^(" + "|".join(prompt.CODES.split()) + ")$")]


class Strict(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)


class Request(Strict):
    operation: Literal["generate", "grade", "diagnose", "rewrite"]
    mode: Mode
    level: Literal["cet4", "cet6", "personal"]
    difficulty: Literal["easy", "normal", "hard"]
    words: list[Text] = Field(min_length=1, max_length=8)
    task: dict[str, object] | None = None
    answer: str = Field(default="", max_length=1200)
    tests: list[Text] = Field(default_factory=list, max_length=6)
    style: str = Field(default="", max_length=40)


class Common(Strict):
    word: Text
    instruction: Text
    sentence: str = Field(max_length=800)
    translation: Text
    solution: Text
    points: list[Text] = Field(min_length=1, max_length=4)
    hints: list[Text] = Field(min_length=3, max_length=3)
    explanation: Text


class Mistake(Strict):
    index: int = Field(ge=0, le=4)
    input: Text
    code: Code
    message: Text


class Fill(Common):
    mode: Literal["compile"]
    blanks: list[list[Text]] = Field(min_length=1, max_length=5)
    errors: list[Mistake]
    choices: list[Text]


class Fault(Strict):
    original: Text
    replacement: str = Field(max_length=500)
    code: Code
    message: Text


class Debug(Common):
    mode: Literal["debug"]
    faults: list[Fault] = Field(min_length=1, max_length=6)


class Refactor(Common):
    mode: Literal["refactor"]


class Unit(Common):
    mode: Literal["unit"]
    requirements: list[Text] = Field(min_length=2, max_length=4)


class Batch(Strict):
    items: list[Annotated[Fill | Debug | Refactor | Unit, Field(discriminator="mode")]] = Field(
        min_length=1, max_length=8
    )


class Check(Strict):
    name: Text
    passed: bool
    point: Text
    reason: str
    hint: str


class Diagnostic(Strict):
    code: Code
    original: str
    message: Text
    hint: str
    point: Text


class Grade(Strict):
    status: Literal["passed", "failed", "needs_review"]
    feedback: Text
    checks: list[Check]
    diagnostics: list[Diagnostic]


class Change(Strict):
    before: str
    after: str
    reason: Text
    grammar: bool
    meaning: Text | bool
    scene: Text


class Rewrite(Strict):
    status: Literal["passed", "needs_review"]
    feedback: Text
    rewrite: Text
    changes: list[Change]


def compact(text: str) -> str:
    return " ".join(text.split())


def has_target(word: str, text: str) -> bool:
    word = word.lower()
    forms = {word, word + "s", word + "es", word + "ed", word + "ing"}
    if word.endswith("y"):
        forms.update([word[:-1] + "ies", word[:-1] + "ied"])
    if word.endswith("e"):
        forms.update([word + "d", word[:-1] + "ing"])
    if word[-1].isalpha():
        forms.update([word + word[-1] + "ed", word + word[-1] + "ing"])
    return any(
        re.search(r"(?<![a-z])" + re.escape(form) + r"(?![a-z])", text.lower()) for form in forms
    )


def verify_faults(t: Debug) -> None:
    fixed = t.sentence
    for f in t.faults:
        if f.original == f.replacement or fixed.count(f.original) != 1:
            raise ValueError("original must occur exactly once")
        if f.code == "SUBJECT_VERB_AGREEMENT":
            pairs = {
                "is": "are",
                "are": "is",
                "has": "have",
                "have": "has",
                "do": "does",
                "does": "do",
                "was": "were",
                "were": "was",
            }
            if pairs.get(f.original.lower()) != f.replacement.lower():
                raise ValueError("change only the verb is/are was/were has/have do/does")
        fixed = fixed.replace(f.original, f.replacement)
        if f.replacement:
            f.message = re.sub(
                r"(?<![a-z])" + re.escape(f.replacement) + r"(?![a-z])",
                "___",
                f.message,
                flags=re.I,
            )
    if compact(fixed) != compact(t.solution) or fixed == t.sentence:
        raise ValueError("correction")


def validate_batch(req: Request, data: dict[str, object]) -> BaseModel:
    if req.operation != "generate":
        return validate(req, data)
    items = data.get("items")
    if not isinstance(items, list) or len(items) != len(req.words):
        raise ValueError("one item per word")
    valid: list[object] = []
    failure: ValueError | None = None
    for word, item in zip(req.words, items, strict=True):
        try:
            batch = validate(req.model_copy(update={"words": [word]}), {"items": [item]})
            valid.extend(batch.model_dump()["items"])
        except ValueError as exc:
            failure = exc
    if not valid and failure:
        raise failure
    return Batch.model_validate({"items": valid})


def validate(req: Request, data: dict[str, object]) -> BaseModel:
    if req.operation == "generate":
        batch = Batch.model_validate(data)
        if [t.word for t in batch.items] != req.words:
            raise ValueError("words")
        for t in batch.items:
            if t.mode != req.mode or (not t.sentence and t.mode != "unit"):
                raise ValueError("mode")
            if isinstance(t, Fill):
                parts = t.sentence.split("___")
                if len(parts) != len(t.blanks) + 1 or not all(t.blanks):
                    raise ValueError("blanks")
                sentence = parts[0] + "".join(
                    b[0] + p for b, p in zip(t.blanks, parts[1:], strict=True)
                )
                if compact(sentence) != compact(t.solution) or any(
                    e.index >= len(t.blanks) or e.input in t.blanks[e.index] for e in t.errors
                ):
                    raise ValueError("solution")
                # Redact answers in student-visible text locally instead of regenerating a batch.
                for answer in {t.word, *(a for b in t.blanks for a in b)}:
                    pattern = re.compile(r"(?<![a-z])" + re.escape(answer) + r"(?![a-z])", re.I)
                    t.instruction = pattern.sub("___", t.instruction)
                    t.hints = [pattern.sub("___", h) for h in t.hints[:2]] + [
                        pattern.sub(answer[:1] + "…", t.hints[2])
                    ]
                    for error in t.errors:
                        error.message = pattern.sub("___", error.message)
            if isinstance(t, Unit):
                t.sentence = ""
                if any(
                    x in t.instruction for x in ("中文提示", "翻译", "补全", "填空", "完成英文句子")
                ):
                    t.instruction = "围绕目标词自由写一句话，并满足下列要求"
            if isinstance(t, Debug):
                if req.difficulty == "easy":
                    # Introduce a verifiable number error into a correct model sentence.
                    verbs = list(re.finditer(r"\b(is|are|was|were|has|have)\b", t.solution))
                    if verbs:
                        verb = verbs[0]
                        wrong = {
                            "is": "are",
                            "are": "is",
                            "was": "were",
                            "were": "was",
                            "has": "have",
                            "have": "has",
                        }[verb[0]]
                        t.sentence = t.solution[: verb.start()] + wrong + t.solution[verb.end() :]
                        t.faults = [
                            Fault(
                                original=wrong,
                                replacement=verb[0],
                                code="SUBJECT_VERB_AGREEMENT",
                                message="谓语形式与主语不一致",
                            )
                        ]
                        t.instruction = "找出句中错误并修改"
                        t.points = ["主谓一致"]
                        t.hints = [
                            "核对主语和谓语",
                            "判断主语是单数还是复数",
                            "检查以 " + verb[0][0] + " 开头的动词形式",
                        ]
                        t.explanation = "动词形式需要与主语的人称和数一致"
                    elif not all(
                        f.code in {"SPELLING_ERROR", "ARTICLE_ERROR", "WORD_FORM_ERROR"}
                        for f in t.faults
                    ):
                        raise ValueError("use is or are in solution")
                verify_faults(t)
            if isinstance(t, Fill):
                if not any(has_target(t.word, b[0]) for b in t.blanks):
                    raise ValueError("must fill in the target word")
                # A regular past tense never distinguishes singular from plural.
                t.errors = [
                    e
                    for e in t.errors
                    if not (
                        e.code == "SUBJECT_VERB_AGREEMENT"
                        and re.search(r"\b[A-Za-z]+ed\b", e.message)
                    )
                ]
            elif not has_target(t.word, t.solution):
                raise ValueError("use exact target form in solution")
        return batch
    if req.operation == "rewrite":
        rewrite = Rewrite.model_validate(data)
        if rewrite.rewrite != req.answer and not rewrite.changes:
            raise ValueError("missing changes")
        for change in rewrite.changes:
            if (
                any(
                    word in change.reason
                    for word in ("冗余", "简洁", "简练", "更自然", "语气", "精简")
                )
                and "错误" not in change.reason
            ):
                change.grammar = False
            if isinstance(change.meaning, bool):
                change.meaning = "含义有变化" if change.meaning else "含义不变"
        if req.style == "使用目标词" and not has_target(req.words[0], rewrite.rewrite):
            rewrite.status = "needs_review"
        return rewrite
    grade = Grade.model_validate(data)
    if grade.status != "needs_review" and (
        [c.name for c in grade.checks] != req.tests
        or (grade.status == "passed") != all(c.passed for c in grade.checks)
        or (grade.status == "failed") != bool(grade.diagnostics)
    ):
        raise ValueError("inconsistent checks")
    return grade


async def run(req: Request, settings: Settings, http: httpx2.AsyncClient) -> dict[str, object]:
    key = settings.llm_api_key.get_secret_value() if settings.llm_api_key else None
    if settings.llm_provider == "scripted" or (settings.llm_provider == "openai" and not key):
        raise NotConfigured("compiler")
    writer = OpenAiCompatibleWriter(
        http,
        model=settings.llm_model,
        base_url=settings.llm_base_url,
        api_key=key,
        timeout=settings.llm_timeout_seconds,
        max_tokens=6000 if req.operation == "generate" else 1800,
    )
    instruction = {
        "generate": prompt.GENERATE + prompt.MODES[req.mode] + " 错误码限 " + prompt.CODES,
        "grade": prompt.GRADE + prompt.RESULT + prompt.CODES,
        "diagnose": prompt.DIAGNOSE + prompt.RESULT + prompt.CODES,
        "rewrite": prompt.REWRITE,
    }[req.operation]
    payload = req.model_dump(exclude_defaults=True)
    if req.operation in {"grade", "diagnose"} and req.task:
        # Only judge the task the learner actually saw. No hidden reference or translation.
        payload["task"] = {k: req.task[k] for k in ("instruction", "sentence") if req.task.get(k)}
        if req.mode == "compile":
            payload.pop("words", None)
        if req.mode == "unit":
            instruction += (
                "开放式写作，student_text 是唯一待评估的句子。只依据 tests 检查这句原创英文。"
                "不比较任何标准答案，仅当 tests 要求时检查目标词，不要添加限制。"
            )
            payload = {"student_text": req.answer, "tests": req.tests, "difficulty": req.difficulty}
            if req.task.get("instruction") and "提示" not in str(req.task["instruction"]):
                payload["instruction"] = req.task["instruction"]
        else:
            instruction += "answer 字段是唯一待检查正文，task.sentence 为未作答的题干。"
    if req.operation == "rewrite":
        # The user can replace the entire exercise with a sentence of their own.
        payload = {
            k: payload[k] for k in ("answer", "level", "difficulty", "style") if k in payload
        }
        if req.style == "使用目标词":
            payload["target"] = req.words[0]
    messages = [
        {"role": "system", "content": prompt.COMMON + instruction},
        {"role": "user", "content": json.dumps(payload, ensure_ascii=False)},
    ]
    meta = {"model": writer.name, "input_tokens": 0, "output_tokens": 0}
    incoming = outgoing = 0
    for attempt in range(2):
        written = await writer.write(messages)
        incoming += written.input_tokens
        outgoing += written.output_tokens
        meta.update(input_tokens=incoming, output_tokens=outgoing, retries=attempt)
        try:
            result = validate_batch(req, object_in(written.text))
        except (NotAnObject, ValueError) as exc:
            issue = (
                json.dumps([e["loc"] for e in exc.errors()][:5])
                if isinstance(exc, ValidationError)
                else str(exc)[:70]
            )
            logging.getLogger(__name__).warning(
                "Compiler validation failed (%s): %s",
                req.mode,
                issue if not isinstance(exc, NotAnObject) else "invalid JSON",
            )
            messages.append({"role": "user", "content": "重新生成完整合规JSON。检查 " + issue})
        else:
            return {"payload": result.model_dump(), "meta": meta}
    return {"payload": None, "meta": meta}
