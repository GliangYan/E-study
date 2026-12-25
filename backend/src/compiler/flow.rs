//! Rust owns authorization and durable business effects. Python owns graph control flow.
use super::*;
use axum::{
    extract::Path,
    response::{IntoResponse, Sse, sse::Event},
};
use rules::{list, text};
use sqlx::{FromRow, Row};
use std::convert::Infallible;

tokio::task_local! {pub static SESSION: String;}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateFlow {
    request_id: String,
    settings: CompilerSettings,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ForkFlow {
    request_id: String,
    attempt_id: String,
}
#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ResumeFlow {
    request_id: String,
    interrupt_id: String,
    action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    difficulty: Option<String>,
}
#[derive(FromRow)]
struct Flow {
    session_id: String,
    user_id: i64,
    thread_id: String,
    settings: Value,
    status: String,
    head: Option<Value>,
    pending: Option<Value>,
    events: Value,
    parent_session: Option<String>,
    parent_attempt: Option<String>,
}
fn conflict() -> AppError {
    AppError::conflict("练习状态已变化，请重新载入")
}
fn invalid() -> AppError {
    AppError::validation("action", "此操作不适用于当前练习")
}
fn missing() -> AppError {
    AppError::not_found("未找到该学习会话")
}
pub(super) async fn exists(s: &AppState, u: i64, id: &str) -> AppResult<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM biz_compiler_flow WHERE session_id=? AND user_id=?)",
    )
    .bind(id)
    .bind(u)
    .fetch_one(&s.db)
    .await
    .map_err(AppError::upstream)
}
async fn load(s: &AppState, u: i64, id: &str) -> AppResult<Flow> {
    sqlx::query_as("SELECT * FROM biz_compiler_flow WHERE session_id=? AND user_id=?")
        .bind(id)
        .bind(u)
        .fetch_optional(&s.db)
        .await
        .map_err(AppError::upstream)?
        .ok_or_else(missing)
}
impl Flow {
    async fn graph(
        &self,
        s: &AppState,
        op: &str,
        interrupt: &str,
        payload: Value,
    ) -> AppResult<Value> {
        let response=s.ai.graph(&json!({"op":op,"thread_id":self.thread_id,"user_id":self.user_id,"session_id":self.session_id,"payload":payload,"interrupt_id":interrupt,"parent":self.pending.as_ref().and_then(|p|p.get("parent"))})).await?;
        if response["error"].is_string() {
            return Err(conflict());
        }
        Ok(response)
    }
    async fn report(&self, s: &AppState, events: &[String]) -> AppResult<()> {
        sqlx::query("UPDATE biz_compiler_flow SET events=? WHERE session_id=? AND user_id=?")
            .bind(json!(events))
            .bind(&self.session_id)
            .bind(self.user_id)
            .execute(&s.db)
            .await
            .map_err(AppError::upstream)?;
        Ok(())
    }
    async fn queue(&self, s: &AppState) -> AppResult<Vec<Value>> {
        let rows=sqlx::query("SELECT e.id,w.headword,e.content FROM biz_compiler_task t JOIN biz_compiler_exercise e ON t.exercise_id=e.id JOIN biz_vocab_word w ON w.id=e.word_id WHERE t.session_id=? ORDER BY t.position").bind(&self.session_id).fetch_all(&s.db).await.map_err(AppError::upstream)?;
        Ok(rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"word":r.get::<String,_>("headword"),"mode":r.get::<Value,_>("content")["mode"]})).collect())
    }
    async fn drive(&self, s: &AppState, p: &Value) -> AppResult<(Value, String)> {
        let id = &self.session_id;
        let uid = self.user_id;
        let rid = text(&p["request_id"]);
        let initial = p["action"] == "start";
        let mut state = if initial {
            let mut config = self.settings.clone();
            let summary = workspace::summary(s, uid).await?;
            config["profile"] = json!({"first":summary["first"],"count":summary["count"],"weak":summary["points"].as_object().into_iter().flat_map(|m|m.iter()).filter(|(_,v)|v[0]!=v[1]).take(6).map(|(k,_)|k).collect::<Vec<_>>()});
            if self.parent_session.is_some() {
                config["queue"] = json!(self.queue(s).await?)
            }
            self.graph(s, "start", "", config).await?
        } else {
            self.graph(s, "recover", "", json!({})).await?
        };
        if !initial && state["action_id"] != rid {
            if state["interrupt_id"] != p["interrupt_id"] || state["wait"]["kind"] != "human" {
                return Err(conflict());
            }
            state = self
                .graph(s, "resume", text(&state["interrupt_id"]), p.clone())
                .await?;
        }
        let mut events = vec![];
        let mut notice = String::new();
        let mut config: CompilerSettings =
            serde_json::from_value(self.settings.clone()).map_err(AppError::internal)?;
        for _ in 0..10 {
            events.extend(
                list(&state["events"])
                    .iter()
                    .filter_map(Value::as_str)
                    .map(String::from),
            );
            let wait = &state["wait"];
            if wait["kind"] != "service" {
                if state["status"] == "running" {
                    return Err(conflict());
                }
                events.push(text(&state["node"]).into());
                events.dedup();
                events.push("checkpoint_saved".into());
                state["events"] = json!(events);
                return Ok((state, notice));
            }
            let job = text(&wait["job"]);
            events.push(text(&state["node"]).into());
            events.dedup();
            self.report(s, &events).await?;
            let eid = text(&wait["id"]);
            let reply = match job {
                "select" => {
                    config.difficulty = text(&wait["difficulty"]).into();
                    let words = match pool::choose(s, uid, &config).await {
                        Ok(words) => words,
                        Err(AppError::NotFound { .. }) if p["action"] == "change_difficulty" => {
                            vec![]
                        }
                        Err(err) => return Err(err),
                    };
                    // Preserve the exact chosen dictionary IDs across a crash before generation.
                    sqlx::query("UPDATE biz_compiler_flow SET pending=JSON_SET(pending,'$.selected',CAST(? AS JSON)) WHERE session_id=?").bind(json!(words)).bind(id).execute(&s.db).await.map_err(AppError::upstream)?;
                    json!({"words":words.iter().map(|w|&w.headword).collect::<Vec<_>>()})
                }
                "generate" => {
                    config.difficulty = text(&wait["difficulty"]).into();
                    let actual = sqlx::query_scalar::<_, Value>(
                        "SELECT settings FROM biz_compiler_session WHERE id=? AND user_id=?",
                    )
                    .bind(id)
                    .bind(uid)
                    .fetch_optional(&s.db)
                    .await
                    .map_err(AppError::upstream)?;
                    if actual
                        .as_ref()
                        .is_none_or(|v| v["difficulty"] != config.difficulty)
                    {
                        let pending = load(s, uid, id).await?.pending.ok_or_else(conflict)?;
                        let words = serde_json::from_value(pending["selected"].clone())
                            .map_err(AppError::internal)?;
                        let offset = actual.map(|_| {
                            self.head
                                .as_ref()
                                .and_then(|h| h["wait"]["index"].as_i64())
                                .unwrap_or(0) as i32
                                + 1
                        });
                        match pool::generate(s, uid, id, &config, words, offset).await {
                            Ok(msg) => notice = msg,
                            Err(err) if offset.is_none() => return Err(err),
                            Err(_) => {
                                // Re-read after the transaction in case a commit response was lost.
                                let stored:Value=sqlx::query_scalar("SELECT settings FROM biz_compiler_session WHERE id=? AND user_id=?").bind(id).bind(uid).fetch_one(&s.db).await.map_err(AppError::upstream)?;
                                if stored["difficulty"] != config.difficulty {
                                    notice = "未能获取新难度的题目，已保留原题和难度".into();
                                    let fallback = json!({"queue":self.queue(s).await?,"fallback":stored["difficulty"]});
                                    state = self
                                        .graph(s, "resume", text(&state["interrupt_id"]), fallback)
                                        .await?;
                                    continue;
                                }
                            }
                        }
                    }
                    json!({"queue":self.queue(s).await?})
                }
                "grade" => {
                    let result = workspace::evaluate(
                        s,
                        uid,
                        id,
                        eid,
                        text(&wait["answer"]),
                        text(&wait["style"]),
                    )
                    .await?;
                    events.push(format!("validation_{}", text(&result["source"])));
                    result
                }
                "persist" => {
                    let outcome = text(&wait["outcome"]);
                    if wait["result"]["status"].is_string() {
                        workspace::save_attempt(
                            s,
                            uid,
                            id,
                            eid,
                            text(&wait["answer"]),
                            &wait["result"],
                            rid,
                        )
                        .await?;
                    }
                    sqlx::query("UPDATE biz_compiler_task SET hints=GREATEST(hints,?), revealed=IF(?='revealed',TRUE,revealed),outcome=? WHERE session_id=? AND exercise_id=?")
 .bind(wait["hints"].as_i64().unwrap_or_default()).bind(outcome).bind(outcome).bind(id).bind(eid).execute(&s.db).await.map_err(AppError::upstream)?;
                    json!({"ok":true})
                }
                _ => return Err(invalid()),
            };
            state = self
                .graph(s, "resume", text(&state["interrupt_id"]), reply)
                .await?;
        }
        Err(conflict())
    }
}

