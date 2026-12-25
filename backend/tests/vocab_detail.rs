//! Vocabulary lookup never asks for generated content.
#[allow(dead_code)]
mod common;

use axum::http::{Method, StatusCode};
use common::fake_ai::Call;
use common::vocab::{
    Rig, a_built_in, a_custom_word, a_word, add, forget, one_holding, rig, say, study,
    the_number_of,
};
use common::{clean_up, new_user};
use serde_json::{Value, json};
const WORDS: &str = "/api/v1/vocab/words";
const WORD_CALL: &str = "/internal/v1/word";

/// The word's own page.
async fn the_word(rig: &Rig, token: &str, word: i64) -> (StatusCode, Value) {
    say(rig, Method::GET, token, &format!("{WORDS}/{word}"), None).await
}

/// What the stand-in has been asked about words so far.
fn asked_about_words(rig: &Rig) -> Vec<Call> {
    rig.ai
        .calls()
        .into_iter()
        .filter(|call| call.path == WORD_CALL)
        .collect()
}

#[tokio::test]
async fn missing_examples_and_meanings_never_request_generation() {
    let rig = rig().await;
    let (one, _) = a_word(&rig.state.db, "cancel").await;
    let (two, _) = a_custom_word(&rig.state.db, "brunch").await;
    sqlx::query("UPDATE biz_vocab_word SET definition='to call off', forms_json=JSON_ARRAY(JSON_OBJECT('kind','p','word','cancelled')),frequency_rank=1234,exam_tags='cet4' WHERE id=?")
      .bind(one).execute(&rig.state.db).await.expect("local entry");
    let current = a_built_in(&rig.state.db, "reading", &[one, two]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 5).await;
    for _ in 0..2 {
        let opened = study(&rig, &actor.token).await;
        assert_eq!(opened["data"]["queue"].as_array().unwrap().len(), 2);
        let entry = &opened["data"]["queue"][0];
        assert_eq!(entry["definition"], "to call off");
        assert_eq!(entry["forms"][0]["word"], "cancelled");
        assert_eq!(entry["exam_tags"], "cet4");
        assert_eq!(entry["frequency_rank"], 1234);
        for word in [one, two] {
            let (status, shown) = the_word(&rig, &actor.token, word).await;
            assert_eq!(status, StatusCode::OK);
            assert!(shown["data"]["sentence_en"].is_null());
        }
    }
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(asked_about_words(&rig).is_empty());
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current], &[one, two]).await;
}
#[tokio::test]
async fn a_word_that_already_has_its_sentence_is_never_asked_for() {
    let rig = rig().await;
    let (word, _) = a_word(&rig.state.db, "cancel").await;
    sqlx::query("UPDATE `biz_vocab_word` SET `sentence_en` = 'Kept already.' WHERE `id` = ?")
        .bind(word)
        .execute(&rig.state.db)
        .await
        .expect("a sentence is kept");
    let current = a_built_in(&rig.state.db, "大学英语四级", &[word]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 5).await;
    let opened = study(&rig, &actor.token).await;
    the_word(&rig, &actor.token, word).await;

    assert_eq!(opened["data"]["queue"][0]["sentence_en"], "Kept already.");
    assert!(asked_about_words(&rig).is_empty());
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current], &[word]).await;
}

#[tokio::test]
async fn a_word_of_somebody_elses_list_is_not_found() {
    let rig = rig().await;
    let owner = new_user(&rig.state).await;
    let other = new_user(&rig.state).await;
    let spelled = format!("brunch{}", common::vocab::letters(6));
    common::vocab::answered(
        &rig,
        Method::POST,
        &owner.token,
        "/api/v1/vocab/dictionaries",
        Some(&json!({
            "name": "我从一本书里抄的",
            "description": "",
            "words": [spelled],
        })),
        StatusCode::CREATED,
    )
    .await;
    let word = the_number_of(&rig.state.db, &spelled).await;

    // The owner sees the word of their own list; anybody else sees nothing.
    let (status, shown) = the_word(&rig, &owner.token, word).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(shown["data"]["headword"], spelled);
    let (status, shown) = the_word(&rig, &other.token, word).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{shown}");
    clean_up(&rig.state, &[&owner, &other], &[]).await;
}

#[tokio::test]
async fn a_word_that_is_no_number_or_nobody_s_is_not_found() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;

    for path in ["not-a-number", "999999999", "-5", "0"] {
        let (status, shown) = say(
            &rig,
            Method::GET,
            &actor.token,
            &format!("{WORDS}/{path}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {shown}");
    }
    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn the_word_page_takes_the_study_permission() {
    let rig = rig().await;
    let (word, _) = a_word(&rig.state.db, "cancel").await;
    let current = a_built_in(&rig.state.db, "大学英语四级", &[word]).await;
    // The dictionaries are this one's to see; the study is not.
    let (librarian, role) = one_holding(&rig.state, &["vocab:dictionary:view"]).await;
    let learner = new_user(&rig.state).await;

    let (status, shown) = the_word(&rig, &librarian.token, word).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{shown}");
    let (status, _) = the_word(&rig, &learner.token, word).await;
    assert_eq!(status, StatusCode::OK);
    clean_up(&rig.state, &[&librarian, &learner], &[role]).await;
    forget(&rig.state.db, &[current], &[word]).await;
}
