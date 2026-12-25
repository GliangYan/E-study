//! What a dictionary is as the browser sees it, what the browser asks for
//! about one, and the rules an ask is held to.
//!
//! A dictionary is shown the same way wherever it turns up: in the catalogue
//! among the built-in ones, among the one asking's own, or on its own. What
//! the one asking keeps about it — the daily goal, how much of it they have
//! studied, whether it is the one they study now — hangs under `mine`, and is
//! left out when they do not have it.

use std::collections::HashSet;

use chrono::Datelike;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub use crate::vocab::words::{Form, Meaning};
use crate::{
    error::{AppError, AppResult},
    shared::pagination::PageResponse,
};

/// How many characters a dictionary's name may have.
pub const NAME_MAX_CHARS: usize = 40;
/// How many characters a dictionary's description may have.
pub const DESCRIPTION_MAX_CHARS: usize = 200;
/// How many characters one word of a list a user pastes may have.
pub const WORD_MAX_CHARS: usize = 40;
/// The daily goal — how many new words one task holds — stays inside these.
pub const PER_DAY_MIN: i64 = 1;
pub const PER_DAY_MAX: i64 = 100;

/// A dictionary as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabDictionaryView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub word_count: i64,
    /// `ecdict`: one of the nine built-in ones; `custom`: one a user built.
    pub source: String,
    /// What the one asking keeps about it; left out when they do not have it.
    #[schema(nullable)]
    pub mine: Option<VocabMine>,
}

impl VocabDictionaryView {
    /// The dictionary as the one asking is shown it, with what they keep
    /// about it when they do.
    pub fn of(row: &DictionaryRow, mine: Option<VocabMine>) -> Self {
        Self {
            id: row.public_id.clone(),
            name: row.name.clone(),
            description: row.description.clone(),
            category: row.category.clone(),
            word_count: i64::from(row.word_count),
            source: row.source().to_owned(),
            mine,
        }
    }
}

/// What a user keeps about a dictionary of theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabMine {
    /// How many new words a task made of this dictionary holds.
    pub per_day: i64,
    /// How many of its words the user has a card for: started, if not finished.
    pub learned: i64,
    /// Whether the tasks of today are made of this one.
    pub is_current: bool,
}

impl VocabMine {
    /// From what is kept: the daily goal as the row holds it, and how many of
    /// the dictionary's words have a card.
    pub fn kept(per_day: i32, is_current: bool, learned: i64) -> Self {
        Self {
            per_day: i64::from(per_day),
            learned,
            is_current,
        }
    }
}

/// A row of `biz_vocab_dictionary`, without what anybody keeps about it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DictionaryRow {
    pub id: i64,
    pub public_id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    /// Set for the built-in ones: the tag that names one in ECDICT.
    pub built_in_key: Option<String>,
    /// Set for the ones users built: who built it.
    pub owner_user_id: Option<i64>,
    pub word_count: i32,
}

impl DictionaryRow {
    /// One of the nine that came with the import.
    pub fn is_builtin(&self) -> bool {
        self.built_in_key.is_some()
    }

    /// `ecdict` for a built-in one, `custom` for one a user built.
    pub fn source(&self) -> &'static str {
        if self.is_builtin() {
            "ecdict"
        } else {
            "custom"
        }
    }
}

/// A row of the catalogue: a dictionary, and what the one asking keeps about
/// it when they do.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CatalogueRow {
    #[sqlx(flatten)]
    pub dictionary: DictionaryRow,
    pub per_day: Option<i32>,
    pub is_current: Option<bool>,
}

/// A row of `biz_vocab_my_dictionary`: what a user keeps about one dictionary.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MineRow {
    pub id: i64,
    pub per_day: i32,
    pub is_current: bool,
}

/// How many of one dictionary's words a user has a card for.
#[derive(Debug, Clone, Copy, sqlx::FromRow)]
pub struct LearnedRow {
    pub dictionary_id: i64,
    pub learned: i64,
}

/// What bringing a word into the pool came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brought {
    /// It was not there, and is now.
    Made(i64),
    /// The pool already had a word it takes this one for, under another
    /// spelling; that one is given, and nothing was made.
    Found(i64),
}

/// A dictionary a user built, before it is kept.
#[derive(Debug, Clone)]
pub struct NewDictionary<'a> {
    pub public_id: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub owner_user_id: i64,
    pub word_count: i32,
}

/// A word of the pool, found by how it is written.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FoundWord {
    pub id: i64,
    pub lookup: String,
}

/// One word of a dictionary's list, as it comes out of the database.
#[derive(Debug, sqlx::FromRow)]
pub struct WordListRow {
    pub position: i32,
    pub word_id: i64,
    pub headword: String,
    pub phonetic: String,
    pub meaning_json: serde_json::Value,
}

