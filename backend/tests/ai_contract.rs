//! The contract with the AI service is a few files that both sides read. The
//! Python service's tests read the same files: a change made on one side only
//! fails here or there, before anything reaches a player.

use std::path::{Path, PathBuf};

use estudy_backend::ai::contract::{
    Dialogue, DialogueRequest, IllustrationRequest, SpeechRequest, WordDetail, WordDetailRequest,
};
use serde::{Serialize, de::DeserializeOwned};

fn contracts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../contracts/ai")
}

fn json_of(path: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(path).expect("the contract file can be read");
    serde_json::from_str(&text).expect("the contract file is JSON")
}

/// Reading a sample and writing it back out has to give the same JSON.
fn round_trips<T: Serialize + DeserializeOwned>(sample: &serde_json::Value) -> T {
    let parsed = serde_json::from_value::<T>(sample.clone()).expect("the sample parses");
    assert_eq!(
        serde_json::to_value(&parsed).expect("it serializes"),
        *sample
    );
    parsed
}

#[test]
fn the_request_samples_are_what_this_side_sends() {
    round_trips::<DialogueRequest>(&json_of(&contracts().join("dialogue-request.json")));
    round_trips::<IllustrationRequest>(&json_of(&contracts().join("illustration-request.json")));
    round_trips::<SpeechRequest>(&json_of(&contracts().join("speech-request.json")));
    round_trips::<WordDetailRequest>(&json_of(&contracts().join("word-request.json")));
}

#[test]
fn a_word_answer_is_a_response_this_side_reads() {
    // A sample of what the service answers for a word, with what was kept
    // about who wrote it: it reads here exactly as it was written there.
    round_trips::<WordDetail>(&json_of(&contracts().join("word-answer.json")));
}

#[test]
fn a_word_the_dictionary_has_no_meaning_for_is_asked_with_null() {
    let asked = WordDetailRequest {
        word: "brunch".to_owned(),
        meaning: None,
    };

    assert_eq!(
        serde_json::to_value(&asked).expect("it serializes"),
        serde_json::json!({"word": "brunch", "meaning": null})
    );
}

#[test]
fn what_is_not_in_the_word_contract_is_refused_here() {
    let answer = json_of(&contracts().join("word-answer.json"));

    for (pointer, replacement) in [
        ("/sentence_en", serde_json::json!(null)),
        ("/sentence_zh", serde_json::json!(7)),
        ("/meaning", serde_json::json!({"pos": "n."})),
        ("/meta/prompt_version", serde_json::json!("one")),
    ] {
        let mut broken = answer.clone();
        *broken
            .pointer_mut(pointer)
            .expect("the field is in the sample") = replacement.clone();
        assert!(
            serde_json::from_value::<WordDetail>(broken).is_err(),
            "{pointer} = {replacement} must not parse"
        );
    }

    let mut no_record = answer;
    no_record.as_object_mut().expect("an object").remove("meta");
    assert!(serde_json::from_value::<WordDetail>(no_record).is_err());
}

#[test]
fn every_bundled_dialogue_is_a_response_this_side_reads() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(contracts().join("scripted"))
        .expect("the bundled dialogues are where both sides expect them")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 4, "the bundled dialogues went missing");

    for path in files {
        let dialogue = round_trips::<Dialogue>(&json_of(&path));
        assert!(dialogue.meta.demo, "{} is a demo", path.display());
    }
}

#[test]
fn a_dialogue_that_does_not_say_it_is_a_demo_is_not_one() {
    let mut value = json_of(&contracts().join("scripted/01-restaurant.json"));
    value["meta"]
        .as_object_mut()
        .expect("meta is an object")
        .remove("demo");

    let dialogue: Dialogue = serde_json::from_value(value).expect("it parses");

    assert!(!dialogue.meta.demo);
}

#[test]
fn what_is_not_in_the_contract_is_refused_here() {
    let value = json_of(&contracts().join("scripted/01-restaurant.json"));

    for (pointer, replacement) in [
        ("/turns/0/options/0/correct", serde_json::json!("yes")),
        ("/meta/prompt_version", serde_json::json!("one")),
        ("/scenario/title_zh", serde_json::json!(null)),
        ("/scenario/other_gender", serde_json::json!("a waiter")),
    ] {
        let mut broken = value.clone();
        *broken
            .pointer_mut(pointer)
            .expect("the field is in the sample") = replacement.clone();
        assert!(
            serde_json::from_value::<Dialogue>(broken).is_err(),
            "{pointer} = {replacement} must not parse"
        );
    }

    let request = json_of(&contracts().join("dialogue-request.json"));
    let mut unknown = request.clone();
    unknown["difficulty"] = serde_json::json!("X9");
    assert!(serde_json::from_value::<DialogueRequest>(unknown).is_err());
    let mut unknown = request;
    unknown["mode"] = serde_json::json!("guessing");
    assert!(serde_json::from_value::<DialogueRequest>(unknown).is_err());
}
