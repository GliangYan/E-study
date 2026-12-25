//! One practice session: starting it, playing it, and looking back on it.
//!
//! - **Starting** takes a place in the player's day first ([`DailyQuota`]),
//!   then asks the AI service for a dialogue. As soon as the dialogue is in
//!   hand the two pictures and the first turn's spoken lines are asked for,
//!   all at once; only then is anything kept. What does not end in a session
//!   a model wrote is neither kept nor counted.
//! - **Playing**: every change to a session is made under its row's lock, so
//!   two requests at once take turns. A session is its player's alone.
//! - **Reading aloud**: when a turn is asked for, the lines of it that have
//!   no file are read, all at once, and waited for no longer than
//!   `[practice] speech_wait_secs`. A line that has not arrived is simply
//!   silent, and is there for whoever asks next.
//!
//! What the player typed and what the model wrote go into the AI calls and
//! into the rows, and never into the log.

use std::{sync::Arc, time::Instant};

use axum::http::StatusCode;
use sqlx::{MySql, Transaction};

use crate::{
    ai::contract::{
        DialogueOption, DialogueRequest, IllustrationKind, IllustrationRequest, Mode,
        SPEECH_TEXT_MAX, Scenario, Speaker,
    },
    auth::extract::CurrentUser,
    error::{AppError, AppResult, RefusalDetail},
    infra::ai::AiFailure,
    media::MediaStore,
    practice::{
        domain::{
            AttemptView, CATEGORIES, Level, MAX_TURNS, MIN_TURNS, NewSession, OPTIONS_PER_TURN,
            Played, PracticeSessionView, ReviewView, SessionRow, SessionStatus, Source, Suggestion,
            TOPIC_MAX_CHARS, TurnRow, TurnStatus, TurnView, is_what_was_asked_for, read_back,
            speaker_of, suggestions,
        },
        quota::{DailyQuota, Taken},
        repository,
        scoring::{MAX_TRIES, earned},
    },
    state::AppState,
};

pub struct PracticeService {
    state: Arc<AppState>,
}

