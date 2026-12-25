//! The tables vocabulary study is kept in, and the menu that leads to it.
//!
//! The built-in migrations are run on `estudy_sandbox`, so this file always
//! sees the schema this binary was compiled with.

#[allow(dead_code)]
mod common;

use chrono::{DateTime, NaiveDate, Utc};
use common::{SANDBOX_LOCK, migrate_sandbox, reset_sandbox, sandbox_pool};
use estudy_backend::permission::seed;
use sqlx::{MySqlPool, mysql::MySqlQueryResult};

/// A card as it is read back: repetitions, ease, interval, due date, last
/// quality, lapses, wrong strokes, times studied.
type KeptCard = (i32, f64, i32, NaiveDate, Option<i8>, i32, i32, i32);

/// A task as it is read back: its day, its number, the totals, the progress,
/// the time studied, whose it is, and when it was finished.
type KeptTask = (
    NaiveDate,
    i32,
    i32,
    i32,
    i32,
    i32,
    i32,
    i32,
    i64,
    i64,
    i64,
    Option<DateTime<Utc>>,
);

/// One practice as it is read back.
type KeptStudy = (i64, i64, i64, String, i16, i8, bool, i32);

/// One entry of the menu as it is read back.
type KeptEntry = (String, String, String, String, String, i32, Option<i64>);

/// A dictionary as a test makes it.
struct NewDictionary<'a> {
    public_id: &'a str,
    name: &'a str,
    /// The ECDICT tag of a built-in dictionary; none for one a user built.
    built_in_key: Option<&'a str>,
    /// Who built it; none for a built-in one.
    owner: Option<i64>,
    /// Its words, in the order they are studied.
    words: &'a [i64],
}

/// The sandbox, emptied and brought to the current schema.
async fn migrated() -> MySqlPool {
    let pool = sandbox_pool().await;
    reset_sandbox(&pool).await;
    migrate_sandbox(&pool).await;
    pool
}

/// The number the database gave a row that was just inserted.
fn id_of(kept: MySqlQueryResult) -> i64 {
    i64::try_from(kept.last_insert_id()).expect("an auto-increment id fits in i64")
}

/// A word of the pool, with a meaning and a sound.
async fn add_a_word(pool: &MySqlPool, headword: &str, source: &str) -> Result<i64, sqlx::Error> {
    sqlx::query(
        "INSERT INTO `biz_vocab_word` (`headword`, `lookup`, `phonetic`, `meaning_json`, `source`)
         VALUES (?, ?, 'kænsəl', '[{\"pos\": \"vt.\", \"zh\": \"取消\"}]', ?)",
    )
    .bind(headword)
    .bind(headword.to_lowercase())
    .bind(source)
    .execute(pool)
    .await
    .map(id_of)
}

/// A dictionary holding its words in order, built in or somebody's own.
async fn add_a_dictionary(pool: &MySqlPool, new: NewDictionary<'_>) -> Result<i64, sqlx::Error> {
    let dictionary = id_of(
        sqlx::query(
            "INSERT INTO `biz_vocab_dictionary`
                (`public_id`, `name`, `description`, `category`, `built_in_key`, `owner_user_id`, `word_count`)
             VALUES (?, ?, '', '', ?, ?, 0)",
        )
        .bind(new.public_id)
        .bind(new.name)
        .bind(new.built_in_key)
        .bind(new.owner)
        .execute(pool)
        .await?,
    );
    for (place, word) in new.words.iter().enumerate() {
        let position = i32::try_from(place + 1).expect("a handful of words");
        sqlx::query(
            "INSERT INTO `biz_vocab_dictionary_word` (`dictionary_id`, `word_id`, `position`)
             VALUES (?, ?, ?)",
        )
        .bind(dictionary)
        .bind(word)
        .bind(position)
        .execute(pool)
        .await?;
    }
    let count = i32::try_from(new.words.len()).expect("a handful of words");
    sqlx::query("UPDATE `biz_vocab_dictionary` SET `word_count` = ? WHERE `id` = ?")
        .bind(count)
        .bind(dictionary)
        .execute(pool)
        .await?;
    Ok(dictionary)
}

