//! What a practice session is as the player's browser sees it, and what the
//! browser asks for.
//!
//! Two things hold every answer back until it may be shown. A turn's view
//! says which option is right only once the turn is over ([`TurnView::of`]
//! is written that way, so no caller has to remember to take the answer
//! out), and the lines of a turn come with their audio only when a file of
//! that line in that voice has been kept.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    ai::contract::{
        Dialogue, DialogueOption, Difficulty, Expression, Gender, GenerationMeta, Scenario,
        Speaker, Turn,
    },
    error::{AppError, AppResult},
    media::{MediaStore, store::audio_key},
    practice::scoring::{FULL_MARKS, Rating, rating},
};

/// The categories a random session is chosen from. Each is one the AI service
/// has a bundled demo for, so that a session started without a model is about
/// the category that was picked; a test holds this list to those demos.
pub const CATEGORIES: &[&str] = &["餐饮", "出行", "面试", "职场"];

/// What the page offers to put in the box: a title, and the category it
/// belongs to.
pub const SUGGESTIONS: &[(&str, &str)] = &[
    ("餐厅点餐", "餐饮"),
    ("在咖啡店点单", "餐饮"),
    ("跟朋友约时间吃饭", "餐饮"),
    ("酒店入住", "出行"),
    ("航班延误了，去改签", "出行"),
    ("向路人问路", "出行"),
    ("求职面试", "面试"),
    ("面试时谈薪资", "面试"),
    ("打电话询问面试结果", "面试"),
    ("团队会议上发言", "职场"),
    ("向经理请假", "职场"),
    ("跟同事讨论项目进度", "职场"),
];

/// How many characters a topic may have: as much as the AI service reads.
pub const TOPIC_MAX_CHARS: usize = 120;

/// A dialogue is asked for with this many turns: no fewer, no more.
pub const MIN_TURNS: u8 = 4;
pub const MAX_TURNS: u8 = 8;

/// Every turn offers this many things to say, one of them right.
pub const OPTIONS_PER_TURN: usize = 4;

crate::varchar_enum! {
    /// Where the idea of the dialogue came from.
    pub enum Source {
        /// The player typed the topic.
        Given = "given",
        /// The player left it blank, and a category was picked here.
        Random = "random",
    }
}

crate::varchar_enum! {
    /// How hard the English is, by the CEFR levels.
    pub enum Level {
        A2 = "A2",
        B1 = "B1",
        B2 = "B2",
        C1 = "C1",
    }
}

impl From<Level> for Difficulty {
    fn from(level: Level) -> Self {
        match level {
            Level::A2 => Self::A2,
            Level::B1 => Self::B1,
            Level::B2 => Self::B2,
            Level::C1 => Self::C1,
        }
    }
}

crate::varchar_enum! {
    /// How a session stands.
    pub enum SessionStatus {
        /// Being played.
        Active = "active",
        /// Played to its last turn.
        Completed = "completed",
        /// Given up on.
        Abandoned = "abandoned",
    }
}

crate::varchar_enum! {
    /// How a turn stands.
    pub enum TurnStatus {
        /// Still to be answered.
        Pending = "pending",
        /// The right thing was said.
        Answered = "answered",
        /// The answer was asked for, or every try was used on something else.
        Revealed = "revealed",
    }
}

/// A row of `biz_practice_session`, as far as playing it goes. How the
/// dialogue was made — the model, the tokens — is for the record and is not
/// read back.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionRow {
    pub id: i64,
    pub public_id: String,
    pub user_id: i64,
    pub source: Source,
    pub topic: String,
    pub category: String,
    pub difficulty: Level,
    pub title_zh: String,
    pub title_en: String,
    pub setting_en: String,
    pub other_name: String,
    pub other_role: String,
    /// As it is written: `female` or `male`.
    pub other_gender: String,
    pub player_role: String,
    pub goal_en: String,
    pub status: SessionStatus,
    pub total_turns: i32,
    pub current_turn: i32,
    pub score: i32,
    pub first_try_turns: i32,
    pub hints_used: i32,
    pub scene_image: Option<String>,
    pub portrait_image: Option<String>,
    pub is_demo: bool,
}

