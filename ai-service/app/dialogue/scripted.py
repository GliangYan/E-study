"""Dialogues bundled with the service, for when no model is configured.

They live under ``contracts/ai/scripted/`` because they are two things at once:
the sample responses the Rust backend is checked against, and what a player
gets to play before any API key is in place. Every one of them is held to the
same rules as a model's output (``tests/test_dialogue_contract.py``).

They are marked ``demo`` so that nobody mistakes them for what a model wrote:
the backend does not count them against the daily limit, and the page says so.
"""

from __future__ import annotations

from pathlib import Path

from app.dialogue.schema import Dialogue

SCRIPTED_DIR = Path(__file__).resolve().parents[3] / "contracts" / "ai" / "scripted"


class ScriptedContentError(Exception):
    """The bundled dialogues are missing: a broken installation, not a model problem."""


def _bundled() -> tuple[Dialogue, ...]:
    files = sorted(SCRIPTED_DIR.glob("*.json"))
    if not files:
        raise ScriptedContentError(f"no bundled dialogues under {SCRIPTED_DIR}")
    return tuple(Dialogue.model_validate_json(path.read_text(encoding="utf-8")) for path in files)


# Read once, at import: a service without its demos must not start as if all were well.
BUNDLED: tuple[Dialogue, ...] = _bundled()

# The categories there is a demo for, in the order the files are named.
CATEGORIES: tuple[str, ...] = tuple(dialogue.scenario.category for dialogue in BUNDLED)


def dialogue_for(category: str | None) -> Dialogue:
    """The demo of ``category``. A category nobody bundled gets the first demo
    rather than an error: the Rust backend picks the category, and its list and
    this one may drift apart."""
    for dialogue in BUNDLED:
        if dialogue.scenario.category == category:
            return dialogue
    return BUNDLED[0]
