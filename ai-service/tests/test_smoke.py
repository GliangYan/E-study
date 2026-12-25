"""The manual smoke command must never spend a model call by accident."""

import asyncio
from pathlib import Path

import httpx2
import pytest

from scripts.smoke import exercise


def test_live_models_require_the_explicit_flag(tmp_path: Path) -> None:
    calls = []

    def reply(request: httpx2.Request) -> httpx2.Response:
        calls.append(request.url.path)
        return httpx2.Response(
            200,
            json={
                "status": "ok",
                "checks": {
                    "dialogue": {"status": "ok", "model": "configured-model"},
                },
            },
        )

    async def run() -> None:
        async with httpx2.AsyncClient(
            transport=httpx2.MockTransport(reply), base_url="http://local"
        ) as client:
            with pytest.raises(RuntimeError, match="--live"):
                await exercise(client, "private-token", tmp_path, live=False)

    asyncio.run(run())
    assert calls == ["/readyz"]


def test_demo_smoke_saves_a_dialogue_without_calling_media(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    calls = []
    dialogue = {
        "scenario": {},
        "turns": [{"other_line": "Hello"}],
        "meta": {"demo": True, "input_tokens": 0, "output_tokens": 0},
    }

    def reply(request: httpx2.Request) -> httpx2.Response:
        calls.append(request.url.path)
        if request.url.path == "/readyz":
            return httpx2.Response(
                200,
                json={
                    "status": "ok",
                    "checks": {
                        "dialogue": {"status": "demo"},
                        "illustration": {"status": "off"},
                        "speech": {"status": "off"},
                    },
                },
            )
        assert request.headers["x-internal-token"] == "private-token"
        return httpx2.Response(200, json={"code": "OK", "data": dialogue})

    async def run() -> None:
        async with httpx2.AsyncClient(
            transport=httpx2.MockTransport(reply), base_url="http://local"
        ) as client:
            await exercise(client, "private-token", tmp_path, live=False)

    asyncio.run(run())
    assert calls == ["/readyz", "/internal/v1/dialogue"]
    assert (tmp_path / "dialogue.json").is_file()
    output = capsys.readouterr().out
    assert "演示" in output
    assert "private-token" not in output


def test_failed_service_response_does_not_print_its_body(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    async def run() -> None:
        async with httpx2.AsyncClient(
            transport=httpx2.MockTransport(lambda _: httpx2.Response(503, text="private-token")),
            base_url="http://local",
        ) as client:
            with pytest.raises(RuntimeError, match="503"):
                await exercise(client, "private-token", tmp_path, live=False)

    asyncio.run(run())
    assert "private-token" not in capsys.readouterr().out