// ---- A day's task, and the words it gives to learn.

/// A word nobody has started yet.
pub const NEW: &str = "new";
/// A card that is due.
pub const REVIEW: &str = "review";
/// A word that was tried in the group and not passed: it comes round again.
pub const RELEARN: &str = "relearn";

/// A task as the study page and the home page show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabTaskView {
    pub id: String,
    /// 哪一天的任务，按服务器的日历。
    pub date: chrono::NaiveDate,
    /// 生成它时的当前词典。
    pub dictionary_id: String,
    pub dictionary_name: String,
    pub new_total: i64,
    pub review_total: i64,
    /// 通过的词数；同一个词只算一次。
    pub done: i64,
    /// 其中新学的。
    pub new_done: i64,
    /// 其中复习的。
    pub review_done: i64,
    /// 敲错的次数之和；“不认识”一次记 3。
    pub wrong: i64,
    /// 用时，毫秒。
    pub study_ms: i64,
    /// 还没通过的词数。
    pub remaining: i64,
    /// 每个词都有了一次结果。
    pub finished: bool,
}

impl VocabTaskView {
    /// The task as it stands, with how many of its words are left to pass.
    /// `dictionary` is the one it was made from.
    pub fn of(task: &TaskRow, dictionary: &DictionaryRow, remaining: i64) -> Self {
        Self {
            id: task.public_id.clone(),
            date: task.task_date,
            dictionary_id: dictionary.public_id.clone(),
            dictionary_name: dictionary.name.clone(),
            new_total: i64::from(task.new_total),
            review_total: i64::from(task.review_total),
            done: i64::from(task.done),
            new_done: i64::from(task.new_done),
            review_done: i64::from(task.review_done),
            wrong: i64::from(task.wrong),
            study_ms: task.study_ms,
            remaining,
            finished: task.is_finished(),
        }
    }
}

/// A word the study page gives to learn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabWordBrief {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<super::typewords::Extra>,
    pub word_id: i64,
    pub headword: String,
    /// 没有就是空串。
    pub phonetic: String,
    pub definition: Option<String>,
    pub forms: Vec<Form>,
    pub exam_tags: String,
    pub frequency_rank: Option<i32>,
    /// 词库未收录的释义为空数组。
    pub meaning: Vec<Meaning>,
    /// 例句和它的中文；还没有就是 `null`。
    #[schema(nullable)]
    pub sentence_en: Option<String>,
    #[schema(nullable)]
    pub sentence_zh: Option<String>,
    /// `new`：新词；`review`：到期的复习；`relearn`：这一组里没通过，再练一遍。
    pub kind: String,
}

impl VocabWordBrief {
    /// From the row, with the meanings as the pool keeps them. Fails only if
    /// what is kept there is not a list of meanings.
    pub fn of(row: &BriefRow, kind: &str) -> AppResult<Self> {
        Ok(Self {
            word_id: row.id,
            headword: row.headword.clone(),
            phonetic: row.phonetic.clone(),
            definition: row.definition.clone(),
            extra: super::typewords::extra(&row.headword),
            forms: row
                .forms_json
                .clone()
                .map(serde_json::from_value)
                .transpose()
                .map_err(AppError::internal)?
                .unwrap_or_default(),
            exam_tags: row.exam_tags.clone(),
            frequency_rank: row.frequency_rank,
            meaning: serde_json::from_value(row.meaning_json.clone())
                .map_err(AppError::internal)?,
            sentence_en: row.sentence_en.clone(),
            sentence_zh: row.sentence_zh.clone(),
            kind: kind.to_owned(),
        })
    }
}

/// A word on its own, as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabWordView {
    pub word_id: i64,
    pub headword: String,
    /// 没有就是空串。
    pub phonetic: String,
    /// 词库未收录的释义为空数组。
    pub meaning: Vec<Meaning>,
    /// 英文释义；没有就是 `null`。
    #[schema(nullable)]
    pub definition: Option<String>,
    /// 例句和它的中文；未收录时为 `null`。
    #[schema(nullable)]
    pub sentence_en: Option<String>,
    #[schema(nullable)]
    pub sentence_zh: Option<String>,
}

/// How the first try of a word went in the task it was tried in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabFirstTry {
    pub word_id: i64,
    /// That try passed the word, and not one key was wrong in it.
    pub clean: bool,
}

impl VocabFirstTry {
    pub fn of(row: &FirstTryRow) -> Self {
        // A word given up on is kept as not passed, with three wrong keys.
        Self {
            word_id: row.word_id,
            clean: row.passed && row.wrong_count == 0,
        }
    }
}

