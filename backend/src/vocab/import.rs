//! ECDICT: one row of its CSV, and how a whole file becomes the pool of words.
//!
//! ECDICT (`skywind3000/ECDICT`, MIT) is a CSV of 770,000 English words with
//! Chinese meanings. Only the rows that carry one of the nine exam tags are
//! imported, and those rows build the nine built-in dictionaries. Importing
//! again over the same file changes nothing: a word is kept by its `lookup`,
//! a dictionary by its tag, and a dictionary's list of words is built anew.

use std::{cmp::Ordering, collections::HashSet, path::Path};

use anyhow::Context;
use sqlx::{MySql, MySqlPool, QueryBuilder, Transaction};

use crate::vocab::{
    catalog::{BUILT_INS, BuiltIn, OXFORD},
    words::{Form, ImportedWord, Meaning, upsert_words},
};

/// The letters ECDICT uses for the shapes of a word that this build can name:
/// past tense, past participle, -ing, third person, comparative, superlative,
/// plural, and the lemma.
const FORM_KINDS: &[&str] = &["p", "d", "i", "3", "r", "t", "s", "0"];

/// One row of the CSV, as text, before anything is made of it.
pub struct RawWord<'a> {
    pub headword: &'a str,
    pub phonetic: &'a str,
    pub definition: &'a str,
    pub translation: &'a str,
    pub frq: &'a str,
    pub bnc: &'a str,
    pub exchange: &'a str,
    pub tags: &'a str,
    pub oxford: &'a str,
}

/// A word of the pool with what puts it in its place in a dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedWord {
    pub id: i64,
    pub headword: String,
    pub frequency_rank: Option<i32>,
    pub bnc_rank: Option<i32>,
}

/// A word of the pool as the built-in dictionaries are rebuilt from it.
#[derive(sqlx::FromRow)]
struct PoolWord {
    id: i64,
    lookup: String,
    headword: String,
    frequency_rank: Option<i32>,
    bnc_rank: Option<i32>,
    exam_tags: String,
}

/// The senses of a word, from the `translation` column.
///
/// Between two senses the column usually has not a newline but a backslash
/// and an `n` (and once a backslash and `rn`): those become newlines first.
/// A sense that starts with a part of speech is split into the two; one that
/// starts with a domain marker in brackets (`[经] 委付`) keeps the marker as
/// part of what it means.
pub fn parse_meaning(translation: &str) -> Vec<Meaning> {
    translation
        .replace("\\r\\n", "\n")
        .replace("\\n", "\n")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (pos, zh) = match line.chars().next() {
                Some('[') => ("", line),
                _ => match line.split_once(' ') {
                    Some((head, rest)) if looks_like_a_pos(head) => (head, rest.trim()),
                    _ => ("", line),
                },
            };
            Meaning {
                pos: pos.to_owned(),
                zh: zh.to_owned(),
            }
        })
        .collect()
}

/// Whether `word` is written the way a part of speech is: letters joined by
/// dots, ending in a dot (`vt.`, `vt.vi.`, `interj.`). By its shape and not
/// from a list, because ECDICT has shapes no list of ours has seen.
fn looks_like_a_pos(word: &str) -> bool {
    word.strip_suffix('.').is_some_and(|body| {
        !body.is_empty()
            && body
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphabetic()))
    })
}

/// The other shapes of a word, from the `exchange` column (`p:did/i:doing`).
/// A shape of a kind this build cannot name is left out.
pub fn parse_forms(exchange: &str) -> Vec<Form> {
    exchange
        .split('/')
        .filter_map(|item| {
            let (kind, word) = item.split_once(':')?;
            FORM_KINDS
                .contains(&kind)
                .then(|| Form {
                    kind: kind.to_owned(),
                    word: word.trim().to_owned(),
                })
                .filter(|form| !form.word.is_empty())
        })
        .collect()
}

/// The tags of a row that name a built-in dictionary, in the order of the
/// catalogue; `None` when the row belongs to none of them.
pub fn exam_tags_of(tag: &str, oxford: &str) -> Option<String> {
    let given: Vec<&str> = tag.split_whitespace().collect();
    let kept: Vec<&str> = BUILT_INS
        .iter()
        .map(|built_in| built_in.key)
        .filter(|key| (*key == OXFORD && oxford.trim() == "1") || given.contains(key))
        .collect();
    (!kept.is_empty()).then(|| kept.join(" "))
}

/// Whether the row is one of the words this import keeps.
pub fn is_wanted(tag: &str, oxford: &str) -> bool {
    exam_tags_of(tag, oxford).is_some()
}

