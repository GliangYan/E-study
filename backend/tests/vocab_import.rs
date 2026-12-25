//! Importing ECDICT into the sandbox: the pool of words, and the nine built-in
//! dictionaries that are made from it.
//!
//! The fixture is a dozen rows of ECDICT with its header and in its order of
//! columns. One test reads the real file instead, and runs only when
//! `ECDICT_FILE` names it. Not `ESTUDY_ECDICT_FILE`: the service refuses to start
//! over an `ESTUDY_*` variable it does not know, and the tests load that config.

#[allow(dead_code)]
mod common;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use common::{SANDBOX_LOCK, migrate_sandbox, reset_sandbox, sandbox_pool};
use estudy_backend::{vocab::catalog::BUILT_INS, vocab::import::import_file};
use sqlx::MySqlPool;

/// Rows of ECDICT: nine the import keeps, one that has a column too few and
/// one with no word in it. Ranks are ECDICT's `frq` and `bnc`.
const FIXTURE: &str = r##"word,phonetic,definition,translation,pos,collins,oxford,tag,bnc,frq,exchange,detail,audio
the,ðə,used before a noun,art. 这;那个,,,0,zk gk,1,1,,,
zoo,zu:,a place where animals are kept,n. 动物园,,,0,zk,3000,2500,,,
abandon,ə'bændən,to leave somebody,"vt. 放弃, 抛弃\nn. 放任",,,0,cet4 cet6,812,2345,p:abandoned/d:abandoned/i:abandoning/0:abandon,,
apple,'æpl,a round fruit,"n. 苹果\n[计] 苹果公司",,,0,,10,50,,,
cancel,'kænsəl,to stop a plan,"[计] 取消\nvt. 取消",,,1,,700,900,,,
xylophone,zaɪləfəʊn,a musical instrument,n. 木琴,,,0,xyz,5,5,,,
cabbage,kæbɪdʒ,a green vegetable,n. 卷心菜,,,0,zk cet4,0,0,,,
delay,dɪ'leɪ,to make late,"v. 推迟\nvt.vi. 耽搁",,,0,cet4 gk,,,p:delayed/1:delaying/f:x,,
dwarf,dwɔːf,very small,"a. 矮小的\nn. 矮子",,,1,cet6 gre,3000,4000,s:dwarves/,,
ear,ɪə,the part of the body one hears with,n. 耳朵,,,0,zk,50,1000,,,
  ferry  ,ˈferɪ,a boat that carries cars,n. 渡船,,,0,ielts gre,60,600,,,
gap,ɡæp,a space,n. 缺口,,,0,cet4,900,900,,
,x,nothing,n. 某物,,,0,cet4,1,1,,,
"##;

/// How every word of the fixture is looked up, kept or not.
const FIXTURE_WORDS: &[&str] = &[
    "the",
    "zoo",
    "abandon",
    "apple",
    "cancel",
    "xylophone",
    "cabbage",
    "delay",
    "dwarf",
    "ear",
    "ferry",
    "gap",
];

/// The same file after one cell of it changed.
const FIXTURE_LATER: &str = r##"word,phonetic,definition,translation,pos,collins,oxford,tag,bnc,frq,exchange,detail,audio
zoo,zuː,a place where animals are kept,n. 动物园,,,0,zk,3000,2500,,,
"##;

/// A CSV, but not ECDICT's.
const SOMETHING_ELSE: &str = "word,meaning\nzoo,动物园\n";

/// The sandbox, emptied and brought to the current schema.
async fn migrated() -> MySqlPool {
    let pool = sandbox_pool().await;
    reset_sandbox(&pool).await;
    migrate_sandbox(&pool).await;
    pool
}

/// A file of the test's own, removed with it.
struct File(PathBuf);

impl File {
    fn written(contents: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "estudy-ecdict-{}.csv",
            estudy_backend::shared::random::hex(8)
        ));
        std::fs::write(&path, contents).expect("write the fixture");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A word of the pool as a test reads it back.