/// What opening the study page gives: the task, the words of it that are
/// still to be passed (the new ones first), and how the words tried in it
/// before went the first time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabStudyView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<Vec<MemoryEvent>>,
    pub task: VocabTaskView,
    pub queue: Vec<VocabWordBrief>,
    /// Every word tried in the task, the earliest tried first. The page
    /// counts what it sees by itself; these are what it could not have seen.
    pub tried: Vec<VocabFirstTry>,
}

/// A past attempt used to reconstruct FSRS state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema, sqlx::FromRow)]
pub struct MemoryEvent {
    pub word_id: i64,
    pub at_ms: i64,
    pub mistakes: i32,
}
pub const TASK: &str = "`id`, `public_id`, `user_id`, `dictionary_id`, `task_date`, `seq`, \
     `new_ids_json`, `review_ids_json`, `new_total`, `review_total`, `done`, `new_done`, \
     `review_done`, `wrong`, `study_ms`, `finished_at`";

/// A row of `biz_vocab_task`: a day's task, as it stands.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TaskRow {
    pub id: i64,
    pub public_id: String,
    pub user_id: i64,
    pub dictionary_id: i64,
    pub task_date: chrono::NaiveDate,
    pub seq: i32,
    /// The numbers of the new words, in the order they are learned.
    pub new_ids_json: serde_json::Value,
    /// The numbers of the words to review, the current dictionary's first.
    pub review_ids_json: serde_json::Value,
    pub new_total: i32,
    pub review_total: i32,
    pub done: i32,
    pub new_done: i32,
    pub review_done: i32,
    pub wrong: i32,
    pub study_ms: i64,
    /// Set once every word of the task has had a result.
    pub finished_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl TaskRow {
    /// The numbers of the new words, in the order they are learned. Fails
    /// only if what is kept is not a list of numbers.
    pub fn new_ids(&self) -> AppResult<Vec<i64>> {
        ids_of(&self.new_ids_json)
    }

    /// The numbers of the words to review.
    pub fn review_ids(&self) -> AppResult<Vec<i64>> {
        ids_of(&self.review_ids_json)
    }

    /// Whether every word of the task has had a result.
    pub fn is_finished(&self) -> bool {
        self.finished_at.is_some()
    }
}

/// The numbers kept in a column of a task.
fn ids_of(kept: &serde_json::Value) -> AppResult<Vec<i64>> {
    serde_json::from_value(kept.clone()).map_err(|_| AppError::bug("a task's words are not a list"))
}

impl TaskRow {
    /// How many of its words are not passed yet.
    pub fn left(&self, passed: &[i64]) -> AppResult<usize> {
        let mut words = self.new_ids()?;
        words.extend(self.review_ids()?);
        Ok(words
            .iter()
            .filter(|word_id| !passed.contains(word_id))
            .count())
    }
}

/// The dictionary a user studies now, with what they keep about it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CurrentRow {
    #[sqlx(flatten)]
    pub dictionary: DictionaryRow,
    pub per_day: i32,
    pub next_position: i32,
}

/// A task before it is kept.
#[derive(Debug, Clone)]
pub struct NewTask<'a> {
    pub public_id: &'a str,
    pub user_id: i64,
    pub dictionary_id: i64,
    pub task_date: chrono::NaiveDate,
    pub seq: i32,
    pub new_ids: &'a [i64],
    pub review_ids: &'a [i64],
}

/// A word as the study page shows it, as it comes out of the database.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct BriefRow {
    pub id: i64,
    pub headword: String,
    pub phonetic: String,
    pub definition: Option<String>,
    pub forms_json: Option<serde_json::Value>,
    pub exam_tags: String,
    pub frequency_rank: Option<i32>,
    pub meaning_json: serde_json::Value,
    pub sentence_en: Option<String>,
    pub sentence_zh: Option<String>,
}

// ---- The result of a word.

/// The mistakes one result may name.
pub const WRONG_MOST: i64 = 255;

/// `POST /vocab/tasks/{id}/results`: how a word of a task went. The server
/// decides what it comes to; the page only tells what happened.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct VocabResultRequest {
    /// 智能模式按 FSRS 计算的间隔，分钟。
    pub fsrs_minutes: Option<i64>,
    /// 这一次结果的编号（UUID），页面生成。同一个编号重发，什么都不改，只回现在的进度。
    #[schema(example = "019a6f5c-7c3e-7b6a-9c52-8f2b6f4d1e55")]
    pub attempt_id: String,
    pub word_id: i64,
    /// 这一次敲错几次，0 到 255。点了“不认识”时记 3，不看这个数。
    #[schema(example = 0)]
    pub wrong_count: i64,
    /// 点了“不认识”。
    #[schema(example = false)]
    pub gave_up: bool,
    /// 这个词从出现到有结果的时长，毫秒。服务器上每个词封顶（默认 120 秒），离开页面不计时。
    #[schema(example = 4200)]
    pub ms_spent: i64,
}

