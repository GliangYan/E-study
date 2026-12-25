"""Durable English practice. Only the Rust coordinator can answer service interrupts."""

from __future__ import annotations

import asyncio
from typing import Any, TypedDict

from langchain_core.runnables import RunnableConfig
from langgraph.checkpoint.base import BaseCheckpointSaver
from langgraph.graph import END, START, StateGraph
from langgraph.types import Command, interrupt
from pydantic import BaseModel, ConfigDict, Field

VERSION = 1
Data = dict[str, Any]


class EnglishCompilerState(TypedDict, total=False):
    user_id: int
    session_id: str
    graph_version: int
    vocabulary_level: str
    difficulty: str
    mode: str
    target_words: list[str]
    exercise_queue: list[Data]
    current_exercise: Data
    exercise_index: int
    user_action: str
    user_answer: str
    attempt_count: int
    hint_level: int
    compile_status: str
    diagnostics: list[Data]
    feedback: str
    completed_count: int
    correct_count: int
    error_records: list[str]
    session_status: str
    session_summary: Data
    profile: Data
    action_id: str
    action_count: int
    result: Data
    outcome: str
    suggested: str
    branch: bool
    style: str


def profile(s: EnglishCompilerState) -> Data:
    return {
        "exercise_index": 0,
        "completed_count": 0,
        "correct_count": 0,
        "error_records": [],
        "session_status": "running",
        "action_count": 0,
        "profile": s.get("profile", {}),
    }


def service(job: str, **params: Any) -> Data:
    # No side effects here. A replay emits the same operation, identified by the
    # command's stable ID. The coordinator handles it without a browser roundtrip.
    value: Data = interrupt({"kind": "service", "job": job, **params})
    return value


def select_vocabulary(s: EnglishCompilerState) -> Data:
    queue = s.get("exercise_queue", [])
    if queue:
        return {
            "target_words": [queue[s["exercise_index"]]["word"]],
            "current_exercise": queue[s["exercise_index"]],
        }
    return {"target_words": service("select", difficulty=s["difficulty"])["words"]}


def generate(s: EnglishCompilerState) -> Data:
    if s.get("exercise_queue"):
        return {"current_exercise": s["exercise_queue"][s["exercise_index"]]}
    reply = service("generate", words=s["target_words"], difficulty=s["difficulty"])
    queue = reply["queue"]
    if reply.get("fallback"):
        # The requested replacement could not be generated. Keep the original tail.
        q = queue[s["exercise_index"]]
        return {
            "exercise_queue": queue,
            "current_exercise": q,
            "target_words": [q["word"]],
            "difficulty": reply["fallback"],
        }
    return {"exercise_queue": queue, "current_exercise": queue[s["exercise_index"]]}


def validate(s: EnglishCompilerState) -> Data:
    q = s["current_exercise"]
    if q["word"] not in s["target_words"] or q["mode"] != s["mode"] or not q["id"]:
        raise ValueError("exercise mismatch")
    return {
        "attempt_count": 0,
        "hint_level": 0,
        "user_answer": "",
        "result": {},
        "diagnostics": [],
        "compile_status": "",
        "feedback": "",
        "user_action": "",
        "outcome": "",
        "target_words": [q["word"]],
        "session_status": "awaiting_answer",
    }


def allowed(s: EnglishCompilerState, after: bool) -> list[str]:
    if s.get("action_count", 0) >= 200:
        return ["finish", "cancel"]
    if after:
        return ["finish", "cancel"] + (
            ["next", "change_difficulty"]
            if s["exercise_index"] + 1 < len(s["exercise_queue"])
            else []
        )
    return ["submit", "skip", "reveal", "finish", "cancel"] + (
        ["hint"] if s["hint_level"] < 3 else []
    )


def wait(s: EnglishCompilerState, after: bool) -> Data:
    # Both input nodes are pure, each has exactly one interrupt.
    action = interrupt(
        {
            "kind": "human",
            "status": "awaiting_next_action" if after else "awaiting_answer",
            "allowed": allowed(s, after),
            "exercise_id": s["current_exercise"]["id"],
            "index": s["exercise_index"],
            "attempts": s["attempt_count"],
            "hints": s["hint_level"],
            "outcome": s["outcome"],
            "level": s["vocabulary_level"],
            "difficulty": s["difficulty"],
            "mode": s["mode"],
            "feedback": s["feedback"],
            "suggested": s.get("suggested", ""),
        }
    )
    return {
        "action_id": action["request_id"],
        "user_action": action["action"],
        "user_answer": action.get("answer", ""),
        "style": action.get("style", "自然"),
        "difficulty": action.get("difficulty", s["difficulty"]),
        "session_status": "running",
        "action_count": s["action_count"] + 1,
    }