impl SessionRow {
    /// The voice the other person's lines are read in.
    pub fn other_speaker(&self) -> AppResult<Speaker> {
        Ok(speaker_of(named(&self.other_gender)?))
    }
}

/// A row of `biz_practice_turn`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TurnRow {
    pub turn_no: i32,
    pub other_line: String,
    pub other_line_zh: String,
    pub options_json: serde_json::Value,
    pub hint: String,
    pub expressions_json: serde_json::Value,
    pub status: TurnStatus,
    pub attempts_json: serde_json::Value,
    pub solved_on_try: Option<i8>,
    pub hint_used: bool,
    pub points: i32,
}

/// A session as it is first written, with every turn of it.
pub struct NewSession<'a> {
    pub public_id: &'a str,
    pub user_id: i64,
    pub source: Source,
    pub topic: &'a str,
    pub difficulty: Level,
    pub scenario: &'a Scenario,
    pub turns: &'a [Turn],
    pub meta: &'a GenerationMeta,
    pub scene_image: Option<&'a str>,
    pub portrait_image: Option<&'a str>,
}

/// Whose voice reads the other person's line.
pub fn speaker_of(gender: Gender) -> Speaker {
    match gender {
        Gender::Female => Speaker::OtherFemale,
        Gender::Male => Speaker::OtherMale,
    }
}

/// Whether a dialogue is what was asked for: four to eight turns, each with
/// four options of which one is right. The AI service holds what it answers
/// to the same rule; this is what this side keeps.
pub fn is_what_was_asked_for(dialogue: &Dialogue) -> bool {
    (MIN_TURNS as usize..=MAX_TURNS as usize).contains(&dialogue.turns.len())
        && dialogue.turns.iter().all(|turn| {
            turn.options.len() == OPTIONS_PER_TURN
                && turn.options.iter().filter(|option| option.correct).count() == 1
        })
}

/// `POST /practice/sessions`
#[derive(Deserialize, ToSchema)]
pub struct StartSession {
    /// 想练什么，一句话，什么语言都行。不填或留空：随机挑一个类别。
    #[serde(default)]
    #[schema(nullable, example = "餐厅点餐")]
    pub topic: Option<String>,
    /// `A2`、`B1`、`B2` 或 `C1`。
    // Left out is a validation error with the field named, as everywhere
    // else, and not the reader's own "missing field".
    #[serde(default)]
    #[schema(value_type = Level, required = true, example = "B1")]
    pub difficulty: String,
}

/// `POST /practice/sessions/{id}/turns/{n}/attempts`
#[derive(Deserialize, ToSchema)]
pub struct Attempt {
    /// 选了第几个选项，从 0 数起。
    // As above: absent is told apart from the first option, and named.
    #[serde(default)]
    #[schema(required = true, value_type = i64, example = 2)]
    pub choice: Option<i64>,
}

/// One thing the page offers to put in the box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Suggestion {
    pub title: String,
    pub category: String,
}

/// The suggestions, ready to be sent.
pub fn suggestions() -> Vec<Suggestion> {
    SUGGESTIONS
        .iter()
        .map(|(title, category)| Suggestion {
            title: (*title).to_owned(),
            category: (*category).to_owned(),
        })
        .collect()
}

