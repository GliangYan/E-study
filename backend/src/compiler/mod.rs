//! A learner's workbook over immutable exercises.
pub mod flow;
mod pool;
mod rules;
mod workspace;
use crate::{
    auth::extract::CurrentUser,
    error::{AppError, AppResult},
    permission::seed::VOCAB_STUDY_VIEW,
    response::{Api, ApiEnvelope},
    routes::Routes,
    state::AppState,
};
use axum::{Json, extract::State, http::Method, response::Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use utoipa::ToSchema;
use uuid::Uuid;

// Bump for any incompatible prompt, exercise or grading rule change.
const VERSION: &str = "v2";
#[derive(Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CompilerSettings {
    level: String,
    difficulty: String,
    mode: String,
    source: String,
    #[serde(default)]
    target: String,
}
impl CompilerSettings {
    fn validate(&self) -> AppResult<()> {
        if !matches!(self.level.as_str(), "cet4" | "cet6" | "personal")
            || !matches!(self.difficulty.as_str(), "easy" | "normal" | "hard")
            || !matches!(
                self.mode.as_str(),
                "compile" | "debug" | "refactor" | "unit"
            )
            || !matches!(
                self.source.as_str(),
                "random" | "today" | "weak" | "wrong" | "personal" | "due"
            )
            || self.target.len() > 64
            || (!self.target.is_empty() && self.mode != "refactor")
        {
            return Err(AppError::validation("settings", "练习设置不正确"));
        }
        Ok(())
    }
    fn spec(&self) -> String {
        format!("{VERSION}:{}:{}:{}", self.level, self.mode, self.difficulty)
    }
    fn request(&self, operation: &str, words: Value) -> Value {
        json!({"operation":operation,"words":words,"difficulty":self.difficulty,"mode":self.mode,"level":self.level})
    }
}
#[derive(Deserialize, ToSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum CompilerCommand {
    Open {
        session: Option<String>,
    },
    Start {
        settings: CompilerSettings,
        request_id: String,
    },
    Hint {
        session: String,
        id: String,
        step: i32,
    },
    Reveal {
        session: String,
        id: String,
    },
    Submit {
        session: String,
        id: String,
        answer: String,
        style: String,
        request_id: String,
    },
}
#[derive(Serialize, ToSchema)]
pub struct Workbook {
    session: Option<String>,
    settings: Option<CompilerSettings>,
    preferred: String,
    tasks: Vec<Value>,
    history: Vec<Value>,
    records: Vec<Value>,
    summary: Value,
    notice: String,
    workflow: Option<Value>,
}
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state.clone())
        .guarded(Method::POST, "/compiler", VOCAB_STUDY_VIEW, command)
        .merge(flow::routes(state))
}
#[utoipa::path(post,path="/api/v1/compiler",operation_id="english_compiler",tag="vocab",
 summary="英语编译器",description="打开本人的练习，按词库创建任务，逐级提示、查看参考答案或提交英文。仅主动创建和提交可能使用模型。",
 request_body=CompilerCommand,extensions(("x-required-permission" = json!("vocab:study:view"))),
 responses((status=200,description="当前用户的工作区，未解锁内容不下发",body=ApiEnvelope<Workbook>)))]
