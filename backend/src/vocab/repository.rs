//! SQL for the dictionaries, the words in them, what a user keeps about
//! one, the cards that remember when a word is due, a day's task, the
//! records of what was studied, and the numbers made of them. No business
//! rule lives here.
//!
//! Every change to what a user keeps about the dictionaries, and every task
//! that is made, starts with [`hold`]: the user's own row is held until the
//! transaction ends, so two requests at once — two tabs, each opening the
//! study page — take turns instead of racing, and whoever gets there first
//! decides what comes of it.
//!
//! A function whose name ends in `_in` reads inside a transaction, so that
//! what it reads stands still with everything else read in the same one.

use chrono::NaiveDate;
use sqlx::{MySql, MySqlPool, QueryBuilder, Transaction};

use super::domain::{
    BriefRow, Brought, CardRow, CatalogueRow, CurrentRow, DayRow, DetailRow, DictionaryRow,
    DoneRow, DueCountRow, EntryRow, FirstTryRow, FoundWord, LearnedRow, MineRow, NewDictionary,
    NewStudy, NewTask, Progress, StudyRow, TASK, TaskRow, WordListRow,
};
use super::sm2::Scheduled;
use crate::{error::AppError, infra::db::is_unique_violation, shared::pagination::PageRequest};

/// The columns of a dictionary, as far as anybody is shown one.
const DICTIONARY: &str = "`id`, `public_id`, `name`, `description`, `category`, `built_in_key`, \
     `owner_user_id`, `word_count`";

/// Which dictionaries are `?`'s to see: the built-in ones, and their own
/// that they have not deleted.
const THEIRS: &str = "`deleted_at` IS NULL AND (`built_in_key` IS NOT NULL OR `owner_user_id` = ?)";

/// A dictionary beside what `?` keeps about it: nothing, when they do not
/// have it. Asking for a row of theirs in the WHERE clause leaves only the
/// dictionaries they do have.
const WITH_KEPT: &str = "SELECT d.`id`, d.`public_id`, d.`name`, d.`description`, d.`category`, \
     d.`built_in_key`, d.`owner_user_id`, d.`word_count`, m.`per_day`, m.`is_current`
     FROM `biz_vocab_dictionary` d
     LEFT JOIN `biz_vocab_my_dictionary` m ON m.`dictionary_id` = d.`id` AND m.`user_id` = ?";

/// A card of `?`'s for a word of a dictionary, and which dictionary that is.
const CARDS_IN: &str = "FROM `biz_vocab_card` c
     JOIN `biz_vocab_dictionary_word` w ON w.`word_id` = c.`word_id`
     WHERE c.`user_id` = ?";

/// Hold every change `user_id` makes to their dictionaries until the
/// transaction ends.
pub async fn hold(db: &mut Transaction<'_, MySql>, user_id: i64) -> Result<(), AppError> {
    let user = sqlx::query("SELECT `id` FROM `sys_user` WHERE `id` = ? FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut **db)
        .await
        .map_err(AppError::upstream)?;
    if user.is_none() {
        return Err(AppError::bug("the user asking is no longer there"));
    }
    Ok(())
}

/// The dictionary `public_id` names, if it is one `user_id` may see.
pub async fn visible(
    db: &MySqlPool,
    public_id: &str,
    user_id: i64,
) -> Result<Option<DictionaryRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {DICTIONARY} FROM `biz_vocab_dictionary` WHERE `public_id` = ? AND {THEIRS}"
    ))
    .bind(public_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)
}

