"""The shape of a dialogue, and of what the Rust backend asks for.

Both sides hold the same shape: the samples under ``contracts/ai/`` are read
through these models here and through the Rust types on the other side, so a
change that is not made in both shows up as a failing test.

Nothing here says whether a dialogue is any good — that is ``rules.py``. These
models only say what parses at all: the fields, their types, nothing empty.
"""

from __future__ import annotations

from enum import StrEnum

from pydantic import BaseModel, Field, model_validator

OPTIONS_PER_TURN = 4


class Mode(StrEnum):
    GIVEN = "given"
    RANDOM = "random"


class Difficulty(StrEnum):
    A2 = "A2"
    B1 = "B1"
    B2 = "B2"
    C1 = "C1"


class Gender(StrEnum):
    FEMALE = "female"
    MALE = "male"


class Speaker(StrEnum):
    """Whose line it is. The other person's gender picks their voice."""

    PLAYER = "player"
    OTHER_FEMALE = "other_female"
    OTHER_MALE = "other_male"


class DialogueRequest(BaseModel):
    mode: Mode
    # What the player typed, in any language. Required when the mode is "given".
    topic: str | None = Field(default=None, min_length=1, max_length=120)
    # Chosen by the Rust backend when the mode is "random".
    category: str | None = Field(default=None, min_length=1, max_length=20)
    difficulty: Difficulty
    min_turns: int = Field(default=4, ge=2, le=8)
    max_turns: int = Field(default=8, ge=2, le=10)

    @model_validator(mode="after")
    def _mode_and_its_input_agree(self) -> DialogueRequest:
        has_topic, has_category = self.topic is not None, self.category is not None
        if self.mode is Mode.GIVEN and not has_topic:
            raise ValueError("a given dialogue needs a topic")
        if self.mode is Mode.RANDOM and not has_category:
            raise ValueError("a random dialogue needs a category")
        if has_topic and has_category:
            raise ValueError("a dialogue comes from a topic or from a category, not both")
        if self.min_turns > self.max_turns:
            raise ValueError("min_turns cannot exceed max_turns")
        return self


class Scenario(BaseModel):
    title_zh: str = Field(min_length=1)
    title_en: str = Field(min_length=1)
    category: str = Field(min_length=1)
    setting_en: str = Field(min_length=1)
    other_name: str = Field(min_length=1)
    other_role: str = Field(min_length=1)
    # Both pictures are drawn from these, and the gender picks the voice.
    other_gender: Gender
    other_look_en: str = Field(min_length=1)
    player_role: str = Field(min_length=1)
    goal_en: str = Field(min_length=1)


class Option(BaseModel):
    text: str = Field(min_length=1)
    correct: bool
    # Why it is right when `correct`, why it is wrong otherwise. Shown to the player.
    why: str = Field(min_length=1)


class Expression(BaseModel):
    text: str = Field(min_length=1)
    meaning: str = Field(min_length=1)


class Turn(BaseModel):
    other_line: str = Field(min_length=1)
    other_line_zh: str = Field(min_length=1)
    options: list[Option]
    hint: str = Field(min_length=1)
    expressions: list[Expression] = Field(default_factory=list, max_length=3)


class GenerationMeta(BaseModel):
    model: str = Field(min_length=1, max_length=64)
    prompt_version: int = Field(ge=0)
    elapsed_ms: int = Field(ge=0)
    input_tokens: int = Field(ge=0)
    output_tokens: int = Field(ge=0)
    retries: int = Field(ge=0)
    # True when this is a bundled demo rather than anything a model wrote.
    demo: bool = False


class Dialogue(BaseModel):
    scenario: Scenario
    turns: list[Turn] = Field(min_length=1)
    meta: GenerationMeta


class IllustrationKind(StrEnum):
    SCENE = "scene"
    PORTRAIT = "portrait"


class IllustrationRequest(BaseModel):
    kind: IllustrationKind
    scenario: Scenario


class SpeechRequest(BaseModel):
    # The provider reads 600 characters at most; a line of dialogue is far shorter.
    text: str = Field(min_length=1, max_length=600)
    speaker: Speaker
