//! The dictionaries of the vocabulary study, through the HTTP surface: the
//! catalogue, the dictionaries of the one asking, the lists of words, and the
//! dictionaries a user builds.
//!
//! Every test makes dictionaries and words of its own, under names no other
//! test uses, and takes them away again. The tests run against the real
//! `estudy_test` and Redis.

#[allow(dead_code)]
mod common;

use axum::http::{Method, StatusCode};
use common::vocab::{
    Dictionary, Rig, a_built_in, a_word, an_owned, answered, counted, forget, letters, rig, say,
    spelled,
};
use common::*;
use serde_json::{Value, json};

const DICTIONARIES: &str = "/api/v1/vocab/dictionaries";

async fn catalogue(rig: &Rig, token: &str) -> Value {
    answered(rig, Method::GET, token, DICTIONARIES, None, StatusCode::OK).await
}

fn uri(dictionary: &Dictionary) -> String {
    format!("{DICTIONARIES}/{}", dictionary.public_id)
}

fn mine_uri(dictionary: &Dictionary) -> String {
    format!("{}/mine", uri(dictionary))
}

async fn add(rig: &Rig, token: &str, dictionary: &Dictionary) -> Value {
    answered(
        rig,
        Method::POST,
        token,
        &mine_uri(dictionary),
        Some(&json!({})),
        StatusCode::CREATED,
    )
    .await
}

/// The dictionary as the catalogue shows it among the built-in ones; `None`
/// when it is not there.
fn built_in<'a>(catalogue: &'a Value, dictionary: &Dictionary) -> Option<&'a Value> {
    catalogue["data"]["builtin"]
        .as_array()
        .expect("the built-in ones")
        .iter()
        .find(|shown| shown["id"] == dictionary.public_id)
}

/// The dictionary as the catalogue shows it among the one asking's; `None`
/// when they do not have it.
fn of_mine<'a>(catalogue: &'a Value, public_id: &str) -> Option<&'a Value> {
    catalogue["data"]["mine"]
        .as_array()
        .expect("the one asking's")
        .iter()
        .find(|shown| shown["id"] == public_id)
}

