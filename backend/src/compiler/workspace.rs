use super::*;
use rules::{list, text};
use sha2::{Digest, Sha256};
use sqlx::Row;

fn missing() -> AppError {
    AppError::not_found("此练习不存在")
}
pub async fn submit(
    s: &AppState,
    uid: i64,
    sid: &str,
    id: &str,
    answer: String,
    style: &str,
    rid: &str,
) -> AppResult<()> {
    let recorded: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM biz_compiler_attempt WHERE user_id=? AND id=?)",
    )
    .bind(uid)
    .bind(rid)
    .fetch_one(&s.db)
    .await
    .map_err(AppError::upstream)?;
    if recorded {
        return Ok(());
    }
    let result = evaluate(s, uid, sid, id, &answer, style).await?;
    save_attempt(s, uid, sid, id, &answer, &result, rid).await
}
pub(super) async fn evaluate(
    s: &AppState,
    uid: i64,
    sid: &str,
    id: &str,
    answer: &str,
    style: &str,
) -> AppResult<Value> {
    if answer.trim().is_empty()
        || answer.chars().count() > 1200
        || !matches!(
            style,
            "自然" | "简洁" | "口语" | "正式" | "学术" | "使用目标词"
        )
    {
        return Err(AppError::validation(
            "answer",
            "请检查表达风格并输入 1 至 1200 个字符",
        ));
    }
    let row=sqlx::query("SELECT s.settings,e.content,w.forms_json FROM biz_compiler_session s JOIN biz_compiler_task t ON t.session_id=s.id JOIN biz_compiler_exercise e ON e.id=t.exercise_id JOIN biz_vocab_word w ON w.id=e.word_id WHERE s.user_id=? AND s.id=? AND e.id=?").bind(uid).bind(sid).bind(id).fetch_optional(&s.db).await.map_err(AppError::upstream)?.ok_or_else(missing)?;
    let task: Value = row.get("content");
    let forms: Option<Value> = row.get("forms_json");
    let c: CompilerSettings =
        serde_json::from_value(row.get("settings")).map_err(AppError::internal)?;
    use base64::Engine;
    let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(
        json!([c.spec(), id, answer, style]).to_string().as_bytes(),
    ));
    let cached = sqlx::query_scalar::<_, Value>(
        "SELECT result FROM biz_compiler_attempt
         WHERE user_id=? AND cache_key=? AND result->>'$.status'<>'needs_review'
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(uid)
    .bind(&key);
    let (mut result, source) = if let Some(r) = rules::local(&task, answer) {
        (r, "local")
    } else if let Some(r) = cached
        .fetch_optional(&s.db)
        .await
        .map_err(AppError::upstream)?
    {
        (r, "cache")
    } else {
        (
            rules::grade(s, uid, &c, &task, answer, style, &forms.unwrap_or_default()).await?,
            "model",
        )
    };
    result["source"] = json!(source);
    result["style"] = json!(style);
    result["difficulty"] = json!(c.difficulty);
    if result["status"] == "needs_review" {
        result["diagnostics"] = json!([]);
        if let Some(checks) = result["checks"].as_array_mut() {
            checks.retain(|check| check["name"] == "Target vocabulary");
        }
    }
    rules::protect(&task, answer, &mut result);
    rules::locate(answer, &mut result);
    result["cache_key"] = json!(key);
    Ok(result)
}
pub(super) async fn save_attempt(
    s: &AppState,
    uid: i64,
    sid: &str,
    id: &str,
    answer: &str,
    raw: &Value,
    rid: &str,
) -> AppResult<()> {
    let mut result = raw.clone();
    let key = result["cache_key"].take();
    let key = key
        .as_str()
        .ok_or_else(|| AppError::bug("missing grade key"))?;
    if let Some(o) = result.as_object_mut() {
        o.remove("cache_key");
    }
    let pass = match text(&result["status"]) {
        "passed" => Some(true),
        "failed" => Some(false),
        _ => None,
    };
    let mut tx = s.db.begin().await.map_err(AppError::upstream)?;
    let written=sqlx::query("INSERT INTO biz_compiler_attempt(id,user_id,session_id,exercise_id,answer,result,cache_key) VALUES(?,?,?,?,?,?,?)")
 .bind(rid).bind(uid).bind(sid).bind(id).bind(answer).bind(result).bind(key).execute(&mut *tx).await;
    match written {
        Err(e) if crate::infra::db::is_unique_violation(&e) => {
            let replay:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM biz_compiler_attempt WHERE id=? AND user_id=? AND session_id=? AND exercise_id=? AND BINARY answer=BINARY ?)")
            .bind(rid).bind(uid).bind(sid).bind(id).bind(answer).fetch_one(&mut *tx).await.map_err(AppError::upstream)?;
            return if replay {
                Ok(())
            } else {
                Err(AppError::conflict("操作编号已使用"))
            };
        }
        Err(e) => return Err(AppError::upstream(e)),
        _ => {}
    }
    sqlx::query("UPDATE biz_compiler_task SET attempts=attempts+1,first_pass=COALESCE(first_pass,?),completed_at=IF(? AND completed_at IS NULL,NOW(3),completed_at) WHERE session_id=? AND exercise_id=?").bind(pass).bind(pass.unwrap_or(false)).bind(sid).bind(id).execute(&mut *tx).await.map_err(AppError::upstream)?;
    tx.commit().await.map_err(AppError::upstream)
}
fn visible(t: &Value, hints: usize, unlocked: bool) -> Value {
    let mut task = json!({"mode":t["mode"],"instruction":t["instruction"],"sentence":t["sentence"],"choices":t["choices"],"requirements":t["requirements"],"hints":list(&t["hints"]).iter().take(hints).collect::<Vec<_>>(),"offline":t["offline"]});
    if unlocked || t["mode"] != "compile" {
        task["word"] = t["word"].clone();
        if unlocked || t["mode"] != "debug" {
            task["points"] = t["points"].clone()
        }
    }
    if unlocked {
        for k in ["solution", "explanation", "translation"] {
            task[k] = t[k].clone()
        }
    }
    task
}
pub async fn load(
    s: &AppState,
    uid: i64,
    session: Option<String>,
    notice: String,
) -> AppResult<Workbook> {
    let preferred=sqlx::query_scalar::<_,String>("SELECT COALESCE(d.built_in_key,'') FROM biz_vocab_my_dictionary m JOIN biz_vocab_dictionary d ON d.id=m.dictionary_id WHERE m.user_id=? AND m.is_current=1 LIMIT 1").bind(uid).fetch_optional(&s.db).await.map_err(AppError::upstream)?.unwrap_or_default();
    let rows=sqlx::query("SELECT s.id,s.settings,MAX(f.status) flow_status,MAX(f.parent_session) parent_session,DATE_FORMAT(DATE_ADD(s.created_at,INTERVAL 8 HOUR),'%m-%d %H:%i') stamp,COUNT(t.completed_at) done,COUNT(*) total FROM biz_compiler_session s JOIN biz_compiler_task t ON t.session_id=s.id LEFT JOIN biz_compiler_flow f ON f.session_id=s.id WHERE s.user_id=? GROUP BY s.id ORDER BY s.created_at DESC,s.id DESC LIMIT 30").bind(uid).fetch_all(&s.db).await.map_err(AppError::upstream)?;
    let history:Vec<_>=rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"status":r.get::<Option<String>,_>("flow_status"),"parent":r.get::<Option<String>,_>("parent_session"),"settings":r.get::<Value,_>("settings"),"date":r.get::<String,_>("stamp"),"done":r.get::<i64,_>("done"),"total":r.get::<i64,_>("total")})).collect();
    let session = session.or_else(|| history.first().map(|h| text(&h["id"]).to_string()));
    let mut book = Workbook {
        session: session.clone(),
        settings: None,
        preferred,
        tasks: vec![],
        history,
        records: vec![],
        summary: json!({}),
        notice,
        workflow: None,
    };
    let Some(sid) = session else { return Ok(book) };
    let settings = sqlx::query_scalar::<_, Value>(
        "SELECT settings FROM biz_compiler_session WHERE user_id=? AND id=?",
    )
    .bind(uid)
    .bind(&sid)
    .fetch_optional(&s.db)
    .await
    .map_err(AppError::upstream)?
    .ok_or_else(missing)?;
    book.settings = Some(serde_json::from_value(settings).map_err(AppError::internal)?);
    let tasks=sqlx::query("SELECT t.*,e.content,w.phonetic,w.meaning_json,w.sentence_en,(t.completed_at IS NOT NULL) done FROM biz_compiler_task t JOIN biz_compiler_exercise e ON e.id=t.exercise_id JOIN biz_vocab_word w ON e.word_id=w.id WHERE t.session_id=? ORDER BY t.position").bind(&sid).fetch_all(&s.db).await.map_err(AppError::upstream)?;
    for r in tasks {
        let done = r.get::<bool, _>("done");
        let reveal = r.get::<bool, _>("revealed");
        let mut v = visible(
            &r.get("content"),
            r.get::<i32, _>("hints") as usize,
            done || reveal,
        );
        if v["word"].is_string() {
            v["phonetic"] = json!(r.get::<String, _>("phonetic"));
            v["meanings"] = r.get("meaning_json");
            v["example"] = json!(r.get::<Option<String>, _>("sentence_en"));
        }
        v["outcome"] = json!(r.get::<String, _>("outcome"));
        v["id"] = json!(r.get::<String, _>("exercise_id"));
        v["done"] = json!(done);
        v["revealed"] = json!(reveal);
        v["first"] = json!(r.get::<Option<bool>, _>("first_pass"));
        v["attempts"] = json!(r.get::<i32, _>("attempts"));
        book.tasks.push(v);
    }
    let rows=sqlx::query("SELECT id,exercise_id,answer,result FROM biz_compiler_attempt WHERE user_id=? AND session_id=? ORDER BY created_at DESC,id DESC LIMIT 80").bind(uid).bind(sid).fetch_all(&s.db).await.map_err(AppError::upstream)?;
    book.records=rows.iter().map(|r|json!({"attempt_id":r.get::<String,_>("id"),"id":r.get::<String,_>("exercise_id"),"answer":r.get::<String,_>("answer"),"result":r.get::<Value,_>("result")})).collect();
    book.summary = summary(s, uid).await?;
    Ok(book)
}