async fn workbook(s: &AppState, u: i64, sid: Option<String>) -> AppResult<Workbook> {
    let mut b = workspace::load(s, u, sid, String::new()).await?;
    if let Some(id) = b.session.as_deref()
        && exists(s, u, id).await?
    {
        let f = load(s, u, id).await?;
        let mut head = f.head.clone().unwrap_or_else(|| json!({}));
        if f.pending.is_none() && !matches!(f.status.as_str(), "completed" | "cancelled") {
            let current = f.graph(s, "get", "", json!({})).await?;
            if current["interrupt_id"] != head["interrupt_id"] {
                return Err(conflict());
            }
            head["wait"] = current["wait"].clone();
        }
        let usage=sqlx::query("SELECT COALESCE(CAST(SUM(COALESCE(meta->>'$.retries',0)+1) AS SIGNED),0) calls,COALESCE(CAST(SUM(meta->>'$.input_tokens') AS SIGNED),0) tokens_in,COALESCE(CAST(SUM(meta->>'$.output_tokens') AS SIGNED),0) tokens_out FROM biz_compiler_usage WHERE user_id=? AND session_id=?").bind(u).bind(id).fetch_one(&s.db).await.map_err(AppError::upstream)?;
        b.workflow = Some(
            json!({"status":f.status,"wait":head["wait"],"interrupt_id":head["interrupt_id"],"node":head["node"],"summary":head["summary"],"saved":head["saved"],"events":f.events,"parent":f.parent_session,"parent_attempt":f.parent_attempt,"recoverable":f.pending.is_some(),"calls":usage.get::<i64,_>("calls"),"input":usage.get::<i64,_>("tokens_in"),"output":usage.get::<i64,_>("tokens_out")}),
        );
    }
    Ok(b)
}