/// A result held to its rules, ready to be kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedResult {
    pub attempt_id: String,
    pub word_id: i64,
    /// What was typed wrong. Giving up counts as three, whatever was typed.
    pub wrong_count: i32,
    pub gave_up: bool,
    pub ms_spent: i64,
}

impl VocabResultRequest {
    /// The result as sent, or why it is not one.
    pub fn checked(self) -> AppResult<CheckedResult> {
        let attempt_id = self.attempt_id.trim();
        if uuid::Uuid::parse_str(attempt_id).is_err() {
            return Err(AppError::validation(
                "attempt_id",
                "结果的编号要是一个 UUID",
            ));
        }
        if !(0..=WRONG_MOST).contains(&self.wrong_count) {
            return Err(AppError::validation(
                "wrong_count",
                format!("敲错的次数：0 到 {WRONG_MOST}"),
            ));
        }
        if self.ms_spent < 0 {
            return Err(AppError::validation("ms_spent", "用时不能是负数"));
        }
        Ok(CheckedResult {
            attempt_id: attempt_id.to_owned(),
            word_id: self.word_id,
            wrong_count: i32::try_from(self.wrong_count).expect("inside 0 to 255"),
            gave_up: self.gave_up,
            ms_spent: self.ms_spent,
        })
    }
}

impl CheckedResult {
    /// The quality of the practice, by how it went.
    pub fn quality(&self) -> u8 {
        crate::vocab::sm2::quality_of(i64::from(self.wrong_count), self.gave_up)
    }

    /// The mistakes it counts as: three for giving up, whatever was typed.
    pub fn mistakes(&self) -> i32 {
        if self.gave_up { 3 } else { self.wrong_count }
    }
}

/// What came of a result: the task as it stands, and what became of the word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabResultView {
    pub task: VocabTaskView,
    /// 这一次的质量分，0 到 5；不低于 3 是通过。
    pub quality: i64,
    pub passed: bool,
    /// 这个词下一次到期的日子。
    pub due_date: chrono::NaiveDate,
}

/// A row of `biz_vocab_card`, as far as moving it goes.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CardRow {
    pub id: i64,
    pub repetitions: i32,
    /// Read through a cast: the column is a decimal, and this build keeps no
    /// decimal crate.
    pub easiness: f64,
    pub interval_days: i32,
    pub due_date: chrono::NaiveDate,
}

/// A word as its own page shows it, as it comes out of the database.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DetailRow {
    pub headword: String,
    pub phonetic: String,
    pub meaning_json: serde_json::Value,
    pub definition: Option<String>,
    pub sentence_en: Option<String>,
    pub sentence_zh: Option<String>,
}

/// The record of a practice, before it is kept.
#[derive(Debug, Clone)]
pub struct NewStudy<'a> {
    pub attempt_id: &'a str,
    pub task_id: i64,
    pub user_id: i64,
    pub word_id: i64,
    pub kind: &'static str,
    pub wrong_count: i32,
    pub quality: i8,
    pub passed: bool,
    pub ms_spent: i32,
}

/// A record of a practice, as it was kept.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct StudyRow {
    pub word_id: i64,
    pub quality: i8,
    pub passed: bool,
}

/// The first practice of a word in a task, as it was kept: whether it
/// passed, and how many keys were wrong in it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FirstTryRow {
    pub word_id: i64,
    pub passed: bool,
    pub wrong_count: i16,
}

/// What one result adds to a task and to the day's entry.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    /// Whether this was the first time the word was passed in the task: only
    /// then is it counted as passed.
    pub first_pass: bool,
    /// Whether the word came to the task as a new one.
    pub is_new: bool,
    pub mistakes: i32,
    pub ms_spent: i32,
}

impl Progress {
    /// The words it counts as passed.
    pub fn passed(&self) -> i32 {
        i32::from(self.first_pass)
    }

    /// The new words it counts as passed.
    pub fn new_passed(&self) -> i32 {
        i32::from(self.first_pass && self.is_new)
    }

    /// The reviews it counts as passed.
    pub fn reviews_passed(&self) -> i32 {
        i32::from(self.first_pass && !self.is_new)
    }
}

/// The catalogue: the built-in dictionaries, and the one asking's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabDictionariesView {
    pub builtin: Vec<VocabDictionaryView>,
    pub mine: Vec<VocabDictionaryView>,
}

/// One word of a dictionary's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabWordListView {
    /// Where the word comes in the dictionary, from 1.
    pub position: i64,
    pub word_id: i64,
    pub headword: String,
    /// 没有就是空串。
    pub phonetic: String,
    /// 词库未收录的释义为空数组。
    pub meaning: Vec<Meaning>,
}