/// A session as its player sees it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PracticeSessionView {
    /// 这局的编号。别的接口都用它来问这一局。
    pub id: String,
    pub status: SessionStatus,
    /// 演示内容：还没有配置模型，这一局是内置的。页面上要标明。
    pub demo: bool,
    pub source: Source,
    /// 玩家输入的主题；随机的一局是空串。
    pub topic: String,
    pub difficulty: Level,
    pub scenario: ScenarioView,
    /// 场景背景图的地址（`/media/images/…`）；没有画出来时为空。
    pub scene_image: Option<String>,
    /// 对方立绘的地址；没有画出来时为空。
    pub portrait_image: Option<String>,
    pub turn_count: i64,
    /// 正在玩的轮次，从 1 数起；结束之后是最后一轮。
    pub current_turn: i64,
    pub score: i64,
    /// 正在玩的这一轮，不含答案；结束之后为空。作答、提示、看答案的应答里也是空：那一轮在应答的 `turn` 里。
    pub turn: Option<TurnView>,
    /// 打完之后的总结；没打完为空。
    pub summary: Option<Summary>,
}

impl PracticeSessionView {
    /// The session as it stands, with `turn` as its current turn when it has
    /// one.
    pub fn of(session: SessionRow, turn: Option<TurnView>) -> AppResult<Self> {
        let total = i64::from(session.total_turns);
        let score = i64::from(session.score);
        let max_score = total * FULL_MARKS;
        Ok(Self {
            id: session.public_id,
            status: session.status,
            demo: session.is_demo,
            source: session.source,
            topic: session.topic,
            difficulty: session.difficulty,
            scenario: ScenarioView {
                title_zh: session.title_zh,
                title_en: session.title_en,
                category: session.category,
                setting_en: session.setting_en,
                other_name: session.other_name,
                other_role: session.other_role,
                other_gender: named(&session.other_gender)?,
                player_role: session.player_role,
                goal_en: session.goal_en,
            },
            scene_image: session.scene_image.as_deref().map(image_address),
            portrait_image: session.portrait_image.as_deref().map(image_address),
            turn_count: total,
            current_turn: i64::from(session.current_turn),
            score,
            turn,
            summary: (session.status == SessionStatus::Completed).then(|| Summary {
                score,
                max_score,
                rating: rating(score, max_score),
                first_try_turns: i64::from(session.first_try_turns),
                hints_used: i64::from(session.hints_used),
            }),
        })
    }
}

/// The situation the dialogue is set in, as the page tells of it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ScenarioView {
    pub title_zh: String,
    pub title_en: String,
    pub category: String,
    pub setting_en: String,
    /// 对方的名字。
    pub other_name: String,
    /// 对方是谁。
    pub other_role: String,
    /// 对方的性别，决定对方的声音。
    pub other_gender: Gender,
    /// 玩家在场景里是谁。
    pub player_role: String,
    /// 这一局要做成什么（英文）。
    pub goal_en: String,
}

/// How a finished session went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Summary {
    pub score: i64,
    /// 每轮 10 分算出来的满分。
    pub max_score: i64,
    /// 按得分率评的：出色、良好、继续加油、再试一次。
    pub rating: Rating,
    pub first_try_turns: i64,
    pub hints_used: i64,
}

/// A turn as it stands. While it is being played it says what was said and
/// what could be said, and nothing about which of those is right; once it is
/// over it says that too, and how it went.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TurnView {
    pub turn_no: i64,
    pub other_line: String,
    pub other_line_zh: String,
    /// 对方这句话的朗读（`/media/audio/…`）；还没有时为空。
    pub other_line_audio: Option<String>,
    pub options: Vec<OptionView>,
    /// 已经选过第几个选项，按先后的顺序；下标从 0 数起。
    pub attempts: Vec<i64>,
    /// 提示。取过之后才有。
    pub hint: Option<String>,
    /// 这一轮怎么结束的；还没结束为空。
    pub result: Option<TurnResult>,
}