pub(super) async fn summary(s: &AppState, uid: i64) -> AppResult<Value> {
    let rows=sqlx::query("SELECT t.first_pass,t.hints,t.revealed,e.content->'$.points' AS topics FROM biz_compiler_session s JOIN biz_compiler_task t ON t.session_id=s.id JOIN biz_compiler_exercise e ON e.id=t.exercise_id WHERE s.user_id=? AND t.first_pass IS NOT NULL AND NOT EXISTS(SELECT 1 FROM biz_compiler_flow f WHERE f.session_id=s.id AND f.parent_attempt IS NOT NULL) ORDER BY (SELECT MAX(a.created_at) FROM biz_compiler_attempt a WHERE a.user_id=s.user_id AND a.session_id=s.id AND a.exercise_id=t.exercise_id) DESC LIMIT 30").bind(uid).fetch_all(&s.db).await.map_err(AppError::upstream)?;
    let mut points = std::collections::BTreeMap::<String, (usize, usize)>::new();
    let mut first = 0;
    let mut independent = 0;
    for (i, r) in rows.iter().enumerate() {
        let pass = r.get::<bool, _>("first_pass");
        first += usize::from(pass);
        let clean = pass && !r.get::<bool, _>("revealed") && r.get::<i32, _>("hints") == 0;
        if i < 5 && clean {
            independent += 1
        }
        for p in list(&r.get("topics")) {
            let pair = points.entry(text(p).to_string()).or_default();
            pair.0 += usize::from(clean);
            pair.1 += 1;
        }
    }
    Ok(json!({"count":rows.len(),"first":first,"points":points,"independent":independent}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hides_answers() {
        let t = json!({"mode":"compile","word":"effect","solution":"an effect","blanks":[["effect"]],"hints":["a","b","e"],"explanation":"secret"});
        let view = visible(&t, 1, false);
        assert_eq!(view["hints"], json!(["a"]));
        assert!(!view.to_string().contains("effect"));
        assert!(view["explanation"].is_null());
    }
}