#[derive(sqlx::FromRow)]
struct KeptWord {
    headword: String,
    lookup: String,
    meaning_json: serde_json::Value,
    definition: Option<String>,
    frequency_rank: Option<i32>,
    bnc_rank: Option<i32>,
    forms_json: Option<serde_json::Value>,
    exam_tags: String,
    source: String,
}

/// How many words the pool holds, and how many of them have a name of their
/// own: the two agree only while no name is kept twice.
async fn pool_size(pool: &MySqlPool) -> (i64, i64) {
    sqlx::query_as("SELECT COUNT(*), COUNT(DISTINCT `lookup`) FROM `biz_vocab_word`")
        .fetch_one(pool)
        .await
        .expect("the pool")
}

/// The words of a built-in dictionary, in the order they are studied.
async fn words_of(pool: &MySqlPool, key: &str) -> Vec<(i32, String)> {
    sqlx::query_as(
        "SELECT dw.`position`, w.`headword`
         FROM `biz_vocab_dictionary_word` dw
         JOIN `biz_vocab_dictionary` d ON d.`id` = dw.`dictionary_id`
         JOIN `biz_vocab_word` w ON w.`id` = dw.`word_id`
         WHERE d.`built_in_key` = ?
         ORDER BY dw.`position`",
    )
    .bind(key)
    .fetch_all(pool)
    .await
    .expect("the words of the dictionary")
}

/// The nine built-in dictionaries by tag: their numbers and their counts.
async fn dictionaries(pool: &MySqlPool) -> HashMap<String, (i64, i32)> {
    sqlx::query_as::<_, (String, i64, i32)>(
        "SELECT `built_in_key`, `id`, `word_count` FROM `biz_vocab_dictionary`
         WHERE `built_in_key` IS NOT NULL",
    )
    .fetch_all(pool)
    .await
    .expect("the built-in dictionaries")
    .into_iter()
    .map(|(key, id, count)| (key, (id, count)))
    .collect()
}

#[tokio::test]
async fn the_file_becomes_the_pool_and_the_dictionaries() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let file = File::written(FIXTURE);

    let summary = import_file(&pool, file.path()).await.expect("the import");

    assert_eq!((summary.words, summary.skipped), (9, 2));
    assert_eq!(
        summary.per_dictionary,
        vec![
            ("中考词汇".to_owned(), 4),
            ("高考词汇".to_owned(), 2),
            ("大学英语四级".to_owned(), 3),
            ("大学英语六级".to_owned(), 2),
            ("考研英语".to_owned(), 0),
            ("托福词汇".to_owned(), 0),
            ("雅思词汇".to_owned(), 1),
            ("GRE 词汇".to_owned(), 2),
            ("牛津 3000 核心词".to_owned(), 2),
        ]
    );
    assert_eq!(pool_size(&pool).await, (9, 9));

    let abandon = sqlx::query_as::<_, KeptWord>(
        "SELECT `headword`, `lookup`, `meaning_json`, `definition`, `frequency_rank`, `bnc_rank`,
                `forms_json`, `exam_tags`, `source`
         FROM `biz_vocab_word` WHERE `lookup` = 'abandon'",
    )
    .fetch_one(&pool)
    .await
    .expect("the word");
    assert_eq!(abandon.headword, "abandon");
    assert_eq!(abandon.lookup, "abandon");
    assert_eq!(
        abandon.meaning_json,
        serde_json::json!([
            {"pos": "vt.", "zh": "放弃, 抛弃"},
            {"pos": "n.", "zh": "放任"}
        ])
    );
    assert_eq!(abandon.definition.as_deref(), Some("to leave somebody"));
    assert_eq!(
        (abandon.frequency_rank, abandon.bnc_rank),
        (Some(2345), Some(812))
    );
    assert_eq!(
        abandon.forms_json,
        Some(serde_json::json!([
            {"kind": "p", "word": "abandoned"},
            {"kind": "d", "word": "abandoned"},
            {"kind": "i", "word": "abandoning"},
            {"kind": "0", "word": "abandon"}
        ]))
    );
    assert_eq!(
        (abandon.exam_tags.as_str(), abandon.source.as_str()),
        ("cet4 cet6", "ecdict")
    );

    // A word around its spaces; a rank of 0 is no rank; a shape this build
    // cannot name is not kept.
    let ferry: (String, String, String, String) = sqlx::query_as(
        "SELECT `headword`, `lookup`, `phonetic`, `exam_tags` FROM `biz_vocab_word`
         WHERE `lookup` = 'ferry'",
    )
    .fetch_one(&pool)
    .await
    .expect("the word");
    assert_eq!(
        ferry,
        (
            "ferry".to_owned(),
            "ferry".to_owned(),
            "ˈferɪ".to_owned(),
            "ielts gre".to_owned()
        )
    );
    let ranks: (Option<i32>, Option<i32>, Option<serde_json::Value>) = sqlx::query_as(
        "SELECT `frequency_rank`, `bnc_rank`, `forms_json` FROM `biz_vocab_word`
         WHERE `lookup` = 'delay'",
    )
    .fetch_one(&pool)
    .await
    .expect("the word");
    assert_eq!(
        ranks,
        (
            None,
            None,
            Some(serde_json::json!([{"kind": "p", "word": "delayed"}]))
        )
    );

    // Every built-in dictionary is there, is nobody's own, and says how many
    // words it holds.
    let dictionaries = dictionaries(&pool).await;
    assert_eq!(dictionaries.len(), 9);
    for (key, count) in [
        ("zk", 4),
        ("gk", 2),
        ("cet4", 3),
        ("cet6", 2),
        ("ky", 0),
        ("toefl", 0),
        ("ielts", 1),
        ("gre", 2),
        ("oxford", 2),
    ] {
        assert_eq!(dictionaries[key].1, count, "{key}");
    }
    let owned: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `built_in_key` IS NOT NULL
          AND (`owner_user_id` IS NOT NULL OR `deleted_at` IS NOT NULL)",
    )
    .fetch_one(&pool)
    .await
    .expect("owned");
    assert_eq!(owned, 0);
}