/// `user` adds the dictionary to theirs, with a daily goal of `per_day`.
async fn add_to_mine(
    pool: &MySqlPool,
    user_id: i64,
    dictionary_id: i64,
    per_day: i32,
    is_current: bool,
) -> Result<i64, sqlx::Error> {
    sqlx::query(
        "INSERT INTO `biz_vocab_my_dictionary` (`user_id`, `dictionary_id`, `per_day`, `is_current`)
         VALUES (?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(dictionary_id)
    .bind(per_day)
    .bind(is_current)
    .execute(pool)
    .await
    .map(id_of)
}

/// A task as a test makes it: the `seq`-th of its dictionary that day.
struct NewTask<'a> {
    public_id: &'a str,
    user_id: i64,
    dictionary_id: i64,
    date: NaiveDate,
    seq: i32,
    new: &'a [i64],
    review: &'a [i64],
}

async fn add_a_task(pool: &MySqlPool, new: NewTask<'_>) -> Result<i64, sqlx::Error> {
    let new_ids: Vec<String> = new.new.iter().map(i64::to_string).collect();
    let review_ids: Vec<String> = new.review.iter().map(i64::to_string).collect();
    let new_total = i32::try_from(new.new.len()).expect("a handful of words");
    let review_total = i32::try_from(new.review.len()).expect("a handful of words");
    sqlx::query(
        "INSERT INTO `biz_vocab_task`
            (`public_id`, `user_id`, `dictionary_id`, `task_date`, `seq`,
             `new_ids_json`, `review_ids_json`, `new_total`, `review_total`)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new.public_id)
    .bind(new.user_id)
    .bind(new.dictionary_id)
    .bind(new.date)
    .bind(new.seq)
    .bind(format!("[{}]", new_ids.join(",")))
    .bind(format!("[{}]", review_ids.join(",")))
    .bind(new_total)
    .bind(review_total)
    .execute(pool)
    .await
    .map(id_of)
}

/// The first practice of the first word of a task: one mistake, passed.
async fn add_a_result(
    pool: &MySqlPool,
    attempt_id: &str,
    task_id: i64,
    user_id: i64,
    word_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query(
        "INSERT INTO `biz_vocab_study`
            (`attempt_id`, `task_id`, `user_id`, `word_id`, `kind`, `wrong_count`, `quality`, `passed`, `ms_spent`)
         VALUES (?, ?, ?, ?, 'new', 1, 4, 1, 8200)",
    )
    .bind(attempt_id)
    .bind(task_id)
    .bind(user_id)
    .bind(word_id)
    .execute(pool)
    .await
    .map(id_of)
}

/// The row of one user's day under one dictionary.
async fn add_a_day(
    pool: &MySqlPool,
    user_id: i64,
    dictionary_id: i64,
    date: NaiveDate,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO `biz_vocab_daily`
            (`user_id`, `stat_date`, `dictionary_id`, `study_ms`, `words_done`, `new_count`, `review_count`,
             `wrong_count`, `first_studied_at`, `last_studied_at`)
         VALUES (?, ?, ?, 8200, 1, 1, 0, 1, NOW(3), NOW(3))",
    )
    .bind(user_id)
    .bind(date)
    .bind(dictionary_id)
    .execute(pool)
    .await
    .map(|_| ())
}

