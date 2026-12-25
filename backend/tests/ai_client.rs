//! The backend's calls to the AI service: what is sent, how long each waits,
//! and how every way of failing comes back as one of ours.
//!
//! The service is the stand-in in `common::fake_ai`: nothing here reaches the
//! real one.

#[allow(dead_code)]
mod common;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use common::{
    dead_port,
    fake_ai::{Answer, FakeAi, Scratch, demo_dialogue, png, wav},
    state_with, test_config,
};
use estudy_backend::{
    ai::contract::{
        DialogueRequest, Difficulty, Gender, GenerationMeta, IllustrationKind, IllustrationRequest,
        Mode, Scenario, Speaker, SpeechRequest, WordDetail, WordDetailRequest,
    },
    config::Config,
    error::AppError,
    infra::ai::{AiClient, AiFailure, FILE_LIMIT},
    state::AppState,
    vocab::words::Meaning,
};

fn a_dialogue_request() -> DialogueRequest {
    DialogueRequest {
        mode: Mode::Random,
        topic: None,
        category: Some("餐饮".to_owned()),
        difficulty: Difficulty::B1,
        min_turns: 4,
        max_turns: 8,
    }
}

fn an_illustration_request() -> IllustrationRequest {
    IllustrationRequest {
        kind: IllustrationKind::Portrait,
        scenario: Scenario {
            title_zh: "餐厅点餐".to_owned(),
            title_en: "Ordering at a Restaurant".to_owned(),
            category: "餐饮".to_owned(),
            setting_en: "A small Italian restaurant on a Friday evening.".to_owned(),
            other_name: "Daniel".to_owned(),
            other_role: "a friendly waiter".to_owned(),
            other_gender: Gender::Male,
            other_look_en: "A man in his thirties with a neat beard.".to_owned(),
            player_role: "a customer".to_owned(),
            goal_en: "Order a meal politely.".to_owned(),
        },
    }
}

fn a_speech_request() -> SpeechRequest {
    SpeechRequest {
        text: "Good evening!".to_owned(),
        speaker: Speaker::OtherMale,
    }
}

fn a_word_request() -> WordDetailRequest {
    WordDetailRequest {
        word: "cancel".to_owned(),
        meaning: Some(vec![Meaning {
            pos: "vt.".to_owned(),
            zh: "取消".to_owned(),
        }]),
    }
}

fn a_word_detail() -> WordDetail {
    WordDetail {
        sentence_en: "The customer called to cancel the order.".to_owned(),
        sentence_zh: "顾客打电话来取消了订单。".to_owned(),
        meaning: None,
        meta: GenerationMeta {
            model: "fake-model".to_owned(),
            prompt_version: 1,
            elapsed_ms: 5,
            input_tokens: 7,
            output_tokens: 11,
            retries: 0,
            demo: false,
        },
    }
}

/// A backend whose AI service is the stand-in, whose files go to a directory
/// of this test's own, and whose configuration `edit` has had.
async fn state_at(fake: &FakeAi, edit: impl FnOnce(&mut Config)) -> (Arc<AppState>, Scratch) {
    let scratch = Scratch::new("ai-client");
    let base_url = fake.base_url.clone();
    let root = scratch.path().to_path_buf();
    let state = state_with(move |config| {
        config.ai.base_url = base_url;
        config.storage.data_dir = root.to_string_lossy().into_owned();
        edit(config);
    })
    .await;
    (state, scratch)
}

fn the_token(state: &AppState) -> &str {
    state.config.ai.internal_token.expose()
}

#[tokio::test]
async fn a_dialogue_is_asked_for_with_the_internal_token_and_read_back() {
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;
    let request = a_dialogue_request();

    let dialogue = state.ai.dialogue(&request).await.expect("a dialogue");

    assert_eq!(dialogue, demo_dialogue());
    let call = &fake.calls()[0];
    assert_eq!(call.path, "/internal/v1/dialogue");
    assert_eq!(call.token.as_deref(), Some(the_token(&state)));
    assert_eq!(
        call.body,
        serde_json::to_value(&request).expect("the request")
    );
}