async fn create(
    s: &AppState,
    u: i64,
    id: String,
    mut c: CompilerSettings,
    parent: Option<(String, String)>,
) -> AppResult<Workbook> {
    c.validate()?;
    if exists(s, u, &id).await? {
        let existing = load(s, u, &id).await?;
        if existing.parent_session.as_ref() != parent.as_ref().map(|x| &x.0)
            || existing.parent_attempt.as_ref() != parent.as_ref().map(|x| &x.1)
        {
            return Err(conflict());
        }
        if existing
            .pending
            .as_ref()
            .is_some_and(|p| p["action"] == "start")
        {
            return advance(s, u, &id, None).await;
        }
        return workbook(s, u, Some(id)).await;
    }
    let mut pending = json!({"action":"start","request_id":id});
    let mut origin = None;
    if let Some((sid, aid)) = &parent {
        let r=sqlx::query("SELECT a.exercise_id,IF(a.result->>'$.difficulty' IS NULL,b.settings,JSON_SET(b.settings,'$.difficulty',a.result->>'$.difficulty')) settings,f.thread_id,j.before_checkpoint FROM biz_compiler_attempt a JOIN biz_compiler_session b ON b.id=a.session_id AND b.user_id=a.user_id LEFT JOIN biz_compiler_flow f ON f.session_id=a.session_id LEFT JOIN biz_compiler_action j ON j.session_id=a.session_id AND j.request_id=a.id WHERE a.user_id=? AND a.session_id=? AND a.id=? AND a.result->>'$.status'='failed'").bind(u).bind(sid).bind(aid).fetch_optional(&s.db).await.map_err(AppError::upstream)?.ok_or_else(missing)?;
        let eid: String = r.get("exercise_id");
        pending["parent"] = json!({"session":sid,"exercise":eid,"thread":r.get::<Option<String>,_>("thread_id"),"checkpoint":r.get::<Option<String>,_>("before_checkpoint")});
        c = serde_json::from_value(r.get("settings")).map_err(AppError::internal)?;
        origin = Some(eid);
    }
    let mut tx = s.db.begin().await.map_err(AppError::upstream)?;
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM biz_compiler_session WHERE id=?)")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await
            .map_err(AppError::upstream)?;
    if taken {
        return Err(conflict());
    }
    sqlx::query("INSERT INTO biz_compiler_flow(session_id,user_id,thread_id,settings,parent_session,parent_attempt,pending,events) VALUES(?,?,?,?,?,?,?,JSON_ARRAY())")
 .bind(&id).bind(u).bind(Uuid::now_v7().to_string()).bind(json!(c)).bind(parent.as_ref().map(|p|&p.0)).bind(parent.as_ref().map(|p|&p.1)).bind(pending).execute(&mut *tx).await.map_err(|_|conflict())?;
    if let Some(eid) = origin {
        sqlx::query("INSERT INTO biz_compiler_session(id,user_id,settings) VALUES(?,?,?)")
            .bind(&id)
            .bind(u)
            .bind(json!(c))
            .execute(&mut *tx)
            .await
            .map_err(AppError::upstream)?;
        sqlx::query("INSERT INTO biz_compiler_task(session_id,exercise_id,position) VALUES(?,?,0)")
            .bind(&id)
            .bind(eid)
            .execute(&mut *tx)
            .await
            .map_err(AppError::upstream)?;
    }
    tx.commit().await.map_err(AppError::upstream)?;
    advance(s, u, &id, None).await
}