impl PracticeService {
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }

    /// A few things the page may offer to put in the box.
    pub fn suggestions() -> Vec<Suggestion> {
        suggestions()
    }

    /// Start a session: about `topic`, or about a category picked here when
    /// there is none. It waits for the AI service to write the dialogue, and
    /// answers only once the session is there to be played — or with why it
    /// is not.
    pub async fn start(
        &self,
        user_id: i64,
        topic: Option<String>,
        difficulty: &str,
    ) -> AppResult<PracticeSessionView> {
        let topic = topic_of(topic)?;
        let level = level_of(difficulty)?;
        let category = topic.is_none().then(|| pick(CATEGORIES));
        let asked = DialogueRequest {
            mode: if topic.is_some() {
                Mode::Given
            } else {
                Mode::Random
            },
            topic: topic.clone(),
            category: category.map(str::to_owned),
            difficulty: level.into(),
            min_turns: MIN_TURNS,
            max_turns: MAX_TURNS,
        };

        // The player's day is counted before anything is asked of the AI
        // service: no number of requests at once gets past the limit.
        let quota = DailyQuota::from_state(&self.state);
        let mut reservation = match quota.reserve(user_id).await? {
            Taken::Full(wait) => return Err(day_is_full(wait)),
            Taken::Counted(reservation) => reservation,
        };
        let started = self.write(user_id, &asked, topic.as_deref(), level).await;
        match &started {
            Ok(session) if !session.demo => reservation.keep(),
            // No dialogue, or one nobody wrote: the day gets the place back.
            Ok(_) | Err(_) => reservation.release().await,
        }
        started
    }

    /// The session as it stands, with the turn being played — read aloud.
    pub async fn get(&self, user: &CurrentUser, id: &str) -> AppResult<PracticeSessionView> {
        let session = self.owned(user.user_id, id).await?;
        let turn = if session.status == SessionStatus::Active {
            Some(
                repository::turn(&self.state.db, session.id, i64::from(session.current_turn))
                    .await?
                    .ok_or_else(|| AppError::bug("a session has no row for its current turn"))?,
            )
        } else {
            None
        };
        self.view(session, turn).await
    }

    /// Choose an option in the turn being played.
    pub async fn attempt(
        &self,
        user: &CurrentUser,
        id: &str,
        turn_no: i64,
        choice: i64,
    ) -> AppResult<AttemptView> {
        if !(0..OPTIONS_PER_TURN as i64).contains(&choice) {
            return Err(AppError::validation(
                "choice",
                "选项是 0 到 3：选了第几个，从 0 数起",
            ));
        }
        let mut kept = self.begin().await?;
        let (session, turn) = locked_turn(&mut kept, user.user_id, id, turn_no).await?;
        let options: Vec<DialogueOption> = read_back(&turn.options_json)?;
        let chosen = &options[choice as usize];
        let mut attempts: Vec<i64> = read_back(&turn.attempts_json)?;
        // A second click on an option already found wrong is not a second try.
        if attempts.contains(&choice) {
            return Err(option_already_tried());
        }
        attempts.push(choice);
        let tries = attempts.len();
        let solved_on_try = chosen.correct.then_some(tries);
        let over = solved_on_try.is_some() || tries >= MAX_TRIES;
        if over {
            // Three wrong and the answer is shown: the turn is over all the same.
            let status = if solved_on_try.is_some() {
                TurnStatus::Answered
            } else {
                TurnStatus::Revealed
            };
            let on_try = solved_on_try
                .map(|try_| i8::try_from(try_).expect("a turn allows three tries, no more"));
            let points = earned(
                solved_on_try.map(|try_| u8::try_from(try_).expect("three tries")),
                turn.hint_used,
            );
            repository::record_choice(
                &mut kept,
                session.id,
                turn_no,
                &attempts,
                Some((status, on_try, points)),
            )
            .await?;
            repository::move_on(
                &mut kept,
                session.id,
                turn_no == i64::from(session.total_turns),
                points,
                solved_on_try == Some(1),
                turn.hint_used,
            )
            .await?;
        } else {
            repository::record_choice(&mut kept, session.id, turn_no, &attempts, None).await?;
        }
        kept.commit().await.map_err(AppError::upstream)?;
        let played = self.played(user.user_id, id, turn_no).await?;
        Ok(AttemptView {
            correct: chosen.correct,
            why: chosen.why.clone(),
            turn: played.turn,
            session: played.session,
        })
    }

    /// Take the hint of the turn being played. However many times it is
    /// asked for, it costs the turn once.
    pub async fn hint(&self, user: &CurrentUser, id: &str, turn_no: i64) -> AppResult<Played> {
        let mut kept = self.begin().await?;
        let (session, turn) = locked_turn(&mut kept, user.user_id, id, turn_no).await?;
        if !turn.hint_used {
            repository::take_hint(&mut kept, session.id, turn_no).await?;
        }
        kept.commit().await.map_err(AppError::upstream)?;
        self.played(user.user_id, id, turn_no).await
    }

    /// Give the turn being played up and see its answer. The turn is over,
    /// and worth nothing.
    pub async fn reveal(&self, user: &CurrentUser, id: &str, turn_no: i64) -> AppResult<Played> {
        let mut kept = self.begin().await?;
        let (session, turn) = locked_turn(&mut kept, user.user_id, id, turn_no).await?;
        let attempts: Vec<i64> = read_back(&turn.attempts_json)?;
        let points = earned(None, turn.hint_used);
        repository::record_choice(
            &mut kept,
            session.id,
            turn_no,
            &attempts,
            Some((TurnStatus::Revealed, None, points)),
        )
        .await?;
        repository::move_on(
            &mut kept,
            session.id,
            turn_no == i64::from(session.total_turns),
            points,
            false,
            turn.hint_used,
        )
        .await?;
        kept.commit().await.map_err(AppError::upstream)?;
        self.played(user.user_id, id, turn_no).await
    }

    /// Give the session up. What was scored stays scored; there is no
    /// summary, for it was not finished.
    pub async fn abandon(&self, user: &CurrentUser, id: &str) -> AppResult<PracticeSessionView> {
        let mut kept = self.begin().await?;
        let mut session = repository::lock(&mut kept, id, user.user_id)
            .await?
            .ok_or_else(no_such_session)?;
        if session.status != SessionStatus::Active {
            return Err(session_finished());
        }
        repository::abandon(&mut kept, session.id).await?;
        kept.commit().await.map_err(AppError::upstream)?;
        session.status = SessionStatus::Abandoned;
        PracticeSessionView::of(session, None)
    }

    /// Every turn of a finished session, answers and all. A session still
    /// being played has nothing to look back on.
    pub async fn review(&self, user: &CurrentUser, id: &str) -> AppResult<ReviewView> {
        let session = self.owned(user.user_id, id).await?;
        if session.status == SessionStatus::Active {
            return Err(session_not_finished());
        }
        let other = session.other_speaker()?;
        let turns = repository::turns(&self.state.db, session.id)
            .await?
            .iter()
            .map(|turn| TurnView::of(turn, &self.state.media, other))
            .collect::<AppResult<Vec<_>>>()?;
        Ok(ReviewView {
            session: PracticeSessionView::of(session, None)?,
            turns,
        })
    }

    /// Ask for the dialogue and keep what came of it: the session with
    /// every turn, its pictures when there are any.
    async fn write(
        &self,
        user_id: i64,
        asked: &DialogueRequest,
        topic: Option<&str>,
        level: Level,
    ) -> AppResult<PracticeSessionView> {
        let waited = Instant::now();
        let dialogue = self.state.ai.dialogue(asked).await?;
        // The AI service holds what it answers to this. It is held to it
        // once more here: a turn with two right answers cannot be played,
        // and nothing is kept that is not whole.
        if !is_what_was_asked_for(&dialogue) {
            return Err(AiFailure::Unusable.into());
        }
        let scenario = &dialogue.scenario;
        let first = &dialogue.turns[0];
        let unread: Vec<_> = unread(
            &self.state.media,
            speaker_of(scenario.other_gender),
            &first.other_line,
            first.options.iter().map(|option| option.text.clone()),
        )
        .collect();
        let ((scene, portrait), ()) = tokio::join!(
            async {
                tokio::join!(
                    self.picture(IllustrationKind::Scene, scenario),
                    self.picture(IllustrationKind::Portrait, scenario),
                )
            },
            self.read_aloud(unread),
        );

        let public_id = uuid::Uuid::now_v7().to_string();
        let mut kept = self.begin().await?;
        repository::insert(
            &mut kept,
            &NewSession {
                public_id: &public_id,
                user_id,
                source: if topic.is_some() {
                    Source::Given
                } else {
                    Source::Random
                },
                topic: topic.unwrap_or_default(),
                difficulty: level,
                scenario,
                turns: &dialogue.turns,
                meta: &dialogue.meta,
                scene_image: scene.as_deref(),
                portrait_image: portrait.as_deref(),
            },
        )
        .await?;
        kept.commit().await.map_err(AppError::upstream)?;
        // Not what it is about: the topic is the player's own words.
        tracing::info!(
            turns = dialogue.turns.len(),
            demo = dialogue.meta.demo,
            pictures = usize::from(scene.is_some()) + usize::from(portrait.is_some()),
            elapsed_ms = u64::try_from(waited.elapsed().as_millis()).unwrap_or(u64::MAX),
            "a practice session was started"
        );

        // What is said of the session is what was kept, read back. Its
        // first turn's lines were asked for above: asked for again here,
        // they would be asked for twice.
        let session = repository::find(&self.state.db, &public_id, user_id)
            .await?
            .ok_or_else(|| AppError::bug("a session that was just written is gone"))?;
        let turn = repository::turn(&self.state.db, session.id, 1)
            .await?
            .ok_or_else(|| AppError::bug("a session that was just written has no first turn"))?;
        self.standing(session, Some(turn))
    }

    /// The session as it stands, with the turn being played read aloud: the
    /// lines of it that have no file are asked for now.
    async fn view(
        &self,
        session: SessionRow,
        turn: Option<TurnRow>,
    ) -> AppResult<PracticeSessionView> {
        let other = session.other_speaker()?;
        if let Some(pending) = turn
            .as_ref()
            .filter(|turn| turn.status == TurnStatus::Pending)
        {
            let options: Vec<DialogueOption> = read_back(&pending.options_json)?;
            let unread: Vec<_> = unread(
                &self.state.media,
                other,
                &pending.other_line,
                options.iter().map(|option| option.text.clone()),
            )
            .collect();
            self.read_aloud(unread).await;
        }
        self.standing(session, turn)
    }

    /// The session as it stands, asking for nothing. The session's view
    /// carries only the turn being played; any other turn is left out.
    fn standing(
        &self,
        session: SessionRow,
        turn: Option<TurnRow>,
    ) -> AppResult<PracticeSessionView> {
        let other = session.other_speaker()?;
        let turn = match turn {
            Some(turn) if turn.status == TurnStatus::Pending => {
                Some(TurnView::of(&turn, &self.state.media, other)?)
            }
            _ => None,
        };
        PracticeSessionView::of(session, turn)
    }

    /// The turn that was just played, and the session as it stands: read
    /// back after the change, so that what is said is what was kept.
    async fn played(&self, user_id: i64, id: &str, turn_no: i64) -> AppResult<Played> {
        let session = self.owned(user_id, id).await?;
        let turn = repository::turn(&self.state.db, session.id, turn_no)
            .await?
            .ok_or_else(|| AppError::bug("a turn that was just written is gone"))?;
        Ok(Played {
            turn: TurnView::of(&turn, &self.state.media, session.other_speaker()?)?,
            session: PracticeSessionView::of(session, None)?,
        })
    }

    /// The session, if it is the player's. Somebody else's is not found, as
    /// far as they are told.
    async fn owned(&self, user_id: i64, id: &str) -> AppResult<SessionRow> {
        repository::find(&self.state.db, id, user_id)
            .await?
            .ok_or_else(no_such_session)
    }

    async fn begin(&self) -> AppResult<Transaction<'static, MySql>> {
        self.state.db.begin().await.map_err(AppError::upstream)
    }

    /// A picture of the scenario, kept under the hash of its bytes. It is
    /// welcome and not required: without it the session goes on.
    async fn picture(&self, kind: IllustrationKind, scenario: &Scenario) -> Option<String> {
        let drawn = IllustrationRequest {
            kind,
            scenario: scenario.clone(),
        };
        match self.state.ai.illustration(&drawn).await {
            Ok(bytes) => match self.state.media.put_image(&bytes).await {
                Ok(key) => Some(key),
                Err(error) => {
                    tracing::warn!(%error, "a picture that was drawn could not be kept");
                    None
                }
            },
            // Why is said by the client; this only means the session has no such picture.
            Err(_) => None,
        }
    }

    /// Queue the lines that have no file and wait for them no
    /// longer than `[practice] speech_wait_secs`. Those not done by then go
    /// on: what they bring is kept, and is there for whoever asks next.
    async fn read_aloud(&self, lines: Vec<(Speaker, String)>) {
        if lines.is_empty() {
            return;
        }
        let mut reading = tokio::task::JoinSet::new();
        for (speaker, text) in lines {
            let ai = self.state.ai.clone();
            let media = self.state.media.clone();
            let speech = self.state.speech.clone();
            reading.spawn(async move {
                speech.read(&ai, &media, speaker, text).await;
            });
        }
        let wait = self.state.config.practice.speech_wait();
        // However many are done by then is how many this request waits for.
        let _ = tokio::time::timeout(wait, async { while reading.join_next().await.is_some() {} })
            .await;
        reading.detach_all();
    }
}