/// The ids of the one asking's dictionaries, in the order they are shown.
fn mine(catalogue: &Value) -> Vec<String> {
    catalogue["data"]["mine"]
        .as_array()
        .expect("the one asking's")
        .iter()
        .map(|shown| shown["id"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// The operation log of `username`, once everything asked for is in it: one
/// line per change, oldest first.
async fn written_down(rig: &Rig, username: &str) -> Vec<String> {
    rig.state.audit.flush().await.expect("the writer is alive");
    operation_logs(&rig.state, username)
        .await
        .into_iter()
        .map(|row| {
            let came_to = if row.4 { "ok" } else { "refused" };
            format!("{} {} {} {}", row.0, row.1, row.2, came_to)
        })
        .collect()
}

/// Why each change of `username` that was refused was refused, oldest first.
async fn refusals(rig: &Rig, username: &str) -> Vec<String> {
    operation_logs(&rig.state, username)
        .await
        .into_iter()
        .filter(|row| !row.4)
        .map(|row| row.5)
        .collect()
}

#[tokio::test]
async fn the_catalogue_lists_the_built_in_dictionaries_and_mine() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let (w2, _) = a_word(&rig.state.db, "abandon").await;
    let (w3, _) = a_word(&rig.state.db, "reduce").await;
    let (w4, _) = a_word(&rig.state.db, "delay").await;
    let (w5, _) = a_word(&rig.state.db, "assign").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3]).await;
    let b = a_built_in(&rig.state.db, "大学英语六级", &[w2, w3, w4]).await;
    let actor = new_user(&rig.state).await;
    let own = an_owned(&rig.state.db, actor.id, "我自己的一本", &[w5]).await;
    let per_day = i64::from(rig.state.config.vocab.per_day_default);

    add(&rig, &actor.token, &a).await;
    add(&rig, &actor.token, &own).await;
    // A card for a word that is in both dictionaries: it counts as learned in each.
    sqlx::query(
        "INSERT INTO `biz_vocab_card` (`user_id`, `word_id`, `due_date`) VALUES (?, ?, CURDATE())",
    )
    .bind(actor.id)
    .bind(w2)
    .execute(&rig.state.db)
    .await
    .expect("a card");

    let shown = catalogue(&rig, &actor.token).await;

    let shown_a = built_in(&shown, &a).expect("the first dictionary is in the catalogue");
    assert_eq!(shown_a["name"], "大学英语四级");
    assert_eq!(shown_a["description"], "一本测试用的内置词典");
    assert_eq!(shown_a["category"], "大学");
    assert_eq!(shown_a["word_count"], 3);
    assert_eq!(shown_a["source"], "ecdict");
    assert_eq!(
        shown_a["mine"],
        json!({"per_day": per_day, "learned": 1, "is_current": true})
    );
    let shown_b = built_in(&shown, &b).expect("the second dictionary is in the catalogue");
    assert!(shown_b["mine"].is_null(), "not added: nothing about it");
    assert_eq!(shown_b["word_count"], 3);

    // What the one asking has, in the order they added it. One a user built is
    // shown among theirs and not among the built-in ones.
    let ids = mine(&shown);
    let at_a = ids
        .iter()
        .position(|id| *id == a.public_id)
        .expect("added first");
    let at_own = ids
        .iter()
        .position(|id| *id == own.public_id)
        .expect("added second");
    assert!(at_a < at_own, "{ids:?}");
    let shown_own = of_mine(&shown, &own.public_id).expect("one a user built");
    assert_eq!(shown_own["source"], "custom");
    assert_eq!(shown_own["word_count"], 1);
    assert_eq!(
        shown_own["mine"],
        json!({"per_day": per_day, "learned": 0, "is_current": false})
    );
    assert!(
        built_in(&shown, &own).is_none(),
        "one a user built is not built in"
    );

    sqlx::query("DELETE FROM `biz_vocab_card` WHERE `user_id` = ?")
        .bind(actor.id)
        .execute(&rig.state.db)
        .await
        .expect("the card");
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a, b, own], &[w1, w2, w3, w4, w5]).await;
}

#[tokio::test]
async fn adding_one_makes_it_current_when_none_is() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let b = a_built_in(&rig.state.db, "大学英语六级", &[w1]).await;
    let actor = new_user(&rig.state).await;

    add(&rig, &actor.token, &a).await;
    let added = add(&rig, &actor.token, &b).await;
    assert_eq!(
        added["data"]["mine"]["is_current"], false,
        "the second one does not take it"
    );

    let shown = catalogue(&rig, &actor.token).await;
    assert_eq!(
        of_mine(&shown, &a.public_id).unwrap()["mine"]["is_current"],
        true
    );
    assert_eq!(
        of_mine(&shown, &b.public_id).unwrap()["mine"]["is_current"],
        false
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a, b], &[w1]).await;
}

#[tokio::test]
async fn the_second_tab_sees_what_the_first_added() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let b = a_built_in(&rig.state.db, "大学英语六级", &[w1]).await;
    let actor = new_user(&rig.state).await;

    // Two tabs of the same user add a dictionary each, at the same moment.
    let (to_a, to_b, nothing) = (mine_uri(&a), mine_uri(&b), json!({}));
    let (first, second) = tokio::join!(
        say(&rig, Method::POST, &actor.token, &to_a, Some(&nothing)),
        say(&rig, Method::POST, &actor.token, &to_b, Some(&nothing))
    );
    assert_eq!(first.0, StatusCode::CREATED, "{}", first.1);
    assert_eq!(second.0, StatusCode::CREATED, "{}", second.1);

    let shown = catalogue(&rig, &actor.token).await;
    let current = shown["data"]["mine"]
        .as_array()
        .expect("the one asking's")
        .iter()
        .filter(|shown| shown["mine"]["is_current"] == true)
        .count();
    assert_eq!(
        current, 1,
        "one current dictionary, whoever got there first: {shown}"
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a, b], &[w1]).await;
}

