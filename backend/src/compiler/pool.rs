use super::*;
use chrono::Local;
use sqlx::FromRow;

#[derive(FromRow, Serialize, Deserialize)]
pub(super) struct Word {
    id: i64,
    pub(super) headword: String,
    meaning: Option<String>,
    sentence_en: Option<String>,
    sentence_zh: Option<String>,
    cached: Option<String>,
}
async fn candidates(
    s: &AppState,
    uid: i64,
    c: &CompilerSettings,
    require_example: bool,
) -> AppResult<Vec<Word>> {
    let filter = match c.source.as_str() {
        "today" => {
            "EXISTS(SELECT 1 FROM biz_vocab_study st JOIN biz_vocab_task t ON t.id=st.task_id WHERE st.user_id=u.uid AND st.word_id=w.id AND t.task_date=u.today)"
        }
        "weak" => {
            "(card.studied_count>0 AND (card.repetitions<3 OR card.last_quality<4) OR misses.word_id IS NOT NULL)"
        }
        "wrong" => "(card.total_wrong>0 OR misses.word_id IS NOT NULL)",
        "due" => "card.due_date<=u.today",
        "personal" => "mine.word_id IS NOT NULL",
        _ => "TRUE",
    };
    let query = format!(
        r#"SELECT w.id,w.headword,CAST(JSON_UNQUOTE(JSON_EXTRACT(w.meaning_json,'$[0].zh')) AS CHAR CHARACTER SET utf8mb4) AS meaning,w.sentence_en,w.sentence_zh,
 (SELECT e.id FROM biz_compiler_exercise e WHERE e.spec=? AND e.word_id=w.id AND NOT EXISTS
 (SELECT 1 FROM biz_compiler_task t JOIN biz_compiler_session s ON s.id=t.session_id WHERE s.user_id=u.uid AND t.exercise_id=e.id)
 LIMIT 1) AS cached
 FROM biz_vocab_word w CROSS JOIN (SELECT ? AS uid,? AS today) u
 LEFT JOIN biz_vocab_card card ON card.word_id=w.id AND card.user_id=u.uid
 LEFT JOIN (SELECT DISTINCT dw.word_id FROM biz_vocab_dictionary_word dw JOIN biz_vocab_dictionary d ON d.id=dw.dictionary_id WHERE d.owner_user_id=? AND d.deleted_at IS NULL) mine ON mine.word_id=w.id
 LEFT JOIN (SELECT DISTINCT e.word_id FROM biz_compiler_task t JOIN biz_compiler_session s ON t.session_id=s.id JOIN biz_compiler_exercise e ON t.exercise_id=e.id WHERE s.user_id=? AND t.first_pass=0) misses ON misses.word_id=w.id
 WHERE (CASE WHEN ?='personal' THEN (mine.word_id IS NOT NULL OR card.total_wrong>0 OR misses.word_id IS NOT NULL OR card.repetitions<3 OR card.due_date<=u.today)
 ELSE EXISTS(SELECT 1 FROM biz_vocab_dictionary d JOIN biz_vocab_dictionary_word dw ON d.id=dw.dictionary_id WHERE (d.built_in_key=? OR (d.built_in_key='tw_cet4' AND ?='cet4')) AND d.deleted_at IS NULL AND dw.word_id=w.id) END)
 AND (?=0 OR w.sentence_en IS NOT NULL) AND (?='' OR LOWER(w.headword)=?) AND {filter} AND w.headword REGEXP '^[a-zA-Z][a-zA-Z -]+$'
 ORDER BY (cached IS NOT NULL) DESC,RAND() LIMIT 40"#
    );
    sqlx::query_as(&query)
        .bind(c.spec())
        .bind(uid)
        .bind(Local::now().date_naive())
        .bind(uid)
        .bind(uid)
        .bind(&c.level)
        .bind(&c.level)
        .bind(&c.level)
        .bind(require_example)
        .bind(&c.target)
        .bind(c.target.to_lowercase())
        .fetch_all(&s.db)
        .await
        .map_err(AppError::upstream)
}