#[tokio::test]
async fn a_picture_and_a_line_are_asked_for_and_come_back_as_the_files() {
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;

    let picture = state
        .ai
        .illustration(&an_illustration_request())
        .await
        .expect("a picture");
    let audio = state
        .ai
        .speech(&a_speech_request())
        .await
        .expect("the audio");

    assert_eq!(picture, png());
    assert_eq!(audio, wav());
    let calls = fake.calls();
    assert_eq!(calls[0].path, "/internal/v1/illustration");
    assert_eq!(
        calls[0].body,
        serde_json::to_value(an_illustration_request()).expect("the request")
    );
    assert_eq!(calls[1].path, "/internal/v1/speech");
    assert_eq!(
        calls[1].body,
        serde_json::to_value(a_speech_request()).expect("the request")
    );
    for call in &calls {
        assert_eq!(call.token.as_deref(), Some(the_token(&state)));
    }
}

#[tokio::test]
async fn a_word_is_asked_for_with_the_internal_token_and_its_sentence_read_back() {
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;
    let request = a_word_request();
    fake.will_answer_words(Answer::json(
        &serde_json::to_value(a_word_detail()).expect("a word's detail"),
    ));

    let detail = state
        .ai
        .word_detail(&request)
        .await
        .expect("a word's detail");

    assert_eq!(detail, a_word_detail());
    let call = &fake.calls()[0];
    assert_eq!(call.path, "/internal/v1/word");
    assert_eq!(call.token.as_deref(), Some(the_token(&state)));
    assert_eq!(
        call.body,
        serde_json::to_value(&request).expect("the request")
    );
}

#[tokio::test]
async fn a_word_call_takes_its_failures_from_the_same_list_as_the_others() {
    let cases: Vec<(StatusCode, &str, AiFailure)> = vec![
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "NOT_CONFIGURED",
            AiFailure::NotConfigured,
        ),
        (StatusCode::BAD_GATEWAY, "MODEL_ERROR", AiFailure::Unusable),
        (
            StatusCode::TOO_MANY_REQUESTS,
            "MODEL_RATE_LIMITED",
            AiFailure::RateLimited,
        ),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "TOPIC_NOT_ALLOWED",
            AiFailure::TopicNotAllowed,
        ),
        (
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            AiFailure::Unavailable,
        ),
    ];
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;

    for (status, code, expected) in cases {
        fake.will_answer_words(Answer::refusal(status, code));

        assert_eq!(
            state.ai.word_detail(&a_word_request()).await.unwrap_err(),
            expected,
            "{code}"
        );
    }

    // A success whose `data` is not a word's detail cannot be used.
    for data in [
        serde_json::json!(null),
        serde_json::json!(42),
        serde_json::json!({"sentence_en": "No translation, no record."}),
    ] {
        fake.will_answer_words(Answer::json(&data));
        assert_eq!(
            state.ai.word_detail(&a_word_request()).await.unwrap_err(),
            AiFailure::Unusable,
            "{data}"
        );
    }
}

#[tokio::test]
async fn a_word_call_waits_only_for_as_long_as_the_study_waits_for_it() {
    // The wait is the vocabulary study's own setting, not the AI service's.
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |config| {
        config.vocab.detail_timeout_secs = 1;
    })
    .await;
    fake.will_answer_words(
        Answer::file("application/json", Vec::new()).delayed(Duration::from_secs(60)),
    );

    let started = Instant::now();
    let answer = state.ai.word_detail(&a_word_request()).await.unwrap_err();

    assert_eq!(answer, AiFailure::Unavailable);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "it waited for its own deadline: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn every_refusal_is_one_of_our_failures_whichever_call_it_was() {
    let cases: Vec<(StatusCode, &str, AiFailure)> = vec![
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "NOT_CONFIGURED",
            AiFailure::NotConfigured,
        ),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "MODEL_UNAVAILABLE",
            AiFailure::Unavailable,
        ),
        (StatusCode::BAD_GATEWAY, "MODEL_ERROR", AiFailure::Unusable),
        (
            StatusCode::TOO_MANY_REQUESTS,
            "MODEL_RATE_LIMITED",
            AiFailure::RateLimited,
        ),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "TOPIC_NOT_ALLOWED",
            AiFailure::TopicNotAllowed,
        ),
        // The two sides do not hold the same internal token.
        (
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            AiFailure::Unavailable,
        ),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            AiFailure::Unavailable,
        ),
    ];
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;

    for (status, code, expected) in cases {
        let refusal = Answer::refusal(status, code);
        fake.will_answer(refusal.clone(), refusal.clone(), refusal);

        let dialogue = state.ai.dialogue(&a_dialogue_request()).await.unwrap_err();
        let picture = state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err();
        let audio = state.ai.speech(&a_speech_request()).await.unwrap_err();
        assert_eq!(dialogue, expected, "dialogue: {code}");
        assert_eq!(picture, expected, "illustration: {code}");
        assert_eq!(audio, expected, "speech: {code}");
    }
}