#[tokio::test]
async fn per_day_is_refused_outside_one_to_hundred() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let actor = new_user(&rig.state).await;

    for per_day in [0, 101, -1] {
        let refused = answered(
            &rig,
            Method::POST,
            &actor.token,
            &mine_uri(&a),
            Some(&json!({"per_day": per_day})),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(refused["code"], "VALIDATION_ERROR", "{refused}");
        assert_eq!(refused["data"]["field"], "per_day", "{refused}");
    }
    assert!(
        of_mine(&catalogue(&rig, &actor.token).await, &a.public_id).is_none(),
        "a refused request adds nothing"
    );

    // Both ends of the rule are inside it.
    let added = answered(
        &rig,
        Method::POST,
        &actor.token,
        &mine_uri(&a),
        Some(&json!({"per_day": 1})),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(added["data"]["mine"]["per_day"], 1);
    let changed = answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&a),
        Some(&json!({"per_day": 100})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(changed["data"]["mine"]["per_day"], 100);
    for per_day in [0, 101] {
        let refused = answered(
            &rig,
            Method::PATCH,
            &actor.token,
            &mine_uri(&a),
            Some(&json!({"per_day": per_day})),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(refused["data"]["field"], "per_day", "{refused}");
    }
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1]).await;
}

#[tokio::test]
async fn making_another_one_current_takes_it_from_the_first() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let b = a_built_in(&rig.state.db, "大学英语六级", &[w1]).await;
    let actor = new_user(&rig.state).await;
    for dictionary in [&a, &b] {
        add(&rig, &actor.token, dictionary).await;
    }

    let made = answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&b),
        Some(&json!({"make_current": true})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(made["data"]["mine"]["is_current"], true);
    let shown = catalogue(&rig, &actor.token).await;
    assert_eq!(
        of_mine(&shown, &a.public_id).unwrap()["mine"]["is_current"],
        false
    );
    assert_eq!(
        of_mine(&shown, &b.public_id).unwrap()["mine"]["is_current"],
        true
    );

    // Changing the daily goal leaves alone which one is current.
    let changed = answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&a),
        Some(&json!({"per_day": 7})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        changed["data"]["mine"],
        json!({"per_day": 7, "learned": 0, "is_current": false})
    );
    let shown = catalogue(&rig, &actor.token).await;
    assert_eq!(
        of_mine(&shown, &b.public_id).unwrap()["mine"]["is_current"],
        true
    );

    // Asking that it not be current any more, when it is, leaves none.
    answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&b),
        Some(&json!({"make_current": false})),
        StatusCode::OK,
    )
    .await;
    let shown = catalogue(&rig, &actor.token).await;
    assert_eq!(
        of_mine(&shown, &b.public_id).unwrap()["mine"]["is_current"],
        false
    );
    assert_eq!(
        of_mine(&shown, &a.public_id).unwrap()["mine"]["is_current"],
        false
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a, b], &[w1]).await;
}

#[tokio::test]
async fn removing_the_current_one_leaves_none() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let b = a_built_in(&rig.state.db, "大学英语六级", &[w1]).await;
    let actor = new_user(&rig.state).await;
    for dictionary in [&a, &b] {
        add(&rig, &actor.token, dictionary).await;
    }

    // The first one is the current one; it goes, and nothing takes its place.
    answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &mine_uri(&a),
        None,
        StatusCode::OK,
    )
    .await;
    let shown = catalogue(&rig, &actor.token).await;
    assert!(of_mine(&shown, &a.public_id).is_none());
    assert_eq!(
        of_mine(&shown, &b.public_id).unwrap()["mine"]["is_current"],
        false
    );
    assert!(
        built_in(&shown, &a).unwrap()["mine"].is_null(),
        "still in the catalogue"
    );
    // Gone is gone: asking again finds nothing to remove.
    answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &mine_uri(&a),
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&a),
        Some(&json!({"per_day": 5})),
        StatusCode::NOT_FOUND,
    )
    .await;
    answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &mine_uri(&b),
        None,
        StatusCode::OK,
    )
    .await;
    assert!(mine(&catalogue(&rig, &actor.token).await).is_empty());
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a, b], &[w1]).await;
}