def await_user_answer(s: EnglishCompilerState) -> Data:
    return wait(s, False)


def await_next_action(s: EnglishCompilerState) -> Data:
    return wait(s, True)


def route(s: EnglishCompilerState) -> str:
    return {
        "submit": "compile_answer",
        "hint": "generate_hint",
        "reveal": "reveal_solution",
        "skip": "skip",
        "next": "adapt_difficulty",
        "change_difficulty": "adapt_difficulty",
        "finish": "session_summary",
        "cancel": "session_summary",
    }[s["user_action"]]


def compile_answer(s: EnglishCompilerState) -> Data:
    r = service("grade", id=s["current_exercise"]["id"], answer=s["user_answer"], style=s["style"])
    return {
        "compile_status": r["status"],
        "attempt_count": s["attempt_count"] + 1,
        "result": r,
        "diagnostics": r.get("diagnostics") or [],
        "feedback": r["feedback"],
    }


def success(s: EnglishCompilerState) -> Data:
    kind = (
        "assisted" if s["hint_level"] else "corrected" if s["attempt_count"] > 1 else "independent"
    )
    return {"outcome": kind, "correct_count": s["correct_count"] + 1}


def diagnose(s: EnglishCompilerState) -> Data:
    return {
        "outcome": "failed",
        "error_records": [*s["error_records"], s["current_exercise"]["id"]][-16:],
    }


def persist(s: EnglishCompilerState) -> Data:
    result = s["result"] if s["user_action"] == "submit" else {}
    service(
        "persist",
        id=s["current_exercise"]["id"],
        outcome=s["outcome"],
        hints=s["hint_level"],
        result=result,
        answer=s["user_answer"],
    )
    after = s["outcome"] not in {"failed", "needs_review", "hint"}
    count = s["completed_count"] + int(after)
    return {
        "completed_count": count,
        "session_status": "awaiting_next_action" if after else "awaiting_answer",
        "result": {},
        "suggested": suggest(s, count) if after else "",
    }


def suggest(s: EnglishCompilerState, count: int) -> str:
    d = s["difficulty"]
    if s["hint_level"] >= 2 or s["attempt_count"] >= 3:
        return {"hard": "normal", "normal": "easy"}.get(d, "")
    if (
        count >= 3
        and s["correct_count"] == count
        and s["outcome"] == "independent"
        and not s["error_records"]
    ):
        return {"easy": "normal", "normal": "hard"}.get(d, "")
    return ""


def adapt(s: EnglishCompilerState) -> Data:
    index = s["exercise_index"] + 1
    if s["user_action"] == "change_difficulty":
        return {"exercise_index": index, "exercise_queue": []}
    return {"exercise_index": index}


def summary(s: EnglishCompilerState) -> Data:
    return {
        "session_status": "cancelled" if s["user_action"] == "cancel" else "completed",
        "session_summary": {
            "completed": s["completed_count"],
            "correct": s["correct_count"],
            "errors": len(set(s["error_records"])),
            "total": len(s["exercise_queue"]),
        },
    }


def build(saver: BaseCheckpointSaver[Any]) -> Any:
    g = StateGraph(EnglishCompilerState)
    nodes: dict[str, Any] = {
        "load_learning_profile": profile,
        "select_vocabulary": select_vocabulary,
        "generate_exercise": generate,
        "validate_exercise": validate,
        "await_user_answer": await_user_answer,
        "await_next_action": await_next_action,
        "route_user_action": lambda s: {"user_action": s["user_action"]},
        "compile_answer": compile_answer,
        "diagnose_error": diagnose,
        "success_feedback": success,
        "needs_review": lambda s: {"outcome": "needs_review"},
        "generate_hint": lambda s: {"hint_level": s["hint_level"] + 1, "outcome": "hint"},
        "reveal_solution": lambda s: {"outcome": "revealed", "feedback": "已查看参考答案"},
        "skip": lambda s: {"outcome": "skipped", "feedback": "已跳过"},
        "persist_learning_record": persist,
        "adapt_difficulty": adapt,
        "session_summary": summary,
    }
    for name, fn in nodes.items():
        g.add_node(name, fn)
    path = [
        START,
        "load_learning_profile",
        "select_vocabulary",
        "generate_exercise",
        "validate_exercise",
        "await_user_answer",
        "route_user_action",
    ]
    for i, name in enumerate(path[:-1]):
        if name == "select_vocabulary":
            g.add_conditional_edges(
                name,
                lambda s: "validate_exercise" if s.get("exercise_queue") else "generate_exercise",
            )
        else:
            g.add_edge(name, path[i + 1])
    g.add_edge("await_next_action", "route_user_action")
    g.add_conditional_edges("route_user_action", route)
    g.add_conditional_edges(
        "compile_answer",
        lambda s: s["compile_status"],
        {"passed": "success_feedback", "failed": "diagnose_error", "needs_review": "needs_review"},
    )
    for name in (
        "diagnose_error",
        "needs_review",
        "success_feedback",
        "skip",
        "generate_hint",
        "reveal_solution",
    ):
        g.add_edge(name, "persist_learning_record")
    g.add_conditional_edges(
        "persist_learning_record",
        lambda s: s["session_status"],
        {"awaiting_answer": "await_user_answer", "awaiting_next_action": "await_next_action"},
    )
    g.add_edge("adapt_difficulty", "select_vocabulary")
    g.add_edge("session_summary", END)
    return g.compile(checkpointer=saver, name="EnglishCompilerGraph")