#[tokio::test]
async fn an_answer_that_is_not_what_was_asked_for_cannot_be_used() {
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;
    let dialogue = serde_json::to_value(demo_dialogue()).expect("a dialogue");
    let (picture, audio) = (
        Answer::file("image/png", png()),
        Answer::file("audio/wav", wav()),
    );

    // A picture asked for; the envelope of a success answered.
    fake.will_answer(
        Answer::json(&dialogue),
        Answer::json(&dialogue),
        audio.clone(),
    );
    assert_eq!(
        state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err(),
        AiFailure::Unavailable
    );

    // A dialogue asked for; `data` is not one.
    for data in [
        serde_json::json!(null),
        serde_json::json!(42),
        serde_json::json!({ "scenario": {} }),
    ] {
        fake.will_answer(Answer::json(&data), picture.clone(), audio.clone());
        assert_eq!(
            state.ai.dialogue(&a_dialogue_request()).await.unwrap_err(),
            AiFailure::Unusable,
            "{data}"
        );
    }

    // A file of another kind than was asked for.
    fake.will_answer(
        Answer::json(&dialogue),
        Answer::file("image/jpeg", png()),
        Answer::file("audio/mpeg", wav()),
    );
    assert_eq!(
        state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err(),
        AiFailure::Unavailable
    );
    assert_eq!(
        state.ai.speech(&a_speech_request()).await.unwrap_err(),
        AiFailure::Unavailable
    );

    // Not the envelope at all: what some other server answers when it is down.
    let not_json = Answer {
        status: StatusCode::BAD_GATEWAY,
        content_type: "text/html",
        body: b"<html>bad gateway</html>".to_vec(),
        location: None,
        delay: Duration::ZERO,
    };
    fake.will_answer(not_json.clone(), not_json.clone(), audio);
    assert_eq!(
        state.ai.dialogue(&a_dialogue_request()).await.unwrap_err(),
        AiFailure::Unavailable
    );
    assert_eq!(
        state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err(),
        AiFailure::Unavailable
    );
}

#[tokio::test]
async fn a_file_larger_than_any_file_should_be_is_not_read_in() {
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;
    let mut huge = png();
    huge.resize(FILE_LIMIT + 1, 0);

    fake.will_answer(
        Answer::json(&serde_json::to_value(demo_dialogue()).expect("a dialogue")),
        Answer::file("image/png", huge),
        Answer::file("audio/wav", wav()),
    );

    assert_eq!(
        state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err(),
        AiFailure::Unavailable
    );
}