impl TurnView {
    /// The turn as it stands. Whether the answer shows is read from the row:
    /// a turn that is still pending shows none of it.
    pub fn of(turn: &TurnRow, media: &MediaStore, other: Speaker) -> AppResult<Self> {
        let options: Vec<DialogueOption> = read_back(&turn.options_json)?;
        let expressions: Vec<Expression> = read_back(&turn.expressions_json)?;
        let attempts: Vec<i64> = read_back(&turn.attempts_json)?;
        let over = turn.status != TurnStatus::Pending;
        Ok(Self {
            turn_no: i64::from(turn.turn_no),
            other_line: turn.other_line.clone(),
            other_line_zh: turn.other_line_zh.clone(),
            other_line_audio: spoken(media, other, &turn.other_line),
            options: options
                .iter()
                .map(|option| OptionView {
                    text: option.text.clone(),
                    audio: spoken(media, Speaker::Player, &option.text),
                    correct: over.then_some(option.correct),
                    why: over.then(|| option.why.clone()),
                })
                .collect(),
            attempts,
            hint: turn.hint_used.then(|| turn.hint.clone()),
            result: over.then(|| TurnResult {
                solved_on_try: turn.solved_on_try.map(i64::from),
                hint_used: turn.hint_used,
                points: i64::from(turn.points),
                expressions,
            }),
        })
    }
}

/// One of the four things the player could say.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OptionView {
    pub text: String,
    /// 这句话的朗读；还没有时为空。
    pub audio: Option<String>,
    /// 是不是恰当的那一个。这一轮结束之后才有。
    pub correct: Option<bool>,
    /// 为什么恰当，或者为什么不对。这一轮结束之后才有。
    pub why: Option<String>,
}

/// How a turn went, once it is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct TurnResult {
    /// 第几次选对的；没选对（三次都错，或者看了答案）为空。
    pub solved_on_try: Option<i64>,
    pub hint_used: bool,
    /// 这一轮的得分：10、6、3 或 0，用过提示再减 2。
    pub points: i64,
    /// 这一轮里值得学的表达。
    pub expressions: Vec<Expression>,
}

/// What choosing an option says.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AttemptView {
    /// 选的这个是不是恰当的那一个。
    pub correct: bool,
    /// 选的这个为什么恰当，或者为什么不对。
    pub why: String,
    /// 这一轮现在的样子：结束了就带着结果。
    pub turn: TurnView,
    /// 这一局现在的样子。它的 `turn` 是空的：下一轮用 `GET /practice/sessions/{id}` 取。
    pub session: PracticeSessionView,
}

/// What taking a hint or asking for the answer says.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Played {
    /// 这一轮现在的样子：带着提示，或者带着答案和结果。
    pub turn: TurnView,
    /// 这一局现在的样子。它的 `turn` 是空的。
    pub session: PracticeSessionView,
}

/// A session looked back on, turn by turn.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ReviewView {
    /// 这一局。它的 `turn` 是空的：每一轮都在 `turns` 里。
    pub session: PracticeSessionView,
    /// 每一轮，按顺序；玩过的带着结果和答案。
    pub turns: Vec<TurnView>,
}

fn spoken(media: &MediaStore, speaker: Speaker, text: &str) -> Option<String> {
    media
        .has_audio(speaker, text)
        .then(|| format!("/media/audio/{}", audio_key(speaker, text)))
}

fn image_address(key: &str) -> String {
    format!("/media/images/{key}")
}

/// A column that holds a list, read back as what it holds.
pub fn read_back<T: serde::de::DeserializeOwned>(kept: &serde_json::Value) -> AppResult<T> {
    serde_json::from_value(kept.clone())
        .map_err(|_| AppError::bug("what was kept in a JSON column cannot be read back"))
}