/// The word a row stands for; `None` when it names no word or belongs to no
/// built-in dictionary.
pub fn to_word(raw: &RawWord<'_>) -> Option<ImportedWord> {
    let headword = raw.headword.trim();
    if headword.is_empty() {
        return None;
    }
    Some(ImportedWord {
        headword: headword.to_owned(),
        lookup: headword.to_lowercase(),
        phonetic: raw.phonetic.trim().to_owned(),
        meaning: parse_meaning(raw.translation),
        definition: kept_text(raw.definition),
        frequency_rank: rank(raw.frq),
        bnc_rank: rank(raw.bnc),
        forms: parse_forms(raw.exchange),
        exam_tags: exam_tags_of(raw.tags, raw.oxford)?,
    })
}

/// 0 is how ECDICT says that a word has no rank, and so is anything that is
/// not a number: one bad cell does not fail the whole import.
fn rank(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok().filter(|rank| *rank > 0)
}

fn kept_text(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The order a dictionary studies its words in: the common ones first (by
/// ECDICT's `frq`, then its `bnc`), those with no rank after them by the same
/// two, and ties by the word itself.
pub fn placed_before(a: &PlacedWord, b: &PlacedWord) -> Ordering {
    a.frequency_rank
        .unwrap_or(i32::MAX)
        .cmp(&b.frequency_rank.unwrap_or(i32::MAX))
        .then_with(|| {
            a.bnc_rank
                .unwrap_or(i32::MAX)
                .cmp(&b.bnc_rank.unwrap_or(i32::MAX))
        })
        .then_with(|| a.headword.to_lowercase().cmp(&b.headword.to_lowercase()))
}

/// How many rows are written in one statement.
const BATCH: usize = 500;

/// What an import wrote.
#[derive(Debug)]
pub struct ImportSummary {
    /// The words kept from the file.
    pub words: u64,
    /// Rows that could not be read: not as many columns as the header says,
    /// or no word in them.
    pub skipped: u64,
    /// Each built-in dictionary, in the order of the catalogue, with the
    /// number of words it holds now.
    pub per_dictionary: Vec<(String, u64)>,
}

/// Read an ECDICT `ecdict.csv` into the pool and build the nine built-in
/// dictionaries from what it brought.
///
/// A dictionary ends up holding exactly the words of the file that carry its
/// tag: its list is built anew, so a word the file no longer has leaves it.
/// A word already in the pool keeps its number.
pub async fn import_file(pool: &MySqlPool, path: &Path) -> anyhow::Result<ImportSummary> {
    let mut reader = csv::ReaderBuilder::new()
        // A row with another number of columns comes back to be skipped and
        // counted, instead of ending the import.
        .flexible(true)
        .from_path(path)
        .with_context(|| format!("打不开词库文件 {}", path.display()))?;
    let headers = reader.headers().context("读不到词库文件的表头")?.clone();
    let at = |name: &str| -> anyhow::Result<usize> {
        headers
            .iter()
            .position(|header| header.trim_start_matches('\u{feff}') == name)
            .with_context(|| format!("这不是 ECDICT 的文件：表头里没有 {name} 这一列"))
    };
    let word = at("word")?;
    let phonetic = at("phonetic")?;
    let definition = at("definition")?;
    let translation = at("translation")?;
    let frq = at("frq")?;
    let bnc = at("bnc")?;
    let exchange = at("exchange")?;
    let tag = at("tag")?;
    let oxford = at("oxford")?;

    let mut batch: Vec<ImportedWord> = Vec::with_capacity(BATCH);
    let mut imported = HashSet::new();
    let (mut words, mut skipped) = (0u64, 0u64);
    // Line 1 is the header.
    for (index, read) in reader.records().enumerate() {
        let line = index + 2;
        let record = read.with_context(|| format!("词库文件第 {line} 行读不出来"))?;
        if record.len() != headers.len() {
            skipped += 1;
            continue;
        }
        let field = |at: usize| record.get(at).unwrap_or_default();
        let raw = RawWord {
            headword: field(word),
            phonetic: field(phonetic),
            definition: field(definition),
            translation: field(translation),
            frq: field(frq),
            bnc: field(bnc),
            exchange: field(exchange),
            tags: field(tag),
            oxford: field(oxford),
        };
        if raw.headword.trim().is_empty() {
            skipped += 1;
            continue;
        }
        // Most of the file carries no tag of ours: those rows are left
        // alone, and are not broken.
        let Some(word) = to_word(&raw) else {
            continue;
        };
        imported.insert(word.lookup.clone());
        batch.push(word);
        if batch.len() == BATCH {
            words += upsert_words(pool, &batch).await?;
            batch.clear();
        }
    }
    words += upsert_words(pool, &batch).await?;

    let per_dictionary = rebuild_dictionaries(pool, &imported).await?;
    Ok(ImportSummary {
        words,
        skipped,
        per_dictionary,
    })
}

/// Build the list of words of every built-in dictionary out of the words this
/// import brought, each in one transaction in place of its last list.
async fn rebuild_dictionaries(
    pool: &MySqlPool,
    imported: &HashSet<String>,
) -> anyhow::Result<Vec<(String, u64)>> {
    let rows: Vec<PoolWord> = sqlx::query_as(
        "SELECT `id`, `lookup`, `headword`, `frequency_rank`, `bnc_rank`, `exam_tags`
         FROM `biz_vocab_word` WHERE `source` = 'ecdict'",
    )
    .fetch_all(pool)
    .await
    .context("读取词库失败")?;
    let mut in_dictionary: Vec<Vec<PlacedWord>> = BUILT_INS.iter().map(|_| Vec::new()).collect();
    for word in rows {
        if !imported.contains(&word.lookup) {
            continue;
        }
        for (at, built_in) in BUILT_INS.iter().enumerate() {
            if word
                .exam_tags
                .split_whitespace()
                .any(|tag| tag == built_in.key)
            {
                in_dictionary[at].push(PlacedWord {
                    id: word.id,
                    headword: word.headword.clone(),
                    frequency_rank: word.frequency_rank,
                    bnc_rank: word.bnc_rank,
                });
            }
        }
    }

    let mut summary = Vec::with_capacity(BUILT_INS.len());
    for (mut words, built_in) in in_dictionary.into_iter().zip(BUILT_INS) {
        let count = refill(pool, built_in, &mut words).await?;
        summary.push((built_in.name.to_owned(), count));
    }
    Ok(summary)
}

/// Put the words of one built-in dictionary in it, in the order they are
/// studied, in place of its last list. The dictionary is made when this is
/// the first import.
async fn refill(
    pool: &MySqlPool,
    built_in: &BuiltIn,
    words: &mut [PlacedWord],
) -> anyhow::Result<u64> {
    words.sort_by(placed_before);
    let mut tx = pool.begin().await.context("开始写入词典失败")?;
    let dictionary = find_or_create(&mut tx, built_in).await?;
    sqlx::query("DELETE FROM `biz_vocab_dictionary_word` WHERE `dictionary_id` = ?")
        .bind(dictionary)
        .execute(&mut *tx)
        .await
        .context("清掉词典原来的词单失败")?;
    let count =
        i32::try_from(words.len()).expect("a dictionary holds fewer words than an int holds");
    sqlx::query(
        "UPDATE `biz_vocab_dictionary` SET `word_count` = ?, `updated_at` = CURRENT_TIMESTAMP(3)
         WHERE `id` = ?",
    )
    .bind(count)
    .bind(dictionary)
    .execute(&mut *tx)
    .await
    .context("写下词典的词数失败")?;
    for (at, chunk) in words.chunks(BATCH).enumerate() {
        let mut rows = QueryBuilder::<MySql>::new(
            "INSERT INTO `biz_vocab_dictionary_word` (`dictionary_id`, `word_id`, `position`)",
        );
        rows.push_values(chunk.iter().enumerate(), |mut row, (index, word)| {
            let position = i32::try_from(at * BATCH + index + 1)
                .expect("a dictionary holds fewer words than an int holds");
            row.push_bind(dictionary)
                .push_bind(word.id)
                .push_bind(position);
        });
        rows.build()
            .execute(&mut *tx)
            .await
            .context("写下词典的词单失败")?;
    }
    tx.commit().await.context("写入词典失败")?;
    Ok(u64::try_from(words.len()).expect("a dictionary fits in a u64"))
}

/// The number of a built-in dictionary, making the dictionary if there is
/// none for its tag yet.
async fn find_or_create(
    tx: &mut Transaction<'_, MySql>,
    built_in: &BuiltIn,
) -> anyhow::Result<i64> {
    let known: Option<(i64,)> =
        sqlx::query_as("SELECT `id` FROM `biz_vocab_dictionary` WHERE `built_in_key` = ?")
            .bind(built_in.key)
            .fetch_optional(&mut **tx)
            .await
            .context("查找内置词典失败")?;
    if let Some((id,)) = known {
        return Ok(id);
    }
    let made = sqlx::query(
        "INSERT INTO `biz_vocab_dictionary`
            (`public_id`, `name`, `description`, `category`, `built_in_key`)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(built_in.name)
    .bind(built_in.description)
    .bind(built_in.category)
    .bind(built_in.key)
    .execute(&mut **tx)
    .await
    .context("建出内置词典失败")?;
    Ok(i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meaning(pos: &str, zh: &str) -> Meaning {
        Meaning {
            pos: pos.to_owned(),
            zh: zh.to_owned(),
        }
    }

    fn form(kind: &str, word: &str) -> Form {
        Form {
            kind: kind.to_owned(),
            word: word.to_owned(),
        }
    }

    fn placed(headword: &str, frequency_rank: Option<i32>, bnc_rank: Option<i32>) -> PlacedWord {
        PlacedWord {
            id: 0,
            headword: headword.to_owned(),
            frequency_rank,
            bnc_rank,
        }
    }

    #[test]
    fn a_meaning_is_split_into_part_of_speech_and_chinese() {
        // Between two senses there is usually not a newline but these two
        // characters.
        assert_eq!(
            parse_meaning(r"vt. 放弃, 抛弃\nn. 放任"),
            vec![meaning("vt.", "放弃, 抛弃"), meaning("n.", "放任")]
        );
        // And once the two characters "backslash r backslash n".
        assert_eq!(
            parse_meaning(r"n. 取消\r\nvt. 取消"),
            vec![meaning("n.", "取消"), meaning("vt.", "取消")]
        );
        // A newline of its own counts too, and empty lines are nothing.
        assert_eq!(
            parse_meaning("n. 取消\n\n  vt. 取消  \n"),
            vec![meaning("n.", "取消"), meaning("vt.", "取消")]
        );
        assert!(parse_meaning("  \n ").is_empty());
        assert!(parse_meaning("").is_empty());
    }

    #[test]
    fn a_domain_marker_stays_with_its_meaning() {
        assert_eq!(parse_meaning("[经] 委付"), vec![meaning("", "[经] 委付")]);
        // A marker that is not at the start of the sense is left alone too.
        assert_eq!(
            parse_meaning("n. [计] 取消"),
            vec![meaning("n.", "[计] 取消")]
        );
    }

    #[test]
    fn a_line_without_a_part_of_speech_is_kept() {
        assert_eq!(
            parse_meaning("一点儿；有一点儿"),
            vec![meaning("", "一点儿；有一点儿")]
        );
        // The sense of an abbreviation that does not start with one.
        assert_eq!(
            parse_meaning("be的单数第一人称"),
            vec![meaning("", "be的单数第一人称")]
        );
    }

    #[test]
    fn a_part_of_speech_is_known_by_its_shape() {
        // Two at once, and one on no list: a word of letters and dots that
        // ends in a dot, followed by a space.
        for pos in ["vt.vi.", "interj.", "pref.", "int."] {
            assert_eq!(parse_meaning(&format!("{pos} 某个意思"))[0].pos, pos);
        }
        // An English word that merely ends in a dot is not a part of speech
        // when nothing follows it, nor when it is made of more than letters
        // and dots.
        assert_eq!(parse_meaning("St."), vec![meaning("", "St.")]);
        assert_eq!(parse_meaning("3rd party"), vec![meaning("", "3rd party")]);
    }

    #[test]
    fn only_the_nine_tags_are_kept() {
        assert_eq!(exam_tags_of("zk cet4 xyz", "0").as_deref(), Some("zk cet4"));
        assert_eq!(exam_tags_of("", "1").as_deref(), Some("oxford"));
        // Always in the order of the catalogue, however the row lists them.
        assert_eq!(
            exam_tags_of("ielts cet4 zk", "1").as_deref(),
            Some("zk cet4 ielts oxford")
        );
        assert_eq!(exam_tags_of("xyz", "0"), None);
        assert_eq!(exam_tags_of("gre toefl", "").as_deref(), Some("toefl gre"));
        // Said twice: kept once.
        assert_eq!(exam_tags_of("zk zk", "1").as_deref(), Some("zk oxford"));
    }

    #[test]
    fn word_forms_are_split() {
        assert_eq!(
            parse_forms("p:abandoned/d:abandoned/i:abandoning/0:abandon"),
            vec![
                form("p", "abandoned"),
                form("d", "abandoned"),
                form("i", "abandoning"),
                form("0", "abandon"),
            ]
        );
        // A shape this build cannot name is left out, and a stray item too.
        assert_eq!(parse_forms("p:did/1:doe/f:x//x/s:"), vec![form("p", "did")]);
        assert!(parse_forms("").is_empty());
    }

    #[test]
    fn a_word_nobody_tagged_is_not_wanted() {
        assert!(!is_wanted("", "0"));
        assert!(!is_wanted("xyz", ""));
        assert!(is_wanted("cet6", "0"));
        assert!(is_wanted("", "1"));
    }

    fn a_row(headword: &str) -> RawWord<'_> {
        RawWord {
            headword,
            phonetic: "'kænsəl",
            definition: "to say that a planned thing will not happen",
            translation: r"vt. 取消\nn. 取消",
            frq: "2345",
            bnc: "812",
            exchange: "p:canceled/d:canceled/i:canceling/0:cancel",
            tags: "cet4 cet6",
            oxford: "1",
        }
    }

    #[test]
    fn a_row_becomes_a_word() {
        let word = to_word(&a_row("  Cancel ")).expect("a word");
        assert_eq!(word.headword, "Cancel");
        assert_eq!(word.lookup, "cancel");
        assert_eq!(word.phonetic, "'kænsəl");
        assert_eq!(
            word.meaning,
            vec![meaning("vt.", "取消"), meaning("n.", "取消")]
        );
        assert_eq!(
            word.definition.as_deref(),
            Some("to say that a planned thing will not happen")
        );
        assert_eq!(word.frequency_rank, Some(2345));
        assert_eq!(word.bnc_rank, Some(812));
        assert_eq!(word.forms[0], form("p", "canceled"));
        assert_eq!(word.exam_tags, "cet4 cet6 oxford");
    }

    #[test]
    fn what_a_row_leaves_out_is_none_or_empty() {
        let word = to_word(&RawWord {
            phonetic: "",
            definition: "",
            translation: "",
            frq: "0",
            bnc: "",
            exchange: "",
            tags: "zk",
            oxford: "0",
            ..a_row("zoo")
        })
        .expect("a word");
        assert_eq!(word.phonetic, "");
        assert_eq!(word.definition, None);
        assert!(word.meaning.is_empty());
        assert_eq!(word.frequency_rank, None);
        assert_eq!(word.bnc_rank, None);
        assert!(word.forms.is_empty());
        assert_eq!(word.exam_tags, "zk");

        // A cell that is not a rank counts as none, not as a failure of the
        // whole import.
        let word = to_word(&RawWord {
            frq: "many",
            bnc: "-3",
            ..a_row("zoo")
        })
        .expect("a word");
        assert_eq!(word.frequency_rank, None);
        assert_eq!(word.bnc_rank, None);
    }

    #[test]
    fn a_row_with_nothing_for_a_word_is_skipped() {
        assert_eq!(to_word(&a_row("   ")), None);
        assert_eq!(to_word(&a_row("")), None);
    }

    #[test]
    fn the_catalogue_names_the_nine_dictionaries_of_the_design() {
        let keys: Vec<&str> = BUILT_INS.iter().map(|built_in| built_in.key).collect();
        assert_eq!(
            keys,
            [
                "zk", "gk", "cet4", "cet6", "ky", "toefl", "ielts", "gre", "oxford"
            ]
        );
        let names: Vec<&str> = BUILT_INS.iter().map(|built_in| built_in.name).collect();
        assert_eq!(
            names,
            [
                "中考词汇",
                "高考词汇",
                "大学英语四级",
                "大学英语六级",
                "考研英语",
                "托福词汇",
                "雅思词汇",
                "GRE 词汇",
                "牛津 3000 核心词",
            ]
        );
        let categories: Vec<&str> = BUILT_INS.iter().map(|built_in| built_in.category).collect();
        assert_eq!(
            categories,
            [
                "中学",
                "中学",
                "大学",
                "大学",
                "考研",
                "出国考试",
                "出国考试",
                "出国考试",
                "常用"
            ]
        );
        for built_in in BUILT_INS {
            assert!(!built_in.description.is_empty(), "{}", built_in.key);
            assert!(built_in.key.len() <= 16 && built_in.name.chars().count() <= 40);
        }
    }

    #[test]
    fn words_are_placed_by_how_common_they_are() {
        let rare = placed("abandon", Some(5000), Some(3000));
        let common = placed("the", Some(1), Some(1));
        let no_frequency = placed("zzz", None, Some(900));
        let no_frequency_at_all = placed("aaa", None, None);
        let mut words = vec![
            no_frequency.clone(),
            rare.clone(),
            no_frequency_at_all.clone(),
            common.clone(),
        ];
        words.sort_by(placed_before);
        assert_eq!(words, vec![common, rare, no_frequency, no_frequency_at_all]);
    }
}