#[tokio::test]
async fn adding_one_twice_is_refused() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let actor = new_user(&rig.state).await;

    add(&rig, &actor.token, &a).await;
    let refused = answered(
        &rig,
        Method::POST,
        &actor.token,
        &mine_uri(&a),
        Some(&json!({"per_day": 3})),
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(refused["code"], "CONFLICT", "{refused}");
    // And the daily goal is the one from before.
    assert_eq!(
        of_mine(&catalogue(&rig, &actor.token).await, &a.public_id).unwrap()["mine"]["per_day"],
        20
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1]).await;
}

#[tokio::test]
async fn a_custom_dictionary_matches_words_from_the_pool() {
    let rig = rig().await;
    let (known, known_spelling) = a_word(&rig.state.db, "cancel").await;
    let actor = new_user(&rig.state).await;
    let fresh = format!("fresh{}", letters(6));
    let twice = format!("icecream{}", letters(6));
    // Two words, as one entry: of the test's own, like the others.
    let phrase = format!("ice c{}", letters(6));

    let made = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({
            "name": "我粘贴的一份词表",
            "description": "从一本书里抄的",
            "words": [
                known_spelling.to_uppercase(),
                format!("  {fresh}  "),
                twice.clone(),
                twice.to_uppercase(),
                phrase
            ]
        })),
        StatusCode::CREATED,
    )
    .await;

    let data = &made["data"];
    assert_eq!(
        (
            data["matched"].as_i64(),
            data["created"].as_i64(),
            data["duplicates"].as_i64()
        ),
        (Some(1), Some(3), Some(1))
    );
    assert_eq!(data["dictionary"]["source"], "custom");
    assert_eq!(data["dictionary"]["name"], "我粘贴的一份词表");
    assert_eq!(data["dictionary"]["description"], "从一本书里抄的");
    assert_eq!(data["dictionary"]["word_count"], 4);
    // One a user built is theirs from the moment it is made; the first is current.
    assert_eq!(
        data["dictionary"]["mine"],
        json!({"per_day": 20, "learned": 0, "is_current": true})
    );

    let public_id = data["dictionary"]["id"]
        .as_str()
        .expect("its id")
        .to_owned();
    let list = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{DICTIONARIES}/{public_id}/words"),
        None,
        StatusCode::OK,
    )
    .await;
    let items = list["data"]["items"].as_array().expect("the words");
    let spellings: Vec<&str> = items
        .iter()
        .map(|word| word["headword"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(
        spellings,
        [
            known_spelling.as_str(),
            fresh.as_str(),
            twice.as_str(),
            phrase.as_str()
        ]
    );
    assert_eq!(
        items[0]["word_id"], known,
        "a word the pool has is used, not made again"
    );
    assert_eq!(items[0]["position"], 1);
    assert_eq!(items[0]["phonetic"], "zu:");
    assert_eq!(items[0]["meaning"], json!([{"pos": "vt.", "zh": "取消"}]));
    // A word the pool did not have waits for the model to say what it means.
    assert_eq!(items[1]["meaning"], json!([]));
    assert_eq!(list["data"]["total"], 4);

    let fresh_kept: (String, String, serde_json::Value) = sqlx::query_as(
        "SELECT `headword`, `source`, `meaning_json` FROM `biz_vocab_word` WHERE `lookup` = ?",
    )
    .bind(fresh.to_lowercase())
    .fetch_one(&rig.state.db)
    .await
    .expect("the word that was made");
    assert_eq!(fresh_kept, (fresh, "custom".to_owned(), json!([])));
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[], &[known]).await;
}

