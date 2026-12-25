//! Words, dictionaries, cards and tasks for the tests of the vocabulary
//! study, and the requests a test makes about them.
//!
//! Everything a test makes here carries letters no other test uses, because
//! the tests of a file run at once against the same tables; [`forget`] takes
//! it away again. What a user keeps about a dictionary goes through the
//! service, the way a user's does.

use std::sync::Arc;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use chrono::{Duration, Local, NaiveDate};
use estudy_backend::{routes::build_router, shared::random, state::AppState};
use serde_json::{Value, json};
use sqlx::MySqlPool;

use super::{
    Actor, announce_change, call, fake_ai::FakeAi, give_role, json_request, new_user, role_granting,
};

/// A user who holds exactly `codes`, and nothing of a learner's. The role is
/// the test's to take away again.
pub async fn one_holding(state: &Arc<AppState>, codes: &[&'static str]) -> (Actor, i64) {
    let actor = new_user(state).await;
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(actor.id)
        .execute(&state.db)
        .await
        .expect("drop the learner role");
    let role = role_granting(state, codes, "SELF").await;
    give_role(state, actor.id, role).await;
    announce_change(state).await;
    (actor, role)
}

/// The service and its state, as the tests drive them: through the router,
/// the way the HTTP service is driven.
pub struct Rig {
    pub app: Router,
    pub state: Arc<AppState>,
    /// The AI service's stand-in. The study page asks it for sentences in the
    /// background, so no test may be pointed at the real one: that holds
    /// model keys, and a test's words would be paid for.
    pub ai: FakeAi,
}

pub async fn rig() -> Rig {
    let ai = FakeAi::start().await;
    let state = super::state_with(|config| config.ai.base_url = ai.base_url.clone()).await;
    Rig {
        app: build_router(state.clone()),
        state,
        ai,
    }
}

/// Send a request, and give its status and the envelope of the answer.
pub async fn say(
    rig: &Rig,
    method: Method,
    token: &str,
    uri: &str,
    body: Option<&Value>,
) -> (StatusCode, Value) {
    let (status, _, body) = call(&rig.app, json_request(method, uri, body, Some(token))).await;
    (status, body)
}

/// Send, and insist on `expected`; the envelope of the answer.
pub async fn answered(
    rig: &Rig,
    method: Method,
    token: &str,
    uri: &str,
    body: Option<&Value>,
    expected: StatusCode,
) -> Value {
    let what = format!("{method} {uri}");
    let (status, answer) = say(rig, method, token, uri, body).await;
    assert_eq!(status, expected, "{what}: {answer}");
    answer
}

/// A dictionary the test made.
#[derive(Debug, Clone)]
pub struct Dictionary {
    pub id: i64,
    pub public_id: String,
}

/// Lower-case letters of the test's own: no other test gets the same ones.
pub fn letters(count: usize) -> String {
    random::secret::<32>()
        .iter()
        .take(count)
        .map(|byte| char::from(b'a' + byte % 16))
        .collect()
}

/// A word spelled with letters only, a different one for every `index`: for
/// lists that have to be long without repeating.
pub fn spelled(index: usize) -> String {
    let mut digits = Vec::new();
    let mut rest = index;
    loop {
        digits.push(char::from(b'a' + (rest % 16) as u8));
        rest /= 16;
        if rest == 0 {
            break;
        }
    }
    digits.into_iter().collect()
}

/// A word of the pool, of the test's own: `stem` followed by letters nobody
/// else uses. Gives its number and how it is written.
pub async fn a_word(db: &MySqlPool, stem: &str) -> (i64, String) {
    let headword = format!("{stem}{}", letters(6));
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_word` (`headword`, `lookup`, `phonetic`, `meaning_json`, `source`)
         VALUES (?, ?, 'zu:', '[{\"pos\": \"vt.\", \"zh\": \"取消\"}]', 'ecdict')",
    )
    .bind(&headword)
    .bind(headword.to_lowercase())
    .execute(db)
    .await
    .expect("a word");
    let id = i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64");
    (id, headword)
}

/// A word a user's list brought into the pool, of the test's own: no meaning
/// the dictionary gave it, and no phonetic. Gives its number and how it is
/// written.
pub async fn a_custom_word(db: &MySqlPool, stem: &str) -> (i64, String) {
    let headword = format!("{stem}{}", letters(6));
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_word` (`headword`, `lookup`, `phonetic`, `meaning_json`, `source`)
         VALUES (?, ?, '', '[]', 'custom')",
    )
    .bind(&headword)
    .bind(headword.to_lowercase())
    .execute(db)
    .await
    .expect("a word of a list");
    let id = i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64");
    (id, headword)
}