#[tokio::test]
async fn a_task_is_kept_with_its_results_and_its_day() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let today = NaiveDate::from_ymd_opt(2026, 12, 11).expect("a date");

    let cancel = add_a_word(&pool, "cancel", "ecdict")
        .await
        .expect("a word of the pool");
    let abandon = add_a_word(&pool, "abandon", "ecdict")
        .await
        .expect("another word");
    let cet4 = add_a_dictionary(
        &pool,
        NewDictionary {
            public_id: "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a21",
            name: "大学英语四级",
            built_in_key: Some("cet4"),
            owner: None,
            words: &[cancel, abandon],
        },
    )
    .await
    .expect("a built-in dictionary");
    add_to_mine(&pool, 7, cet4, 20, true)
        .await
        .expect("the dictionary is added to mine");

    // A card moves on as it is studied: an ease of 2.60 is given as a number
    // and comes back as one.
    sqlx::query(
        "INSERT INTO `biz_vocab_card`
            (`user_id`, `word_id`, `repetitions`, `easiness`, `interval_days`, `due_date`, `last_quality`, `lapses`,
             `total_wrong`, `studied_count`, `last_studied_at`)
         VALUES (7, ?, 1, ?, 1, ?, 5, 0, 1, 1, NOW(3))",
    )
    .bind(abandon)
    .bind(2.6_f64)
    .bind(today)
    .execute(&pool)
    .await
    .expect("a card");

    let task = add_a_task(
        &pool,
        NewTask {
            public_id: "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a22",
            user_id: 7,
            dictionary_id: cet4,
            date: today,
            seq: 1,
            new: &[cancel],
            review: &[abandon],
        },
    )
    .await
    .expect("a task");
    add_a_result(
        &pool,
        "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a23",
        task,
        7,
        cancel,
    )
    .await
    .expect("a result");
    add_a_day(&pool, 7, cet4, today)
        .await
        .expect("the day's row");

    let dictionary: (Option<String>, Option<i64>, i32, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT `built_in_key`, `owner_user_id`, `word_count`, `deleted_at`
         FROM `biz_vocab_dictionary` WHERE `id` = ?",
    )
    .bind(cet4)
    .fetch_one(&pool)
    .await
    .expect("the dictionary");
    assert_eq!(dictionary, (Some("cet4".to_owned()), None, 2, None));

    let words: Vec<(i32, i64)> = sqlx::query_as(
        "SELECT `position`, `word_id` FROM `biz_vocab_dictionary_word`
         WHERE `dictionary_id` = ? ORDER BY `position`",
    )
    .bind(cet4)
    .fetch_all(&pool)
    .await
    .expect("the words of the dictionary");
    assert_eq!(words, vec![(1, cancel), (2, abandon)]);

    let mine: (i32, i32, bool) = sqlx::query_as(
        "SELECT `per_day`, `next_position`, `is_current` FROM `biz_vocab_my_dictionary`
         WHERE `user_id` = 7 AND `dictionary_id` = ?",
    )
    .bind(cet4)
    .fetch_one(&pool)
    .await
    .expect("it is in mine");
    assert_eq!(mine, (20, 1, true));

    // A decimal column is read as a number by way of a cast, and a date is a
    // calendar day: JSON columns as JSON.
    let card: KeptCard = sqlx::query_as(
        "SELECT `repetitions`, CAST(`easiness` AS DOUBLE), `interval_days`, `due_date`, `last_quality`,
                `lapses`, `total_wrong`, `studied_count`
         FROM `biz_vocab_card` WHERE `user_id` = 7 AND `word_id` = ?",
    )
    .bind(abandon)
    .fetch_one(&pool)
    .await
    .expect("the card");
    assert_eq!(card, (1, 2.6, 1, today, Some(5), 0, 1, 1));

    let kept: KeptTask = sqlx::query_as(
        "SELECT `task_date`, `seq`, `new_total`, `review_total`, `done`, `new_done`, `review_done`,
                `wrong`, `study_ms`, `user_id`, `dictionary_id`, `finished_at`
         FROM `biz_vocab_task` WHERE `public_id` = ?",
    )
    .bind("0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a22")
    .fetch_one(&pool)
    .await
    .expect("the task");
    assert_eq!(kept, (today, 1, 1, 1, 0, 0, 0, 0, 0, 7, cet4, None));
    let lists: (serde_json::Value, serde_json::Value) = sqlx::query_as(
        "SELECT `new_ids_json`, `review_ids_json` FROM `biz_vocab_task` WHERE `id` = ?",
    )
    .bind(task)
    .fetch_one(&pool)
    .await
    .expect("the word lists");
    assert_eq!(
        lists,
        (serde_json::json!([cancel]), serde_json::json!([abandon]))
    );

    let result: KeptStudy = sqlx::query_as(
        "SELECT `task_id`, `user_id`, `word_id`, `kind`, `wrong_count`, `quality`, `passed`, `ms_spent`
         FROM `biz_vocab_study` WHERE `attempt_id` = ?",
    )
    .bind("0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a23")
    .fetch_one(&pool)
    .await
    .expect("the result");
    assert_eq!(
        result,
        (task, 7, cancel, "new".to_owned(), 1, 4, true, 8200)
    );

    let day: (i64, i32, i32, i32, i32) = sqlx::query_as(
        "SELECT `study_ms`, `words_done`, `new_count`, `review_count`, `wrong_count`
         FROM `biz_vocab_daily` WHERE `user_id` = 7 AND `stat_date` = ? AND `dictionary_id` = ?",
    )
    .bind(today)
    .bind(cet4)
    .fetch_one(&pool)
    .await
    .expect("the day");
    assert_eq!(day, (8200, 1, 1, 0, 1));
}