fn check_action(a: &ResumeFlow, head: &Value) -> AppResult<()> {
    if a.interrupt_id.is_empty() || head["interrupt_id"] != a.interrupt_id {
        return Err(conflict());
    }
    if !list(&head["wait"]["allowed"]).contains(&json!(a.action)) {
        return Err(invalid());
    }
    if a.action == "submit" {
        let answer = a.answer.as_deref().unwrap_or_default();
        if answer.trim().is_empty()
            || answer.chars().count() > 1200
            || !matches!(
                a.style.as_deref().unwrap_or("自然"),
                "自然" | "简洁" | "口语" | "正式" | "学术" | "使用目标词"
            )
        {
            return Err(invalid());
        }
    } else if a.answer.is_some() || a.style.is_some() {
        return Err(invalid());
    }
    if a.action == "change_difficulty" {
        if !matches!(a.difficulty.as_deref(), Some("easy" | "normal" | "hard"))
            || head["wait"]["difficulty"] == json!(a.difficulty)
        {
            return Err(invalid());
        }
    } else if a.difficulty.is_some() {
        return Err(invalid());
    }
    Ok(())
}

async fn advance(s: &AppState, u: i64, id: &str, input: Option<ResumeFlow>) -> AppResult<Workbook> {
    let mut f = load(s, u, id).await?;
    let head = f.head.as_ref().cloned().unwrap_or_default();
    let mut p = f.pending.clone();
    let mut fresh = false;
    if let Some(a) = input {
        let rid = uuid(a.request_id.clone())?;
        let done: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM biz_compiler_action WHERE session_id=? AND request_id=?)",
        )
        .bind(id)
        .bind(&rid)
        .fetch_one(&s.db)
        .await
        .map_err(AppError::upstream)?;
        if done {
            return workbook(s, u, Some(id.into())).await;
        }
        if let Some(prior) = &p {
            if (a.action == "recover" && a.interrupt_id != text(&head["interrupt_id"]))
                || (a.action != "recover" && prior["request_id"] != rid)
            {
                return Err(conflict());
            }
        } else {
            check_action(&a, &head)?;
            if a.action == "submit"
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM biz_compiler_attempt WHERE id=?)",
                )
                .bind(&rid)
                .fetch_one(&s.db)
                .await
                .map_err(AppError::upstream)?
            {
                return Err(conflict());
            }
            let mut data = json!(a);
            data["request_id"] = json!(rid);
            p = Some(data);
            fresh = true
        }
    }
    let Some(p) = p else {
        return workbook(s, u, Some(id.into())).await;
    };
    let token = Uuid::now_v7().to_string();
    // Claim with an atomic compare-and-set. No SQL connection stays pinned across inference.
    let claimed=sqlx::query("UPDATE biz_compiler_flow SET pending=?,lease=?,expires_at=DATE_ADD(NOW(3),INTERVAL 180 SECOND),status='running',events=JSON_ARRAY() WHERE session_id=? AND user_id=? AND (lease IS NULL OR expires_at<NOW(3)) AND ((? AND pending IS NULL AND head->>'$.interrupt_id'=?) OR (NOT ? AND pending->>'$.request_id'=?))")
 .bind(&p).bind(&token).bind(id).bind(u).bind(fresh).bind(text(&p["interrupt_id"])).bind(fresh).bind(text(&p["request_id"])).execute(&s.db).await.map_err(AppError::upstream)?;
    if claimed.rows_affected() != 1 {
        return Err(conflict());
    }
    f.pending = Some(p.clone());
    let (state, notice) = match SESSION.scope(id.into(), f.drive(s, &p)).await {
        Ok(result) => result,
        Err(e) => {
            sqlx::query("UPDATE biz_compiler_flow SET status='failed',lease=NULL WHERE session_id=? AND lease=?").bind(id).bind(&token).execute(&s.db).await.map_err(AppError::upstream)?;
            return Err(e);
        }
    };
    let mut tx = s.db.begin().await.map_err(AppError::upstream)?;
    let update=sqlx::query("UPDATE biz_compiler_flow SET head=?,events=?,status=?,settings=IF(?,JSON_SET(settings,'$.difficulty',?),settings),pending=NULL,lease=NULL,expires_at=NULL WHERE session_id=? AND lease=?")
 .bind(&state).bind(&state["events"]).bind(text(&state["status"])).bind(p["difficulty"].is_string()).bind(text(&state["wait"]["difficulty"])).bind(id).bind(&token).execute(&mut *tx).await.map_err(AppError::upstream)?;
    if update.rows_affected() != 1 {
        return Err(conflict());
    }
    sqlx::query("INSERT INTO biz_compiler_action(session_id,request_id,action,before_checkpoint,interrupt_id,outcome,exercise_id) VALUES(?,?,?,?,?,?,?)")
 .bind(id).bind(text(&p["request_id"])).bind(text(&p["action"])).bind(head["checkpoint"].as_str()).bind(head["interrupt_id"].as_str()).bind(state["wait"]["outcome"].as_str()).bind(head["wait"]["exercise_id"].as_str()).execute(&mut *tx).await.map_err(AppError::upstream)?;
    tx.commit().await.map_err(AppError::upstream)?;
    let mut b = workbook(s, u, Some(id.into())).await?;
    b.notice = notice;
    Ok(b)
}
pub(super) fn routes(s: Arc<AppState>) -> Routes {
    Routes::new(s)
        .guarded(Method::POST, "/compiler/sessions", VOCAB_STUDY_VIEW, begin)
        .guarded(Method::GET, "/compiler/sessions", VOCAB_STUDY_VIEW, history)
        .guarded(
            Method::GET,
            "/compiler/sessions/{id}",
            VOCAB_STUDY_VIEW,
            show,
        )
        .guarded(
            Method::POST,
            "/compiler/sessions/{id}/resume",
            VOCAB_STUDY_VIEW,
            resume,
        )
        .guarded(
            Method::POST,
            "/compiler/sessions/{id}/branches",
            VOCAB_STUDY_VIEW,
            branch,
        )
        .guarded(
            Method::GET,
            "/compiler/sessions/{id}/events",
            VOCAB_STUDY_VIEW,
            events,
        )
}
#[utoipa::path(post,path="/api/v1/compiler/sessions",operation_id="compiler_begin",tag="vocab",
 summary="创建编译器会话",description="创建编译器会话。仅限会话所有者。",request_body=CreateFlow,
 extensions(("x-required-permission"=json!("vocab:study:view"))),
 responses((status=200,description="学习工作区",body=ApiEnvelope<Workbook>)))]