fn offline(w: &Word, c: &CompilerSettings) -> Option<Value> {
    if c.mode != "compile" {
        return None;
    }
    let text = w.sentence_en.as_ref()?;
    let word = &w.headword;
    let (i, _) = text
        .to_ascii_lowercase()
        .match_indices(&word.to_ascii_lowercase())
        .find(|(i, _)| {
            !text[..*i].ends_with(char::is_alphabetic)
                && !text[*i + word.len()..].starts_with(char::is_alphabetic)
        })?;
    let en = &text[i..i + word.len()];
    if text
        .to_ascii_lowercase()
        .matches(&word.to_ascii_lowercase())
        .count()
        != 1
    {
        return None;
    }
    let masked = format!("{}___{}", &text[..i], &text[i + word.len()..]);
    let meaning = w.meaning.as_deref().unwrap_or("根据上下文推断词义");
    Some(
        json!({"mode":"compile","word":word,"instruction":if c.difficulty=="easy"{format!("按中文释义补全例句 · {meaning}")}else{"补全词典例句，保留原句标点".into()},"sentence":masked,"translation":w.sentence_zh,"points":["语境选词"],"hints":[meaning,format!("检查搭配，共 {} 个字母",word.len()),format!("首字母 {}",en.chars().next()?)],"solution":text,"explanation":meaning,"blanks":[[en]],"choices":[],"errors":[],"offline":true}),
    )
}
pub async fn start(s: &AppState, uid: i64, id: &str, c: &CompilerSettings) -> AppResult<String> {
    let words = choose(s, uid, c).await?;
    generate(s, uid, id, c, words, None).await
}
pub(super) async fn choose(s: &AppState, uid: i64, c: &CompilerSettings) -> AppResult<Vec<Word>> {
    let mut words = candidates(s, uid, c, false).await?;
    let mut seen = std::collections::HashSet::new();
    words.retain(|w| seen.insert(w.headword.to_ascii_lowercase()));
    let batch = std::env::var("ENGLISH_COMPILER_BATCH")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(5)
        .clamp(1, 8);
    let cached = words
        .iter()
        .take_while(|w| w.cached.is_some())
        .count()
        .min(batch);
    words.truncate(if cached > 0 { cached } else { batch });
    if words.is_empty() {
        return Err(AppError::not_found(
            "没有符合条件的词，请检查词库或练习来源",
        ));
    }
    Ok(words)
}
pub(super) async fn generate(
    s: &AppState,
    uid: i64,
    id: &str,
    c: &CompilerSettings,
    mut words: Vec<Word>,
    offset: Option<i32>,
) -> AppResult<String> {
    let batch = words.len();
    let cached = words.iter().take_while(|w| w.cached.is_some()).count();
    let mut notice = String::new();
    let mut items = vec![];
    if cached > 0 {
        words.truncate(cached);
        notice = "已从题库载入，无需生成".into();
    } else {
        if words.is_empty() {
            return Err(AppError::not_found(
                "没有符合条件的词，请检查词库、目标词或练习来源",
            ));
        }
        let targets = words
            .iter()
            .take(batch)
            .map(|w| &w.headword)
            .collect::<Vec<_>>();
        match infer(s, uid, &c.request("generate", json!(targets))).await {
            Ok(data) => {
                items = data["items"]
                    .as_array()
                    .cloned()
                    .ok_or_else(|| AppError::conflict("题目格式异常"))?;
                if items.is_empty() || items.len() > targets.len() {
                    return Err(AppError::conflict("题目数量不匹配"));
                }
                words.truncate(batch);
                // The validator may discard malformed items. Keep the matching word IDs in order.
                let mut cursor = 0;
                words.retain(|w| {
                    if items
                        .get(cursor)
                        .is_some_and(|it| it["word"] == w.headword && it["mode"] == c.mode)
                    {
                        cursor += 1;
                        true
                    } else {
                        false
                    }
                });
                if cursor != items.len() {
                    return Err(AppError::conflict("题目与词库不匹配"));
                }
            }
            Err(error) => {
                if matches!(error, AppError::RateLimited) {
                    return Err(error);
                }
                if c.mode != "compile" {
                    return Err(error);
                }
                if offset.is_some() {
                    return Err(error);
                }
                if !flow::SESSION.try_with(|_| true).unwrap_or(false) {
                    words = candidates(s, uid, c, true).await?;
                }
                words.retain(|w| {
                    if let Some(it) = offline(w, c) {
                        items.push(it);
                        true
                    } else {
                        false
                    }
                });
                if items.is_empty() {
                    return Err(error);
                }
                words.truncate(batch);
                notice = format!("{}。已切换为词典原句练习，难度仅影响提示", error);
            }
        }
    }
    let mut tx = s.db.begin().await.map_err(AppError::upstream)?;
    if let Some(pos) = offset {
        sqlx::query("DELETE FROM biz_compiler_task WHERE session_id=? AND position>=? AND attempts=0 AND outcome='unfinished'").bind(id).bind(pos).execute(&mut *tx).await.map_err(AppError::upstream)?;
        sqlx::query("UPDATE biz_compiler_session SET settings=? WHERE id=? AND user_id=?")
            .bind(json!(c))
            .bind(id)
            .bind(uid)
            .execute(&mut *tx)
            .await
            .map_err(AppError::upstream)?;
    } else {
        sqlx::query("INSERT INTO biz_compiler_session(id,user_id,settings) VALUES(?,?,?)")
            .bind(id)
            .bind(uid)
            .bind(json!(c))
            .execute(&mut *tx)
            .await
            .map_err(AppError::upstream)?;
    }
    for (i, w) in words.iter().enumerate() {
        let eid = if let Some(eid) = &w.cached {
            eid.clone()
        } else {
            let eid = Uuid::now_v7().to_string();
            let spec = if c.level == "personal" || items[i]["offline"] == true {
                format!("private:{uid}")
            } else {
                c.spec()
            };
            sqlx::query(
                "INSERT INTO biz_compiler_exercise(id,word_id,spec,content) VALUES(?,?,?,?)",
            )
            .bind(&eid)
            .bind(w.id)
            .bind(spec)
            .bind(&items[i])
            .execute(&mut *tx)
            .await
            .map_err(AppError::upstream)?;
            eid
        };
        sqlx::query("INSERT INTO biz_compiler_task(session_id,exercise_id,position) VALUES(?,?,?)")
            .bind(id)
            .bind(eid)
            .bind(offset.unwrap_or(0) + i as i32)
            .execute(&mut *tx)
            .await
            .map_err(AppError::upstream)?;
    }
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(notice)
}