#[tokio::test]
async fn what_breaks_the_rules_is_refused_by_the_database() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let today = NaiveDate::from_ymd_opt(2026, 12, 11).expect("a date");

    let cancel = add_a_word(&pool, "cancel", "ecdict")
        .await
        .expect("a word of the pool");
    let cet4 = add_a_dictionary(
        &pool,
        NewDictionary {
            public_id: "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a31",
            name: "大学英语四级",
            built_in_key: Some("cet4"),
            owner: None,
            words: &[cancel],
        },
    )
    .await
    .expect("a built-in dictionary");
    add_to_mine(&pool, 7, cet4, 20, true)
        .await
        .expect("the dictionary is added to mine");
    let task = add_a_task(
        &pool,
        NewTask {
            public_id: "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a32",
            user_id: 7,
            dictionary_id: cet4,
            date: today,
            seq: 1,
            new: &[cancel],
            review: &[],
        },
    )
    .await
    .expect("a task");
    add_a_result(
        &pool,
        "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a33",
        task,
        7,
        cancel,
    )
    .await
    .expect("a result");

    // A card, so that the rules about a card have a row to be applied to.
    sqlx::query("INSERT INTO `biz_vocab_card` (`user_id`, `word_id`, `due_date`) VALUES (7, ?, ?)")
        .bind(cancel)
        .bind(today)
        .execute(&pool)
        .await
        .expect("a card");

    // Each rule is shown two ways: the same statement with a value inside the
    // rule goes through, so the one with a value outside it is refused for
    // that value and not for a slip in the statement.
    for (sound, breaking, value, of) in [
        (
            "UPDATE `biz_vocab_my_dictionary` SET `per_day` = 1 WHERE `user_id` = ?",
            "UPDATE `biz_vocab_my_dictionary` SET `per_day` = 0 WHERE `user_id` = ?",
            "a daily goal of zero",
            7,
        ),
        (
            "UPDATE `biz_vocab_my_dictionary` SET `per_day` = 100 WHERE `user_id` = ?",
            "UPDATE `biz_vocab_my_dictionary` SET `per_day` = 101 WHERE `user_id` = ?",
            "a daily goal above a hundred",
            7,
        ),
        (
            "UPDATE `biz_vocab_study` SET `quality` = 5 WHERE `task_id` = ?",
            "UPDATE `biz_vocab_study` SET `quality` = 6 WHERE `task_id` = ?",
            "a quality above five",
            task,
        ),
        (
            "UPDATE `biz_vocab_study` SET `kind` = 'relearn' WHERE `task_id` = ?",
            "UPDATE `biz_vocab_study` SET `kind` = 'other' WHERE `task_id` = ?",
            "a kind there is no name for",
            task,
        ),
        (
            "UPDATE `biz_vocab_word` SET `source` = 'custom' WHERE `id` = ?",
            "UPDATE `biz_vocab_word` SET `source` = 'other' WHERE `id` = ?",
            "a source there is no name for",
            cancel,
        ),
        (
            "UPDATE `biz_vocab_card` SET `easiness` = 1.30 WHERE `user_id` = ?",
            "UPDATE `biz_vocab_card` SET `easiness` = 1.20 WHERE `user_id` = ?",
            "an ease below 1.30",
            7,
        ),
        (
            "UPDATE `biz_vocab_dictionary` SET `word_count` = 0 WHERE `id` = ?",
            "UPDATE `biz_vocab_dictionary` SET `word_count` = -1 WHERE `id` = ?",
            "a negative count of words",
            cet4,
        ),
        (
            "UPDATE `biz_vocab_dictionary` SET `built_in_key` = 'cet6' WHERE `id` = ?",
            "UPDATE `biz_vocab_dictionary` SET `owner_user_id` = 7 WHERE `id` = ?",
            "a dictionary that is built in and somebody's own",
            cet4,
        ),
        (
            "UPDATE `biz_vocab_dictionary` SET `category` = '大学' WHERE `id` = ?",
            "UPDATE `biz_vocab_dictionary` SET `built_in_key` = NULL WHERE `id` = ?",
            "a dictionary that is neither built in nor somebody's own",
            cet4,
        ),
    ] {
        let through = sqlx::query(sound).bind(of).execute(&pool).await;
        assert!(
            through.is_ok(),
            "the statement inside the rule failed: {through:?}"
        );
        let refused = sqlx::query(breaking).bind(of).execute(&pool).await;
        assert!(refused.is_err(), "{value} was accepted");
    }

    // A card is one person's one word: the second one has nothing left to say.
    assert!(
        sqlx::query(
            "INSERT INTO `biz_vocab_card` (`user_id`, `word_id`, `due_date`) VALUES (7, ?, ?)"
        )
        .bind(cancel)
        .bind(today)
        .execute(&pool)
        .await
        .is_err(),
        "the same word's card twice for one person"
    );

    for (statement, value) in [
        (
            "INSERT INTO `biz_vocab_dictionary_word` (`dictionary_id`, `word_id`, `position`)
             VALUES (?, ?, 0)",
            "a word at position zero",
        ),
        (
            "INSERT INTO `biz_vocab_dictionary_word` (`dictionary_id`, `word_id`, `position`)
             VALUES (?, ?, 1)",
            "two words at one position",
        ),
    ] {
        let refused = sqlx::query(statement)
            .bind(cet4)
            .bind(cancel)
            .execute(&pool)
            .await;
        assert!(refused.is_err(), "{value} was accepted");
    }

    assert!(
        add_a_task(
            &pool,
            NewTask {
                public_id: "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a34",
                user_id: 7,
                dictionary_id: cet4,
                date: today,
                seq: 0,
                new: &[],
                review: &[],
            },
        )
        .await
        .is_err(),
        "the zeroth task of a day"
    );
    assert!(
        add_a_task(
            &pool,
            NewTask {
                public_id: "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a35",
                user_id: 7,
                dictionary_id: cet4,
                date: today,
                seq: 1,
                new: &[],
                review: &[],
            },
        )
        .await
        .is_err(),
        "the same task of a day twice"
    );
    assert!(
        add_a_result(
            &pool,
            "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a33",
            task,
            7,
            cancel,
        )
        .await
        .is_err(),
        "the same attempt kept twice"
    );
}

