"""Exercise the running local AI service. Add --live to permit paid model calls.

Run from ai-service: uv run --no-sync python -m scripts.smoke [--live].
Only safe metrics are printed; prompts, responses and credentials stay off stdout.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import time
from pathlib import Path
from typing import Any

import httpx2

from app.config import Settings, SettingsError


async def exercise(client: httpx2.AsyncClient, token: str, output: Path, *, live: bool) -> None:
    probe = await client.get("/readyz", timeout=3)
    if probe.status_code != 200:
        raise RuntimeError(f"AI 服务尚未就绪（HTTP {probe.status_code}）")
    checks = probe.json().get("checks", {})
    if any(item.get("status") == "ok" for item in checks.values()) and not live:
        raise RuntimeError("已配置真实模型，请加 --live 允许产生模型调用费用")
    output.mkdir(parents=True, exist_ok=True, mode=0o700)
    headers = {"X-Internal-Token": token}

    async def ask(kind: str, body: dict[str, Any], timeout: float) -> httpx2.Response:
        started = time.monotonic()
        response = await client.post(
            f"/internal/v1/{kind}", json=body, headers=headers, timeout=timeout
        )
        if response.status_code != 200:
            raise RuntimeError(f"{kind} 失败（HTTP {response.status_code}），请检查服务日志")
        print(f"{kind}: {time.monotonic() - started:.2f} 秒，{len(response.content)} 字节")
        return response

    response = await ask(
        "dialogue",
        {
            "mode": "given",
            "topic": "餐厅点餐",
            "difficulty": "B1",
            "min_turns": 4,
            "max_turns": 4,
        },
        130,
    )
    envelope = response.json()
    if envelope.get("code") != "OK":
        raise RuntimeError("对话生成失败，请检查服务日志")
    dialogue = envelope["data"]
    (output / "dialogue.json").write_text(json.dumps(dialogue, ensure_ascii=False, indent=2))
    meta = dialogue["meta"]
    print(
        f"{'演示' if meta['demo'] else '模型生成'}：{len(dialogue['turns'])} 轮，"
        f"输入 {meta['input_tokens']} / 输出 {meta['output_tokens']} tokens"
    )
    if checks.get("illustration", {}).get("status") == "ok":
        for kind in ("scene", "portrait"):
            image = await ask("illustration", {"kind": kind, "scenario": dialogue["scenario"]}, 80)
            if not image.content.startswith(b"\x89PNG\r\n\x1a\n"):
                raise RuntimeError("插画不是 PNG")
            (output / f"{kind}.png").write_bytes(image.content)
    else:
        print("插画未配置，跳过")
    if checks.get("speech", {}).get("status") == "ok":
        for speaker in ("player", "other_female", "other_male"):
            audio = await ask(
                "speech",
                {
                    "text": dialogue["turns"][0]["other_line"],
                    "speaker": speaker,
                },
                50,
            )
            if not (audio.content.startswith(b"RIFF") and audio.content[8:12] == b"WAVE"):
                raise RuntimeError("语音不是 WAV")
            (output / f"{speaker}.wav").write_bytes(audio.content)
    else:
        print("语音未配置，跳过")
    print(f"结果已保存：{output}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", action="store_true", help="允许调用配置的真实模型（会计费）")
    args = parser.parse_args()

    async def run() -> None:
        settings = Settings.load()
        host = f"[{settings.host}]" if ":" in settings.host else settings.host
        async with httpx2.AsyncClient(
            base_url=f"http://{host}:{settings.port}", trust_env=False, follow_redirects=False
        ) as client:
            await exercise(
                client,
                settings.internal_token.get_secret_value(),
                Path(__file__).resolve().parents[2] / ".runtime" / "smoke",
                live=args.live,
            )

    try:
        asyncio.run(run())
    except (httpx2.HTTPError, SettingsError, ValueError, KeyError, RuntimeError) as error:
        # Never print an arbitrary exception: transport errors may carry headers.
        message = str(error) if isinstance(error, RuntimeError) else "请检查配置和 AI 服务运行状态"
        print(f"冒烟检查未完成：{message}")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