#[tokio::test]
async fn a_dictionary_lists_its_words_by_frequency() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let file = File::written(FIXTURE);
    import_file(&pool, file.path()).await.expect("the import");

    // The common ones first by `frq`; the ones with no rank after them.
    assert_eq!(
        words_of(&pool, "zk").await,
        vec![
            (1, "the".to_owned()),
            (2, "ear".to_owned()),
            (3, "zoo".to_owned()),
            (4, "cabbage".to_owned()),
        ]
    );
    // Of two without a rank, the one ECDICT ranks by `bnc` comes first; two
    // it ranks not at all go by the word.
    assert_eq!(
        words_of(&pool, "cet4").await,
        vec![
            (1, "abandon".to_owned()),
            (2, "cabbage".to_owned()),
            (3, "delay".to_owned()),
        ]
    );
    assert_eq!(
        words_of(&pool, "gre").await,
        vec![(1, "ferry".to_owned()), (2, "dwarf".to_owned())]
    );
    // A word sits in every dictionary whose tag it carries.
    let places: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_dictionary_word` dw
         JOIN `biz_vocab_word` w ON w.`id` = dw.`word_id` WHERE w.`lookup` = 'dwarf'",
    )
    .fetch_one(&pool)
    .await
    .expect("the places of a word");
    assert_eq!(places, 3);
}

#[tokio::test]
async fn importing_twice_changes_nothing() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let file = File::written(FIXTURE);

    let first = import_file(&pool, file.path())
        .await
        .expect("the first import");
    let zoo_then: i64 =
        sqlx::query_scalar("SELECT `id` FROM `biz_vocab_word` WHERE `lookup` = 'zoo'")
            .fetch_one(&pool)
            .await
            .expect("the word");
    let placed_then: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_dictionary_word`")
        .fetch_one(&pool)
        .await
        .expect("the placed words");
    let dictionaries_then = dictionaries(&pool).await;

    let second = import_file(&pool, file.path())
        .await
        .expect("the second import");

    assert_eq!((second.words, second.skipped), (first.words, first.skipped));
    assert_eq!(second.per_dictionary, first.per_dictionary);
    assert_eq!(pool_size(&pool).await, (9, 9));
    let zoo_now: i64 =
        sqlx::query_scalar("SELECT `id` FROM `biz_vocab_word` WHERE `lookup` = 'zoo'")
            .fetch_one(&pool)
            .await
            .expect("the word");
    assert_eq!(zoo_now, zoo_then, "a word keeps its number");
    let placed_now: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_dictionary_word`")
        .fetch_one(&pool)
        .await
        .expect("the placed words");
    assert_eq!(
        placed_now, placed_then,
        "a dictionary's list is replaced, not added to"
    );
    assert_eq!(dictionaries(&pool).await, dictionaries_then);
}

#[tokio::test]
async fn importing_again_brought_up_to_date_what_the_file_says_and_nothing_else() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let first = File::written(FIXTURE);
    import_file(&pool, first.path())
        .await
        .expect("the first import");
    // What the model wrote for a word, and how often it was asked.
    sqlx::query(
        "UPDATE `biz_vocab_word`
         SET `sentence_en` = 'We saw a lion at the zoo.', `sentence_zh` = '我们在动物园看到了一头狮子。',
             `sentence_model` = 'some-model', `sentence_prompt_version` = 1, `detail_attempts` = 2,
             `detail_error` = 'once it failed'
         WHERE `lookup` = 'zoo'",
    )
    .execute(&pool)
    .await
    .expect("what was written for the word");

    let later = File::written(FIXTURE_LATER);
    let summary = import_file(&pool, later.path())
        .await
        .expect("the second import");

    assert_eq!(summary.words, 1);
    let zoo: (
        String,
        Option<String>,
        String,
        Option<i32>,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT `phonetic`, `sentence_en`, `detail_error`, `detail_attempts`, `source`, `sentence_zh`
         FROM `biz_vocab_word` WHERE `lookup` = 'zoo'",
    )
    .fetch_one(&pool)
    .await
    .expect("the word");
    assert_eq!(zoo.0, "zuː", "the cell that changed");
    assert_eq!(zoo.1.as_deref(), Some("We saw a lion at the zoo."));
    assert_eq!(zoo.5, "我们在动物园看到了一头狮子。");
    assert_eq!(zoo.2, "once it failed");
    assert_eq!(zoo.3, Some(2));
    assert_eq!(zoo.4, "ecdict");
}

#[tokio::test]
async fn a_word_that_was_already_in_the_pool_keeps_its_number() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    // Two words a user's own list brought in before anybody imported: one of
    // them is in ECDICT after all, the other is not.
    let zoo_then = insert_custom_word(&pool, "zoo").await;
    let apple_then = insert_custom_word(&pool, "apple").await;
    let file = File::written(FIXTURE);

    let summary = import_file(&pool, file.path()).await.expect("the import");

    assert_eq!(summary.words, 9);
    assert_eq!(pool_size(&pool).await, (10, 10), "no second row for a word");
    let zoo: (i64, String, serde_json::Value) = sqlx::query_as(
        "SELECT `id`, `source`, `meaning_json` FROM `biz_vocab_word` WHERE `lookup` = 'zoo'",
    )
    .fetch_one(&pool)
    .await
    .expect("the word");
    assert_eq!(zoo.0, zoo_then);
    assert_eq!(zoo.1, "ecdict", "taken to be ECDICT's from now on");
    assert_eq!(zoo.2, serde_json::json!([{"pos": "n.", "zh": "动物园"}]));
    let apple: (i64, String, serde_json::Value) = sqlx::query_as(
        "SELECT `id`, `source`, `meaning_json` FROM `biz_vocab_word` WHERE `lookup` = 'apple'",
    )
    .fetch_one(&pool)
    .await
    .expect("the word");
    assert_eq!(
        apple,
        (apple_then, "custom".to_owned(), serde_json::json!([]))
    );
}

async fn insert_custom_word(pool: &MySqlPool, lookup: &str) -> i64 {
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_word` (`headword`, `lookup`, `meaning_json`, `source`)
         VALUES (?, ?, '[]', 'custom')",
    )
    .bind(lookup)
    .bind(lookup)
    .execute(pool)
    .await
    .expect("a custom word");
    i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64")
}