impl VocabWordListView {
    /// From the row, with the meanings as the pool keeps them. Fails only if
    /// what is kept there is not a list of meanings.
    pub fn of(row: &WordListRow) -> AppResult<Self> {
        Ok(Self {
            position: i64::from(row.position),
            word_id: row.word_id,
            headword: row.headword.clone(),
            phonetic: row.phonetic.clone(),
            meaning: serde_json::from_value(row.meaning_json.clone())
                .map_err(AppError::internal)?,
        })
    }
}

/// `POST /vocab/dictionaries`
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct VocabCreateDictionary {
    /// 1 到 40 个字符。
    #[schema(example = "我自己整理的词")]
    pub name: String,
    /// 最多 200 个字符。
    #[schema(example = "从一本书里抄的")]
    #[serde(default)]
    pub description: String,
    /// 一行一个词或者一个短语，1 到 2000 个；重复的只留一个。只收字母、撇号、点、连字符和空格。
    #[schema(example = json!(["cancel", "ice cream", "Mr."]))]
    pub words: Vec<String>,
}

/// What came of a list a user pasted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabCreateDictionaryView {
    /// The dictionary, already among the user's own.
    pub dictionary: VocabDictionaryView,
    /// Words the pool already had.
    pub matched: i64,
    /// Words made for this list: they have no meaning and no sentence.
    pub created: i64,
    /// Words the list said more than once, beyond the first.
    pub duplicates: i64,
}

/// `POST /vocab/dictionaries/{id}/mine`
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct VocabAddMine {
    /// 每天学几个新词，1 到 100。不填就是默认的 20。
    #[schema(nullable, example = 20)]
    #[serde(default)]
    pub per_day: Option<i64>,
}

/// `PATCH /vocab/dictionaries/{id}/mine`. Left out is left alone.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct VocabPatchMine {
    #[schema(nullable, example = 20)]
    #[serde(default)]
    pub per_day: Option<i64>,
    /// `true`：把它设为当前词典；`false`：它要是当前词典，就不再有当前词典。
    #[schema(nullable)]
    #[serde(default)]
    pub make_current: Option<bool>,
}

/// A page of a dictionary's words.
pub type VocabWordPage = PageResponse<VocabWordListView>;

/// What a pasted list of words comes to once it is held to its rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordList {
    /// Each word once, trimmed, in the order of the list.
    pub words: Vec<String>,
    /// How many were dropped for being there already, in another capitalization.
    pub duplicates: usize,
}

/// The daily goal as sent, or why it is not one.
pub fn checked_per_day(per_day: i64) -> AppResult<i32> {
    if !(PER_DAY_MIN..=PER_DAY_MAX).contains(&per_day) {
        return Err(AppError::validation("per_day", "每天学几个新词：1 到 100"));
    }
    Ok(i32::try_from(per_day).expect("inside 1 to 100"))
}

/// The name of a dictionary as sent: trimmed, and neither empty nor long.
pub fn checked_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
        return Err(AppError::validation(
            "name",
            format!("名字须为 1 到 {NAME_MAX_CHARS} 个字符"),
        ));
    }
    Ok(name.to_owned())
}

/// The description of a dictionary as sent: trimmed, and not long. It may be
/// empty.
pub fn checked_description(description: &str) -> AppResult<String> {
    let description = description.trim();
    if description.chars().count() > DESCRIPTION_MAX_CHARS {
        return Err(AppError::validation(
            "description",
            format!("说明最多 {DESCRIPTION_MAX_CHARS} 个字符"),
        ));
    }
    Ok(description.to_owned())
}

/// A pasted list of words, held to its rules: not empty, not longer than
/// `most`, each word spelled with letters and the marks of English spelling
/// and said once. The length is judged on the list as it came, before anything
/// is dropped, so that nobody is kept waiting on a list that is far too long.
pub fn checked_words(words: &[String], most: usize) -> AppResult<WordList> {
    if words.is_empty() || words.len() > most {
        return Err(AppError::validation(
            "words",
            format!("词表须有 1 到 {most} 个词"),
        ));
    }
    let mut kept: Vec<String> = Vec::with_capacity(words.len());
    let mut seen: HashSet<String> = HashSet::new();
    for word in words {
        let spelled = spelled_neatly(word);
        let sound = !spelled.is_empty()
            && spelled.chars().count() <= WORD_MAX_CHARS
            && spelled.chars().any(char::is_alphabetic)
            && spelled
                .chars()
                .all(|mark| mark.is_alphabetic() || matches!(mark, '\'' | '.' | '-' | ' '));
        if !sound {
            return Err(AppError::validation(
                "words",
                format!("每个词 1 到 {WORD_MAX_CHARS} 个字符，只收字母、撇号、点、连字符和空格"),
            ));
        }
        if seen.insert(spelled.to_lowercase()) {
            kept.push(spelled);
        }
    }
    let duplicates = words.len() - kept.len();
    Ok(WordList {
        words: kept,
        duplicates,
    })
}

