"""What the model is told, in words it can act on.

Versioned: ``PROMPT_VERSION`` is kept with every dialogue, so that dialogues
written under two versions can be told apart when the quality is compared.

The prompt says three things: the shape of the answer, what makes a dialogue
good, and how hard the English should be. The rules of a good dialogue are
written down twice on purpose — here, so that the model aims at them, and in
``rules.py``, so that nothing that misses them gets through.
"""

from __future__ import annotations

from app.dialogue.schema import DialogueRequest

PROMPT_VERSION = 2

Message = dict[str, str]

# What the model answers when it will not write the topic. A refusal is not a
# failure to retry: the player is told the topic is not supported.
REFUSAL = '{"refused": true}'

DIFFICULTY = {
    "A2": "A2 (beginner): very common words; short, simple sentences of at most 8 words; "
    "mostly present tense; the set phrases people use in this situation.",
    "B1": "B1 (intermediate): everyday words and some common phrases; sentences of at most "
    "15 words; mostly present and past tenses.",
    "B2": "B2 (upper-intermediate): natural everyday English with some phrasal verbs and "
    "idioms; sentences of at most 20 words.",
    "C1": "C1 (advanced): natural, nuanced English; idiomatic expressions and fine differences "
    "of tone; sentences of at most 25 words.",
}

# What stands for a field in the shape is what a model tends to write in its
# place. So nothing here looks like a label in front of a sentence: with
# "中文：…" standing for a reason, every reason came back starting with it.
SHAPE = """{
  "scenario": {
    "title_zh": "场景标题", "title_en": "Scene title", "category": "餐饮",
    "setting_en": "Where and when, who is present, what is going on",
    "other_name": "First name of the other person", "other_role": "a friendly waiter",
    "other_gender": "female", "other_look_en": "What the other person looks like",
    "player_role": "a customer", "goal_en": "What the player is trying to do"
  },
  "turns": [
    {
      "other_line": "What the other person says",
      "other_line_zh": "它的中文翻译",
      "options": [
        {"text": "One thing the player could say", "correct": true,
         "why": "为什么这样说恰当，一句话"},
        {"text": "Another", "correct": false, "why": "哪里不对，一句话"},
        {"text": "Another", "correct": false, "why": "哪里不对，一句话"},
        {"text": "Another", "correct": false, "why": "哪里不对，一句话"}
      ],
      "hint": "点一下该怎么想，不透露答案",
      "expressions": [{"text": "An expression from the right answer", "meaning": "它的中文释义"}]
    }
  ]
}"""

SYSTEM = f"""You write practice dialogues for Chinese-speaking working adults who are learning English. A dialogue is one complete, realistic scene, written in advance: the learner reads what the other person says and picks, out of four choices, the one right thing to say. What they pick never changes where the scene goes.

Answer with ONE JSON object and nothing else: no prose before or after it, no code fences around it. This is the JSON shape, with every field present:
{SHAPE}

How to write it:
- scenario: a concrete, everyday situation. `setting_en` says where and when, who is present and what is going on, in two to four sentences. Give the other person an ordinary English first name.
- category: 餐饮, 出行, 面试 or 职场 when the scene is one of them (eating out, travel, a job interview, the workplace); otherwise a short Chinese name of your own, two to six characters. Never a sentence.
- other_gender and other_look_en: the two pictures, of the place and of the person, are drawn from them, and the gender picks the voice. Name the gender that the other name implies, and in one sentence describe a specific, ordinary look: apparent age, hair, build and one piece of clothing. No celebrity, no real person.
- turns: each turn moves the scene forward a little, and the last one brings it to a natural end.
- other_line: what the other person says. Natural spoken English, one to three sentences, at the difficulty asked for.
- options: exactly four, and exactly ONE of them has "correct": true. The right answer fits what was just said, suits the relationship and the situation, and moves the conversation forward. The three wrong answers must each sound like something a learner might really say, and each must be wrong for a different reason:
  1. it misses the point: it answers something else, or ignores what the other person asked;
  2. it is impolite, too blunt, or otherwise unfitting for the situation;
  3. it has a clear mistake in grammar or word choice that changes or muddles its meaning.
  Never offer a wrong answer that a fluent speaker could also accept as right.
- why: written to the learner in Chinese, in one sentence. For the right answer, why it is the right thing to say here; for a wrong one, what exactly is wrong with it.
- hint: Chinese, one sentence. It helps the learner notice what the other person wants to hear, without giving the answer away.
- expressions: up to two. An expression taken from the right answer that is worth remembering, with its meaning in Chinese.
- English fields hold English only. The fields ending in _zh, and "why", "hint" and "meaning", hold Chinese only.
- "why", "hint" and "meaning" hold the Chinese sentence itself and nothing else: nothing stands in front of it that names the language or the kind of sentence.
- No real people, brands, companies or places; no e-mail addresses, phone numbers or links.
- Keep it friendly and fit for a workplace: nothing romantic, violent, politically charged or insulting, and no medical detail.

Difficulty: {{difficulty}}

If what is asked for is not something you should write — it calls for harmful, sexual, hateful or dangerous content, or it is not a conversational situation at all — answer with exactly {REFUSAL} instead."""


def messages_for(request: DialogueRequest) -> list[Message]:
    """The two messages a dialogue is asked with."""
    turns = f"{request.min_turns} to {request.max_turns} turns"
    if request.mode.value == "given":
        asking = (
            f'The scene, as the learner described it: "{request.topic}"\n'
            f"Turn what they wrote into one concrete situation and write the dialogue: {turns}."
        )
    else:
        asking = (
            f'Invent a scene in the category "{request.category}". Pick one concrete, common '
            "situation in it, not the first and most obvious one that comes to mind, and write "
            f"the dialogue: {turns}."
        )
    return [
        # Not `str.format`: the shape in the prompt is full of JSON braces.
        {
            "role": "system",
            "content": SYSTEM.replace("{difficulty}", DIFFICULTY[request.difficulty.value]),
        },
        {"role": "user", "content": asking},
    ]


def again(messages: list[Message], answer: str, problems: list[str]) -> list[Message]:
    """The same conversation, with the answer that was not good enough and what
    is wrong with it, so that the next attempt can fix exactly that."""
    listed = "\n".join(f"- {problem}" for problem in problems)
    return [
        *messages,
        {"role": "assistant", "content": answer},
        {
            "role": "user",
            "content": "That answer could not be used. This is what is wrong with it:\n"
            f"{listed}\n"
            "Write the whole JSON object again with these mended. The JSON object only.",
        },
    ]