pub(crate) async fn begin(
    api: Api,
    u: CurrentUser,
    State(s): State<Arc<AppState>>,
    Json(body): Json<CreateFlow>,
) -> Response {
    api.result(
        async { create(&s, u.user_id, uuid(body.request_id)?, body.settings, None).await }.await,
    )
}
#[utoipa::path(get,path="/api/v1/compiler/sessions",operation_id="compiler_history",tag="vocab",
 summary="获取个人工作区与会话记录",description="获取个人工作区与会话记录。仅限会话所有者。",
 extensions(("x-required-permission"=json!("vocab:study:view"))),
 responses((status=200,description="学习工作区",body=ApiEnvelope<Workbook>)))]
pub(crate) async fn history(api: Api, u: CurrentUser, State(s): State<Arc<AppState>>) -> Response {
    api.result(async { workbook(&s, u.user_id, None).await }.await)
}
#[utoipa::path(get,path="/api/v1/compiler/sessions/{id}",operation_id="compiler_show",tag="vocab",
 summary="恢复个人学习会话",description="恢复个人学习会话。仅限会话所有者。",params(("id"=String,Path,description="会话编号")),
 extensions(("x-required-permission"=json!("vocab:study:view"))),
 responses((status=200,description="学习工作区",body=ApiEnvelope<Workbook>)))]