/// A word as it is kept: the apostrophe of a phone's keyboard as the plain
/// one, and runs of spaces, of whatever kind, as one plain space.
fn spelled_neatly(word: &str) -> String {
    let plain: String = word
        .chars()
        .map(|mark| if mark == '\u{2019}' { '\'' } else { mark })
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused<T: std::fmt::Debug>(result: AppResult<T>, field: &str) {
        match result {
            Ok(value) => panic!("{value:?} was taken"),
            Err(error) => assert!(
                matches!(&error, AppError::Validation { field: named, .. } if named == field),
                "not refused over {field}: {error}"
            ),
        }
    }

    #[test]
    fn a_daily_goal_stays_inside_one_to_a_hundred() {
        assert_eq!(checked_per_day(1).expect("one"), 1);
        assert_eq!(checked_per_day(100).expect("a hundred"), 100);
        for outside in [0, -1, 101, i64::MAX] {
            refused(checked_per_day(outside), "per_day");
        }
    }

    #[test]
    fn a_name_is_trimmed_and_no_longer_than_forty_characters() {
        assert_eq!(checked_name("  四级  ").expect("a name"), "四级");
        assert_eq!(
            checked_name(&"词".repeat(40))
                .expect("forty")
                .chars()
                .count(),
            40
        );
        refused(checked_name("   "), "name");
        refused(checked_name(""), "name");
        refused(checked_name(&"词".repeat(41)), "name");
    }

    #[test]
    fn a_description_may_be_empty_but_not_long() {
        assert_eq!(checked_description("").expect("nothing"), "");
        assert_eq!(
            checked_description(&"说".repeat(200))
                .expect("two hundred")
                .chars()
                .count(),
            200
        );
        refused(checked_description(&"说".repeat(201)), "description");
    }

    #[test]
    fn a_word_is_trimmed_and_written_with_single_spaces() {
        let list = checked_words(&["  ice   cream ".to_owned()], 10).expect("words");
        assert_eq!(list.words, ["ice cream"]);
        assert_eq!(list.duplicates, 0);
    }

    #[test]
    fn a_word_is_letters_and_the_marks_of_english_spelling() {
        let list = checked_words(
            &[
                "don’t".to_owned(),
                "Mr.".to_owned(),
                "avant-garde".to_owned(),
                "café".to_owned(),
            ],
            10,
        )
        .expect("words");
        // The apostrophe of a phone's keyboard is kept as the plain one, so
        // that a word is spelled one way whatever keyed it in.
        assert_eq!(list.words, ["don't", "Mr.", "avant-garde", "café"]);
        // A space that is not the plain one is written as the plain one.
        let list = checked_words(&["ice\u{a0}cream".to_owned()], 10).expect("words");
        assert_eq!(list.words, ["ice cream"]);
        for bad in [
            "",
            "   ",
            "abc123",
            "ice_cream",
            "ca&t",
            "half-time!",
            "-",
            "'",
            "...",
        ] {
            refused(checked_words(&[bad.to_owned()], 10), "words");
        }
        refused(
            checked_words(&["a".repeat(WORD_MAX_CHARS + 1)], 10),
            "words",
        );
        let longest = "a".repeat(WORD_MAX_CHARS);
        assert_eq!(
            checked_words(&[longest], 10)
                .expect("the longest")
                .words
                .len(),
            1
        );
    }

    #[test]
    fn a_word_said_twice_is_kept_once_whatever_its_capitals() {
        let list = checked_words(
            &[
                "Cancel".to_owned(),
                "cancel".to_owned(),
                "CANCEL".to_owned(),
            ],
            10,
        )
        .expect("words");
        assert_eq!(list.words, ["Cancel"]);
        assert_eq!(list.duplicates, 2);
    }

    #[test]
    fn a_list_is_neither_empty_nor_longer_than_it_may_be() {
        refused(checked_words(&[], 10), "words");
        let eleven: Vec<String> = (0..11).map(|_| "cat".to_owned()).collect();
        refused(checked_words(&eleven, 10), "words");
        // Exactly as many as it may hold is inside the rule.
        let ten: Vec<String> = (0..10u32)
            .map(|at| format!("word{}", char::from(b'a' + at as u8)))
            .collect();
        assert_eq!(checked_words(&ten, 10).expect("ten words").words.len(), 10);
    }

    #[test]
    fn a_stretch_of_days_takes_its_ends_and_no_more_than_a_year() {
        use chrono::NaiveDate;

        let day = |text: &str| NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a day");
        let stretch = |from: &str, to: &str| {
            let range = VocabDayRange::parse(Some(from), Some(to)).expect("a stretch of days");
            (range.from, range.to)
        };
        // A year and a day — 366 days, both ends counted — is the longest
        // stretch there is: it is taken.
        assert_eq!(
            stretch("2026-01-01", "2027-01-01"),
            (day("2026-01-01"), day("2027-01-01"))
        );
        // A leap year is that long by itself.
        assert_eq!(
            stretch("2028-01-01", "2028-12-31"),
            (day("2028-01-01"), day("2028-12-31"))
        );
        // So is one day, both ends the same, and spaces around a day are nothing.
        assert_eq!(
            stretch(" 2026-06-15 ", "2026-06-15 "),
            (day("2026-06-15"), day("2026-06-15"))
        );
        // One day more than that is one too many, and so is the end before
        // the beginning: both are refused on `to`.
        refused(
            VocabDayRange::parse(Some("2026-01-01"), Some("2027-01-02")),
            "to",
        );
        refused(
            VocabDayRange::parse(Some("2028-01-01"), Some("2029-01-01")),
            "to",
        );
        refused(
            VocabDayRange::parse(Some("2026-12-31"), Some("2026-01-01")),
            "to",
        );
        // A missing end, a blank one, a day there is no such thing as, and a
        // day before anybody could have studied on.
        for (from, to, field) in [
            (None, Some("2026-12-31"), "from"),
            (Some("2026-01-01"), None, "to"),
            (Some(" 2026-01-01 "), Some("  "), "to"),
            (Some("2026-02-29"), Some("2026-03-01"), "from"),
            (Some("20261211"), Some("2026-12-12"), "from"),
            (Some("1999-12-31"), Some("2000-01-01"), "from"),
        ] {
            refused(VocabDayRange::parse(from, to), field);
        }
    }
}

