//! Generate once at start. Every operation after insertion uses the ordinary immutable snapshot.
use super::{domain::*, repository};
use crate::{
    ai::contract::Speaker,
    error::{AppError, AppResult, RefusalDetail},
    infra::ai::AiFailure,
    media::store::audio_key,
    practice::{
        quota::{DailyQuota, Taken},
        scoring::FULL_MARKS,
    },
    state::AppState,
};
use axum::http::StatusCode;
use rand::seq::SliceRandom;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use tokio::task::JoinSet;

#[derive(Deserialize)]
pub(crate) struct Task {
    title: String,
    role: String,
    speaker: String,
    setting: String,
    items: Vec<Item>,
}
#[derive(Deserialize)]
struct Item {
    label: String,
    line: String,
    translation: String,
    answer: String,
    distractors: [String; 2],
    phrase: String,
    meaning: String,
    tip: String,
}

impl ListeningBrief {
    fn normalize(&mut self) -> AppResult<String> {
        self.role = self.role.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.role.chars().count() > 20 {
            return Err(AppError::validation("role", "角色最多 20 字"));
        }
        if !matches!(self.level.as_str(), "基础" | "进阶" | "挑战") {
            return Err(AppError::validation("level", "请选择听力难度"));
        }
        // Preserve the lookup key of existing role-only rounds for repeat detection.
        let key = serde_json::to_vec(&["", self.role.as_str(), ""]).map_err(AppError::internal)?;
        let digest = Sha256::digest(key);
        let suffix: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("generated-{suffix}"))
    }
}
pub async fn start(
    state: &AppState,
    user: i64,
    mut brief: ListeningBrief,
) -> AppResult<ListeningSession> {
    let id = brief.normalize()?;
    // Independent counter, same configured ceiling as dialogue.
    let quota = DailyQuota::new(
        state.redis.clone(),
        &format!("{}listening:", state.config.redis.key_prefix),
        state.config.practice.daily_session_limit,
    );
    let mut reservation = match quota.reserve(user).await? {
        Taken::Counted(reservation) => reservation,
        Taken::Full(wait) => {
            return Err(AppError::rejected_with_data(
                "PRACTICE_LIMIT_REACHED",
                StatusCode::TOO_MANY_REQUESTS,
                "今天的听力生成次数已用完，仍可续练或复习错项",
                RefusalDetail::waiting(wait),
            ));
        }
    };
    let result = create(state, user, brief, id).await;
    if result.is_ok() {
        reservation.keep()
    } else {
        reservation.release().await
    }
    result
}

async fn create(
    state: &AppState,
    user: i64,
    brief: ListeningBrief,
    id: String,
) -> AppResult<ListeningSession> {
    let previous = sqlx::query_scalar::<_, Json<Snapshot>>(
        "SELECT snapshot FROM biz_listening_session WHERE user_id=?
        AND snapshot->>'$.scene.id'=? AND snapshot->>'$.script.level'=?
        AND JSON_TYPE(progress->'$.review_of')='NULL' ORDER BY id DESC LIMIT 1",
    )
    .bind(user)
    .bind(&id)
    .bind(&brief.level)
    .fetch_optional(&state.db)
    .await
    .map_err(AppError::upstream)?
    .map(|s| {
        s.0.script
            .steps
            .into_iter()
            .map(|i| i.line)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    let input = serde_json::json!({"role":brief.role,"level":brief.level,"previous":previous,"topic":"","speaker":""});
    let task = state.ai.listening(&input).await?;
    let voice = if rand::random() {
        Speaker::OtherFemale
    } else {
        Speaker::OtherMale
    };
    let snapshot = task.snapshot(brief, id, voice)?;
    let mut jobs = JoinSet::new();
    for step in &snapshot.script.steps {
        let (speech, ai, media, line) = (
            state.speech.clone(),
            state.ai.clone(),
            state.media.clone(),
            step.line.clone(),
        );
        jobs.spawn(async move {
            speech.read(&ai, &media, voice, line.clone()).await;
            media.has_audio(voice, &line)
        });
    }
    while let Some(result) = jobs.join_next().await {
        if !result.map_err(AppError::internal)? {
            return Err(AppError::rejected(
                "AI_UNAVAILABLE",
                StatusCode::SERVICE_UNAVAILABLE,
                "本局语音未能完整生成，请稍后重试。本次不扣次数。",
            ));
        }
    }
    let session = ListeningSession::new(&snapshot, None);
    repository::insert(&state.db, user, &snapshot, &session).await?;
    Ok(session)
}
impl Task {
    fn snapshot(self, brief: ListeningBrief, id: String, voice: Speaker) -> AppResult<Snapshot> {
        if self.items.len() != 6 {
            return Err(AiFailure::Unusable.into());
        }
        let mut fields = Vec::new();
        let mut steps = Vec::new();
        for (index, item) in self.items.into_iter().enumerate() {
            let field = format!("item-{}", index + 1);
            let [a, b] = item.distractors;
            let mut choices = [(item.answer, true), (a, false), (b, false)];
            choices.shuffle(&mut rand::rng());
            let mut correct = String::new();
            let options = choices
                .into_iter()
                .enumerate()
                .map(|(i, (text, right))| {
                    let id = format!("{field}-{i}");
                    if right {
                        correct = id.clone();
                    }
                    ListeningOption { id, text }
                })
                .collect();
            fields.push(ListeningField {
                id: field.clone(),
                label: item.label,
                options,
            });
            steps.push(ListeningLine {
                id: field,
                audio: format!("media/audio/{}", audio_key(voice, &item.line)),
                line: item.line,
                translation: item.translation,
                correct,
                phrase: item.phrase,
                meaning: item.meaning,
                tip: item.tip,
            });
        }
        let background = match self.setting.as_str() {
            "restaurant" => "listening/restaurant/counter.jpg",
            "hotel" => "listening/hotel/counter.jpg",
            "taxi" => "listening/taxi/driver.jpg",
            _ => "listening/neutral.svg",
        };
        let snapshot = Snapshot {
            fields,
            script: Script {
                level: brief.level.clone(),
                steps,
            },
            marks: FULL_MARKS,
            scene: ListeningScene {
                id,
                version: 1,
                title: self.title,
                role: self.role,
                goal: format!("请听{}说英语，记录关键信息", self.speaker),
                speaker: self.speaker,
                background: background.into(),
                start: "随机生成".into(),
                receipt: "任务记录".into(),
                finish: "核对记录".into(),
                brief: Some(brief),
            },
        };
        snapshot.valid().map_err(|_| AiFailure::Unusable)?;
        Ok(snapshot)
    }
}