/// The session and the turn being played, both held until `kept` ends.
async fn locked_turn(
    kept: &mut Transaction<'_, MySql>,
    user_id: i64,
    id: &str,
    turn_no: i64,
) -> AppResult<(SessionRow, TurnRow)> {
    let session = repository::lock(kept, id, user_id)
        .await?
        .ok_or_else(no_such_session)?;
    if session.status != SessionStatus::Active {
        return Err(session_finished());
    }
    // Only the turn being played can be played: not one that is over, and
    // not one that has not come yet.
    if turn_no != i64::from(session.current_turn) {
        return Err(turn_not_current());
    }
    let turn = repository::lock_turn(kept, session.id, turn_no)
        .await?
        .ok_or_else(|| AppError::bug("a session has no row for its current turn"))?;
    // Cannot happen while the session's row is held; it sees to it that a
    // turn is never answered twice.
    if turn.status != TurnStatus::Pending {
        return Err(turn_not_current());
    }
    Ok((session, turn))
}

/// The lines of a turn that have not been read aloud in the voice they are
/// read in: nobody is asked for a line whose file is there, nor for one too
/// long for the model to read.
fn unread<'a>(
    media: &'a MediaStore,
    other: Speaker,
    line: &str,
    options: impl Iterator<Item = String> + 'a,
) -> impl Iterator<Item = (Speaker, String)> + 'a {
    std::iter::once((other, line.to_owned()))
        .chain(options.map(|text| (Speaker::Player, text)))
        .filter(|(speaker, text)| {
            !text.is_empty()
                && text.chars().count() <= SPEECH_TEXT_MAX
                && !media.has_audio(*speaker, text)
        })
}

