//! What this service and the AI service say to each other.
//!
//! The shape is written down once, as samples under `contracts/ai/`, and read
//! by both sides: `tests/ai_contract.rs` here, and the Python service's tests.
//! Field names are `snake_case` on the wire, as everywhere else.

use serde::{Deserialize, Serialize};

/// Where the idea of the dialogue comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The player typed the topic.
    Given,
    /// The player left it blank; the backend picked a category.
    Random,
}

/// How hard the English has to be, by the CEFR levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Difficulty {
    A2,
    B1,
    B2,
    C1,
}

impl Difficulty {
    /// As it is written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::A2 => "A2",
            Self::B1 => "B1",
            Self::B2 => "B2",
            Self::C1 => "C1",
        }
    }
}

/// `POST /internal/v1/dialogue`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueRequest {
    pub mode: Mode,
    /// What the player typed, in any language. Set when the mode is [`Mode::Given`].
    #[serde(default)]
    pub topic: Option<String>,
    /// Chosen here when the mode is [`Mode::Random`].
    #[serde(default)]
    pub category: Option<String>,
    pub difficulty: Difficulty,
    pub min_turns: u8,
    pub max_turns: u8,
}

/// The gender of whoever the player is talking to. It picks their voice.
///
/// It is also in the interface document, as part of what a session says
/// about the other person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Gender {
    Female,
    Male,
}

impl Gender {
    /// As it is written on the wire, and so as it is kept.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Female => "female",
            Self::Male => "male",
        }
    }
}

/// The situation a dialogue is set in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    pub title_zh: String,
    pub title_en: String,
    pub category: String,
    pub setting_en: String,
    /// Who the player is talking to.
    pub other_name: String,
    pub other_role: String,
    /// Picks their voice.
    pub other_gender: Gender,
    /// What they look like. Both pictures are drawn from it.
    pub other_look_en: String,
    pub player_role: String,
    pub goal_en: String,
}

/// One of the four things the player could say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueOption {
    pub text: String,
    pub correct: bool,
    /// Why it is right when `correct`, why it is wrong otherwise. Shown to the player.
    pub why: String,
}

/// An expression from the turn worth keeping. It is shown to the player once
/// the turn is over, so it is in the interface document too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Expression {
    pub text: String,
    pub meaning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub other_line: String,
    pub other_line_zh: String,
    /// Already shuffled by the AI service: the correct one is not always in the same place.
    pub options: Vec<DialogueOption>,
    pub hint: String,
    #[serde(default)]
    pub expressions: Vec<Expression>,
}

/// How the dialogue came to be, for the record and for comparing models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationMeta {
    pub model: String,
    pub prompt_version: u32,
    pub elapsed_ms: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub retries: u8,
    /// True of a dialogue bundled for when no model is configured.
    #[serde(default)]
    pub demo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dialogue {
    pub scenario: Scenario,
    pub turns: Vec<Turn>,
    pub meta: GenerationMeta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IllustrationKind {
    /// The place the dialogue happens in, wide, behind everything.
    Scene,
    /// Whoever the player is talking to, upright, on the left.
    Portrait,
}

impl IllustrationKind {
    /// As it is written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Portrait => "portrait",
        }
    }
}

/// `POST /internal/v1/illustration`. The answer is the image itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IllustrationRequest {
    pub kind: IllustrationKind,
    pub scenario: Scenario,
}

/// Whose line it is, and so which voice reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    Player,
    OtherFemale,
    OtherMale,
}

impl Speaker {
    /// As it is written on the wire, and as it tells one voice from another.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::OtherFemale => "other_female",
            Self::OtherMale => "other_male",
        }
    }
}

/// The most the speech model reads of one line.
pub const SPEECH_TEXT_MAX: usize = 600;

/// `POST /internal/v1/speech`. The answer is the audio itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeechRequest {
    pub text: String,
    pub speaker: Speaker,
}

/// `POST /internal/v1/word`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordDetailRequest {
    pub word: String,
    /// What the dictionary says the word means. Left out — `null` on the
    /// wire — for a word that came out of a list a user pasted: then the
    /// meanings are asked for too.
    #[serde(default)]
    pub meaning: Option<Vec<crate::vocab::words::Meaning>>,
}

/// What the AI service answers about a word. It is also in the interface
/// document, as part of what a word says about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordDetail {
    pub sentence_en: String,
    pub sentence_zh: String,
    /// The meanings, when they were asked for; left out when they were given.
    #[serde(default)]
    pub meaning: Option<Vec<crate::vocab::words::Meaning>>,
    /// Who wrote it and with which prompt, for the record.
    pub meta: GenerationMeta,
}
