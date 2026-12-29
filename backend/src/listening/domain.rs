//! A published script is copied into the session. Only answered lines enter the receipt.
use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use utoipa::ToSchema;

#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct ListeningBrief {
    pub role: String,
    pub level: String,
}
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct ListeningScene {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<ListeningBrief>,
    pub id: String,
    pub version: u32,
    pub title: String,
    pub role: String,
    pub speaker: String,
    pub goal: String,
    pub background: String,
    pub start: String,
    pub receipt: String,
    pub finish: String,
}
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct ListeningOption {
    pub id: String,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct ListeningField {
    pub id: String,
    pub label: String,
    pub options: Vec<ListeningOption>,
}
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct ListeningPrompt {
    pub field: ListeningField,
    pub audio: String,
}
#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct ListeningLine {
    pub id: String,
    pub audio: String,
    pub line: String,
    pub translation: String,
    pub correct: String,
    pub phrase: String,
    pub meaning: String,
    pub tip: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Script {
    pub level: String,
    pub steps: Vec<ListeningLine>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub scene: ListeningScene,
    pub fields: Vec<ListeningField>,
    pub script: Script,
    pub marks: i64,
}

impl Snapshot {
    pub(super) fn valid(&self) -> AppResult<()> {
        if self.scene.version == 0
            || self.scene.id.is_empty()
            || self.scene.id.len() > 64
            || [
                &self.scene.title,
                &self.scene.role,
                &self.scene.speaker,
                &self.scene.goal,
                &self.scene.background,
                &self.scene.start,
                &self.scene.finish,
                &self.scene.receipt,
                &self.script.level,
            ]
            .iter()
            .any(|v| v.trim().is_empty())
        {
            return Err(AppError::validation(
                "scene",
                "场景版本、身份、发声角色或任务信息无效",
            ));
        }
        let steps = &self.script.steps;
        if !(1..=10).contains(&steps.len()) {
            return Err(AppError::validation("steps", "每个难度必须有 1～10 项"));
        }
        let mut ids = HashSet::new();
        for s in steps {
            let f = self
                .fields
                .iter()
                .find(|f| f.id == s.id)
                .ok_or_else(|| AppError::validation("id", "找不到听力字段"))?;
            if !ids.insert(&s.id)
                || self.fields.iter().filter(|f| f.id == s.id).count() != 1
                || [
                    &s.id,
                    &s.line,
                    &s.translation,
                    &s.phrase,
                    &s.meaning,
                    &s.tip,
                    &f.label,
                ]
                .iter()
                .any(|x| x.trim().is_empty())
                || !(if self.scene.brief.is_some() {
                    s.audio.strip_prefix("media/audio/").is_some_and(|key| {
                        key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit())
                    })
                } else {
                    s.audio.starts_with("listening/") && s.audio.ends_with(".wav")
                })
                || s.audio.contains("..")
            {
                return Err(AppError::validation(
                    "step",
                    "步骤重复、内容缺失或语音路径无效",
                ));
            }
            let mut options = HashSet::new();
            let mut labels = HashSet::new();
            if f.options.len() != 3
                || !f.options.iter().all(|o| {
                    !o.id.is_empty()
                        && options.insert(&o.id)
                        && labels.insert(&o.text)
                        && o.text.chars().any(|c| ('一'..='鿿').contains(&c))
                        && !o.text.chars().any(|c| c.is_ascii_alphabetic())
                })
                || !options.contains(&s.correct)
            {
                return Err(AppError::validation(
                    "options",
                    "需三个不同的中文选项和唯一有效答案",
                ));
            }
        }
        Ok(())
    }
    pub fn card(&self) -> ListeningCard {
        ListeningCard {
            scene: self.scene.clone(),
            level: self.script.level.clone(),
            total: self.script.steps.len(),
        }
    }
    fn prompt(&self, index: usize) -> ListeningPrompt {
        let s = &self.script.steps[index];
        ListeningPrompt {
            audio: s.audio.clone(),
            field: self
                .fields
                .iter()
                .find(|f| f.id == s.id)
                .expect("validated field")
                .clone(),
        }
    }
    pub fn mistakes(mut self, session: &ListeningSession) -> AppResult<Self> {
        if !session.done {
            return Err(AppError::conflict("请先完成原练习"));
        }
        self.script.steps.retain(|s| {
            session
                .answers
                .iter()
                .any(|a| a.line.id == s.id && a.points == 0)
        });
        if self.script.steps.is_empty() {
            return Err(AppError::conflict("全部录对"));
        }
        Ok(self)
    }
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
pub struct ListeningCard {
    pub scene: ListeningScene,
    pub level: String,
    pub total: usize,
}
#[derive(Serialize, Deserialize, ToSchema)]
pub struct ListeningAnswer {
    pub request_id: String,
    pub choice: String,
    pub selected: String,
    pub expected: String,
    pub label: String,
    pub line: ListeningLine,
    pub points: i64,
    pub replays: u32,
    pub slow: bool,
}
#[derive(Serialize, Deserialize, ToSchema)]
pub struct ListeningSession {
    pub id: String,
    pub card: ListeningCard,
    pub revision: u32,
    pub prompt: ListeningPrompt,
    pub heard: bool,
    pub answered: bool,
    pub done: bool,
    pub answers: Vec<ListeningAnswer>,
    pub score: i64,
    pub maximum: i64,
    pub review_of: Option<String>,
    pub time: String,
}
#[derive(Serialize, Deserialize, ToSchema)]
pub struct ListeningRecord {
    pub id: String,
    pub card: ListeningCard,
    pub done: bool,
    pub review_of: Option<String>,
    pub time: String,
    pub score: i64,
    pub maximum: i64,
    pub first: usize,
    pub assisted: usize,
    pub mistakes: Vec<String>,
}
#[derive(Serialize, ToSchema)]
pub struct ListeningHome {
    pub records: Vec<ListeningRecord>,
}
#[derive(Deserialize, ToSchema)]
pub struct ListeningStart {
    pub review_of: String,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ListeningAction {
    Heard,
    Answer,
    Next,
}
#[derive(Deserialize, ToSchema)]
pub struct ListeningMove {
    pub action: ListeningAction,
    pub step: String,
    pub revision: u32,
    pub request_id: String,
    pub choice: Option<String>,
    pub replays: u32,
    pub slow: bool,
}
impl ListeningSession {
    pub fn new(snapshot: &Snapshot, review_of: Option<String>) -> Self {
        Self {
            id: uuid::Uuid::now_v7().to_string(),
            card: snapshot.card(),
            revision: 0,
            prompt: snapshot.prompt(0),
            heard: false,
            answered: false,
            done: false,
            answers: vec![],
            score: 0,
            maximum: snapshot.marks * snapshot.script.steps.len() as i64,
            review_of,
            time: chrono::Utc::now().to_rfc3339(),
        }
    }
    pub fn summary(&self) -> ListeningRecord {
        let mut r = ListeningRecord {
            id: self.id.clone(),
            card: self.card.clone(),
            done: self.done,
            review_of: self.review_of.clone(),
            time: self.time.clone(),
            score: self.score,
            maximum: self.maximum,
            first: 0,
            assisted: 0,
            mistakes: vec![],
        };
        for a in &self.answers {
            if a.points == 0 {
                r.mistakes.push(a.label.clone());
            } else if a.slow || a.replays > 0 {
                r.assisted += 1;
            } else {
                r.first += 1;
            }
        }
        r
    }
    /// Under the session row lock a stale revision or duplicate just reads the latest receipt.
    pub fn apply(&mut self, s: &Snapshot, m: ListeningMove) -> AppResult<bool> {
        if self.done
            || self.revision != m.revision
            || self.prompt.field.id != m.step
            || self.answers.iter().any(|a| a.request_id == m.request_id)
        {
            return Ok(false);
        }
        match m.action {
            ListeningAction::Heard if !self.heard => {
                self.heard = true;
                return Ok(true);
            }
            ListeningAction::Answer if self.heard && !self.answered => {
                let line = s.script.steps[self.answers.len()].clone();
                let f = &self.prompt.field;
                let option = |id: &str| {
                    f.options
                        .iter()
                        .find(|o| o.id == id)
                        .map(|o| o.text.clone())
                        .ok_or_else(|| AppError::validation("choice", "无效的选项"))
                };
                let choice = m.choice.unwrap_or_default();
                let points = if choice == line.correct { s.marks } else { 0 };
                if uuid::Uuid::parse_str(&m.request_id).is_err() {
                    return Err(AppError::validation("request_id", "无效的提交编号"));
                }
                self.answers.push(ListeningAnswer {
                    request_id: m.request_id,
                    selected: option(&choice)?,
                    expected: option(&line.correct)?,
                    label: f.label.clone(),
                    line,
                    points,
                    choice,
                    replays: m.replays,
                    slow: m.slow,
                });
                self.score += points;
                self.answered = true;
            }
            ListeningAction::Next if self.answered => {
                if self.answers.len() == s.script.steps.len() {
                    self.done = true;
                } else {
                    self.prompt = s.prompt(self.answers.len());
                    self.answered = false;
                    self.heard = false;
                }
            }
            _ => return Ok(false),
        }
        self.revision += 1;
        self.time = chrono::Utc::now().to_rfc3339();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice::scoring::FULL_MARKS;
    // Legacy recordings must remain playable for existing receipts.
    #[derive(Deserialize)]
    struct Config {
        #[serde(flatten)]
        scene: ListeningScene,
        fields: Vec<ListeningField>,
        levels: Vec<Script>,
    }
    fn catalog() -> AppResult<Vec<Snapshot>> {
        let configs: Vec<Config> =
            serde_json::from_str(include_str!("../../../contracts/listening.json"))
                .map_err(AppError::internal)?;
        let mut result = vec![];
        let mut keys = HashSet::new();
        for c in configs {
            for script in c.levels {
                if !keys.insert((c.scene.id.clone(), script.level.clone())) {
                    return Err(AppError::validation("level", "场景难度重复"));
                }
                let snapshot = Snapshot {
                    scene: c.scene.clone(),
                    fields: c.fields.clone(),
                    script,
                    marks: FULL_MARKS,
                };
                snapshot.valid()?;
                result.push(snapshot);
            }
        }
        Ok(result)
    }

    fn config(n: usize) -> Snapshot {
        let mut s = catalog()
            .unwrap()
            .into_iter()
            .find(|s| s.script.level == "进阶")
            .unwrap();
        let field = s.fields[0].clone();
        let line = s.script.steps[0].clone();
        s.fields.clear();
        s.script.steps.clear();
        for i in 0..n {
            let mut field = field.clone();
            let mut line = line.clone();
            field.id = i.to_string();
            line.id = field.id.clone();
            s.fields.push(field);
            s.script.steps.push(line);
        }
        s
    }
    #[test]
    fn step_count_and_answer_references() {
        for n in [0, 11] {
            assert!(config(n).valid().unwrap_err().to_string().contains("1～10"));
        }
        let mut s = config(1);
        s.script.steps[0].correct = "absent".into();
        assert!(s.valid().is_err());
        let mut s = config(1);
        s.fields[0].options[1] = s.fields[0].options[0].clone();
        assert!(s.valid().is_err());
        let mut s = config(1);
        s.script.steps[0].audio.clear();
        assert!(s.valid().is_err());
    }
    #[test]
    fn ordered_sessions_and_immutable_version() {
        for n in [1, 6, 10] {
            let mut published = config(n);
            published.valid().unwrap();
            let saved = serde_json::to_string(&published).unwrap();
            published.scene.version += 1;
            published.script.steps[0].correct = "main-1".into();
            let snapshot: Snapshot = serde_json::from_str(&saved).unwrap();
            let mut p = ListeningSession::new(&snapshot, None);
            assert_ne!(p.card.scene.version, published.scene.version);
            for i in 0..n {
                for action in [
                    ListeningAction::Heard,
                    ListeningAction::Answer,
                    ListeningAction::Next,
                ] {
                    let m = ListeningMove {
                        action,
                        step: i.to_string(),
                        request_id: uuid::Uuid::now_v7().to_string(),
                        revision: p.revision,
                        choice: Some("main-2".into()),
                        replays: 0,
                        slow: false,
                    };
                    assert!(p.apply(&snapshot, m).unwrap());
                }
            }
            assert!(p.done);
            assert_eq!(p.score, 10 * n as i64);
            assert_eq!(p.summary().first, n);
        }
    }
    #[test]
    fn all_published_media_are_present() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/public");
        for snapshot in catalog().unwrap() {
            assert!(root.join(&snapshot.scene.background).is_file());
            for line in snapshot.script.steps {
                let data = std::fs::read(root.join(line.audio)).unwrap();
                assert!(data.len() > 44 && data.starts_with(b"RIFF") && &data[8..12] == b"WAVE");
            }
        }
    }
}