pub(crate) async fn show(
    api: Api,
    u: CurrentUser,
    State(s): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    api.result(async { workbook(&s, u.user_id, Some(uuid(id)?)).await }.await)
}
#[utoipa::path(post,path="/api/v1/compiler/sessions/{id}/resume",operation_id="compiler_resume",tag="vocab",
 summary="恢复当前中断",description="恢复当前中断。仅限会话所有者。",request_body=ResumeFlow,params(("id"=String,Path,description="会话编号")),
 extensions(("x-required-permission"=json!("vocab:study:view"))),
 responses((status=200,description="学习工作区",body=ApiEnvelope<Workbook>)))]
pub(crate) async fn resume(
    api: Api,
    u: CurrentUser,
    State(s): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<ResumeFlow>,
) -> Response {
    api.result(async { advance(&s, u.user_id, &uuid(id)?, Some(body)).await }.await)
}
#[utoipa::path(post,path="/api/v1/compiler/sessions/{id}/branches",operation_id="compiler_branch",tag="vocab",
 summary="从历史错题建立独立分支",description="从历史错题建立独立分支。仅限会话所有者。",request_body=ForkFlow,params(("id"=String,Path,description="会话编号")),
 extensions(("x-required-permission"=json!("vocab:study:view"))),
 responses((status=200,description="学习工作区",body=ApiEnvelope<Workbook>)))]
pub(crate) async fn branch(
    api: Api,
    u: CurrentUser,
    State(s): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<ForkFlow>,
) -> Response {
    api.result(
        async {
            create(
                &s,
                u.user_id,
                uuid(body.request_id)?,
                CompilerSettings {
                    level: "cet4".into(),
                    mode: "compile".into(),
                    difficulty: "normal".into(),
                    source: "random".into(),
                    target: String::new(),
                },
                Some((uuid(id)?, uuid(body.attempt_id)?)),
            )
            .await
        }
        .await,
    )
}
#[utoipa::path(get,path="/api/v1/compiler/sessions/{id}/events",operation_id="compiler_events",tag="vocab",
 summary="订阅本次工作流节点事件",description="订阅本次工作流节点事件。仅限会话所有者。",params(("id"=String,Path,description="会话编号")),
 extensions(("x-required-permission"=json!("vocab:study:view"))),
 responses((status=200,description="学习工作区",body=String,content_type="text/event-stream")))]
pub(crate) async fn events(
    api: Api,
    u: CurrentUser,
    State(s): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    if !matches!(exists(&s, u.user_id, &id).await, Ok(true)) {
        return api.error(missing());
    }
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(8);
    tokio::spawn(async move {
        let mut last = Value::Null;
        for _ in 0..100 {
            let Ok(f) = load(&s, u.user_id, &id).await else {
                break;
            };
            let data = json!({"status":f.status,"events":f.events});
            if data != last {
                if tx
                    .send(Ok(Event::default().data(data.to_string())))
                    .await
                    .is_err()
                {
                    break;
                }
                last = data;
            }
            if f.status != "running" || tx.is_closed() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        }
    });
    Sse::new(tokio_stream::wrappers::ReceiverStream::new(rx)).into_response()
}