// ---- The numbers of the study.

/// What was done: time spent, words passed, of which new, of which reviews,
/// and mistakes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabTotals {
    /// 用时，毫秒。
    pub study_ms: i64,
    /// 通过的词数。
    pub words_done: i64,
    /// 其中新学的。
    pub new_count: i64,
    /// 其中复习的。
    pub review_count: i64,
    /// 敲错的次数之和；“不认识”一次记 3。
    pub wrong_count: i64,
}

/// How many dialogue sessions a day is meant to hold: one, as the home page
/// shows.
pub const DIALOGUE_GOAL_A_DAY: i64 = 1;

/// The dialogue game's numbers, for the home page and the statistics page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabDialogue {
    /// 今天完成的局数。
    pub completed_today: i64,
    /// 一共完成的局数。
    pub completed_total: i64,
    /// 一天想完成几局。
    pub daily_goal: i64,
}

/// How far a dictionary is for the one asking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabDictionaryProgress {
    /// 词典的编号。
    /// 词典的编号。
    pub dictionary_id: String,
    /// 词典的名字。
    pub dictionary_name: String,
    /// 词典里一共多少个词。
    pub word_count: i64,
    /// 学过的词数：已经有卡片的。
    pub learned: i64,
    /// 今天到期该复习的词数。
    pub due_today: i64,
}

/// What the home page asks for at once. Looking at it makes nothing: no task
/// is made by it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabOverviewView {
    /// 当前词典；没有就是 `null`。
    #[schema(nullable)]
    pub current: Option<VocabDictionaryView>,
    /// 当前词典的每日目标；没有当前词典时是默认的。
    pub per_day: i64,
    /// 当前词典里还没学过的词数，从下一个要学的位置算起。`0`：这本词典的新词学完了。
    pub new_words_left: i64,
    /// 到期该复习的卡片数，所有词典的，不设上限。
    pub due_review_count: i64,
    /// 当前词典今天没走完的那份任务；没有就是 `null`。
    #[schema(nullable)]
    pub task: Option<VocabTaskView>,
    /// 当前词典今天走完了几份任务。
    pub sets_finished_today: i64,
    /// 当前词典今天试过、还没记住的词数：它们会在下一组里再出现。
    pub unpassed_today: i64,
    /// 今天在当前词典下做完的。
    pub today_for_current: VocabTotals,
    /// 今天在所有词典下做完的。
    pub today: VocabTotals,
    /// 有通过记录的天数。
    pub total_days: i64,
    /// 一共做完的。
    pub total: VocabTotals,
    /// 一共学过多少个词：已经有卡片的词，每个算一个。
    pub words_learned: i64,
    /// 我的词典，和词典库那一页一样。
    pub mine: Vec<VocabDictionaryView>,
    /// 对话练习：今天几局、累计几局。
    pub dialogue: VocabDialogue,
}