#[tokio::test]
async fn each_call_waits_only_for_its_own_deadline() {
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |config| {
        config.ai.dialogue_timeout_secs = 1;
        config.ai.illustration_timeout_secs = 1;
        config.ai.speech_timeout_secs = 1;
    })
    .await;
    let never = Answer::file("image/png", png()).delayed(Duration::from_secs(60));
    fake.will_answer(never.clone(), never.clone(), never);

    let started = std::time::Instant::now();
    let answers = [
        state.ai.dialogue(&a_dialogue_request()).await.unwrap_err(),
        state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err(),
        state.ai.speech(&a_speech_request()).await.unwrap_err(),
    ];

    assert_eq!(answers, [AiFailure::Unavailable; 3]);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "it waited for its own deadline, not for the service: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_service_that_is_not_there_is_unavailable() {
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |config| {
        config.ai.base_url = format!("http://127.0.0.1:{}", dead_port());
    })
    .await;

    let answers = [
        state.ai.dialogue(&a_dialogue_request()).await.unwrap_err(),
        state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err(),
        state.ai.speech(&a_speech_request()).await.unwrap_err(),
    ];

    assert_eq!(answers, [AiFailure::Unavailable; 3]);
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    // "Ask there instead" ends the call. To follow would be to send the
    // request — internal token included — wherever the answer says, and
    // nowhere in this design does the AI service send anybody anywhere.
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;
    let elsewhere = Answer::redirecting("/readyz");
    fake.will_answer(elsewhere.clone(), elsewhere.clone(), elsewhere);

    let answers = [
        state.ai.dialogue(&a_dialogue_request()).await.unwrap_err(),
        state
            .ai
            .illustration(&an_illustration_request())
            .await
            .unwrap_err(),
        state.ai.speech(&a_speech_request()).await.unwrap_err(),
    ];

    assert_eq!(answers, [AiFailure::Unavailable; 3]);
    // One call each, and nothing asked elsewhere.
    let paths: Vec<String> = fake.calls().into_iter().map(|call| call.path).collect();
    assert_eq!(
        paths,
        [
            "/internal/v1/dialogue",
            "/internal/v1/illustration",
            "/internal/v1/speech"
        ]
    );
}

#[tokio::test]
async fn the_proxy_settings_of_the_shell_are_not_followed() {
    // Something that listens, and must never be spoken to. Proxies read from
    // the environment would send every call here, internal token included.
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a port");
    let address = proxy.local_addr().expect("the port it bound");
    // The environment is the whole process's. Every client in this file is
    // built the same way, so a client built meanwhile behaves alike.
    unsafe {
        std::env::set_var("HTTP_PROXY", format!("http://{address}"));
        std::env::set_var("http_proxy", format!("http://{address}"));
        std::env::set_var("ALL_PROXY", format!("http://{address}"));
    }
    let fake = FakeAi::start().await;
    let (state, _scratch) = state_at(&fake, |_| {}).await;

    let dialogue = state.ai.dialogue(&a_dialogue_request()).await;

    unsafe {
        std::env::remove_var("HTTP_PROXY");
        std::env::remove_var("http_proxy");
        std::env::remove_var("ALL_PROXY");
    }
    assert_eq!(
        dialogue.expect("the service is reached directly"),
        demo_dialogue()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(500), proxy.accept())
            .await
            .is_err(),
        "something came to the proxy"
    );
}

#[test]
fn each_failure_tells_the_player_one_thing_and_nothing_of_why() {
    let cases = [
        (
            AiFailure::NotConfigured,
            StatusCode::SERVICE_UNAVAILABLE,
            "AI_UNAVAILABLE",
        ),
        (
            AiFailure::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
            "AI_UNAVAILABLE",
        ),
        (
            AiFailure::Unusable,
            StatusCode::SERVICE_UNAVAILABLE,
            "AI_UNAVAILABLE",
        ),
        (
            AiFailure::RateLimited,
            StatusCode::TOO_MANY_REQUESTS,
            "AI_UNAVAILABLE",
        ),
        (
            AiFailure::TopicNotAllowed,
            StatusCode::UNPROCESSABLE_ENTITY,
            "TOPIC_NOT_SUPPORTED",
        ),
    ];

    for (failure, status, code) in cases {
        let error = AppError::from(failure);

        assert_eq!((error.status(), error.code()), (status, code));
        assert!(!error.to_string().is_empty());
        // Why it failed is in the server log, never in what a player is shown.
        assert_eq!(error.detail(), "");
        assert!(error.data().is_none());
    }
}

#[test]
fn a_client_is_built_from_the_configuration_and_shares_its_time_limits() {
    let client = AiClient::new(&test_config().ai).expect("a client");

    let _unused = client;
    let config = test_config();
    assert_eq!(config.ai.dialogue_timeout().as_secs(), 120);
    assert_eq!(config.ai.illustration_timeout().as_secs(), 75);
    assert_eq!(config.ai.speech_timeout().as_secs(), 45);
}
