"""New tasks are validated before synthesis. No live provider calls here."""

import asyncio
import json

import pytest

from app.core.provider import ModelUnavailable, TopicNotAllowed
from app.dialogue.generate import Written
from app.dialogue.listening import Brief, write_task


class Writer:
    name = "fake"
    demo = False

    def __init__(self, *answers: str) -> None:
        self.answers = iter(answers)
        self.calls = 0

    async def write(self, messages: list[dict[str, str]]) -> Written:
        self.calls += 1
        return Written(next(self.answers), 1, 1)


def task() -> str:
    return json.dumps(
        {
            "title": "酒店入住",
            "role": "前台",
            "speaker": "住客",
            "setting": "hotel",
            "items": [
                {
                    "spoken_by": "住客",
                    "label": f"项目{i}",
                    "answer": "高层",
                    "distractors": ["中层", "低层"],
                    "line": f"I'd like a high floor in building {i}.",
                    "phrase": "high floor",
                    "meaning": "高层",
                    "translation": "我想住高层。",
                    "tip": "注意楼层。",
                }
                for i in range(6)
            ],
        },
        ensure_ascii=False,
    )


@pytest.mark.parametrize(
    "bad",
    [
        task().replace("前台", "其他"),
        task().replace('"spoken_by": "住客"', '"spoken_by": "前台"', 1),
        task().replace("中层", "高层"),
        task().replace("高层", "非一楼").replace("中层", "二楼"),
        task().replace("中层", "A层"),
        task().replace("I'd", "顾客说"),
        task().replace('"phrase": "high floor"', '"phrase": "double room"'),
        "not json",
    ],
)
def test_rewrites_invalid_scripts(bad: str) -> None:
    writer = Writer(bad, task())
    brief = Brief(topic="", role="前台", speaker="", level="进阶", previous=[])
    result = asyncio.run(write_task(brief, writer))
    assert writer.calls == 2
    assert result.role == "前台"
    assert len(result.items) == 6


def test_rejects_repeated_round_and_honors_refusal() -> None:
    brief = Brief(
        topic="",
        role="",
        speaker="",
        level="基础",
        previous=["I'd like a high floor in building 1."],
    )
    with pytest.raises(ModelUnavailable):
        asyncio.run(write_task(brief, Writer(task(), task(), task())))
    with pytest.raises(TopicNotAllowed):
        asyncio.run(write_task(brief, Writer('{"refused":true}')))