/// What the statistics page shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabStatsView {
    /// 今天在所有词典下做完的。
    pub today: VocabTotals,
    /// 一共做完的。
    pub total: VocabTotals,
    /// 有通过记录的天数。
    pub total_days: i64,
    /// 一共学过多少个词：已经有卡片的词，每个算一个。
    pub words_learned: i64,
    /// 我的词典里每一本的进度，按加入的先后。
    pub dictionaries: Vec<VocabDictionaryProgress>,
    /// 对话练习：今天几局、累计几局。
    pub dialogue: VocabDialogue,
}

/// One day of a stretch: the day, and what was done on it under every
/// dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabDayView {
    /// 这一天，`YYYY-MM-DD`。
    pub date: chrono::NaiveDate,
    /// 用时，毫秒。
    pub study_ms: i64,
    /// 通过的词数。
    pub words_done: i64,
    /// 其中新学的。
    pub new_count: i64,
    /// 其中复习的。
    pub review_count: i64,
    /// 敲错的次数之和；“不认识”一次记 3。
    pub wrong_count: i64,
}

/// What was done on a day under one dictionary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct VocabDayRow {
    /// 词典的编号。
    pub dictionary_id: String,
    /// 词典的名字；后来删掉的自建词典也还是这个名字。
    pub dictionary_name: String,
    /// 用时，毫秒。
    pub study_ms: i64,
    /// 通过的词数。
    pub words_done: i64,
    /// 其中新学的。
    pub new_count: i64,
    /// 其中复习的。
    pub review_count: i64,
    /// 敲错的次数之和；“不认识”一次记 3。
    pub wrong_count: i64,
}

/// The years a day asked for may be in: what a `DATE` column keeps without
/// fuss, and what anybody would ask about.
const FIRST_ASKED_YEAR: i32 = 2000;
const LAST_ASKED_YEAR: i32 = 9999;

/// How long a stretch of days may be, both ends counted: a year, to the day.
pub const LONGEST_STRETCH_DAYS: i64 = 366;

/// A stretch of days, both ends counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VocabDayRange {
    pub from: chrono::NaiveDate,
    pub to: chrono::NaiveDate,
}

impl VocabDayRange {
    /// The stretch as asked for in a query string, or why it is not one.
    pub fn parse(from: Option<&str>, to: Option<&str>) -> AppResult<Self> {
        let from = asked_day("from", from)?;
        let to = asked_day("to", to)?;
        if to < from {
            return Err(AppError::validation("to", "结束日期不能早于开始日期"));
        }
        // Two years apart or more is over the limit whatever the days are;
        // nearer than that, the difference of the days is small enough to take.
        let too_long = if i64::from(to.year()) - i64::from(from.year()) >= 2 {
            true
        } else {
            (to - from).num_days() >= LONGEST_STRETCH_DAYS
        };
        if too_long {
            return Err(AppError::validation(
                "to",
                format!("跨度最多 {LONGEST_STRETCH_DAYS} 天"),
            ));
        }
        Ok(Self { from, to })
    }
}

/// The day a query string names, written `YYYY-MM-DD`.
fn asked_day(field: &'static str, text: Option<&str>) -> AppResult<chrono::NaiveDate> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .and_then(|text| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())
        .filter(|day| (FIRST_ASKED_YEAR..=LAST_ASKED_YEAR).contains(&day.year()))
        .ok_or_else(|| AppError::validation(field, "日期要写成 YYYY-MM-DD"))
}

/// The day a path names, when it names one.
pub fn day_named(text: &str) -> Option<chrono::NaiveDate> {
    asked_day("date", Some(text)).ok()
}

/// What was done on a day, as it comes out of the database.
#[derive(Debug, Clone, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct DoneRow {
    pub study_ms: i64,
    pub words_done: i64,
    pub new_count: i64,
    pub review_count: i64,
    pub wrong_count: i64,
}

impl From<DoneRow> for VocabTotals {
    fn from(done: DoneRow) -> Self {
        Self {
            study_ms: done.study_ms,
            words_done: done.words_done,
            new_count: done.new_count,
            review_count: done.review_count,
            wrong_count: done.wrong_count,
        }
    }
}

/// A day of a stretch, as it comes out of the database.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct DayRow {
    pub stat_date: chrono::NaiveDate,
    #[sqlx(flatten)]
    pub done: DoneRow,
}

/// An entry of a day under a dictionary, as it comes out of the database.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct EntryRow {
    pub public_id: String,
    pub name: String,
    #[sqlx(flatten)]
    pub done: DoneRow,
}

/// How many cards are due today under a dictionary, by the dictionary's
/// number.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct DueCountRow {
    pub dictionary_id: i64,
    pub due: i64,
}