/// What the player typed, on one line and no longer than the AI service
/// reads. Left out, blank, or nothing but spaces: `None`, and a category is
/// picked instead.
fn topic_of(topic: Option<String>) -> AppResult<Option<String>> {
    let topic = topic
        .map(|typed| typed.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|typed| !typed.is_empty());
    if topic
        .as_ref()
        .is_some_and(|typed| typed.chars().count() > TOPIC_MAX_CHARS)
    {
        return Err(AppError::validation(
            "topic",
            format!("主题最多 {TOPIC_MAX_CHARS} 个字"),
        ));
    }
    Ok(topic)
}

/// The level asked for, however it is spelled: `b1` is `B1`.
fn level_of(given: &str) -> AppResult<Level> {
    let given = given.trim();
    Level::parse(given)
        .or_else(|| Level::parse(&given.to_ascii_uppercase()))
        .ok_or_else(|| AppError::validation("difficulty", "难度只能是 A2、B1、B2 或 C1"))
}

/// A category at random: where a session nobody asked for in particular is set.
fn pick(categories: &'static [&'static str]) -> &'static str {
    categories[rand::random_range(0..categories.len())]
}

fn no_such_session() -> AppError {
    AppError::not_found("这一局不存在")
}

fn session_finished() -> AppError {
    AppError::rejected("SESSION_FINISHED", StatusCode::CONFLICT, "这一局已经结束了")
}

