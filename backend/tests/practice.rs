//! One practice session, from starting it to looking back on it, through the
//! HTTP surface.
//!
//! The AI service is a stand-in served from inside the test process
//! (`common::fake_ai`): no test reaches the real one, which holds model keys
//! and would spend money. What the stand-in answers is scripted per test — a
//! dialogue, a file, or a refusal — and it remembers what it was asked.
//!
//! The bundled demo dialogue is what the stand-in writes unless a test says
//! otherwise. Where the right option is in each turn is read from the
//! database, never assumed: their order is the AI service's business.

#[allow(dead_code)]
mod common;

use std::{path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router,
    http::{HeaderMap, Method, StatusCode, header},
};
use common::fake_ai::{Answer, FakeAi, Scratch, demo_dialogue, png, wav};
use common::*;
use estudy_backend::{
    config::Config,
    practice::domain::{CATEGORIES, OPTIONS_PER_TURN},
    routes::build_router,
    state::AppState,
};
use serde_json::{Value, json};

const START: &str = "/api/v1/practice/sessions";

/// An application wired to a stand-in AI service, keeping its files in a
/// directory of its own.
struct Rig {
    app: Router,
    state: Arc<AppState>,
    ai: FakeAi,
    /// Gone when the rig is.
    _files: Scratch,
}

async fn rig_with(edit: impl FnOnce(&mut Config)) -> Rig {
    let ai = FakeAi::start().await;
    let files = Scratch::new("practice");
    let state = state_with(|config| {
        config.ai.base_url = ai.base_url.clone();
        config.storage.data_dir = files.path().to_string_lossy().into_owned();
        edit(config);
    })
    .await;
    let app = build_router(state.clone());
    Rig {
        app,
        state,
        ai,
        _files: files,
    }
}

/// The bundled dialogue as a model would have written it: what is counted
/// against the daily limit.
fn written_by_a_model() -> Value {
    let mut value = serde_json::to_value(demo_dialogue()).expect("a dialogue");
    value["meta"]["demo"] = json!(false);
    value["meta"]["model"] = json!("some-model");
    value
}

/// What the AI service answers when nothing is configured for a call.
fn not_configured() -> Answer {
    Answer::refusal(StatusCode::SERVICE_UNAVAILABLE, "NOT_CONFIGURED")
}

async fn post(
    rig: &Rig,
    token: Option<&str>,
    uri: &str,
    body: &Value,
) -> (StatusCode, HeaderMap, Value) {
    call(&rig.app, json_request(Method::POST, uri, Some(body), token)).await
}

async fn start(rig: &Rig, token: &str, body: Value) -> (StatusCode, HeaderMap, Value) {
    post(rig, Some(token), START, &body).await
}

/// `GET uri` signed in; the envelope of a 200.
async fn fetch(rig: &Rig, token: &str, uri: &str) -> Value {
    let (status, _, body) = call(&rig.app, json_request(Method::GET, uri, None, Some(token))).await;
    assert_eq!(status, StatusCode::OK, "GET {uri}: {body}");
    body
}

fn turn_uri(id: &str, turn_no: i64, action: &str) -> String {
    format!("{START}/{id}/turns/{turn_no}/{action}")
}

fn session_uri(id: &str) -> String {
    format!("{START}/{id}")
}

/// Where a choice is sent for a turn.
fn attempt_uri(id: &str, turn_no: i64) -> String {
    turn_uri(id, turn_no, "attempts")
}

/// The row id behind a session's public id.
async fn row_id(state: &AppState, id: &str) -> i64 {
    sqlx::query_scalar("SELECT `id` FROM `biz_practice_session` WHERE `public_id` = ?")
        .bind(id)
        .fetch_one(&state.db)
        .await
        .expect("the session row")
}

/// Where the right option is in a turn, and where the wrong ones are.
async fn picks(state: &AppState, session_id: i64, turn_no: i64) -> (usize, Vec<usize>) {
    let options: Value = sqlx::query_scalar(
        "SELECT `options_json` FROM `biz_practice_turn` WHERE `session_id` = ? AND `turn_no` = ?",
    )
    .bind(session_id)
    .bind(turn_no)
    .fetch_one(&state.db)
    .await
    .expect("the turn's options");
    let mut right = None;
    let mut wrong = Vec::new();
    for (index, option) in options.as_array().expect("the options").iter().enumerate() {
        if option["correct"] == json!(true) {
            right = Some(index);
        } else {
            wrong.push(index);
        }
    }
    (right.expect("one option is right"), wrong)
}

/// How many sessions the player has been counted for today.
async fn counted(state: &AppState, user_id: i64) -> i64 {
    use redis::AsyncCommands;

    let day = chrono::Local::now().date_naive();
    let key = format!(
        "{}practice:daily:{user_id}:{day}",
        state.config.redis.key_prefix
    );
    let mut redis = state.redis.clone();
    let count: Option<i64> = redis.get(key).await.expect("the counter");
    count.unwrap_or(0)
}

