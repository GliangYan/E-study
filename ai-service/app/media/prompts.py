"""What the image model is told, built from the scene of the dialogue.

Versioned like the dialogue prompt: ``PROMPT_VERSION`` says which words a
picture was drawn by, for when the style changes and old pictures are compared
with new ones.

The style is fixed here and goes into every prompt, so that the place and the
person look as if they came out of the same book. The person is described by
``scenario.other_look_en`` in both pictures, so that the portrait shows the
one who stands in the scene.
"""

from __future__ import annotations

import re

from app.dialogue.schema import Scenario

PROMPT_VERSION = 2

# The provider reads this much of a prompt and silently drops the rest.
LIMIT = 800

STYLE = (
    "Anime illustration, cel-shaded, clean line art, flat colors with soft shading, "
    "warm and cozy palette. No text, no speech bubbles, no subtitles, no watermark, no logo."
)

_SENTENCE_END = re.compile(r"(?<=[.!?])\s+")


def scene_prompt(scenario: Scenario) -> str:
    """The place, with the other person standing in it, wide."""
    person = _person(scenario)
    tail = (
        # Without the last clause a restaurant scene showed the guest in the
        # same shirt and apron as the waiter: two of the staff, and nobody to wait on.
        " Standing in the scene, facing the viewer and about to speak. Anyone else in the "
        "scene is an ordinary visitor, dressed differently from this person. "
        f"Wide shot at eye level. {STYLE}"
    )
    # The place gets whatever room the person and the style leave it.
    place = _leading_sentences(scenario.setting_en, LIMIT - len(person) - len(tail) - 2)
    return _no_longer_than(f"{place}\n{person}{tail}")


def portrait_prompt(scenario: Scenario) -> str:
    """The other person alone, from the chest up, upright."""
    return _no_longer_than(
        f"Portrait picture of {_person(scenario)}. Seen from the chest up, facing the viewer "
        f"with a friendly, welcoming expression, mouth closed. Soft, simple background. {STYLE}"
    )


def _person(scenario: Scenario) -> str:
    # "A man in his thirties with a beard" rather than a sentence of its own.
    look = scenario.other_look_en.strip().rstrip(".!")
    return f"{look}, {scenario.other_role}"


def _leading_sentences(text: str, room: int) -> str:
    """As many whole sentences of ``text`` as fit in ``room`` characters."""
    kept = ""
    for sentence in _SENTENCE_END.split(text.strip()):
        piece = sentence if not kept else f" {sentence}"
        if len(kept) + len(piece) > room:
            break
        kept += piece
    if not kept and room > 1:
        kept = text.strip()[: room - 1] + "…"
    return kept


def _no_longer_than(prompt: str) -> str:
    # Nothing above should get here; this is what stands between us and the
    # provider's silent cut-off if the rules are ever loosened.
    return prompt if len(prompt) <= LIMIT else prompt[: LIMIT - 1] + "…"
