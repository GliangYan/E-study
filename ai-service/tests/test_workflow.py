import asyncio
from uuid import uuid4

import pytest
from langgraph.checkpoint.memory import InMemorySaver

from app.compiler.workflow import Turn, Workflow


@pytest.mark.parametrize(("level", "difficulty"), [("cet4", "easy"), ("cet6", "hard")])
def test_resume_and_fork(level, difficulty):
    async def scenario():
        store = InMemorySaver()
        base = {"user_id": 1, "thread_id": "original", "session_id": "original"}
        queue = [
            {"id": str(i), "mode": "compile", "word": word}
            for i, word in enumerate(["effect", "access"])
        ]
        with store:
            w = Workflow(store)
            start = Turn(
                **base,
                op="start",
                payload={"level": level, "difficulty": difficulty, "mode": "compile"},
            )
            state = await w.step(start)
            assert state["wait"]["job"] == "select"
            state = await w.step(
                Turn(
                    **base,
                    op="resume",
                    interrupt_id=state["interrupt_id"],
                    payload={"words": ["effect", "access"]},
                )
            )
            assert state["wait"]["job"] == "generate"
            state = await w.step(
                Turn(
                    **base,
                    op="resume",
                    interrupt_id=state["interrupt_id"],
                    payload={"queue": queue},
                )
            )
            assert state["status"] == "awaiting_answer"
            assert "effect" not in str(state)
        with store:
            w = Workflow(store)
            loaded = await w.step(Turn(**base, op="get"))
            assert loaded["interrupt_id"] == state["interrupt_id"]
            assert "error" in await w.step(Turn(**{**base, "user_id": 2}, op="get"))

            async def resume(payload):
                nonlocal state
                state = await w.step(
                    Turn(**base, op="resume", interrupt_id=state["interrupt_id"], payload=payload)
                )
                assert "generate_exercise" not in state["events"]

            def action(name):
                return {"request_id": str(uuid4()), "answer": "test", "action": name}

            initial = state["checkpoint"]
            req = Turn(
                **base, op="resume", interrupt_id=state["interrupt_id"], payload=action("submit")
            )
            outcomes = await asyncio.gather(w.step(req), w.step(req))
            assert sum("error" in o for o in outcomes) == 1
            state = next(o for o in outcomes if "error" not in o)
            assert state["wait"]["job"] == "grade"
            await resume({"status": "failed", "feedback": "retry"})
            assert "diagnose_error" in state["events"]
            await resume({"ok": True})
            assert state["wait"]["attempts"] == 1
            branch = await w.step(
                Turn(
                    user_id=1,
                    session_id="branch",
                    thread_id="branch",
                    op="start",
                    payload=start.payload,
                    parent={
                        "thread": "original",
                        "session": "original",
                        "checkpoint": initial,
                        "exercise": "0",
                    },
                )
            )
            assert branch["wait"]["attempts"] == 0 and branch["wait"]["exercise_id"] == "0"
            assert (await w.step(Turn(**base, op="get")))["wait"]["attempts"] == 1
            await resume(action("hint"))
            await resume({"ok": True})
            assert state["wait"]["hints"] == 1
            for result in ("needs_review", "passed"):
                await resume(action("submit"))
                await resume({"status": result, "feedback": "test"})
                await resume({"ok": True})
                if result == "needs_review":
                    assert state["status"] == "awaiting_answer"
            assert state["status"] == "awaiting_next_action"
            await resume(action("next"))
            assert state["wait"]["index"] == 1 and state["wait"]["attempts"] == 0
            await resume(action("reveal"))
            await resume({"ok": True})
            assert state["status"] == "awaiting_next_action"
            await resume(action("finish"))
            assert state["status"] == "completed" and state["summary"]["correct"] == 1

    asyncio.run(scenario())


def test_mysql_restart():
    """Opt-in restart across pools, always against the test schema."""
    import os
    from pathlib import Path

    import asyncmy
    from langgraph.checkpoint.mysql.asyncmy import AsyncMySaver

    from app.config import Settings

    if os.getenv("RUN_COMPILER_MYSQL_TESTS") != "1":
        pytest.skip("requires migrated estudy_test")
    cfg = Settings(_env_file=Path(__file__).resolve().parents[2] / ".env")
    base = {"thread_id": str(uuid4()), "session_id": str(uuid4()), "user_id": 1}

    def connect():
        return asyncmy.create_pool(
            host=cfg.db_host,
            port=cfg.db_port,
            unix_socket=cfg.db_socket,
            user=cfg.db_user,
            password=cfg.db_password.get_secret_value(),
            db="estudy_test",
            autocommit=True,
            minsize=1,
            maxsize=2,
            charset="utf8mb4",
        )

    async def scenario():
        try:
            async with connect() as pool:
                original = Workflow(AsyncMySaver(pool))
                state = await original.step(
                    Turn(
                        **base,
                        op="start",
                        payload={
                            "level": "cet6",
                            "difficulty": "hard",
                            "mode": "debug",
                            "queue": [{"id": "a", "mode": "debug", "word": "effect"}],
                        },
                    )
                )
                assert state["status"] == "awaiting_answer"
            async with connect() as pool:
                restored = Workflow(AsyncMySaver(pool))
                loaded = await restored.step(Turn(**base, op="get"))
                assert state["checkpoint"] == loaded["checkpoint"]
                assert state["interrupt_id"] == loaded["interrupt_id"]
                reply = await restored.step(
                    Turn(
                        **base,
                        op="resume",
                        interrupt_id=loaded["interrupt_id"],
                        payload={"request_id": str(uuid4()), "action": "cancel"},
                    )
                )
                assert reply["status"] == "cancelled"
                assert "generate_exercise" not in reply["events"]
        finally:
            async with connect() as pool:
                await AsyncMySaver(pool).adelete_thread(base["thread_id"])

    asyncio.run(scenario())