fn session_not_finished() -> AppError {
    AppError::rejected(
        "SESSION_NOT_FINISHED",
        StatusCode::CONFLICT,
        "这一局还没有结束，结束后可以回顾",
    )
}

fn turn_not_current() -> AppError {
    AppError::rejected("TURN_NOT_CURRENT", StatusCode::CONFLICT, "这一轮已经过去了")
}

fn option_already_tried() -> AppError {
    AppError::rejected(
        "OPTION_ALREADY_TRIED",
        StatusCode::CONFLICT,
        "这个选项已经选过了，换一个试试",
    )
}

/// The day holds no more sessions, for `wait` seconds.
fn day_is_full(wait: i64) -> AppError {
    AppError::rejected_with_data(
        "PRACTICE_LIMIT_REACHED",
        StatusCode::TOO_MANY_REQUESTS,
        "今天的练习局数用完了，明天再来",
        RefusalDetail::waiting(wait.max(1)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_topic_is_one_line_and_no_longer_than_what_is_read() {
        assert_eq!(topic_of(None).expect("no topic"), None);
        for blank in ["", "   ", " \n\t "] {
            assert_eq!(
                topic_of(Some(blank.to_owned())).expect("no topic"),
                None,
                "{blank:?}"
            );
        }
        assert_eq!(
            topic_of(Some("  在餐厅\n 点餐 ".to_owned()))
                .expect("a topic")
                .as_deref(),
            Some("在餐厅 点餐")
        );
        let longest = "长".repeat(TOPIC_MAX_CHARS);
        assert!(topic_of(Some(longest.clone())).expect("a topic").is_some());
        let error = topic_of(Some(format!("{longest}长"))).expect_err("too long");
        assert_eq!(error.code(), "VALIDATION_ERROR");
    }

    #[test]
    fn a_level_is_read_however_it_is_spelled() {
        for (given, expected) in [
            ("A2", Level::A2),
            (" b1 ", Level::B1),
            ("B2", Level::B2),
            ("c1", Level::C1),
        ] {
            assert_eq!(level_of(given).expect("a level"), expected, "{given}");
        }
        for given in ["", "B9", "初级", "A1"] {
            let error = level_of(given).expect_err("no such level");
            assert_eq!(error.code(), "VALIDATION_ERROR", "{given}");
        }
    }
}