#[tokio::test]
async fn the_learner_is_given_the_four_permissions() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;

    for code in seed::VOCAB_PERMISSIONS {
        let held: Vec<(String, i64)> = sqlx::query_as(
            "SELECT r.`code`, COUNT(*) FROM `sys_role_permission` rp
             JOIN `sys_role` r ON r.`id` = rp.`role_id`
             JOIN `sys_permission` p ON p.`id` = rp.`permission_id`
             WHERE p.`code` = ?
             GROUP BY r.`code`",
        )
        .bind(code)
        .fetch_all(&pool)
        .await
        .expect("who holds it");
        assert_eq!(held, vec![(seed::LEARNER_ROLE.to_owned(), 1)], "{code}");
    }

    // The folder, its two pages and its button: where each sits, and what it
    // is called.
    let folder: i64 = sqlx::query_scalar("SELECT `id` FROM `sys_permission` WHERE `code` = ?")
        .bind(seed::VOCAB_STUDY_VIEW)
        .fetch_one(&pool)
        .await
        .expect("the folder is seeded");
    let entries: Vec<KeptEntry> = sqlx::query_as(
        "SELECT `code`, `name`, `kind`, `path`, `icon`, `sort_order`, `parent_id`
         FROM `sys_permission` WHERE `code` LIKE 'vocab:%' ORDER BY `sort_order`",
    )
    .fetch_all(&pool)
    .await
    .expect("the entries of the menu");
    assert_eq!(
        entries,
        vec![
            (
                seed::VOCAB_DICTIONARY_VIEW.to_owned(),
                "词典库".to_owned(),
                "menu".to_owned(),
                "/vocab/dictionaries".to_owned(),
                "list".to_owned(),
                10,
                Some(folder)
            ),
            (
                seed::VOCAB_DICTIONARY_MANAGE.to_owned(),
                "新建和删除词典".to_owned(),
                "button".to_owned(),
                String::new(),
                String::new(),
                11,
                Some(folder)
            ),
            (
                seed::VOCAB_STATS_VIEW.to_owned(),
                "学习统计".to_owned(),
                "menu".to_owned(),
                "/vocab/stats".to_owned(),
                "chart".to_owned(),
                20,
                Some(folder)
            ),
            (
                seed::VOCAB_STUDY_VIEW.to_owned(),
                "单词学习".to_owned(),
                "menu".to_owned(),
                "/vocab".to_owned(),
                "book".to_owned(),
                200,
                None
            ),
        ]
    );
}

#[tokio::test]
async fn the_code_and_the_migration_name_the_same_permissions() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;

    let mut seeded: Vec<String> = sqlx::query_scalar(
        "SELECT `code` FROM `sys_permission` WHERE `code` LIKE 'vocab:%' ORDER BY `code`",
    )
    .fetch_all(&pool)
    .await
    .expect("the permissions of the module");
    let mut named: Vec<String> = seed::VOCAB_PERMISSIONS
        .iter()
        .map(|code| (*code).to_owned())
        .collect();
    seeded.sort();
    named.sort();
    assert_eq!(seeded, named, "the migration and the constants disagree");
}