/// The number of the word written `headword` in the pool.
pub async fn the_number_of(db: &MySqlPool, headword: &str) -> i64 {
    sqlx::query_scalar("SELECT `id` FROM `biz_vocab_word` WHERE `lookup` = ?")
        .bind(headword.to_lowercase())
        .fetch_one(db)
        .await
        .expect("the word is in the pool")
}

/// A dictionary holding `words`, in that order, that every user is shown.
/// Its tag is unlike any real one's, so no test sees another's.
pub async fn a_built_in(db: &MySqlPool, name: &str, words: &[i64]) -> Dictionary {
    let public_id = uuid::Uuid::now_v7().to_string();
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_dictionary`
            (`public_id`, `name`, `description`, `category`, `built_in_key`, `word_count`)
         VALUES (?, ?, '一本测试用的内置词典', '大学', ?, 0)",
    )
    .bind(&public_id)
    .bind(name)
    .bind(format!("t{}", random::hex(5)))
    .execute(db)
    .await
    .expect("a built-in dictionary");
    let dictionary = Dictionary {
        id: i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64"),
        public_id,
    };
    place(db, &dictionary, words).await;
    dictionary
}

/// A dictionary `owner` built, put straight into the database and into
/// nobody's list of theirs.
pub async fn an_owned(db: &MySqlPool, owner: i64, name: &str, words: &[i64]) -> Dictionary {
    let public_id = uuid::Uuid::now_v7().to_string();
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_dictionary`
            (`public_id`, `name`, `description`, `category`, `owner_user_id`, `word_count`)
         VALUES (?, ?, '', '', ?, 0)",
    )
    .bind(&public_id)
    .bind(name)
    .bind(owner)
    .execute(db)
    .await
    .expect("a dictionary of one's own");
    let dictionary = Dictionary {
        id: i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64"),
        public_id,
    };
    place(db, &dictionary, words).await;
    dictionary
}

async fn place(db: &MySqlPool, dictionary: &Dictionary, words: &[i64]) {
    for (index, word) in words.iter().enumerate() {
        sqlx::query(
            "INSERT INTO `biz_vocab_dictionary_word` (`dictionary_id`, `word_id`, `position`)
             VALUES (?, ?, ?)",
        )
        .bind(dictionary.id)
        .bind(word)
        .bind(i32::try_from(index + 1).expect("a handful of words"))
        .execute(db)
        .await
        .expect("a word in the dictionary");
    }
    let count = i32::try_from(words.len()).expect("a handful of words");
    sqlx::query("UPDATE `biz_vocab_dictionary` SET `word_count` = ? WHERE `id` = ?")
        .bind(count)
        .bind(dictionary.id)
        .execute(db)
        .await
        .expect("how many words it holds");
}