#[tokio::test]
async fn a_file_that_is_not_ecdict_changes_nothing() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;

    let other = File::written(SOMETHING_ELSE);
    let error = import_file(&pool, other.path())
        .await
        .expect_err("not ECDICT's columns");
    assert!(
        error.to_string().contains("表头里没有 phonetic 这一列"),
        "{error:#}"
    );
    let missing = import_file(&pool, Path::new("/nowhere/at/all/ecdict.csv")).await;
    assert!(missing.is_err(), "a file that is not there");
    assert_eq!(pool_size(&pool).await, (0, 0));
    let dictionaries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_dictionary`")
        .fetch_one(&pool)
        .await
        .expect("dictionaries");
    assert_eq!(dictionaries, 0);
}

/// Run `statement`, which ends in `IN (`, with `values` inside the brackets.
async fn over(db: &MySqlPool, statement: &str, values: &[&str]) {
    let mut query = sqlx::QueryBuilder::<sqlx::MySql>::new(statement);
    let mut listed = query.separated(", ");
    for value in values {
        listed.push_bind(*value);
    }
    listed.push_unseparated(")");
    query
        .build()
        .execute(db)
        .await
        .expect("the statement over what was named");
}

/// How many rows a count finds among the nine dictionaries, which the import
/// makes and names by their tags. `counting` ends in `IN (`.
async fn among_the_nine(db: &MySqlPool, counting: &str) -> i64 {
    let keys: Vec<&str> = BUILT_INS.iter().map(|built_in| built_in.key).collect();
    let mut query = sqlx::QueryBuilder::<sqlx::MySql>::new(counting);
    let mut listed = query.separated(", ");
    for key in &keys {
        listed.push_bind(*key);
    }
    listed.push_unseparated(")");
    query
        .build_query_scalar()
        .fetch_one(db)
        .await
        .expect("counted among the nine")
}

/// The command the way `make import-ecdict` runs it: the built binary with
/// the account that can only read and write rows, pointed at a database by
/// name.
///
/// It runs on the database every other test uses, so it counts only what it
/// wrote itself — the nine dictionaries, and the words of its file — and
/// takes only that away again. Whatever else is in there is left as it was
/// found, as a command would leave it.
#[tokio::test]
async fn the_command_imports_into_the_database_it_is_named() {
    common::init_tracing();
    let state = common::business_state().await;
    let file = File::written(FIXTURE);
    // What somebody else left in the database: a dictionary no import makes,
    // with a word of its own. None of it is the command's to count or to take
    // away.
    let stray = format!("stray{}", estudy_backend::shared::random::hex(6));
    let stray_word = sqlx::query(
        "INSERT INTO `biz_vocab_word` (`headword`, `lookup`, `meaning_json`, `source`)
         VALUES (?, ?, '[]', 'ecdict')",
    )
    .bind(&stray)
    .bind(&stray)
    .execute(&state.db)
    .await
    .expect("a word no import brought")
    .last_insert_id();
    let stray_key = format!("t{}", estudy_backend::shared::random::hex(6));
    let stray_dictionary = sqlx::query(
        "INSERT INTO `biz_vocab_dictionary` (`public_id`, `name`, `built_in_key`, `word_count`)
         VALUES (?, 'a test''s own', ?, 1)",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(&stray_key)
    .execute(&state.db)
    .await
    .expect("a dictionary no import makes")
    .last_insert_id();
    sqlx::query(
        "INSERT INTO `biz_vocab_dictionary_word` (`dictionary_id`, `word_id`, `position`)
         VALUES (?, ?, 1)",
    )
    .bind(stray_dictionary)
    .bind(stray_word)
    .execute(&state.db)
    .await
    .expect("the word in it");

    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_estudy-backend"))
        .arg("import-ecdict")
        .arg("--file")
        .arg(file.path())
        .args(["--database", "estudy_test"])
        .output()
        .await
        .expect("run the command");

    // Read what it wrote before taking it away again, whatever the output says.
    let in_the_nine = "JOIN `biz_vocab_dictionary` d ON d.`id` = w.`dictionary_id`
         WHERE d.`built_in_key` IN (";
    let written = (
        among_the_nine(
            &state.db,
            "SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `built_in_key` IN (",
        )
        .await,
        among_the_nine(
            &state.db,
            &format!("SELECT COUNT(*) FROM `biz_vocab_dictionary_word` w {in_the_nine}"),
        )
        .await,
        among_the_nine(
            &state.db,
            &format!("SELECT COUNT(DISTINCT w.`word_id`) FROM `biz_vocab_dictionary_word` w {in_the_nine}"),
        )
        .await,
    );
    let keys: Vec<&str> = BUILT_INS.iter().map(|built_in| built_in.key).collect();
    for statement in [
        format!("DELETE w FROM `biz_vocab_dictionary_word` w {in_the_nine}"),
        "DELETE FROM `biz_vocab_dictionary` WHERE `built_in_key` IN (".to_owned(),
    ] {
        over(&state.db, &statement, &keys).await;
    }
    over(
        &state.db,
        "DELETE FROM `biz_vocab_word` WHERE `source` = 'ecdict' AND `lookup` IN (",
        FIXTURE_WORDS,
    )
    .await;

    // What the command did not write is as it was found.
    let left: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `id` = ?),
                (SELECT COUNT(*) FROM `biz_vocab_dictionary_word` WHERE `dictionary_id` = ?),
                (SELECT COUNT(*) FROM `biz_vocab_word` WHERE `id` = ?)",
    )
    .bind(stray_dictionary)
    .bind(stray_dictionary)
    .bind(stray_word)
    .fetch_one(&state.db)
    .await
    .expect("what was left there");
    for (statement, id) in [
        (
            "DELETE FROM `biz_vocab_dictionary_word` WHERE `dictionary_id` = ?",
            stray_dictionary,
        ),
        (
            "DELETE FROM `biz_vocab_dictionary` WHERE `id` = ?",
            stray_dictionary,
        ),
        ("DELETE FROM `biz_vocab_word` WHERE `id` = ?", stray_word),
    ] {
        sqlx::query(statement)
            .bind(id)
            .execute(&state.db)
            .await
            .expect("take the stray rows away");
    }
    assert_eq!(
        left,
        (1, 1, 1),
        "what the command did not write is left alone"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "the command failed\nstdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.contains("词库：导入 9 个词，跳过 2 行"), "{stdout}");
    assert!(stdout.contains("中考词汇：4 个词"), "{stdout}");
    // Nine dictionaries, 4 + 2 + 3 + 2 + 1 + 2 + 2 places in them, and nine
    // distinct words.
    assert_eq!(written, (9, 16, 9));
}

/// Run with `ECDICT_FILE=<path to ecdict.csv> cargo test --test vocab_import`.
#[tokio::test]
async fn the_totals_match_the_real_file() {
    let Some(path) = std::env::var_os("ECDICT_FILE") else {
        // E.g. "skipped" in the output of the run; nothing to read.
        eprintln!("ECDICT_FILE is not set: the real file is not read");
        return;
    };
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;

    let summary = import_file(&pool, Path::new(&path))
        .await
        .expect("the import");

    assert_eq!(summary.skipped, 0);
    // Counted on the file of 2026-12-11 (design 4.1).
    assert_eq!(summary.words, 15_279);
    assert_eq!(
        summary.per_dictionary,
        vec![
            ("中考词汇".to_owned(), 1603),
            ("高考词汇".to_owned(), 3677),
            ("大学英语四级".to_owned(), 3849),
            ("大学英语六级".to_owned(), 5407),
            ("考研英语".to_owned(), 4801),
            ("托福词汇".to_owned(), 6974),
            ("雅思词汇".to_owned(), 5040),
            ("GRE 词汇".to_owned(), 7504),
            ("牛津 3000 核心词".to_owned(), 3461),
        ]
    );
    assert_eq!(pool_size(&pool).await, (15_279, 15_279));
}