/// The same, inside a transaction.
pub async fn visible_in(
    db: &mut Transaction<'_, MySql>,
    public_id: &str,
    user_id: i64,
) -> Result<Option<DictionaryRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {DICTIONARY} FROM `biz_vocab_dictionary` WHERE `public_id` = ? AND {THEIRS}"
    ))
    .bind(public_id)
    .bind(user_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The built-in dictionaries, each in the place the import gave it. With
/// what `user_id` keeps about each, when they have it.
pub async fn built_in(db: &MySqlPool, user_id: i64) -> Result<Vec<CatalogueRow>, AppError> {
    sqlx::query_as(&format!(
        "{WITH_KEPT} WHERE d.`deleted_at` IS NULL AND d.`built_in_key` IS NOT NULL ORDER BY (d.`built_in_key`='tw_cet4') DESC,d.`id`"
    ))
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// The dictionaries among `user_id`'s, in the order they added them, with
/// what they keep about each.
pub async fn mine(db: &MySqlPool, user_id: i64) -> Result<Vec<CatalogueRow>, AppError> {
    sqlx::query_as(&format!(
        "{WITH_KEPT} WHERE m.`user_id` = ? AND d.`deleted_at` IS NULL ORDER BY m.`id`"
    ))
    .bind(user_id)
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// The same, read inside a transaction.
pub async fn mine_in(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
) -> Result<Vec<CatalogueRow>, AppError> {
    sqlx::query_as(&format!(
        "{WITH_KEPT} WHERE m.`user_id` = ? AND d.`deleted_at` IS NULL ORDER BY m.`id`"
    ))
    .bind(user_id)
    .bind(user_id)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// What `user_id` keeps about the dictionary, when they have it.
pub async fn kept(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
) -> Result<Option<MineRow>, AppError> {
    sqlx::query_as(
        "SELECT `id`, `per_day`, `is_current` FROM `biz_vocab_my_dictionary`
         WHERE `user_id` = ? AND `dictionary_id` = ?",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// Whether `user_id` has a current dictionary.
pub async fn any_current(db: &mut Transaction<'_, MySql>, user_id: i64) -> Result<bool, AppError> {
    let current: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_my_dictionary` WHERE `user_id` = ? AND `is_current` = 1",
    )
    .bind(user_id)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(current > 0)
}

/// How many words of each dictionary `user_id` has a card for. Only those
/// with at least one are listed.
pub async fn learned_by_dictionary(
    db: &MySqlPool,
    user_id: i64,
) -> Result<Vec<LearnedRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT w.`dictionary_id`, COUNT(*) AS `learned` {CARDS_IN} GROUP BY w.`dictionary_id`"
    ))
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// The same, read inside a transaction.
pub async fn learned_in_each(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
) -> Result<Vec<LearnedRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT w.`dictionary_id`, COUNT(*) AS `learned` {CARDS_IN} GROUP BY w.`dictionary_id`"
    ))
    .bind(user_id)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How many of one dictionary's words `user_id` has a card for, read inside
/// a transaction.
pub async fn learned_in(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
) -> Result<i64, AppError> {
    sqlx::query_scalar(&format!(
        "SELECT COUNT(*) {CARDS_IN} AND w.`dictionary_id` = ?"
    ))
    .bind(user_id)
    .bind(dictionary_id)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// One page of a dictionary's words, in the order they are learned, and how
/// many there are in all.
pub async fn page_words(
    db: &MySqlPool,
    dictionary_id: i64,
    request: &PageRequest,
) -> Result<(Vec<WordListRow>, i64), AppError> {
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_dictionary_word` WHERE `dictionary_id` = ?",
    )
    .bind(dictionary_id)
    .fetch_one(db)
    .await
    .map_err(AppError::upstream)?;
    let rows = sqlx::query_as(
        "SELECT w.`position`, w.`word_id`, p.`headword`, p.`phonetic`, p.`meaning_json`
         FROM `biz_vocab_dictionary_word` w
         JOIN `biz_vocab_word` p ON p.`id` = w.`word_id`
         WHERE w.`dictionary_id` = ?
         ORDER BY w.`position` LIMIT ? OFFSET ?",
    )
    .bind(dictionary_id)
    .bind(i64::from(request.page_size))
    .bind(request.offset())
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)?;
    Ok((rows, total))
}

/// Put a dictionary among `user_id`'s.
pub async fn add(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    per_day: i32,
    is_current: bool,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO `biz_vocab_my_dictionary` (`user_id`, `dictionary_id`, `per_day`, `is_current`)
         VALUES (?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .bind(per_day)
    .bind(is_current)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// Change how many new words a task made of this dictionary holds.
pub async fn set_per_day(
    db: &mut Transaction<'_, MySql>,
    mine_id: i64,
    per_day: i32,
) -> Result<(), AppError> {
    sqlx::query("UPDATE `biz_vocab_my_dictionary` SET `per_day` = ? WHERE `id` = ?")
        .bind(per_day)
        .bind(mine_id)
        .execute(&mut **db)
        .await
        .map_err(AppError::upstream)?;
    Ok(())
}

/// Make the row `mine_id` names — or none at all, when it is `None` — the
/// one current dictionary of `user_id`.
pub async fn make_current(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    mine_id: Option<i64>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE `biz_vocab_my_dictionary` SET `is_current` = 0
         WHERE `user_id` = ? AND `is_current` <> 0",
    )
    .bind(user_id)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    if let Some(mine_id) = mine_id {
        sqlx::query("UPDATE `biz_vocab_my_dictionary` SET `is_current` = 1 WHERE `id` = ?")
            .bind(mine_id)
            .execute(&mut **db)
            .await
            .map_err(AppError::upstream)?;
    }
    Ok(())
}

/// Take the row `mine_id` names out of the user's dictionaries.
pub async fn remove(db: &mut Transaction<'_, MySql>, mine_id: i64) -> Result<(), AppError> {
    sqlx::query("DELETE FROM `biz_vocab_my_dictionary` WHERE `id` = ?")
        .bind(mine_id)
        .execute(&mut **db)
        .await
        .map_err(AppError::upstream)?;
    Ok(())
}

/// Take every row of `dictionary_id` out of its users' dictionaries.
pub async fn remove_everywhere(
    db: &mut Transaction<'_, MySql>,
    dictionary_id: i64,
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM `biz_vocab_my_dictionary` WHERE `dictionary_id` = ?")
        .bind(dictionary_id)
        .execute(&mut **db)
        .await
        .map_err(AppError::upstream)?;
    Ok(())
}

/// The dictionary is deleted: its row stays for the record, and it is shown
/// to nobody from now on.
pub async fn mark_deleted(
    db: &mut Transaction<'_, MySql>,
    dictionary_id: i64,
) -> Result<(), AppError> {
    sqlx::query("UPDATE `biz_vocab_dictionary` SET `deleted_at` = NOW(3) WHERE `id` = ?")
        .bind(dictionary_id)
        .execute(&mut **db)
        .await
        .map_err(AppError::upstream)?;
    Ok(())
}

/// Keep a dictionary a user built. Gives its number.
pub async fn insert_dictionary(
    db: &mut Transaction<'_, MySql>,
    dictionary: &NewDictionary<'_>,
) -> Result<i64, AppError> {
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_dictionary`
            (`public_id`, `name`, `description`, `category`, `owner_user_id`, `word_count`)
         VALUES (?, ?, ?, '', ?, ?)",
    )
    .bind(dictionary.public_id)
    .bind(dictionary.name)
    .bind(dictionary.description)
    .bind(dictionary.owner_user_id)
    .bind(dictionary.word_count)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64"))
}

/// The words of the pool written as one of `lookups`.
pub async fn find_words(
    db: &mut Transaction<'_, MySql>,
    lookups: &[String],
) -> Result<Vec<FoundWord>, AppError> {
    // `IN ()` says nothing in MySQL; an empty list is answered here.
    if lookups.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = QueryBuilder::<MySql>::new(
        "SELECT `id`, `lookup` FROM `biz_vocab_word` WHERE `lookup` IN (",
    );
    let mut spellings = found.separated(", ");
    for lookup in lookups {
        spellings.push_bind(lookup);
    }
    spellings.push_unseparated(")");
    found
        .build_query_as::<FoundWord>()
        .fetch_all(&mut **db)
        .await
        .map_err(AppError::upstream)
}

/// Bring a word into the pool: a word a user's list brought in, with no
/// meaning and no sentence.
///
/// The pool may already have a word that it takes this one for — they are
/// told apart the way the database orders text, without regard to accents —
/// under a spelling nothing looked for. Then that word is given instead, and
/// nothing is made.
pub async fn bring_word(db: &mut Transaction<'_, MySql>, word: &str) -> Result<Brought, AppError> {
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_word` (`headword`, `lookup`, `meaning_json`, `source`)
         VALUES (?, ?, '[]', 'custom')",
    )
    .bind(word)
    .bind(word.to_lowercase())
    .execute(&mut **db)
    .await;
    let made = match made {
        Ok(made) => made,
        Err(error) if is_unique_violation(&error) => {
            let id = sqlx::query_scalar("SELECT `id` FROM `biz_vocab_word` WHERE `lookup` = ?")
                .bind(word.to_lowercase())
                .fetch_one(&mut **db)
                .await
                .map_err(AppError::upstream)?;
            return Ok(Brought::Found(id));
        }
        Err(error) => return Err(AppError::upstream(error)),
    };
    Ok(Brought::Made(
        i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64"),
    ))
}

/// Put the words into a dictionary, in this order and numbered from 1.
pub async fn place_words(
    db: &mut Transaction<'_, MySql>,
    dictionary_id: i64,
    word_ids: &[i64],
) -> Result<(), AppError> {
    let mut placed = QueryBuilder::<MySql>::new(
        "INSERT INTO `biz_vocab_dictionary_word` (`dictionary_id`, `word_id`, `position`)",
    );
    placed.push_values(word_ids.iter().enumerate(), |mut row, (index, word_id)| {
        row.push_bind(dictionary_id)
            .push_bind(word_id)
            .push_bind(i32::try_from(index + 1).expect("no dictionary holds two billion words"));
    });
    placed
        .build()
        .execute(&mut **db)
        .await
        .map_err(AppError::upstream)?;
    Ok(())
}

/// The word `id` names as its own page shows it, when it is in a dictionary
/// `user_id` may see: a built-in one, or their own.
pub async fn word_visible(
    db: &MySqlPool,
    user_id: i64,
    id: i64,
) -> Result<Option<DetailRow>, AppError> {
    sqlx::query_as(
        "SELECT w.`headword`, w.`phonetic`, w.`meaning_json`, w.`definition`, w.`sentence_en`,
                w.`sentence_zh`
         FROM `biz_vocab_word` w
         WHERE w.`id` = ? AND EXISTS (
             SELECT 1 FROM `biz_vocab_dictionary_word` dw
             JOIN `biz_vocab_dictionary` d ON d.`id` = dw.`dictionary_id`
             WHERE dw.`word_id` = w.`id` AND d.`deleted_at` IS NULL
               AND (d.`built_in_key` IS NOT NULL OR d.`owner_user_id` = ?))",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)
}

// ---- A day's task.

/// The dictionary `user_id` studies now, with what they keep about it, when
/// they have one. Read inside a transaction.
pub async fn current_in(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
) -> Result<Option<CurrentRow>, AppError> {
    sqlx::query_as(
        "SELECT d.`id`, d.`public_id`, d.`name`, d.`description`, d.`category`, d.`built_in_key`,
                d.`owner_user_id`, d.`word_count`, m.`per_day`, m.`next_position`
         FROM `biz_vocab_my_dictionary` m
         JOIN `biz_vocab_dictionary` d ON d.`id` = m.`dictionary_id`
         WHERE m.`user_id` = ? AND m.`is_current` = 1 AND d.`deleted_at` IS NULL",
    )
    .bind(user_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The task of `user_id`'s made from the dictionary on `day` that is not
/// finished, when there is one. Read inside a transaction.
pub async fn unfinished_in(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    day: NaiveDate,
    review: Option<bool>,
) -> Result<Option<TaskRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {TASK} FROM `biz_vocab_task`
         WHERE `user_id` = ? AND `dictionary_id` = ? AND `task_date` = ? AND `finished_at` IS NULL AND (? IS NULL OR (`new_total` = 0) = ?)
         ORDER BY `seq` DESC LIMIT 1"
    ))
    .bind(user_id)
    .bind(dictionary_id)
    .bind(day).bind(review).bind(review)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The words of the dictionary from `position` on, in the order they are
/// learned, that `user_id` has no card for: at most `most`.
pub async fn new_words(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    position: i32,
    most: i64,
) -> Result<Vec<i64>, AppError> {
    sqlx::query_scalar(
        "SELECT w.`word_id` FROM `biz_vocab_dictionary_word` w
         LEFT JOIN `biz_vocab_card` c ON c.`word_id` = w.`word_id` AND c.`user_id` = ?
         WHERE w.`dictionary_id` = ? AND w.`position` >= ? AND c.`id` IS NULL
         ORDER BY w.`position` LIMIT ?",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .bind(position)
    .bind(most)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The cards of `user_id`'s that are due on or before `day`: at most `most`.
/// The words that are in `dictionary_id` come first; among those, and among
/// the rest, the ones that have waited longest.
pub async fn due_cards(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    day: NaiveDate,
    most: i64,
    smart: bool,
) -> Result<Vec<i64>, AppError> {
    sqlx::query_scalar(
        "SELECT c.`word_id` FROM `biz_vocab_card` c
         LEFT JOIN `biz_vocab_dictionary_word` dw
                ON dw.`word_id` = c.`word_id` AND dw.`dictionary_id` = ?
         WHERE c.`user_id` = ? AND c.`due_date` <= ?
         AND (?=0 OR dw.`word_id` IS NOT NULL) ORDER BY dw.`word_id` IS NULL, c.`due_date`, c.`id`
         LIMIT ?",
    )
    .bind(dictionary_id)
    .bind(user_id)
    .bind(day)
    .bind(smart)
    .bind(most)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The number the next task of the day gets: one more than the last.
pub async fn next_seq(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    day: NaiveDate,
) -> Result<i32, AppError> {
    let last: Option<i32> = sqlx::query_scalar(
        "SELECT MAX(`seq`) FROM `biz_vocab_task`
         WHERE `user_id` = ? AND `dictionary_id` = ? AND `task_date` = ?",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .bind(day)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(last.unwrap_or(0) + 1)
}

/// Keep a task. Gives its number.
pub async fn insert_task(
    db: &mut Transaction<'_, MySql>,
    task: &NewTask<'_>,
) -> Result<i64, AppError> {
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_task`
            (`public_id`, `user_id`, `dictionary_id`, `task_date`, `seq`, `new_ids_json`,
             `review_ids_json`, `new_total`, `review_total`)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(task.public_id)
    .bind(task.user_id)
    .bind(task.dictionary_id)
    .bind(task.task_date)
    .bind(task.seq)
    .bind(serde_json::to_value(task.new_ids).expect("a list of numbers is JSON"))
    .bind(serde_json::to_value(task.review_ids).expect("a list of numbers is JSON"))
    .bind(i32::try_from(task.new_ids.len()).expect("no task holds two billion words"))
    .bind(i32::try_from(task.review_ids.len()).expect("no task holds two billion words"))
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64"))
}

/// The words of the task that were passed in it.
pub async fn passed_words(
    db: &mut Transaction<'_, MySql>,
    task_id: i64,
) -> Result<Vec<i64>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT `word_id` FROM `biz_vocab_study` WHERE `task_id` = ? AND `passed` = 1",
    )
    .bind(task_id)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The words of the task that were tried in it and not passed.
pub async fn failed_words(
    db: &mut Transaction<'_, MySql>,
    task_id: i64,
) -> Result<Vec<i64>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT `word_id` FROM `biz_vocab_study` WHERE `task_id` = ? AND `passed` = 0",
    )
    .bind(task_id)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How the first try of each word tried in the task went, the word tried
/// first coming first. A record is made of every practice, and a word's
/// first try is the record of it with the least id.
pub async fn first_tries(
    db: &mut Transaction<'_, MySql>,
    task_id: i64,
) -> Result<Vec<FirstTryRow>, AppError> {
    sqlx::query_as(
        "SELECT s.`word_id`, s.`passed`, s.`wrong_count`
         FROM `biz_vocab_study` s
         JOIN (
             SELECT `word_id`, MIN(`id`) AS `id`
             FROM `biz_vocab_study`
             WHERE `task_id` = ?
             GROUP BY `word_id`
         ) earliest ON earliest.`id` = s.`id`
         ORDER BY s.`id`",
    )
    .bind(task_id)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The words, as the study page shows them.
pub async fn briefs(db: &MySqlPool, word_ids: &[i64]) -> Result<Vec<BriefRow>, AppError> {
    // `IN ()` says nothing in MySQL; nothing asked for is nothing given.
    if word_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = QueryBuilder::<MySql>::new(
        "SELECT `id`, `headword`, `phonetic`, `meaning_json`, `sentence_en`, `sentence_zh`,
                `definition`, `forms_json`, `exam_tags`, `frequency_rank`
         FROM `biz_vocab_word` WHERE `id` IN (",
    );
    let mut wanted = found.separated(", ");
    for word_id in word_ids {
        wanted.push_bind(word_id);
    }
    wanted.push_unseparated(")");
    found
        .build_query_as::<BriefRow>()
        .fetch_all(db)
        .await
        .map_err(AppError::upstream)
}

// ---- The result of a word.

/// The task `public_id` names, if it is `user_id`'s. Read inside a
/// transaction.
pub async fn task_in(
    db: &mut Transaction<'_, MySql>,
    public_id: &str,
    user_id: i64,
) -> Result<Option<TaskRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {TASK} FROM `biz_vocab_task` WHERE `public_id` = ? AND `user_id` = ?"
    ))
    .bind(public_id)
    .bind(user_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The task by its number, inside a transaction that holds its user.
pub async fn task_by_id(
    db: &mut Transaction<'_, MySql>,
    task_id: i64,
) -> Result<Option<TaskRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {TASK} FROM `biz_vocab_task` WHERE `id` = ?"
    ))
    .bind(task_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The dictionary by its number, deleted or not: what was studied under it
/// is still worth naming.
pub async fn dictionary_of(
    db: &mut Transaction<'_, MySql>,
    dictionary_id: i64,
) -> Result<Option<DictionaryRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {DICTIONARY} FROM `biz_vocab_dictionary` WHERE `id` = ?"
    ))
    .bind(dictionary_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The record kept under `attempt_id`, when the attempt was kept already.
pub async fn attempt_kept(
    db: &mut Transaction<'_, MySql>,
    attempt_id: &str,
) -> Result<Option<StudyRow>, AppError> {
    sqlx::query_as(
        "SELECT `word_id`, `quality`, `passed` FROM `biz_vocab_study` WHERE `attempt_id` = ?",
    )
    .bind(attempt_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How many results a task has taken.
pub async fn results_count(db: &mut Transaction<'_, MySql>, task_id: i64) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_study` WHERE `task_id` = ?")
        .bind(task_id)
        .fetch_one(&mut **db)
        .await
        .map_err(AppError::upstream)
}

/// Keep the record of a practice.
pub async fn insert_study(
    db: &mut Transaction<'_, MySql>,
    study: &NewStudy<'_>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO `biz_vocab_study`
            (`attempt_id`, `task_id`, `user_id`, `word_id`, `kind`, `wrong_count`, `quality`,
             `passed`, `ms_spent`)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(study.attempt_id)
    .bind(study.task_id)
    .bind(study.user_id)
    .bind(study.word_id)
    .bind(study.kind)
    .bind(study.wrong_count)
    .bind(study.quality)
    .bind(study.passed)
    .bind(study.ms_spent)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// The place of a word in a dictionary, when it is in it.
pub async fn place_of_word(
    db: &mut Transaction<'_, MySql>,
    dictionary_id: i64,
    word_id: i64,
) -> Result<Option<i32>, AppError> {
    sqlx::query_scalar(
        "SELECT `position` FROM `biz_vocab_dictionary_word`
         WHERE `dictionary_id` = ? AND `word_id` = ?",
    )
    .bind(dictionary_id)
    .bind(word_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The next task of the dictionary is to start at `position` at the
/// earliest. It never moves backwards.
pub async fn start_after(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    position: i32,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE `biz_vocab_my_dictionary` SET `next_position` = ?
         WHERE `user_id` = ? AND `dictionary_id` = ? AND `next_position` < ?",
    )
    .bind(position)
    .bind(user_id)
    .bind(dictionary_id)
    .bind(position)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// The card of `user_id`'s for a word, when they have one.
pub async fn card_of(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    word_id: i64,
) -> Result<Option<CardRow>, AppError> {
    sqlx::query_as(
        "SELECT `id`, `repetitions`, CAST(`easiness` AS DOUBLE) AS `easiness`, `interval_days`,
                `due_date`
         FROM `biz_vocab_card` WHERE `user_id` = ? AND `word_id` = ?",
    )
    .bind(user_id)
    .bind(word_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// Where a card stands, in the widths the columns keep.
fn kept_standing(standing: &Scheduled) -> (i32, f64, i32, chrono::NaiveDate) {
    (
        i32::try_from(standing.repetitions).unwrap_or(i32::MAX),
        standing.easiness,
        i32::try_from(standing.interval_days).unwrap_or(i32::MAX),
        standing.due_date,
    )
}

/// Start the card of a word that was never studied.
pub async fn start_card(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    word_id: i64,
    standing: &Scheduled,
    quality: i8,
    not_passed: i32,
    mistakes: i32,
) -> Result<(), AppError> {
    let (repetitions, easiness, interval_days, due_date) = kept_standing(standing);
    sqlx::query(
        "INSERT INTO `biz_vocab_card`
            (`user_id`, `word_id`, `repetitions`, `easiness`, `interval_days`, `due_date`,
             `last_quality`, `lapses`, `total_wrong`, `studied_count`, `last_studied_at`)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 1, NOW(3))",
    )
    .bind(user_id)
    .bind(word_id)
    .bind(repetitions)
    .bind(easiness)
    .bind(interval_days)
    .bind(due_date)
    .bind(quality)
    .bind(not_passed)
    .bind(mistakes)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// Move a card that was studied before.
pub async fn move_card(
    db: &mut Transaction<'_, MySql>,
    card_id: i64,
    standing: &Scheduled,
    quality: i8,
    not_passed: i32,
    mistakes: i32,
) -> Result<(), AppError> {
    let (repetitions, easiness, interval_days, due_date) = kept_standing(standing);
    sqlx::query(
        "UPDATE `biz_vocab_card`
         SET `repetitions` = ?, `easiness` = ?, `interval_days` = ?, `due_date` = ?,
             `last_quality` = ?, `lapses` = `lapses` + ?, `total_wrong` = `total_wrong` + ?,
             `studied_count` = `studied_count` + 1, `last_studied_at` = NOW(3)
         WHERE `id` = ?",
    )
    .bind(repetitions)
    .bind(easiness)
    .bind(interval_days)
    .bind(due_date)
    .bind(quality)
    .bind(not_passed)
    .bind(mistakes)
    .bind(card_id)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// Move the task on by one result.
pub async fn advance_task(
    db: &mut Transaction<'_, MySql>,
    task_id: i64,
    by: &Progress,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE `biz_vocab_task`
         SET `done` = `done` + ?, `new_done` = `new_done` + ?, `review_done` = `review_done` + ?,
             `wrong` = `wrong` + ?, `study_ms` = `study_ms` + ?
         WHERE `id` = ?",
    )
    .bind(by.passed())
    .bind(by.new_passed())
    .bind(by.reviews_passed())
    .bind(by.mistakes)
    .bind(by.ms_spent)
    .bind(task_id)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// Move the day's entry on by one result: the entry of the day, under the
/// dictionary the task was made from.
pub async fn advance_day(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    day: chrono::NaiveDate,
    dictionary_id: i64,
    by: &Progress,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO `biz_vocab_daily`
            (`user_id`, `stat_date`, `dictionary_id`, `study_ms`, `words_done`, `new_count`,
             `review_count`, `wrong_count`, `first_studied_at`, `last_studied_at`)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, NOW(3), NOW(3)) AS new
         ON DUPLICATE KEY UPDATE
             `study_ms` = `biz_vocab_daily`.`study_ms` + new.`study_ms`,
             `words_done` = `biz_vocab_daily`.`words_done` + new.`words_done`,
             `new_count` = `biz_vocab_daily`.`new_count` + new.`new_count`,
             `review_count` = `biz_vocab_daily`.`review_count` + new.`review_count`,
             `wrong_count` = `biz_vocab_daily`.`wrong_count` + new.`wrong_count`,
             `last_studied_at` = NOW(3)",
    )
    .bind(user_id)
    .bind(day)
    .bind(dictionary_id)
    .bind(i64::from(by.ms_spent))
    .bind(by.passed())
    .bind(by.new_passed())
    .bind(by.reviews_passed())
    .bind(by.mistakes)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// Mark the task over when every word of it has had a result. A task that is
/// over stays over.
pub async fn finish_if_walked_through(
    db: &mut Transaction<'_, MySql>,
    task_id: i64,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE `biz_vocab_task`
         SET `finished_at` = NOW(3)
         WHERE `id` = ? AND `finished_at` IS NULL
           AND `new_total` + `review_total` <=
               (SELECT COUNT(DISTINCT `word_id`) FROM `biz_vocab_study` WHERE `task_id` = ?)",
    )
    .bind(task_id)
    .bind(task_id)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

// ---- The numbers of the study.

/// The columns of a day's entry that are added up.
const COUNTED: [&str; 5] = [
    "study_ms",
    "words_done",
    "new_count",
    "review_count",
    "wrong_count",
];

/// Each of those columns added up, as a whole number: a `SUM` of integers
/// comes back as a decimal, and nothing found comes back as zero. `of` goes
/// before each column name, for when the table is joined under an alias.
fn summed(of: &str) -> String {
    COUNTED
        .iter()
        .map(|column| format!("CAST(COALESCE(SUM({of}`{column}`), 0) AS SIGNED) AS `{column}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// How many words of the dictionary, from `position` on, `user_id` has no
/// card for: what is left to be taken as new.
pub async fn unlearned_from(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    position: i32,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_dictionary_word` w
         LEFT JOIN `biz_vocab_card` c ON c.`word_id` = w.`word_id` AND c.`user_id` = ?
         WHERE w.`dictionary_id` = ? AND w.`position` >= ? AND c.`id` IS NULL",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .bind(position)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How many cards of `user_id`'s are due on or before `day`, from whichever
/// dictionary the words were learned in.
pub async fn due_count(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    day: NaiveDate,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_card` WHERE `user_id` = ? AND `due_date` <= ?",
    )
    .bind(user_id)
    .bind(day)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How many of the tasks made from the dictionary on `day` are finished.
pub async fn sets_finished(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    day: NaiveDate,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_task`
         WHERE `user_id` = ? AND `dictionary_id` = ? AND `task_date` = ? AND `finished_at` IS NOT NULL",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .bind(day)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// What `user_id` did on `day` under the dictionary.
pub async fn done_under(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    day: NaiveDate,
    dictionary_id: i64,
) -> Result<DoneRow, AppError> {
    let summed = summed("");
    sqlx::query_as(&format!(
        "SELECT {summed} FROM `biz_vocab_daily`
         WHERE `user_id` = ? AND `stat_date` = ? AND `dictionary_id` = ?"
    ))
    .bind(user_id)
    .bind(day)
    .bind(dictionary_id)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// What `user_id` did on `day`, under every dictionary.
pub async fn done_on(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    day: NaiveDate,
) -> Result<DoneRow, AppError> {
    let summed = summed("");
    sqlx::query_as(&format!(
        "SELECT {summed} FROM `biz_vocab_daily` WHERE `user_id` = ? AND `stat_date` = ?"
    ))
    .bind(user_id)
    .bind(day)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// What `user_id` has ever done.
pub async fn done_ever(db: &mut Transaction<'_, MySql>, user_id: i64) -> Result<DoneRow, AppError> {
    let summed = summed("");
    sqlx::query_as(&format!(
        "SELECT {summed} FROM `biz_vocab_daily` WHERE `user_id` = ?"
    ))
    .bind(user_id)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How many days `user_id` passed a word on: a day is one day, however many
/// dictionaries its entries are under. A day that only time was spent on
/// does not count.
pub async fn days_done(db: &mut Transaction<'_, MySql>, user_id: i64) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM (
             SELECT `stat_date` FROM `biz_vocab_daily`
             WHERE `user_id` = ? GROUP BY `stat_date` HAVING SUM(`words_done`) > 0
         ) AS `days`",
    )
    .bind(user_id)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// The days from `from` to `to` that `user_id` passed a word on, oldest
/// first, each with what was done on it under every dictionary.
pub async fn days_between(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<DayRow>, AppError> {
    let summed = summed("");
    sqlx::query_as(&format!(
        "SELECT `stat_date`, {summed} FROM `biz_vocab_daily`
         WHERE `user_id` = ? AND `stat_date` BETWEEN ? AND ?
         GROUP BY `stat_date` HAVING SUM(`words_done`) > 0
         ORDER BY `stat_date`"
    ))
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// What `user_id` did on `day` under each dictionary, in the order they were
/// studied that day. A dictionary that was deleted since is still named:
/// what was studied under it is still worth showing.
pub async fn entries_on(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    day: NaiveDate,
) -> Result<Vec<EntryRow>, AppError> {
    let summed = summed("s.");
    sqlx::query_as(&format!(
        "SELECT d.`public_id`, d.`name`, {summed}
         FROM `biz_vocab_daily` s
         JOIN `biz_vocab_dictionary` d ON d.`id` = s.`dictionary_id`
         WHERE s.`user_id` = ? AND s.`stat_date` = ?
         GROUP BY d.`id`, d.`public_id`, d.`name`
         ORDER BY MIN(s.`first_studied_at`), d.`id`"
    ))
    .bind(user_id)
    .bind(day)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How many cards of `user_id`'s due on or before `day` are under each
/// dictionary. Only those with at least one are listed.
pub async fn due_by_dictionary(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    day: NaiveDate,
) -> Result<Vec<DueCountRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT w.`dictionary_id`, COUNT(*) AS `due` {CARDS_IN} AND c.`due_date` <= ?
         GROUP BY w.`dictionary_id`"
    ))
    .bind(user_id)
    .bind(day)
    .fetch_all(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// How many words `user_id` has a card for: each word once, from whichever
/// dictionary it was learned in.
pub async fn words_learned(db: &mut Transaction<'_, MySql>, user_id: i64) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_card` WHERE `user_id` = ?")
        .bind(user_id)
        .fetch_one(&mut **db)
        .await
        .map_err(AppError::upstream)
}

/// How many words of the tasks made from the dictionary on `day` were tried
/// in them and passed in none: the ones that will come round again.
pub async fn unpassed_today(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    dictionary_id: i64,
    day: NaiveDate,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM (
             SELECT s.`word_id` FROM `biz_vocab_study` s
             JOIN `biz_vocab_task` t ON t.`id` = s.`task_id`
             WHERE t.`user_id` = ? AND t.`dictionary_id` = ? AND t.`task_date` = ?
             GROUP BY s.`word_id`
             HAVING SUM(s.`passed` = 0) > 0 AND SUM(s.`passed` = 1) = 0
         ) AS `words`",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .bind(day)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}
