//! The pool of words: what a word is, and how words are written and read.
//!
//! The pool is shared by everybody. Most of it comes from ECDICT (see
//! [`super::import`]); the rest is words that a user's own list brought in and
//! the pool did not have.

use serde::{Deserialize, Serialize};
use sqlx::{MySql, MySqlPool, QueryBuilder};

/// One sense of a word: its part of speech, and what it means in Chinese.
///
/// `pos` is written the way a dictionary writes it (`vt.`, `n.`), and is empty
/// where the sense has none to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Meaning {
    /// Written the way a dictionary writes it (`vt.`, `n.`); empty where the
    /// sense has none to show.
    pub pos: String,
    pub zh: String,
}

/// Another shape a word takes. `kind` is ECDICT's letter for it (`p` for the
/// past tense, `s` for the plural, `0` for the lemma).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Form {
    pub kind: String,
    pub word: String,
}

/// A word as the import reads it out of ECDICT, before it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedWord {
    pub headword: String,
    pub lookup: String,
    pub phonetic: String,
    pub meaning: Vec<Meaning>,
    pub definition: Option<String>,
    pub frequency_rank: Option<i32>,
    pub bnc_rank: Option<i32>,
    pub forms: Vec<Form>,
    /// The tags that name a built-in dictionary, separated by spaces.
    pub exam_tags: String,
}

/// Write the words into the pool, each by its `lookup`: one that is not there
/// yet is inserted, and one that is has what the file says brought up to
/// date, and nothing else — a sentence the model wrote for it stays. A word
/// a user's list brought in first is taken to be ECDICT's from then on, under
/// the number it already had, so that cards and tasks pointing at it still do.
///
/// Returns how many words were written, inserted and updated alike.
pub async fn upsert_words(pool: &MySqlPool, words: &[ImportedWord]) -> Result<u64, sqlx::Error> {
    if words.is_empty() {
        return Ok(0);
    }
    let mut statement = QueryBuilder::<MySql>::new(
        "INSERT INTO `biz_vocab_word`
            (`headword`, `lookup`, `phonetic`, `meaning_json`, `definition`, `frequency_rank`,
             `bnc_rank`, `forms_json`, `exam_tags`, `source`)",
    );
    statement.push_values(words, |mut row, word| {
        row.push_bind(&word.headword)
            .push_bind(&word.lookup)
            .push_bind(&word.phonetic)
            .push_bind(serde_json::to_value(&word.meaning).expect("a meaning is JSON"))
            .push_bind(&word.definition)
            .push_bind(word.frequency_rank)
            .push_bind(word.bnc_rank)
            .push_bind(forms_of(word))
            .push_bind(&word.exam_tags)
            .push_bind("ecdict");
    });
    statement.push(
        " AS new ON DUPLICATE KEY UPDATE
            `headword` = new.`headword`, `phonetic` = new.`phonetic`,
            `meaning_json` = new.`meaning_json`, `definition` = new.`definition`,
            `frequency_rank` = new.`frequency_rank`, `bnc_rank` = new.`bnc_rank`,
            `forms_json` = new.`forms_json`, `exam_tags` = new.`exam_tags`, `source` = new.`source`",
    );
    statement.build().execute(pool).await?;
    Ok(u64::try_from(words.len()).expect("a batch of words fits in a u64"))
}

/// A word with no other shape has none, not an empty list.
fn forms_of(word: &ImportedWord) -> Option<serde_json::Value> {
    (!word.forms.is_empty()).then(|| serde_json::to_value(&word.forms).expect("forms are JSON"))
}