pub(crate) async fn command(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Json(cmd): Json<CompilerCommand>,
) -> Response {
    api.result(execute(&state, user.user_id, cmd).await)
}
fn uuid(id: String) -> AppResult<String> {
    Uuid::parse_str(&id)
        .map(|u| u.to_string())
        .map_err(|_| AppError::validation("id", "无效的练习编号"))
}
async fn execute(s: &AppState, uid: i64, cmd: CompilerCommand) -> AppResult<Workbook> {
    // The legacy endpoint can still read workbooks, but may never bypass a graph interrupt.
    if let CompilerCommand::Hint { session, .. }
    | CompilerCommand::Reveal { session, .. }
    | CompilerCommand::Submit { session, .. } = &cmd
        && flow::exists(s, uid, session).await?
    {
        return Err(AppError::conflict("请通过会话恢复接口提交"));
    }
    let mut notice = String::new();
    let session = match cmd {
        CompilerCommand::Open { session } => session.map(uuid).transpose()?,
        CompilerCommand::Start {
            settings,
            request_id,
        } => {
            settings.validate()?;
            let id = uuid(request_id)?;
            let existing: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM biz_compiler_session WHERE id=? AND user_id=?)",
            )
            .bind(&id)
            .bind(uid)
            .fetch_one(&s.db)
            .await
            .map_err(AppError::upstream)?;
            if !existing {
                notice = pool::start(s, uid, &id, &settings).await?;
            }
            Some(id)
        }
        CompilerCommand::Hint { session, id, step } => {
            let session = uuid(session)?;
            if !(1..=3).contains(&step) {
                return Err(AppError::validation("step", "提示级别有误"));
            }
            sqlx::query("UPDATE biz_compiler_task t JOIN biz_compiler_session s ON s.id=t.session_id SET t.hints=? WHERE s.user_id=? AND t.session_id=? AND t.exercise_id=? AND t.hints=?")
 .bind(step).bind(uid).bind(&session).bind(uuid(id)?).bind(step-1).execute(&s.db).await.map_err(AppError::upstream)?;
            Some(session)
        }
        CompilerCommand::Reveal { session, id } => {
            let session = uuid(session)?;
            sqlx::query("UPDATE biz_compiler_task t JOIN biz_compiler_session s ON s.id=t.session_id SET t.revealed=TRUE WHERE s.user_id=? AND t.session_id=? AND t.exercise_id=?")
 .bind(uid).bind(&session).bind(uuid(id)?).execute(&s.db).await.map_err(AppError::upstream)?;
            Some(session)
        }
        CompilerCommand::Submit {
            session,
            id,
            answer,
            style,
            request_id,
        } => {
            let session = uuid(session)?;
            workspace::submit(
                s,
                uid,
                &session,
                &uuid(id)?,
                answer,
                &style,
                &uuid(request_id)?,
            )
            .await?;
            Some(session)
        }
    };
    workspace::load(s, uid, session, notice).await
}

// Per-user in-flight lock and one-minute quota. No SQL transaction during inference.
async fn infer(s: &AppState, uid: i64, req: &Value) -> AppResult<Value> {
    let key = format!("{}compiler:{uid}", s.config.redis.key_prefix);
    let token = Uuid::now_v7().to_string();
    let mut redis = s.redis.clone();
    let allowed: i32 = redis::Script::new(
        r#"
 if redis.call('EXISTS',KEYS[1])==1 then return 0 end
 local n=redis.call('INCR',KEYS[2])
 if n==1 then redis.call('EXPIRE',KEYS[2],60) end
 if n>12 then return 0 end
 redis.call('SET',KEYS[1],ARGV[1],'EX',150)
 return 1"#,
    )
    .key(&key)
    .key(format!("{key}:count"))
    .arg(&token)
    .invoke_async(&mut redis)
    .await
    .map_err(AppError::upstream)?;
    if allowed == 0 {
        return Err(AppError::RateLimited);
    }
    let result = s.ai.compiler(req).await;
    let _: Result<i32, _> = redis::Script::new(
        "if redis.call('GET',KEYS[1])==ARGV[1] then return redis.call('DEL',KEYS[1]) end return 0",
    )
    .key(key)
    .arg(token)
    .invoke_async(&mut redis)
    .await;
    let reply = result.map_err(|e| match e {
        crate::infra::ai::AiFailure::NotConfigured => AppError::rejected(
            "AI_UNAVAILABLE",
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "英语编译器未配置语言模型，请检查 AI_LLM 配置",
        ),
        _ => AppError::from(e),
    })?;
    sqlx::query(
        "INSERT INTO biz_compiler_usage(user_id,operation,meta,session_id) VALUES(?,?,?,?)",
    )
    .bind(uid)
    .bind(req["operation"].as_str())
    .bind(&reply["meta"])
    .bind(flow::SESSION.try_with(Clone::clone).ok())
    .execute(&s.db)
    .await
    .map_err(AppError::upstream)?;
    if reply["payload"].is_null() {
        return Err(AppError::conflict("模型未返回符合要求的结果，请重试"));
    }
    Ok(reply["payload"].clone())
}