#[tokio::test]
async fn words_that_differ_only_by_an_accent_are_one_word() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    // The pool tells words apart the way MySQL orders text, which is without
    // regard to accents: `café` cannot be in it beside `cafe`. So a list that
    // says one of them where the pool has the other uses that word.
    let (known, plain) = a_word(&rig.state.db, "resume").await;
    let tail = plain.strip_prefix("resume").expect("how the word was made");
    let accented = format!("résumé{tail}");
    let made = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({"name": "只差重音", "description": "", "words": [accented]})),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        (
            made["data"]["matched"].as_i64(),
            made["data"]["created"].as_i64(),
            made["data"]["duplicates"].as_i64()
        ),
        (Some(1), Some(0), Some(0))
    );
    let public_id = made["data"]["dictionary"]["id"]
        .as_str()
        .expect("its id")
        .to_owned();
    let list = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{DICTIONARIES}/{public_id}/words"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(list["data"]["items"][0]["word_id"], known);
    assert_eq!(list["data"]["items"][0]["headword"], plain);

    // And a list that says both makes the word once: the second is that word
    // again, and takes no place of its own.
    let suffix = letters(6);
    let accented = format!("café{suffix}");
    let plain = format!("cafe{suffix}");
    let made = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({"name": "两个写法", "description": "", "words": [accented, plain]})),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        (
            made["data"]["matched"].as_i64(),
            made["data"]["created"].as_i64(),
            made["data"]["duplicates"].as_i64()
        ),
        (Some(1), Some(1), Some(1))
    );
    assert_eq!(made["data"]["dictionary"]["word_count"], 1);

    clean_up(&rig.state, &[&actor], &[]).await;
    // The word the list made went with the dictionaries: nothing uses it now.
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_word` WHERE `lookup` IN (?, ?)")
            .bind(accented.to_lowercase())
            .bind(plain.to_lowercase())
            .fetch_one(&rig.state.db)
            .await
            .expect("the words");
    assert_eq!(left, 0, "one word was made, and it is gone");
    forget(&rig.state.db, &[], &[known]).await;
}

#[tokio::test]
async fn a_custom_dictionary_is_invisible_to_everyone_else() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    let made = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({
            "name": "只给我自己",
            "description": "",
            "words": [format!("word{}", letters(6))]
        })),
        StatusCode::CREATED,
    )
    .await;
    let public_id = made["data"]["dictionary"]["id"]
        .as_str()
        .expect("its id")
        .to_owned();
    let own = format!("{DICTIONARIES}/{public_id}");

    // Another learner and the super administrator: nobody else sees it, so
    // for them it might as well not be there.
    let other = new_user(&rig.state).await;
    let root = super_administrator(&rig.state).await;
    for (method, tail, body) in [
        (Method::GET, "/words", None),
        (Method::POST, "/mine", Some(json!({}))),
        (Method::PATCH, "/mine", Some(json!({"per_day": 3}))),
        (Method::DELETE, "/mine", None),
        (Method::DELETE, "", None),
    ] {
        for token in [&other.token, &root.token] {
            let (status, answer) = say(
                &rig,
                method.clone(),
                token,
                &format!("{own}{tail}"),
                body.as_ref(),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{method} {own}{tail}: {answer}"
            );
        }
    }
    assert!(of_mine(&catalogue(&rig, &other.token).await, &public_id).is_none());

    // The one who built it may delete it; then it is gone for them too.
    answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &own,
        None,
        StatusCode::OK,
    )
    .await;
    let (status, answer) = say(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{own}/words"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
    assert!(of_mine(&catalogue(&rig, &actor.token).await, &public_id).is_none());
    // Taken out, it is out: nothing of the user's is left but the word the
    // list brought in, which stays in the pool for whoever looks it up.
    clean_up(&rig.state, &[&actor, &other, &root], &[]).await;
}

#[tokio::test]
async fn removing_one_a_user_built_from_theirs_deletes_it() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    let made = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({"name": "留不住的一本", "description": "", "words": [format!("gone{}", letters(6))]})),
        StatusCode::CREATED,
    )
    .await;
    let public_id = made["data"]["dictionary"]["id"]
        .as_str()
        .expect("its id")
        .to_owned();

    answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &format!("{DICTIONARIES}/{public_id}/mine"),
        None,
        StatusCode::OK,
    )
    .await;

    // A dictionary a user built lives in their list and nowhere else: taken
    // out of it, it is deleted, not left where nobody could reach it.
    let (status, answer) = say(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{DICTIONARIES}/{public_id}/words"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
    let marked: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT `deleted_at` FROM `biz_vocab_dictionary` WHERE `public_id` = ?")
            .bind(&public_id)
            .fetch_optional(&rig.state.db)
            .await
            .expect("the dictionary")
            .expect("its row stays, marked");
    assert!(marked.is_some());
    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn a_builtin_dictionary_cannot_be_deleted() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let actor = new_user(&rig.state).await;

    let refused = answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &uri(&a),
        None,
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(refused["code"], "CONFLICT", "{refused}");
    assert!(
        refused["message"].as_str().unwrap_or("").contains("内置"),
        "{refused}"
    );
    let kept: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `id` = ? AND `deleted_at` IS NULL",
    )
    .bind(a.id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the dictionary");
    assert_eq!(kept, 1);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1]).await;
}

#[tokio::test]
async fn a_dictionary_that_is_not_there_is_not_found() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    let nowhere = format!("{DICTIONARIES}/{}", uuid::Uuid::now_v7());
    let not_an_id = format!("{DICTIONARIES}/not-a-dictionary-at-all");

    for base in [nowhere.as_str(), not_an_id.as_str()] {
        for (method, tail, body) in [
            (Method::GET, "/words", None),
            (Method::POST, "/mine", Some(json!({}))),
            (Method::DELETE, "", None),
        ] {
            let (status, answer) = say(
                &rig,
                method.clone(),
                &actor.token,
                &format!("{base}{tail}"),
                body.as_ref(),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{method} {base}{tail}: {answer}"
            );
        }
    }
    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn bad_words_are_refused() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    let most = rig.state.config.vocab.custom_dictionary_max_words;
    let too_many: Vec<String> = (0..=most).map(spelled).collect();

    let before: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `owner_user_id` = ?")
            .bind(actor.id)
            .fetch_one(&rig.state.db)
            .await
            .expect("the user's dictionaries");

    for (field, input) in [
        (
            "words",
            json!({"name": "一本", "description": "", "words": []}),
        ),
        (
            "words",
            json!({"name": "一本", "description": "", "words": [""]}),
        ),
        (
            "words",
            json!({"name": "一本", "description": "", "words": ["   "]}),
        ),
        (
            "words",
            json!({"name": "一本", "description": "", "words": ["a".repeat(41)]}),
        ),
        (
            "words",
            json!({"name": "一本", "description": "", "words": ["abc123"]}),
        ),
        (
            "words",
            json!({"name": "一本", "description": "", "words": ["ice_cream"]}),
        ),
        (
            "words",
            json!({"name": "一本", "description": "", "words": ["cat", "ca&t"]}),
        ),
        (
            "words",
            json!({"name": "一本", "description": "", "words": too_many}),
        ),
        (
            "name",
            json!({"name": "  ", "description": "", "words": ["cat"]}),
        ),
        (
            "name",
            json!({"name": "词".repeat(41), "description": "", "words": ["cat"]}),
        ),
        (
            "description",
            json!({"name": "一本", "description": "说".repeat(201), "words": ["cat"]}),
        ),
    ] {
        let refused = answered(
            &rig,
            Method::POST,
            &actor.token,
            DICTIONARIES,
            Some(&input),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(refused["code"], "VALIDATION_ERROR", "{input}: {refused}");
        assert_eq!(refused["data"]["field"], field, "{input}: {refused}");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `owner_user_id` = ?"
        )
        .bind(actor.id)
        .fetch_one(&rig.state.db)
        .await
        .expect("the user's dictionaries"),
        before,
        "a refused list makes nothing"
    );

    // What a word may be written with: letters, and the four marks of English spelling.
    let made = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({
            "name": "词".repeat(40),
            "description": "说".repeat(200),
            "words": ["don’t", "Mr.", "avant-garde", "ice cream", "café"]
        })),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(made["data"]["dictionary"]["word_count"], 5);
    let public_id = made["data"]["dictionary"]["id"]
        .as_str()
        .expect("its id")
        .to_owned();
    let list = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{DICTIONARIES}/{public_id}/words?page_size=100"),
        None,
        StatusCode::OK,
    )
    .await;
    let spellings: Vec<&str> = list["data"]["items"]
        .as_array()
        .expect("the words")
        .iter()
        .map(|word| word["headword"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(
        spellings,
        ["don't", "Mr.", "avant-garde", "ice cream", "café"]
    );
    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn creating_many_in_an_hour_is_refused() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    let a_name = letters(6);

    for attempt in 0..10 {
        let made = answered(
            &rig,
            Method::POST,
            &actor.token,
            DICTIONARIES,
            Some(&json!({"name": format!("{a_name}{attempt}"), "description": "", "words": [spelled(attempt)]})),
            StatusCode::CREATED,
        )
        .await;
        assert_eq!(
            made["data"]["dictionary"]["name"],
            format!("{a_name}{attempt}")
        );
    }
    let refused = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({"name": "第十一次", "description": "", "words": ["once"]})),
        StatusCode::TOO_MANY_REQUESTS,
    )
    .await;
    assert_eq!(refused["code"], "RATE_LIMITED", "{refused}");
    let wait = refused["data"]["retry_after_secs"]
        .as_i64()
        .expect("how long to wait");
    assert!((1..=3600).contains(&wait), "{refused}");

    // Another user is not held back by this one, and the refused request made nothing.
    let made: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `owner_user_id` = ?")
            .bind(actor.id)
            .fetch_one(&rig.state.db)
            .await
            .expect("the user's dictionaries");
    assert_eq!(made, 10);
    let other = new_user(&rig.state).await;
    answered(
        &rig,
        Method::POST,
        &other.token,
        DICTIONARIES,
        Some(&json!({"name": "另一个人的", "description": "", "words": [format!("other{}", letters(6))]})),
        StatusCode::CREATED,
    )
    .await;
    clean_up(&rig.state, &[&actor, &other], &[]).await;
}

#[tokio::test]
async fn every_change_is_written_down_against_its_dictionary() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let actor = new_user(&rig.state).await;

    add(&rig, &actor.token, &a).await;
    answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&a),
        Some(&json!({"per_day": 7})),
        StatusCode::OK,
    )
    .await;
    let made = answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({"name": "记在日志里的一本", "description": "", "words": [format!("logged{}", letters(6))]})),
        StatusCode::CREATED,
    )
    .await;
    let own = made["data"]["dictionary"]["id"]
        .as_str()
        .expect("its id")
        .to_owned();
    answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &format!("{DICTIONARIES}/{own}"),
        None,
        StatusCode::OK,
    )
    .await;
    // What is refused is written down too, against what it asked for.
    let refused = answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &uri(&a),
        None,
        StatusCode::CONFLICT,
    )
    .await;
    answered(
        &rig,
        Method::DELETE,
        &actor.token,
        &mine_uri(&a),
        None,
        StatusCode::OK,
    )
    .await;

    // What was written down, oldest first: the module, the action, what it
    // was about, and whether it went through.
    let written = written_down(&rig, &actor.username).await;
    let of_a = format!("dictionary:{}", a.public_id);
    assert_eq!(
        written,
        [
            format!("vocab add_dictionary {of_a} ok"),
            format!("vocab update_my_dictionary {of_a} ok"),
            format!("vocab create_dictionary dictionary:{own} ok"),
            format!("vocab delete_dictionary dictionary:{own} ok"),
            format!("vocab delete_dictionary {of_a} refused"),
            format!("vocab remove_dictionary {of_a} ok"),
        ]
    );
    // Why it was refused, in the words the client was given.
    assert_eq!(
        refusals(&rig, &actor.username).await,
        [refused["message"].as_str().unwrap().to_owned()]
    );

    // A path that names no dictionary puts nothing of itself into the record.
    let (status, _) = say(
        &rig,
        Method::POST,
        &actor.token,
        &format!("{DICTIONARIES}/not-a-dictionary/mine"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        written_down(&rig, &actor.username).await.last(),
        Some(&"vocab add_dictionary vocab refused".to_owned())
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1]).await;
}

#[tokio::test]
async fn the_word_list_is_paged() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, s3) = a_word(&rig.state.db, "three").await;
    let (w4, s4) = a_word(&rig.state.db, "four").await;
    let (w5, _) = a_word(&rig.state.db, "five").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3, w4, w5]).await;
    let actor = new_user(&rig.state).await;
    let words = format!("{}/words", uri(&a));

    let page = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{words}?page=2&page_size=2"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        page["data"],
        json!({
            "items": [
                {"position": 3, "word_id": w3, "headword": s3, "phonetic": "zu:", "meaning": [{"pos": "vt.", "zh": "取消"}]},
                {"position": 4, "word_id": w4, "headword": s4, "phonetic": "zu:", "meaning": [{"pos": "vt.", "zh": "取消"}]}
            ],
            "total": 5,
            "page": 2,
            "page_size": 2
        })
    );
    // The first page of twenty when nothing is said.
    let page = answered(
        &rig,
        Method::GET,
        &actor.token,
        &words,
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["data"]["items"].as_array().unwrap().len(), 5);
    assert_eq!(
        (
            page["data"]["page"].as_u64(),
            page["data"]["page_size"].as_u64()
        ),
        (Some(1), Some(20))
    );
    // Past the end: nothing, and still the whole count.
    let page = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{words}?page=9"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["data"]["items"], json!([]));
    assert_eq!(page["data"]["total"], 5);
    // A page size over the maximum is taken as the maximum, not refused.
    let page = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{words}?page_size=500"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["data"]["page_size"], 100);
    for query in ["page=0", "page_size=0", "page=many"] {
        let refused = answered(
            &rig,
            Method::GET,
            &actor.token,
            &format!("{words}?{query}"),
            None,
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(refused["code"], "VALIDATION_ERROR", "{query}: {refused}");
    }
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3, w4, w5]).await;
}

#[tokio::test]
async fn a_test_leaves_nothing_of_its_users() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "cancel").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    let actor = new_user(&rig.state).await;
    let spelling = format!("kept{}", letters(6));
    add(&rig, &actor.token, &a).await;
    answered(
        &rig,
        Method::POST,
        &actor.token,
        DICTIONARIES,
        Some(&json!({"name": "一本", "description": "", "words": [spelling.clone()]})),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        counted(&rig.state.db, "biz_vocab_my_dictionary", actor.id).await,
        2
    );
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_word` WHERE `lookup` = ?")
        .bind(spelling.to_lowercase())
        .fetch_one(&rig.state.db)
        .await
        .expect("the word");
    assert_eq!(left, 1);

    clean_up(&rig.state, &[&actor], &[]).await;

    assert_eq!(
        counted(&rig.state.db, "biz_vocab_my_dictionary", actor.id).await,
        0
    );
    let own: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_dictionary` WHERE `owner_user_id` = ?")
            .bind(actor.id)
            .fetch_one(&rig.state.db)
            .await
            .expect("the user's dictionaries");
    assert_eq!(own, 0);
    // The word the list brought in went with the dictionary that alone used it.
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `biz_vocab_word` WHERE `lookup` = ?")
        .bind(spelling.to_lowercase())
        .fetch_one(&rig.state.db)
        .await
        .expect("the word");
    assert_eq!(left, 0);
    forget(&rig.state.db, &[a], &[w1]).await;
}