/// A stored value read back as the enum it is written as: `female` is
/// `Gender::Female` on every wire.
fn named<T: serde::de::DeserializeOwned>(text: &str) -> AppResult<T> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| AppError::bug("a stored value is not one this build knows"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(status: TurnStatus) -> TurnRow {
        TurnRow {
            turn_no: 2,
            other_line: "Good evening!".to_owned(),
            other_line_zh: "晚上好！".to_owned(),
            options_json: json!([
                {"text": "Bye.", "correct": false, "why": "答非所问"},
                {"text": "Good evening.", "correct": true, "why": "礼貌的回应"},
                {"text": "I sleep.", "correct": false, "why": "不成句"},
                {"text": "No.", "correct": false, "why": "不礼貌"},
            ]),
            hint: "对方在跟你打招呼。".to_owned(),
            expressions_json: json!([{"text": "Good evening to you too", "meaning": "也祝您晚上好"}]),
            status,
            attempts_json: json!([0]),
            solved_on_try: None,
            hint_used: false,
            points: 0,
        }
    }

    fn written(view: &TurnView) -> serde_json::Value {
        serde_json::to_value(view).expect("serializable")
    }

    #[test]
    fn a_turn_being_played_says_nothing_about_which_option_is_right() {
        let media = MediaStore::new("/nowhere/estudy-test");
        let view =
            TurnView::of(&row(TurnStatus::Pending), &media, Speaker::OtherMale).expect("a view");

        assert_eq!(view.turn_no, 2);
        assert_eq!(view.other_line, "Good evening!");
        assert_eq!(view.attempts, vec![0]);
        // The hint shows once it was taken, and not before.
        assert_eq!(view.hint, None);
        assert_eq!(view.result, None);
        assert_eq!(view.options.len(), 4);
        for option in &view.options {
            assert_eq!(option.correct, None);
            assert_eq!(option.why, None);
            // No file of any line has been kept, so there is no audio.
            assert_eq!(option.audio, None);
        }
        assert_eq!(view.other_line_audio, None);

        // And written as JSON — which is all the browser ever sees — the
        // places the answer goes are empty, and nothing of it is in there
        // under another name.
        let shown = written(&view);
        for option in shown["options"].as_array().expect("the options") {
            assert!(option["correct"].is_null(), "{option}");
            assert!(option["why"].is_null(), "{option}");
        }
        assert!(shown["hint"].is_null());
        assert!(shown["result"].is_null());
        let text = shown.to_string();
        for kept in [
            "答非所问",
            "礼貌的回应",
            "打招呼",
            "to you too",
            "也祝您晚上好",
        ] {
            assert!(
                !text.contains(kept),
                "`{kept}` shows before the turn is over: {text}"
            );
        }

        // The hint is the player's once it was taken.
        let mut taken = row(TurnStatus::Pending);
        taken.hint_used = true;
        let view = TurnView::of(&taken, &media, Speaker::OtherMale).expect("a view");
        assert_eq!(view.hint.as_deref(), Some("对方在跟你打招呼。"));
    }

    #[test]
    fn a_turn_that_is_over_says_which_option_was_right_and_how_it_went() {
        let media = MediaStore::new("/nowhere/estudy-test");
        let mut turn = row(TurnStatus::Answered);
        turn.solved_on_try = Some(2);
        turn.hint_used = true;
        turn.points = 4;
        turn.attempts_json = json!([0, 1]);
        let view = TurnView::of(&turn, &media, Speaker::OtherMale).expect("a view");

        assert_eq!(
            view.options
                .iter()
                .map(|option| option.correct)
                .collect::<Vec<_>>(),
            vec![Some(false), Some(true), Some(false), Some(false)]
        );
        assert_eq!(view.options[1].why.as_deref(), Some("礼貌的回应"));
        assert_eq!(view.hint.as_deref(), Some("对方在跟你打招呼。"));
        assert_eq!(view.attempts, vec![0, 1]);
        let result = view.result.expect("it is over");
        assert_eq!(result.solved_on_try, Some(2));
        assert!(result.hint_used);
        assert_eq!(result.points, 4);
        assert_eq!(result.expressions.len(), 1);
        assert_eq!(result.expressions[0].meaning, "也祝您晚上好");
    }

    #[test]
    fn a_turn_that_was_given_up_on_shows_the_answer_and_no_try() {
        let media = MediaStore::new("/nowhere/estudy-test");
        let view =
            TurnView::of(&row(TurnStatus::Revealed), &media, Speaker::OtherMale).expect("a view");
        let result = view.result.expect("it is over");
        assert_eq!(result.solved_on_try, None);
        assert_eq!(result.points, 0);
        assert_eq!(view.options[1].correct, Some(true));
    }

    #[test]
    fn every_suggestion_belongs_to_a_category_a_random_session_comes_from() {
        assert!(!SUGGESTIONS.is_empty());
        for (title, category) in SUGGESTIONS {
            assert!(
                CATEGORIES.contains(category),
                "`{title}` is filed under `{category}`, which nobody picks"
            );
            assert!(!title.is_empty());
        }
        let shown = suggestions();
        assert_eq!(shown[0].title, "餐厅点餐");
        assert_eq!(shown[0].category, "餐饮");
        assert_eq!(shown.len(), SUGGESTIONS.len());
    }

    #[test]
    fn a_dialogue_is_of_the_shape_that_was_asked_for_or_it_is_not() {
        let scenario: Scenario = serde_json::from_value(json!({
            "title_zh": "测试", "title_en": "A test", "category": "餐饮",
            "setting_en": "A table.", "other_name": "Ada", "other_role": "a waiter",
            "other_gender": "female", "other_look_en": "Tall.", "player_role": "a guest",
            "goal_en": "Order."
        }))
        .expect("a scenario");
        let meta = GenerationMeta {
            model: "test".to_owned(),
            prompt_version: 1,
            elapsed_ms: 0,
            input_tokens: 0,
            output_tokens: 0,
            retries: 0,
            demo: false,
        };
        let turn = |right: Option<usize>| Turn {
            other_line: "Hello.".to_owned(),
            other_line_zh: "你好。".to_owned(),
            options: (0..4)
                .map(|index| DialogueOption {
                    text: format!("Option {index}."),
                    correct: Some(index) == right,
                    why: "因为".to_owned(),
                })
                .collect(),
            hint: "想一想。".to_owned(),
            expressions: Vec::new(),
        };
        let dialogue = |turns: Vec<Turn>| Dialogue {
            scenario: scenario.clone(),
            turns,
            meta: meta.clone(),
        };

        // No turns, then three.
        assert!(!is_what_was_asked_for(&dialogue(Vec::new())));
        assert!(!is_what_was_asked_for(&dialogue(
            (0..3).map(|_| turn(Some(1))).collect()
        )));
        // Four to eight.
        for count in 4..=8 {
            let turns = (0..count).map(|_| turn(Some(1))).collect();
            assert!(is_what_was_asked_for(&dialogue(turns)), "{count} turns");
        }
        // Nine.
        let turns = (0..9).map(|_| turn(Some(1))).collect();
        assert!(!is_what_was_asked_for(&dialogue(turns)));
        // A turn with two right, with none, with three options.
        let mut turns = (0..4).map(|_| turn(Some(1))).collect::<Vec<_>>();
        turns[2].options[3].correct = true;
        assert!(!is_what_was_asked_for(&dialogue(turns)));
        let mut turns = (0..4).map(|_| turn(None)).collect::<Vec<_>>();
        turns[0].options[1].correct = false;
        assert!(!is_what_was_asked_for(&dialogue(turns)));
        let mut turns = (0..4).map(|_| turn(Some(1))).collect::<Vec<_>>();
        turns[3].options.pop();
        assert!(!is_what_was_asked_for(&dialogue(turns)));
    }

    #[test]
    fn the_other_person_is_read_in_the_voice_of_their_gender() {
        assert_eq!(speaker_of(Gender::Female), Speaker::OtherFemale);
        assert_eq!(speaker_of(Gender::Male), Speaker::OtherMale);
        // What the page lets the player pick is what the AI service is asked for.
        let asked: Difficulty = Level::B1.into();
        assert_eq!(asked, Difficulty::B1);
    }
}

/// One finished session owned by the requesting learner.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct HistoryItem {
    pub id: String,
    pub title: String,
    pub difficulty: String,
    pub score: i64,
    pub turns: i64,
    pub finished: String,
    pub completed: bool,
}