/// How many sessions the player has, and how many turns they hold.
async fn kept(state: &AppState, user_id: i64) -> (i64, i64) {
    let sessions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `biz_practice_session` WHERE `user_id` = ?")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("the sessions");
    let turns: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_practice_turn`
         WHERE `session_id` IN (SELECT `id` FROM `biz_practice_session` WHERE `user_id` = ?)",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .expect("the turns");
    (sessions, turns)
}

/// What the stand-in was asked, by call.
fn asked(rig: &Rig, call: &str) -> Vec<Value> {
    rig.ai
        .calls()
        .iter()
        .filter(|asked| asked.path == format!("/internal/v1/{call}"))
        .map(|asked| asked.body.clone())
        .collect()
}

async fn the_bytes_of(rig: &Rig, address: &str) -> Vec<u8> {
    let response = get(rig.app.clone(), address).await;
    assert_eq!(response.status(), StatusCode::OK, "{address}");
    axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the file")
        .to_vec()
}

// ---- Starting --------------------------------------------------------------

#[tokio::test]
async fn a_session_is_written_for_a_given_topic_with_its_turns_and_no_answer() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let dialogue = demo_dialogue();

    let (status, _, started) = start(
        &rig,
        &actor.token,
        json!({ "topic": "  餐厅点餐 ", "difficulty": "B1" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{started}");
    let session = &started["data"];
    assert_eq!(session["status"], "active");
    assert_eq!(session["demo"], true);
    assert_eq!(session["source"], "given");
    assert_eq!(session["topic"], "餐厅点餐");
    assert_eq!(session["difficulty"], "B1");
    assert_eq!(session["scenario"]["title_zh"], dialogue.scenario.title_zh);
    assert_eq!(
        session["scenario"]["other_name"],
        dialogue.scenario.other_name
    );
    assert_eq!(
        session["scenario"]["other_gender"],
        serde_json::to_value(dialogue.scenario.other_gender).unwrap()
    );
    assert_eq!(session["turn_count"], 4);
    assert_eq!(session["current_turn"], 1);
    assert_eq!(session["score"], 0);
    assert!(session["summary"].is_null());

    // Both pictures were asked for and kept.
    for field in ["scene_image", "portrait_image"] {
        let address = session[field].as_str().unwrap_or_else(|| panic!("{field}"));
        assert!(address.starts_with("/media/images/"), "{address}");
        assert_eq!(the_bytes_of(&rig, address).await, png());
    }

    // The first turn is there to be played. Its five lines were read aloud
    // while the pictures were being drawn.
    let turn = &session["turn"];
    assert_eq!(turn["turn_no"], 1);
    assert_eq!(turn["other_line"], dialogue.turns[0].other_line);
    assert_eq!(turn["other_line_zh"], dialogue.turns[0].other_line_zh);
    let address = turn["other_line_audio"].as_str().expect("read aloud");
    assert!(address.starts_with("/media/audio/"), "{address}");
    assert_eq!(the_bytes_of(&rig, address).await, wav());
    let options = turn["options"].as_array().expect("the options");
    assert_eq!(options.len(), OPTIONS_PER_TURN);
    for (shown, written) in options.iter().zip(&dialogue.turns[0].options) {
        assert_eq!(shown["text"], written.text);
        assert!(
            shown["audio"]
                .as_str()
                .is_some_and(|a| a.starts_with("/media/audio/"))
        );
        // Nothing says which one is right.
        assert!(shown["correct"].is_null(), "{shown}");
        assert!(shown["why"].is_null(), "{shown}");
    }
    assert_eq!(turn["attempts"], json!([]));
    assert!(turn["hint"].is_null());
    assert!(turn["result"].is_null());

    // What it was asked, and how: with the token both sides share.
    let calls = rig.ai.calls();
    let dialogues: Vec<_> = calls
        .iter()
        .filter(|c| c.path.ends_with("/dialogue"))
        .collect();
    assert_eq!(dialogues.len(), 1);
    assert_eq!(
        dialogues[0].token.as_deref(),
        Some(rig.state.config.ai.internal_token.expose())
    );
    assert_eq!(
        dialogues[0].body,
        json!({
            "mode": "given", "topic": "餐厅点餐", "category": null,
            "difficulty": "B1", "min_turns": 4, "max_turns": 8,
        })
    );
    for call in calls.iter().filter(|c| c.path.ends_with("/illustration")) {
        assert!(
            matches!(call.body["kind"].as_str(), Some("scene" | "portrait")),
            "{}",
            call.body
        );
        assert_eq!(
            call.body["scenario"],
            serde_json::to_value(&dialogue.scenario).unwrap()
        );
    }
    assert_eq!(asked(&rig, "illustration").len(), 2);
    // The other person's line in their voice, the four options in the player's.
    let speech = asked(&rig, "speech");
    let mut speakers: Vec<&str> = speech
        .iter()
        .map(|body| body["speaker"].as_str().expect("a speaker"))
        .collect();
    speakers.sort_unstable();
    assert_eq!(
        speakers,
        vec!["other_male", "player", "player", "player", "player"]
    );
    let spoken: Vec<&str> = speech
        .iter()
        .map(|body| body["text"].as_str().expect("words"))
        .collect();
    assert!(spoken.contains(&dialogue.turns[0].other_line.as_str()));
    for option in &dialogue.turns[0].options {
        assert!(spoken.contains(&option.text.as_str()), "{}", option.text);
    }

    // What was kept: the session with its four turns, each as it came —
    // already shuffled — and not yet played.
    let id = session["id"].as_str().expect("the id");
    let session_id = row_id(&rig.state, id).await;
    let turns: Vec<(i64, String, Value, Value, bool, i64)> = sqlx::query_as(
        "SELECT `turn_no`, `status`, `options_json`, `attempts_json`, `hint_used`, `points`
         FROM `biz_practice_turn` WHERE `session_id` = ? ORDER BY `turn_no`",
    )
    .bind(session_id)
    .fetch_all(&rig.state.db)
    .await
    .expect("the turns");
    assert_eq!(turns.len(), 4);
    for ((_, status, options, attempts, hint_used, points), written) in
        turns.iter().zip(&dialogue.turns)
    {
        assert_eq!(*status, "pending");
        assert_eq!(*options, serde_json::to_value(&written.options).unwrap());
        assert_eq!(*attempts, json!([]));
        assert!(!*hint_used);
        assert_eq!(*points, 0);
    }
    let made: (String, i32, i64, Option<String>, String, bool) = sqlx::query_as(
        "SELECT `source`, `total_turns`, `user_id`, `topic`, `model`, `is_demo`
         FROM `biz_practice_session` WHERE `id` = ?",
    )
    .bind(session_id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the session");
    assert_eq!(
        made,
        (
            "given".to_owned(),
            4,
            actor.id,
            Some("餐厅点餐".to_owned()),
            dialogue.meta.model.clone(),
            true
        )
    );

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn without_a_topic_a_category_is_picked_here_and_sent() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;

    let (status, _, started) = start(&rig, &actor.token, json!({ "difficulty": "A2" })).await;
    assert_eq!(status, StatusCode::CREATED, "{started}");
    assert_eq!(started["data"]["source"], "random");
    assert_eq!(started["data"]["topic"], "");
    assert_eq!(started["data"]["difficulty"], "A2");
    // Blank means the same as left out.
    let (status, _, blank) = start(
        &rig,
        &actor.token,
        json!({ "topic": "   ", "difficulty": "C1" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{blank}");
    assert_eq!(blank["data"]["source"], "random");
    assert_eq!(blank["data"]["difficulty"], "C1");

    // Enough of them to see that it is a pick, and not always the first.
    for _ in 0..24 {
        let (status, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
        assert_eq!(status, StatusCode::CREATED, "{started}");
    }
    assert_eq!(asked(&rig, "dialogue").len(), 26);

    // The category is this side's choice, out of its own list, and it is
    // what the AI service is given.
    let mut categories = Vec::new();
    for body in asked(&rig, "dialogue") {
        assert_eq!(body["mode"], "random");
        assert!(body["topic"].is_null());
        let category = body["category"].as_str().expect("a category was sent");
        assert!(CATEGORIES.contains(&category), "{category}");
        categories.push(category.to_owned());
    }
    categories.sort();
    categories.dedup();
    // Of 26 picks from four, all alike happens once in 4^25 tries.
    assert!(categories.len() >= 2, "always the same: {categories:?}");
    assert_eq!(kept(&rig.state, actor.id).await, (26, 26 * 4));

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[test]
fn every_category_a_random_session_comes_from_has_a_demo_behind_it() {
    // Without a model, the AI service answers a random request with the demo
    // of the category it was given: a category with no demo would be answered
    // with some other scene.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contracts/ai/scripted");
    let mut bundled: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("the bundled dialogues") {
        let path = entry.expect("an entry").path();
        let dialogue: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("a dialogue")).expect("JSON");
        bundled.push(
            dialogue["scenario"]["category"]
                .as_str()
                .expect("a category")
                .to_owned(),
        );
    }
    assert!(!bundled.is_empty());
    for category in CATEGORIES {
        assert!(
            bundled.contains(&category.to_string()),
            "no demo of `{category}`"
        );
    }
}

#[tokio::test]
async fn what_cannot_be_asked_for_is_refused_before_the_ai_service_is_disturbed() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;

    let long = "长".repeat(121);
    for (body, field) in [
        (json!({ "topic": long, "difficulty": "B1" }), "topic"),
        (
            json!({ "topic": "餐厅点餐", "difficulty": "B9" }),
            "difficulty",
        ),
        (json!({ "topic": "餐厅点餐" }), "difficulty"),
        (
            json!({ "topic": "餐厅点餐", "difficulty": "" }),
            "difficulty",
        ),
        (
            json!({ "topic": "餐厅点餐", "difficulty": "初级" }),
            "difficulty",
        ),
    ] {
        let (status, _, answer) = start(&rig, &actor.token, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {answer}");
        assert_eq!(answer["code"], "VALIDATION_ERROR", "{body}");
        assert_eq!(answer["data"]["field"], field, "{body}");
    }
    assert!(
        rig.ai.calls().is_empty(),
        "nothing is asked of a request that cannot be started"
    );
    assert_eq!(kept(&rig.state, actor.id).await, (0, 0));

    // As long as a topic is 120 characters and a level is spelled in any case, it is asked for.
    let long = "长".repeat(120);
    for body in [
        json!({ "topic": long, "difficulty": "B1" }),
        json!({ "topic": "餐厅点餐", "difficulty": "b1 " }),
    ] {
        let (status, _, started) = start(&rig, &actor.token, body.clone()).await;
        assert_eq!(status, StatusCode::CREATED, "{body}: {started}");
    }

    // A choice that is not one of the options.
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    for choice in [json!({ "choice": 4 }), json!({ "choice": -1 }), json!({})] {
        let (status, _, answer) = post(
            &rig,
            Some(&actor.token),
            &turn_uri(&id, 1, "attempts"),
            &choice,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{choice}: {answer}");
        assert_eq!(answer["data"]["field"], "choice", "{choice}");
    }

    clean_up(&rig.state, &[&actor], &[]).await;
}

// ---- Playing ---------------------------------------------------------------

#[tokio::test]
async fn a_turn_is_worth_ten_six_three_or_nothing_less_two_for_a_hint() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let dialogue = demo_dialogue();
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    let session_id = row_id(&rig.state, &id).await;

    // ---- Turn 1: wrong once, then right. Six.
    let (right, wrong) = picks(&rig.state, session_id, 1).await;
    let (status, _, answered) = post(
        &rig,
        Some(&actor.token),
        &attempt_uri(&id, 1),
        &json!({ "choice": wrong[0] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answered}");
    assert_eq!(answered["data"]["correct"], false);
    assert_eq!(
        answered["data"]["why"],
        dialogue.turns[0].options[wrong[0]].why
    );
    assert_eq!(answered["data"]["turn"]["attempts"], json!([wrong[0]]));
    // The turn goes on, so the answer is still nowhere in it.
    assert_eq!(answered["data"]["turn"]["result"], Value::Null);
    assert_eq!(
        answered["data"]["turn"]["options"][right]["correct"],
        Value::Null
    );
    assert_eq!(answered["data"]["session"]["score"], 0);
    assert_eq!(answered["data"]["session"]["current_turn"], 1);
    assert_eq!(answered["data"]["session"]["turn"], Value::Null);

    let (status, _, answered) = post(
        &rig,
        Some(&actor.token),
        &attempt_uri(&id, 1),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answered}");
    assert_eq!(answered["data"]["correct"], true);
    assert_eq!(
        answered["data"]["why"],
        dialogue.turns[0].options[right].why
    );
    let turn = &answered["data"]["turn"];
    assert_eq!(turn["result"]["solved_on_try"], 2);
    assert_eq!(turn["result"]["points"], 6);
    assert_eq!(turn["options"][right]["correct"], true);
    assert_eq!(
        turn["result"]["expressions"],
        serde_json::to_value(&dialogue.turns[0].expressions).unwrap()
    );
    assert_eq!(answered["data"]["session"]["score"], 6);
    assert_eq!(answered["data"]["session"]["current_turn"], 2);
    assert_eq!(answered["data"]["session"]["status"], "active");

    // ---- Turn 2: a hint, then right at once. Ten, less two.
    let (status, _, hinted) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 2, "hint"),
        &json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hinted}");
    assert_eq!(hinted["data"]["turn"]["hint"], dialogue.turns[1].hint);
    // A hint costs its own turn, when that turn is over: the session's score has not moved.
    assert_eq!(hinted["data"]["session"]["score"], 6);
    let (right, _) = picks(&rig.state, session_id, 2).await;
    let (status, _, answered) = post(
        &rig,
        Some(&actor.token),
        &attempt_uri(&id, 2),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answered}");
    assert_eq!(answered["data"]["turn"]["result"]["points"], 8);
    assert_eq!(answered["data"]["turn"]["result"]["solved_on_try"], 1);
    assert_eq!(answered["data"]["turn"]["result"]["hint_used"], true);
    assert_eq!(answered["data"]["session"]["score"], 14);

    // ---- Turn 3: three wrong tries. Nothing, and the answer is shown.
    let (right, wrong) = picks(&rig.state, session_id, 3).await;
    assert_eq!(wrong.len(), 3);
    for choice in &wrong[..2] {
        let (status, _, answered) = post(
            &rig,
            Some(&actor.token),
            &attempt_uri(&id, 3),
            &json!({ "choice": choice }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{answered}");
        assert_eq!(answered["data"]["correct"], false);
        assert_eq!(answered["data"]["turn"]["result"], Value::Null);
        assert_eq!(answered["data"]["session"]["current_turn"], 3);
    }
    let (status, _, last) = post(
        &rig,
        Some(&actor.token),
        &attempt_uri(&id, 3),
        &json!({ "choice": wrong[2] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{last}");
    assert_eq!(last["data"]["correct"], false);
    assert_eq!(last["data"]["why"], dialogue.turns[2].options[wrong[2]].why);
    let turn = &last["data"]["turn"];
    assert_eq!(turn["attempts"], json!(wrong));
    assert_eq!(turn["result"]["solved_on_try"], Value::Null);
    assert_eq!(turn["result"]["points"], 0);
    // Every option is explained now that the turn is over.
    assert_eq!(turn["options"][right]["correct"], true);
    assert_eq!(
        turn["options"][wrong[0]]["why"],
        dialogue.turns[2].options[wrong[0]].why
    );
    assert_eq!(last["data"]["session"]["current_turn"], 4);
    assert_eq!(last["data"]["session"]["score"], 14);

    // ---- Turn 4: the answer is asked for. Nothing.
    let (right, _) = picks(&rig.state, session_id, 4).await;
    let (status, _, shown) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 4, "reveal"),
        &json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(shown["data"]["turn"]["options"][right]["correct"], true);
    assert_eq!(shown["data"]["turn"]["result"]["points"], 0);
    assert_eq!(shown["data"]["turn"]["attempts"], json!([]));
    let session = &shown["data"]["session"];
    assert_eq!(session["status"], "completed");
    assert_eq!(session["current_turn"], 4);
    assert_eq!(session["turn"], Value::Null);
    assert_eq!(
        session["summary"],
        json!({
            "score": 14, "max_score": 40, "rating": "再试一次",
            "first_try_turns": 1, "hints_used": 1,
        })
    );
    // Asking for the session says the same.
    let fetched = fetch(&rig, &actor.token, &format!("{START}/{id}")).await;
    assert_eq!(fetched["data"], *session);

    // ---- Nothing more can be done to it.
    for (suffix, body) in [
        ("turns/4/attempts", json!({ "choice": 0 })),
        ("turns/4/hint", json!({})),
        ("turns/4/reveal", json!({})),
        ("abandon", json!({})),
    ] {
        let (status, _, answer) = post(
            &rig,
            Some(&actor.token),
            &format!("{START}/{id}/{suffix}"),
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{suffix}: {answer}");
        assert_eq!(answer["code"], "SESSION_FINISHED", "{suffix}");
    }

    // ---- And every turn of it can be looked back on, answers and all.
    let history = fetch(&rig, &actor.token, "/api/v1/practice/history/1").await;
    assert_eq!(history["data"][0]["id"], id, "{history}");
    assert_eq!(history["data"][0]["completed"], true);
    let empty = fetch(&rig, &actor.token, "/api/v1/practice/history/2").await;
    assert_eq!(empty["data"], json!([]));
    let review = fetch(&rig, &actor.token, &format!("{START}/{id}/review")).await;
    assert_eq!(review["data"]["session"]["status"], "completed");
    assert_eq!(review["data"]["session"]["turn"], Value::Null);
    assert_eq!(review["data"]["session"]["summary"], session["summary"]);
    let turns = review["data"]["turns"].as_array().expect("the turns");
    assert_eq!(turns.len(), 4);
    for (turn, written) in turns.iter().zip(&dialogue.turns) {
        assert_eq!(turn["other_line"], written.other_line);
        assert_eq!(turn["options"].as_array().unwrap().len(), 4);
        assert!(turn["result"].is_object());
        for (shown, option) in turn["options"]
            .as_array()
            .unwrap()
            .iter()
            .zip(&written.options)
        {
            assert_eq!(shown["correct"], option.correct);
            assert_eq!(shown["why"], option.why);
        }
    }
    assert_eq!(
        turns[0]["attempts"],
        json!([wrong_of(&dialogue, 0), right_of(&dialogue, 0)])
    );
    assert_eq!(turns[2]["result"]["solved_on_try"], Value::Null);
    // Only the hint that was taken shows.
    assert!(turns[0]["hint"].is_null());
    assert!(turns[1]["hint"].is_string());
    assert_eq!(turns[0]["result"]["points"], 6);
    assert_eq!(turns[1]["result"]["points"], 8);
    assert_eq!(turns[2]["result"]["points"], 0);
    assert_eq!(turns[3]["result"]["points"], 0);

    // The rows say what the review says.
    let rows: Vec<(i64, String, Option<i8>, bool, i64)> = sqlx::query_as(
        "SELECT `turn_no`, `status`, `solved_on_try`, `hint_used`, `points`
         FROM `biz_practice_turn` WHERE `session_id` = ? ORDER BY `turn_no`",
    )
    .bind(session_id)
    .fetch_all(&rig.state.db)
    .await
    .expect("the turns");
    assert_eq!(
        rows,
        vec![
            (1, "answered".to_owned(), Some(2), false, 6),
            (2, "answered".to_owned(), Some(1), true, 8),
            (3, "revealed".to_owned(), None, false, 0),
            (4, "revealed".to_owned(), None, false, 0),
        ]
    );
    let over: (String, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT `status`, `score`, `first_try_turns`, `hints_used`, `finished_at` IS NOT NULL
         FROM `biz_practice_session` WHERE `id` = ?",
    )
    .bind(session_id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the session");
    assert_eq!(over, ("completed".to_owned(), 14, 1, 1, 1));

    clean_up(&rig.state, &[&actor], &[]).await;
}

/// Where the right option is in a turn of the bundled dialogue.
fn right_of(dialogue: &estudy_backend::ai::contract::Dialogue, turn: usize) -> usize {
    dialogue.turns[turn]
        .options
        .iter()
        .position(|option| option.correct)
        .expect("one is right")
}

/// Where the first wrong option is in a turn of the bundled dialogue.
fn wrong_of(dialogue: &estudy_backend::ai::contract::Dialogue, turn: usize) -> usize {
    dialogue.turns[turn]
        .options
        .iter()
        .position(|option| !option.correct)
        .expect("three are wrong")
}

#[tokio::test]
async fn two_answers_sent_at_once_are_counted_once() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    let session_id = row_id(&rig.state, &id).await;
    let (right, _) = picks(&rig.state, session_id, 1).await;

    // Two clicks, one on top of the other.
    let uri = turn_uri(&id, 1, "attempts");
    let body = json!({ "choice": right });
    let (first, second) = tokio::join!(
        call(
            &rig.app,
            json_request(Method::POST, &uri, Some(&body), Some(&actor.token))
        ),
        call(
            &rig.app,
            json_request(Method::POST, &uri, Some(&body), Some(&actor.token))
        ),
    );
    let mut statuses = vec![first.0, second.0];
    statuses.sort();
    assert_eq!(
        statuses,
        vec![StatusCode::OK, StatusCode::CONFLICT],
        "{} {}",
        first.2,
        second.2
    );
    // Ten points, one try: not twenty.
    let (attempts, points, score): (Value, i64, i64) = sqlx::query_as(
        "SELECT t.`attempts_json`, t.`points`, s.`score`
         FROM `biz_practice_turn` t JOIN `biz_practice_session` s ON s.`id` = t.`session_id`
         WHERE t.`session_id` = ? AND t.`turn_no` = 1",
    )
    .bind(session_id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the turn");
    assert_eq!(attempts, json!([right]));
    assert_eq!((points, score), (10, 10));

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn what_is_not_the_current_turn_or_was_chosen_already_is_refused() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    let session_id = row_id(&rig.state, &id).await;
    let (right, wrong) = picks(&rig.state, session_id, 1).await;

    // A turn that has not come, and one there is not.
    for turn_no in [2i64, 0, 5, -1] {
        for action in ["attempts", "hint", "reveal"] {
            let body = json!({ "choice": right });
            let (status, _, answer) = post(
                &rig,
                Some(&actor.token),
                &turn_uri(&id, turn_no, action),
                &body,
            )
            .await;
            assert_eq!(
                status,
                StatusCode::CONFLICT,
                "turn {turn_no} {action}: {answer}"
            );
            assert_eq!(
                answer["code"], "TURN_NOT_CURRENT",
                "turn {turn_no} {action}"
            );
        }
    }

    // The same wrong option twice: the second click is not a second try.
    let (status, _, first) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 1, "attempts"),
        &json!({ "choice": wrong[0] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, _, again) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 1, "attempts"),
        &json!({ "choice": wrong[0] }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    assert_eq!(again["code"], "OPTION_ALREADY_TRIED");

    // None of that was kept.
    let row: (Value, bool) = sqlx::query_as(
        "SELECT `attempts_json`, `hint_used` FROM `biz_practice_turn`
         WHERE `session_id` = ? AND `turn_no` = 1",
    )
    .bind(session_id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the turn");
    assert_eq!(row, (json!([wrong[0]]), false));

    // A turn that is over is not the current one any more.
    let (status, _, done) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 1, "attempts"),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    for action in ["attempts", "hint", "reveal"] {
        let (status, _, answer) = post(
            &rig,
            Some(&actor.token),
            &turn_uri(&id, 1, action),
            &json!({ "choice": right }),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{action}: {answer}");
        assert_eq!(answer["code"], "TURN_NOT_CURRENT", "{action}");
    }
    // And the session is where the play left it.
    let fetched = fetch(&rig, &actor.token, &format!("{START}/{id}")).await;
    assert_eq!(fetched["data"]["current_turn"], 2);
    assert_eq!(fetched["data"]["turn"]["turn_no"], 2);

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn a_hint_is_given_as_often_as_it_is_asked_for_and_costs_its_turn_once() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let dialogue = demo_dialogue();
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    let session_id = row_id(&rig.state, &id).await;

    for _ in 0..3 {
        let (status, _, hinted) = post(
            &rig,
            Some(&actor.token),
            &turn_uri(&id, 1, "hint"),
            &json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{hinted}");
        assert_eq!(hinted["data"]["turn"]["hint"], dialogue.turns[0].hint);
    }
    let used: bool = sqlx::query_scalar(
        "SELECT `hint_used` FROM `biz_practice_turn` WHERE `session_id` = ? AND `turn_no` = 1",
    )
    .bind(session_id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the turn");
    assert!(used);
    // Right at once after a hint: eight, and not six.
    let (right, _) = picks(&rig.state, session_id, 1).await;
    let (status, _, answered) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 1, "attempts"),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answered}");
    assert_eq!(answered["data"]["turn"]["result"]["points"], 8);

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn a_session_given_up_on_can_be_looked_back_on_but_not_played() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    let session_id = row_id(&rig.state, &id).await;
    let (right, _) = picks(&rig.state, session_id, 1).await;
    let (status, _, answered) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 1, "attempts"),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answered}");

    let (status, _, given_up) = post(
        &rig,
        Some(&actor.token),
        &format!("{START}/{id}/abandon"),
        &json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{given_up}");
    assert_eq!(given_up["data"]["status"], "abandoned");
    assert!(given_up["data"]["turn"].is_null());
    assert!(given_up["data"]["summary"].is_null());
    assert_eq!(given_up["data"]["current_turn"], 2);
    assert_eq!(given_up["data"]["score"], 10);
    let fetched = fetch(&rig, &actor.token, &format!("{START}/{id}")).await;
    assert_eq!(fetched["data"]["status"], "abandoned");

    // Not twice, and nothing else.
    for (suffix, body) in [
        ("abandon", json!({})),
        ("turns/2/attempts", json!({ "choice": 0 })),
        ("turns/2/hint", json!({})),
        ("turns/2/reveal", json!({})),
    ] {
        let (status, _, answer) = post(
            &rig,
            Some(&actor.token),
            &format!("{START}/{id}/{suffix}"),
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{suffix}: {answer}");
        assert_eq!(answer["code"], "SESSION_FINISHED", "{suffix}");
    }

    // The turn that was played has its result. The others are as they were
    // met: no answer in them, for nobody earned it.
    let review = fetch(&rig, &actor.token, &format!("{START}/{id}/review")).await;
    let turns = review["data"]["turns"].as_array().expect("the turns");
    assert_eq!(turns.len(), 4);
    assert!(turns[0]["result"].is_object());
    assert_eq!(turns[0]["result"]["points"], 10);
    for unplayed in &turns[1..] {
        assert!(unplayed["result"].is_null());
        assert!(unplayed["hint"].is_null());
        assert_eq!(unplayed["attempts"], json!([]));
        for option in unplayed["options"].as_array().unwrap() {
            assert!(option["correct"].is_null());
            assert!(option["why"].is_null());
        }
    }
    let over: (String, i64) = sqlx::query_as(
        "SELECT `status`, `finished_at` IS NOT NULL FROM `biz_practice_session` WHERE `id` = ?",
    )
    .bind(session_id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the session");
    assert_eq!(over, ("abandoned".to_owned(), 1));

    let other = new_user(&rig.state).await;
    let mine = fetch(&rig, &actor.token, "/api/v1/practice/history/1").await;
    assert_eq!(mine["data"][0]["id"], id);
    assert_eq!(mine["data"][0]["completed"], false);
    let theirs = fetch(&rig, &other.token, "/api/v1/practice/history/1").await;
    assert_eq!(theirs["data"], json!([]));
    clean_up(&rig.state, &[&actor, &other], &[]).await;
}

#[tokio::test]
async fn a_session_is_its_players_alone() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let other = new_user(&rig.state).await;
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    let uri = format!("{START}/{id}");
    let one: [(Method, String, Value); 6] = [
        (Method::GET, uri.clone(), Value::Null),
        (
            Method::POST,
            turn_uri(&id, 1, "attempts"),
            json!({ "choice": 0 }),
        ),
        (Method::POST, turn_uri(&id, 1, "hint"), json!({})),
        (Method::POST, turn_uri(&id, 1, "reveal"), json!({})),
        (Method::POST, format!("{uri}/abandon"), json!({})),
        (Method::GET, format!("{uri}/review"), Value::Null),
    ];

    // Not signed in.
    for (method, uri, body) in &one {
        let (status, _, answer) = call(
            &rig.app,
            json_request(method.clone(), uri, (!body.is_null()).then_some(body), None),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}: {answer}");
    }

    // Signed in, and holding no permission at all.
    let stripped = new_user(&rig.state).await;
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(stripped.id)
        .execute(&rig.state.db)
        .await
        .expect("take every role");
    announce_change(&rig.state).await;
    for (method, uri, body) in &one {
        let (status, _, answer) = call(
            &rig.app,
            json_request(
                method.clone(),
                uri,
                (!body.is_null()).then_some(body),
                Some(&stripped.token),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {answer}");
        assert_eq!(answer["code"], "FORBIDDEN");
    }

    // Another player: not found, as far as they are told.
    for (method, uri, body) in &one {
        let (status, _, answer) = call(
            &rig.app,
            json_request(
                method.clone(),
                uri,
                (!body.is_null()).then_some(body),
                Some(&other.token),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}: {answer}");
    }
    // So for a session there is none of, and for something not shaped like one.
    let (status, _, _) = call(
        &rig.app,
        json_request(
            Method::GET,
            &format!("{START}/0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a11"),
            None,
            Some(&actor.token),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(
        &rig.app,
        json_request(
            Method::GET,
            &format!("{START}/not-a-session"),
            None,
            Some(&actor.token),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The player's own is untouched by any of that, and cannot be reviewed while it goes on.
    let fetched = fetch(&rig, &actor.token, &uri).await;
    assert_eq!(fetched["data"]["status"], "active");
    assert_eq!(fetched["data"]["turn"]["attempts"], json!([]));
    let (status, _, answer) = call(
        &rig.app,
        json_request(
            Method::GET,
            &format!("{uri}/review"),
            None,
            Some(&actor.token),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    assert_eq!(answer["code"], "SESSION_NOT_FINISHED");

    clean_up(&rig.state, &[&actor, &other, &stripped], &[]).await;
}

#[tokio::test]
async fn the_page_is_offered_a_few_things_to_practise() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let shown = fetch(&rig, &actor.token, "/api/v1/practice/scenarios/suggestions").await;
    let list = shown["data"].as_array().expect("a list");
    assert!(list.len() >= 6, "{}", shown);
    for suggestion in list {
        assert!(
            suggestion["title"].as_str().is_some_and(|t| !t.is_empty()),
            "{suggestion}"
        );
        let category = suggestion["category"].as_str().expect("a category");
        assert!(CATEGORIES.contains(&category), "{category}");
    }
    let (status, _, _) = call(
        &rig.app,
        json_request(
            Method::GET,
            "/api/v1/practice/scenarios/suggestions",
            None,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    clean_up(&rig.state, &[&actor], &[]).await;
}

// ---- When the AI service cannot --------------------------------------------

#[tokio::test]
async fn when_no_dialogue_can_be_written_nothing_is_kept_and_nothing_is_counted() {
    let rig = rig_with(|config| config.practice.daily_session_limit = 1).await;
    let actor = new_user(&rig.state).await;

    let mut two_right = written_by_a_model();
    two_right["turns"][0]["options"][0]["correct"] = json!(true);
    let mut three_turns = written_by_a_model();
    three_turns["turns"] = json!(three_turns["turns"].as_array().unwrap()[..3]);
    let unavailable = StatusCode::SERVICE_UNAVAILABLE;
    for (answer, status, code) in [
        (not_configured(), unavailable, "AI_UNAVAILABLE"),
        (
            Answer::refusal(StatusCode::UNPROCESSABLE_ENTITY, "TOPIC_NOT_ALLOWED"),
            StatusCode::UNPROCESSABLE_ENTITY,
            "TOPIC_NOT_SUPPORTED",
        ),
        (
            Answer::refusal(StatusCode::TOO_MANY_REQUESTS, "MODEL_RATE_LIMITED"),
            StatusCode::TOO_MANY_REQUESTS,
            "AI_UNAVAILABLE",
        ),
        (
            Answer::refusal(StatusCode::BAD_GATEWAY, "MODEL_ERROR"),
            unavailable,
            "AI_UNAVAILABLE",
        ),
        (
            Answer::refusal(unavailable, "MODEL_UNAVAILABLE"),
            unavailable,
            "AI_UNAVAILABLE",
        ),
        // A token it does not know, and a page that is not the envelope.
        (
            Answer::refusal(StatusCode::UNAUTHORIZED, "UNAUTHORIZED"),
            unavailable,
            "AI_UNAVAILABLE",
        ),
        (
            Answer::json(&json!({ "nonsense": true })),
            unavailable,
            "AI_UNAVAILABLE",
        ),
        (Answer::json(&two_right), unavailable, "AI_UNAVAILABLE"),
        (Answer::json(&three_turns), unavailable, "AI_UNAVAILABLE"),
    ] {
        rig.ai.will_answer(
            answer,
            Answer::file("image/png", png()),
            Answer::file("audio/wav", wav()),
        );
        let (got, _, body) = start(
            &rig,
            &actor.token,
            json!({ "topic": "餐厅点餐", "difficulty": "B1" }),
        )
        .await;
        assert_eq!(got, status, "{body}");
        assert_eq!(body["code"], code, "{body}");
        assert!(!body["message"].as_str().unwrap().is_empty());
        assert_eq!(
            kept(&rig.state, actor.id).await,
            (0, 0),
            "nothing is kept of a session that could not be started"
        );
        assert_eq!(
            counted(&rig.state, actor.id).await,
            0,
            "and none is counted"
        );
    }
    // Only the dialogue was asked for each time.
    assert_eq!(asked(&rig, "dialogue").len(), 9);
    assert!(asked(&rig, "illustration").is_empty());
    assert!(asked(&rig, "speech").is_empty());

    // So the day still holds a session.
    rig.ai.will_answer(
        Answer::json(&written_by_a_model()),
        Answer::file("image/png", png()),
        Answer::file("audio/wav", wav()),
    );
    let (status, _, body) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(counted(&rig.state, actor.id).await, 1);

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn when_the_ai_service_cannot_be_reached_no_session_is_started() {
    let rig =
        rig_with(|config| config.ai.base_url = format!("http://127.0.0.1:{}", dead_port())).await;
    let actor = new_user(&rig.state).await;
    let (status, _, body) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "AI_UNAVAILABLE");
    assert_eq!(kept(&rig.state, actor.id).await, (0, 0));

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn a_session_goes_on_without_its_pictures() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let dialogue = Answer::json(&serde_json::to_value(demo_dialogue()).unwrap());

    // Not configured, then something that is not a picture at all.
    for picture in [
        not_configured(),
        Answer::refusal(StatusCode::INTERNAL_SERVER_ERROR, "MODEL_UNAVAILABLE"),
        Answer::file("application/json", b"{}".to_vec()),
    ] {
        rig.ai
            .will_answer(dialogue.clone(), picture, Answer::file("audio/wav", wav()));
        let (status, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
        assert_eq!(status, StatusCode::CREATED, "{started}");
        assert!(started["data"]["scene_image"].is_null(), "{started}");
        assert!(started["data"]["portrait_image"].is_null(), "{started}");
        // The turn is all there.
        assert_eq!(
            started["data"]["turn"]["options"].as_array().unwrap().len(),
            4
        );
        assert!(started["data"]["turn"]["other_line_audio"].is_string());
    }
    assert_eq!(kept(&rig.state, actor.id).await, (3, 12));

    clean_up(&rig.state, &[&actor], &[]).await;
}

// ---- Reading aloud ---------------------------------------------------------

#[tokio::test]
async fn the_lines_of_a_turn_are_read_aloud_once_and_served_from_then_on() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    let (_, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let id = started["data"]["id"].as_str().expect("the id").to_owned();
    assert_eq!(asked(&rig, "speech").len(), 5);

    // Asked for again: the files are there, so nobody is asked.
    let uri = session_uri(&id);
    let fetched = fetch(&rig, &actor.token, &uri).await;
    assert!(fetched["data"]["turn"]["other_line_audio"].is_string());
    for option in fetched["data"]["turn"]["options"].as_array().unwrap() {
        assert!(option["audio"].is_string(), "{option}");
    }
    assert_eq!(asked(&rig, "speech").len(), 5);

    // A line's address serves the file itself, to be kept for good.
    let address = fetched["data"]["turn"]["other_line_audio"]
        .as_str()
        .unwrap();
    let response = get(rig.app.clone(), address).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("the audio");
    assert_eq!(bytes.as_ref(), wav());

    // The next turn's lines are read when that turn is asked for.
    let session_id = row_id(&rig.state, &id).await;
    let (right, _) = picks(&rig.state, session_id, 1).await;
    let (status, _, answered) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 1, "attempts"),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answered}");
    let fetched = fetch(&rig, &actor.token, &uri).await;
    assert_eq!(fetched["data"]["turn"]["turn_no"], 2);
    assert_eq!(asked(&rig, "speech").len(), 10);

    // With nothing configured to read: the turn is there, silent.
    rig.ai.will_answer(
        Answer::json(&serde_json::to_value(demo_dialogue()).unwrap()),
        Answer::file("image/png", png()),
        not_configured(),
    );
    let (right, _) = picks(&rig.state, session_id, 2).await;
    let (status, _, answered) = post(
        &rig,
        Some(&actor.token),
        &turn_uri(&id, 2, "attempts"),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answered}");
    let fetched = fetch(&rig, &actor.token, &uri).await;
    let turn = &fetched["data"]["turn"];
    assert_eq!(turn["turn_no"], 3);
    assert!(turn["other_line_audio"].is_null(), "{turn}");
    for option in turn["options"].as_array().unwrap() {
        assert!(option["audio"].is_null(), "{option}");
        assert!(!option["text"].as_str().unwrap().is_empty());
    }

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn a_line_that_is_not_read_in_time_is_simply_silent_and_may_come_later() {
    let rig = rig_with(|config| config.practice.speech_wait_secs = 1).await;
    let actor = new_user(&rig.state).await;
    // Three seconds each; the request waits one.
    rig.ai.will_answer(
        Answer::json(&serde_json::to_value(demo_dialogue()).unwrap()),
        Answer::file("image/png", png()),
        Answer::file("audio/wav", wav()).delayed(Duration::from_secs(3)),
    );

    let waited = std::time::Instant::now();
    let (status, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    let elapsed = waited.elapsed();
    assert_eq!(status, StatusCode::CREATED, "{started}");
    // It waited for the lines, and then not for them to arrive.
    assert!(elapsed >= Duration::from_millis(900), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(2500), "{elapsed:?}");
    let turn = &started["data"]["turn"];
    assert!(turn["other_line_audio"].is_null(), "{turn}");
    for option in turn["options"].as_array().unwrap() {
        assert!(option["audio"].is_null(), "{option}");
    }
    // Everything else about the turn is there.
    assert_eq!(turn["options"].as_array().unwrap().len(), 4);
    assert!(!turn["other_line"].as_str().unwrap().is_empty());

    // Two tabs reopen the still-generating turn. They must join its work,
    // not pay for the same five lines another two times.
    let uri = session_uri(started["data"]["id"].as_str().unwrap());
    tokio::join!(
        fetch(&rig, &actor.token, &uri),
        fetch(&rig, &actor.token, &uri)
    );
    // The shared queue also paces provider requests, with at most two in flight.
    tokio::time::sleep(Duration::from_secs(9)).await;
    let fetched = fetch(
        &rig,
        &actor.token,
        &session_uri(started["data"]["id"].as_str().unwrap()),
    )
    .await;
    let turn = &fetched["data"]["turn"];
    assert!(turn["other_line_audio"].is_string(), "{turn}");
    for option in turn["options"].as_array().unwrap() {
        assert!(option["audio"].is_string(), "{option}");
    }
    // Nobody was asked twice.
    assert_eq!(asked(&rig, "speech").len(), 5);

    clean_up(&rig.state, &[&actor], &[]).await;
}

// ---- How many in a day -----------------------------------------------------

#[tokio::test]
async fn a_day_holds_only_so_many_sessions_and_says_when_the_next_one_may_start() {
    let rig = rig_with(|config| config.practice.daily_session_limit = 2).await;
    let actor = new_user(&rig.state).await;
    rig.ai.will_answer(
        Answer::json(&written_by_a_model()),
        Answer::file("image/png", png()),
        Answer::file("audio/wav", wav()),
    );

    for _ in 0..2 {
        let (status, _, body) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let before = rig.ai.calls().len();
    let (status, headers, body) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["code"], "PRACTICE_LIMIT_REACHED");
    // Until tomorrow, by the clock on this machine.
    let wait = body["data"]["retry_after_secs"]
        .as_i64()
        .expect("for how long");
    assert!((1..=86_400).contains(&wait), "{wait}");
    assert_eq!(headers[header::RETRY_AFTER], wait.to_string());
    // Nobody was asked for a dialogue, and nothing was kept.
    assert_eq!(rig.ai.calls().len(), before);
    assert_eq!(kept(&rig.state, actor.id).await, (2, 8));

    // Another player's day is their own.
    let other = new_user(&rig.state).await;
    let (status, _, body) = start(&rig, &other.token, json!({ "difficulty": "B1" })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    clean_up(&rig.state, &[&actor, &other], &[]).await;
}

#[tokio::test]
async fn sessions_nobody_wrote_are_not_counted_and_nobody_counts_when_the_limit_is_zero() {
    // What is bundled is not counted, however many are played.
    let rig = rig_with(|config| config.practice.daily_session_limit = 1).await;
    let actor = new_user(&rig.state).await;
    for _ in 0..3 {
        let (status, _, body) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    assert_eq!(counted(&rig.state, actor.id).await, 0);
    clean_up(&rig.state, &[&actor], &[]).await;

    // `0` is no limit at all: nothing is counted, even what a model wrote.
    let rig = rig_with(|config| config.practice.daily_session_limit = 0).await;
    let actor = new_user(&rig.state).await;
    rig.ai.will_answer(
        Answer::json(&written_by_a_model()),
        Answer::file("image/png", png()),
        Answer::file("audio/wav", wav()),
    );
    for _ in 0..3 {
        let (status, _, body) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    assert_eq!(counted(&rig.state, actor.id).await, 0);

    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn what_a_test_leaves_behind_goes_with_its_user() {
    let rig = rig_with(|_| {}).await;
    let actor = new_user(&rig.state).await;
    rig.ai.will_answer(
        Answer::json(&written_by_a_model()),
        Answer::file("image/png", png()),
        Answer::file("audio/wav", wav()),
    );
    let (status, _, body) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(counted(&rig.state, actor.id).await, 1);

    clean_up(&rig.state, &[&actor], &[]).await;
    assert_eq!(kept(&rig.state, actor.id).await, (0, 0));
    assert_eq!(counted(&rig.state, actor.id).await, 0);
}

// ---- How long a request may take -------------------------------------------

#[tokio::test]
async fn starting_a_session_may_take_longer_than_any_other_request() {
    let rig = rig_with(|config| {
        // Every request but one may take a second.
        config.server.request_timeout_secs = 1;
        config.practice.speech_wait_secs = 3;
    })
    .await;
    let actor = new_user(&rig.state).await;
    // The dialogue takes two.
    rig.ai.will_answer(
        Answer::json(&serde_json::to_value(demo_dialogue()).unwrap())
            .delayed(Duration::from_secs(2)),
        Answer::file("image/png", png()),
        not_configured(),
    );

    let (status, _, started) = start(&rig, &actor.token, json!({ "difficulty": "B1" })).await;
    assert_eq!(status, StatusCode::CREATED, "{started}");

    // Move to an uncached turn; the first turn's failed speech now has a
    // cooldown, so reopening it immediately intentionally does no new work.
    let id = started["data"]["id"].as_str().unwrap();
    let session_id = row_id(&rig.state, id).await;
    let (right, _) = picks(&rig.state, session_id, 1).await;
    let (status, _, _) = post(
        &rig,
        Some(&actor.token),
        &attempt_uri(id, 1),
        &json!({ "choice": right }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Any other request is still cut off at its own limit: this one would
    // wait two seconds for lines to be read aloud, and may take one.
    rig.ai.will_answer(
        Answer::json(&serde_json::to_value(demo_dialogue()).unwrap()),
        Answer::file("image/png", png()),
        Answer::file("audio/wav", wav()).delayed(Duration::from_secs(2)),
    );
    let response = send(
        rig.app.clone(),
        json_request(
            Method::GET,
            &format!("{START}/{}", started["data"]["id"].as_str().unwrap()),
            None,
            Some(&actor.token),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    let body = json_body(response).await;
    assert_eq!(body["code"], "REQUEST_TIMEOUT");

    clean_up(&rig.state, &[&actor], &[]).await;
}
