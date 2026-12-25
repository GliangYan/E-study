"""The shape of what the Rust backend asks about a word, and of the answer.

Both sides hold the same shape: the samples under ``contracts/ai/`` are read
through these models here and through the Rust types on the other side, so a
change that is not made in both shows up as a failing test.

Nothing here says whether an answer is any good — that is ``rules.py``. These
models only say what parses at all.
"""

from __future__ import annotations

from pydantic import BaseModel, ConfigDict, Field, field_validator

from app.dialogue.schema import GenerationMeta

# What may stand in a word besides letters: the marks of English spelling. The
# apostrophe of a phone's keyboard is among them (U+2019).
MARKS = frozenset("'.- \u2019")


class Meaning(BaseModel):
    model_config = ConfigDict(extra="forbid")

    # Written the way a dictionary writes it (`vt.`, `n.`); empty where the
    # sense has none to show.
    pos: str = Field(default="", max_length=16)
    zh: str = Field(min_length=1, max_length=200)


class WordRequest(BaseModel):
    model_config = ConfigDict(extra="forbid")

    word: str = Field(min_length=1, max_length=40)
    # What the dictionary says the word means, the senses worth showing first.
    # None for a word that came out of a list a user pasted: then the meanings
    # are asked for too.
    meaning: list[Meaning] | None = Field(default=None, min_length=1, max_length=8)

    @field_validator("word")
    @classmethod
    def _letters_and_the_marks_of_spelling(cls, value: str) -> str:
        # A word comes out of a list a user pasted. Only letters and the marks
        # of English spelling go to the model; a trim, as nothing else, is done.
        word = value.strip()
        if (
            not word
            or not any(mark.isalpha() for mark in word)
            or any(not mark.isalpha() and mark not in MARKS for mark in word)
        ):
            raise ValueError("a word is letters, with apostrophes, dots, hyphens and spaces")
        return word


class WordDetail(BaseModel):
    model_config = ConfigDict(extra="forbid")

    sentence_en: str = Field(min_length=1, max_length=300)
    sentence_zh: str = Field(min_length=1, max_length=300)
    # What was asked for: None when a meaning was given, some when none was.
    # More than are shown is not refused here: the first ones are kept.
    meaning: list[Meaning] | None = Field(default=None, min_length=1, max_length=12)
    # Who wrote it and what it cost: the model's answer never carries this.
    meta: GenerationMeta