/// A card of `user_id`'s for a word: started, and due on `due`. Gives its
/// number.
pub async fn a_card(db: &MySqlPool, user_id: i64, word_id: i64, due: NaiveDate) -> i64 {
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_card` (`user_id`, `word_id`, `due_date`) VALUES (?, ?, ?)",
    )
    .bind(user_id)
    .bind(word_id)
    .bind(due)
    .execute(db)
    .await
    .expect("a card");
    i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64")
}

/// Take the test's dictionaries and words away again. The cards anybody
/// made for those words go with the people, when the test takes them away.
pub async fn forget(db: &MySqlPool, dictionaries: &[Dictionary], words: &[i64]) {
    for dictionary in dictionaries {
        for statement in [
            "DELETE FROM `biz_vocab_dictionary_word` WHERE `dictionary_id` = ?",
            "DELETE FROM `biz_vocab_dictionary` WHERE `id` = ?",
        ] {
            sqlx::query(statement)
                .bind(dictionary.id)
                .execute(db)
                .await
                .expect("take the dictionary away");
        }
    }
    for word in words {
        sqlx::query("DELETE FROM `biz_vocab_word` WHERE `id` = ?")
            .bind(word)
            .execute(db)
            .await
            .expect("take the word away");
    }
}

/// How many rows of `table` are the user's. For the tables that keep
/// something per user.
pub async fn counted(db: &MySqlPool, table: &str, user_id: i64) -> i64 {
    let sql = format!("SELECT COUNT(*) FROM `{table}` WHERE `user_id` = ?");
    sqlx::query_scalar(&sql)
        .bind(user_id)
        .fetch_one(db)
        .await
        .expect("counted")
}

// ---- Through the HTTP surface, the way a page does it.

pub const STUDY: &str = "/api/v1/vocab/study";
pub const DICTIONARIES: &str = "/api/v1/vocab/dictionaries";

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn days_ago(days: i64) -> NaiveDate {
    today() - Duration::days(days)
}

pub fn days_ahead(days: i64) -> NaiveDate {
    today() + Duration::days(days)
}

/// Put a dictionary among the user's, with a daily goal.
pub async fn add(rig: &Rig, token: &str, dictionary: &Dictionary, per_day: i64) {
    answered(
        rig,
        Method::POST,
        token,
        &mine_uri(&dictionary.public_id),
        Some(&json!({ "per_day": per_day })),
        StatusCode::CREATED,
    )
    .await;
}

/// Make the dictionary the one the user studies now.
pub async fn make_current(rig: &Rig, token: &str, dictionary: &Dictionary) {
    answered(
        rig,
        Method::PATCH,
        token,
        &mine_uri(&dictionary.public_id),
        Some(&json!({ "make_current": true })),
        StatusCode::OK,
    )
    .await;
}

/// Where what the user keeps about the dictionary is changed.
pub fn mine_uri(public_id: &str) -> String {
    format!("{DICTIONARIES}/{public_id}/mine")
}

/// Say where the next new word of the dictionary is to be looked for.
pub async fn studying_from(db: &MySqlPool, user_id: i64, dictionary: &Dictionary, position: i32) {
    sqlx::query(
        "UPDATE `biz_vocab_my_dictionary` SET `next_position` = ?
         WHERE `user_id` = ? AND `dictionary_id` = ?",
    )
    .bind(position)
    .bind(user_id)
    .bind(dictionary.id)
    .execute(db)
    .await
    .expect("where to study from");
}

/// Open the study page.
pub async fn study(rig: &Rig, token: &str) -> Value {
    answered(rig, Method::GET, token, STUDY, None, StatusCode::OK).await
}

/// What the page gives to learn, in order: each word's number and its kind.
pub fn queue(view: &Value) -> Vec<(i64, String)> {
    view["data"]["queue"]
        .as_array()
        .expect("the queue")
        .iter()
        .map(|word| {
            (
                word["word_id"].as_i64().expect("a word's number"),
                word["kind"].as_str().unwrap_or("").to_owned(),
            )
        })
        .collect()
}

/// The numbers the task carries, in a row: new words, reviews, passed, of
/// which new, of which reviews, mistakes, time spent, and what is left.
pub fn standing(view: &Value) -> Vec<i64> {
    [
        "new_total",
        "review_total",
        "done",
        "new_done",
        "review_done",
        "wrong",
        "study_ms",
        "remaining",
    ]
    .iter()
    .map(|field| view["data"]["task"][field].as_i64().expect("a number"))
    .collect()
}

pub fn the_task(view: &Value) -> &Value {
    &view["data"]["task"]
}

/// The tasks kept of the user's: which of the dictionary's day each is, and
/// whether it is finished.
pub async fn tasks_kept(db: &MySqlPool, user_id: i64) -> Vec<(i32, bool)> {
    let kept: Vec<(i32, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT `seq`, `finished_at` FROM `biz_vocab_task` WHERE `user_id` = ? ORDER BY `id`",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .expect("the tasks");
    kept.into_iter()
        .map(|(seq, finished)| (seq, finished.is_some()))
        .collect()
}