class Turn(BaseModel):
    model_config = ConfigDict(extra="forbid")
    thread_id: str = Field(min_length=1, max_length=80)
    user_id: int
    session_id: str
    op: str
    payload: Data = Field(default_factory=dict)
    interrupt_id: str = ""
    parent: Data | None = None


class Workflow:
    def __init__(self, saver: BaseCheckpointSaver[Any]):
        self.graph = build(saver)
        self.saver = saver
        self.locks = [asyncio.Lock() for _ in range(64)]

    async def step(self, t: Turn) -> Data:
        async with self.locks[hash(t.thread_id) % len(self.locks)]:
            return await self._step(t)

    async def _step(self, t: Turn) -> Data:
        config: RunnableConfig = {"configurable": {"thread_id": t.thread_id}, "recursion_limit": 32}
        state = await self.graph.aget_state(config)
        old = state.values
        if old and (
            old["user_id"] != t.user_id
            or old["session_id"] != t.session_id
            or old["graph_version"] != VERSION
        ):
            return {"error": "owner_or_version"}
        if t.op == "delete":
            await self.saver.adelete_thread(t.thread_id)
            return {"deleted": True}
        events: list[str] = []
        arg: Any = None
        if t.op == "start" and not old:
            p = t.payload
            arg = {
                "session_id": t.session_id,
                "user_id": t.user_id,
                "graph_version": VERSION,
                "vocabulary_level": p["level"],
                "difficulty": p["difficulty"],
                "mode": p["mode"],
                "profile": p.get("profile", {}),
                "exercise_queue": p.get("queue", []),
                "branch": bool(t.parent),
            }
            if t.parent and t.parent.get("checkpoint"):
                origin = await self.graph.aget_state(
                    {
                        "configurable": {
                            "thread_id": t.parent["thread"],
                            "checkpoint_id": t.parent["checkpoint"],
                        }
                    }
                )
                if (
                    not origin.values
                    or origin.values["user_id"] != t.user_id
                    or origin.values["session_id"] != t.parent["session"]
                    or origin.values["current_exercise"]["id"] != t.parent["exercise"]
                ):
                    return {"error": "origin"}
                # Copy only the task at the pre-attempt checkpoint, never the old writes or answer.
                arg["exercise_queue"] = [origin.values["current_exercise"]]
                arg["difficulty"] = origin.values["difficulty"]
        elif t.op == "resume":
            if not state.interrupts or state.interrupts[0].id != t.interrupt_id:
                return {"error": "stale"}
            current = state.interrupts[0]
            if current.value["kind"] == "human":
                if t.payload.get("action") not in current.value["allowed"] or not t.payload.get(
                    "request_id"
                ):
                    return {"error": "action"}
                if "difficulty" in t.payload and (
                    t.payload.get("action") != "change_difficulty"
                    or t.payload["difficulty"] not in ("easy", "normal", "hard")
                ):
                    return {"error": "difficulty"}
                if (
                    t.payload["action"] == "submit"
                    and not 0 < len(t.payload.get("answer", "").strip()) <= 1200
                ):
                    return {"error": "answer"}
            arg = Command(resume={current.id: t.payload})
        elif not old:
            return {"error": "missing"}
        if arg is not None or (
            t.op in {"start", "recover"} and state.next and not state.interrupts
        ):
            async for update in self.graph.astream(
                arg, config, stream_mode="updates", durability="sync"
            ):
                events.extend(k for k in update if k != "__interrupt__")
            state = await self.graph.aget_state(config)
        wait_at = state.interrupts[0] if state.interrupts else None
        return {
            "interrupt_id": wait_at.id if wait_at else "",
            "checkpoint": state.config["configurable"]["checkpoint_id"],
            "wait": wait_at.value if wait_at else None,
            "events": events,
            "action_id": state.values.get("action_id", ""),
            "node": state.next[0] if state.next else "session_summary",
            "status": state.values.get("session_status", "running"),
            "saved": state.created_at,
            "summary": state.values.get("session_summary", {}),
            "version": VERSION,
        }
