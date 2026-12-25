//! TypeWords open edition, pinned in data/typewords. Keep its order independent
//! of the ECDICT import and never replace any existing dictionary or progress.
use super::words::Meaning;
use serde::{Deserialize, Serialize};
use sqlx::{MySql, MySqlPool, QueryBuilder};
use std::{collections::HashMap, sync::LazyLock};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq, utoipa::ToSchema)]
pub struct Pair {
    #[serde(alias = "t")]
    pub c: String,
    #[serde(alias = "d")]
    pub cn: String,
}
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq, utoipa::ToSchema)]
pub struct Extra {
    pub phonetic0: String,
    pub phonetic1: String,
    pub sentences: Vec<Pair>,
    pub phrases: Vec<Pair>,
    pub synonyms: Vec<Pair>,
    pub related: Vec<Pair>,
    pub origins: Vec<Pair>,
}
struct Entry {
    word: String,
    meaning: Vec<Meaning>,
    extra: Extra,
}
static BOOK: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../data/typewords/CET4_T.json"))
            .expect("bundled book");
    rows.into_iter()
        .map(|row| {
            let pairs = |key: &str| {
                serde_json::from_value::<Option<Vec<Pair>>>(row[key].clone())
                    .expect("word pairs")
                    .unwrap_or_default()
            };
            let meaning = row["trans"]
                .as_array()
                .unwrap()
                .iter()
                .map(|sense| Meaning {
                    pos: sense["pos"].as_str().unwrap_or_default().into(),
                    zh: sense["cn"].as_str().unwrap_or_default().into(),
                })
                .collect();
            let synonyms = row["synos"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| Pair {
                    c: s["ws"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    cn: s["cn"].as_str().unwrap_or_default().into(),
                })
                .collect();
            let related = row["relWords"]["rels"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|r| r["words"].as_array().into_iter().flatten())
                .filter_map(|v| serde_json::from_value(v.clone()).ok())
                .collect();
            Entry {
                word: row["word"].as_str().unwrap().into(),
                meaning,
                extra: Extra {
                    phonetic0: row["phonetic0"].as_str().unwrap().into(),
                    phonetic1: row["phonetic1"].as_str().unwrap().into(),
                    sentences: pairs("sentences"),
                    phrases: pairs("phrases"),
                    origins: pairs("etymology"),
                    synonyms,
                    related,
                },
            }
        })
        .collect()
});
static INDEX: LazyLock<HashMap<String, usize>> = LazyLock::new(|| {
    BOOK.iter()
        .enumerate()
        .map(|(i, e)| (e.word.to_lowercase(), i))
        .collect()
});
pub fn extra(word: &str) -> Option<Extra> {
    INDEX
        .get(&word.to_lowercase())
        .map(|i| BOOK[*i].extra.clone())
}

pub async fn install(pool: &MySqlPool) -> Result<(), sqlx::Error> {
    if sqlx::query_scalar::<_, i64>(
        "SELECT id FROM biz_vocab_dictionary WHERE built_in_key='tw_cet4'",
    )
    .fetch_optional(pool)
    .await?
    .is_some()
    {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    let book=sqlx::query("INSERT INTO biz_vocab_dictionary(public_id,name,description,category,built_in_key,word_count) VALUES (?, 'CET-4 · Type Words','大学英语四级 · 原版词序与例句','Type Words','tw_cet4',2607) ON DUPLICATE KEY UPDATE id=id").bind(uuid::Uuid::now_v7().to_string()).execute(&mut *tx).await?;
    if book.rows_affected() == 0 || book.last_insert_id() == 0 {
        return Ok(());
    }
    for (n, batch) in BOOK.chunks(200).enumerate() {
        let mut insert = QueryBuilder::<MySql>::new(
            "INSERT INTO biz_vocab_word(headword,lookup,phonetic,meaning_json,sentence_en,sentence_zh,source,exam_tags) ",
        );
        insert.push_values(batch, |mut row, e| {
            let first = e.extra.sentences.first();
            row.push_bind(&e.word)
                .push_bind(format!("tw:{}", e.word.to_lowercase()))
                .push_bind(&e.extra.phonetic0)
                .push_bind(sqlx::types::Json(&e.meaning))
                .push_bind(first.map(|p| p.c.chars().take(300).collect::<String>()))
                .push_bind(first.map(|p| p.cn.chars().take(300).collect::<String>()))
                .push_bind("custom")
                .push_bind("cet4");
        });
        insert
            .push(" ON DUPLICATE KEY UPDATE id=id")
            .build()
            .execute(&mut *tx)
            .await?;
        let names: Vec<_> = batch
            .iter()
            .map(|e| format!("tw:{}", e.word.to_lowercase()))
            .collect();
        sqlx::query("INSERT INTO biz_vocab_dictionary_word(dictionary_id,word_id,position) SELECT ?,w.id,?+j.idx FROM JSON_TABLE(?, '$[*]' COLUMNS(idx FOR ORDINALITY, term VARCHAR(64) PATH '$')) j JOIN biz_vocab_word w ON w.lookup=j.term COLLATE utf8mb4_0900_ai_ci")
 .bind(book.last_insert_id()).bind(n as i64*200).bind(sqlx::types::Json(names)).execute(&mut *tx).await?;
    }
    tx.commit().await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_words_are_complete() {
        assert_eq!(INDEX.len(), 2607);
        assert_eq!(BOOK[0].word, "cancel");
        assert_eq!(BOOK[7].word, "remote");
        assert_eq!(
            BOOK.iter()
                .filter(|e| !e.extra.sentences.is_empty())
                .count(),
            2604
        );
    }
}
