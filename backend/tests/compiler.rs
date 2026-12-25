//! Offline study through the authenticated HTTP surface, with the actual MySQL and Redis.
#[allow(dead_code)]
mod common;
use axum::http::{Method, StatusCode};
use common::{
    clean_up, new_user,
    vocab::{a_card, a_word, answered, forget, rig, today},
};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn due_word_fallback_is_private_and_never_reschedules_spelling() {
    let rig = rig().await;
    let owner = new_user(&rig.state).await;
    let other = new_user(&rig.state).await;
    let db = &rig.state.db;
    let (word_id, word) = a_word(db, "effect").await;
    let solution = format!("This is the {word}.");
    sqlx::query("UPDATE biz_vocab_word SET sentence_en=? WHERE id=?")
        .bind(&solution)
        .bind(word_id)
        .execute(db)
        .await
        .unwrap();
    let card = a_card(db, owner.id, word_id, today()).await;
    let session = Uuid::now_v7().to_string();
    let url = "/api/v1/compiler";
    let start = json!({"action":"start","request_id":session,"settings":{"level":"personal","difficulty":"normal","mode":"compile","source":"due"}});
    let initial = answered(
        &rig,
        Method::POST,
        &owner.token,
        url,
        Some(&start),
        StatusCode::OK,
    )
    .await;
    let item = &initial["data"]["tasks"][0];
    assert_eq!(item["offline"], true);
    assert!(item["word"].is_null() && !initial.to_string().contains(&solution));
    let id = &item["id"];
    let reveal = json!({"action":"reveal","session":session,"id":id});
    answered(
        &rig,
        Method::POST,
        &other.token,
        url,
        Some(&reveal),
        StatusCode::NOT_FOUND,
    )
    .await;
    let hint = json!({"action":"hint","session":session,"id":id,"step":1});
    for _ in 0..2 {
        let view = answered(
            &rig,
            Method::POST,
            &owner.token,
            url,
            Some(&hint),
            StatusCode::OK,
        )
        .await;
        assert_eq!(
            view["data"]["tasks"][0]["hints"].as_array().unwrap().len(),
            1
        );
    }
    let submit = json!({"action":"submit","id":id,"session":session,"style":"自然","request_id":Uuid::now_v7().to_string(),"answer":solution});
    for _ in 0..2 {
        let view = answered(
            &rig,
            Method::POST,
            &owner.token,
            url,
            Some(&submit),
            StatusCode::OK,
        )
        .await;
        assert_eq!(view["data"]["records"][0]["result"]["source"], "local");
        assert_eq!(view["data"]["tasks"][0]["attempts"], 1);
        assert_eq!(view["data"]["tasks"][0]["revealed"], false);
        assert_eq!(view["data"]["tasks"][0]["done"], true);
    }
    assert_eq!(
        sqlx::query_scalar::<_, i32>("SELECT studied_count FROM biz_vocab_card WHERE id=?")
            .bind(card)
            .fetch_one(db)
            .await
            .unwrap(),
        0
    );
    for sql in [
        "DELETE FROM biz_compiler_attempt WHERE session_id=?",
        "DELETE FROM biz_compiler_task WHERE session_id=?",
        "DELETE FROM biz_compiler_session WHERE id=?",
    ] {
        sqlx::query(sql).bind(&session).execute(db).await.unwrap();
    }
    sqlx::query("DELETE FROM biz_compiler_exercise WHERE word_id=?")
        .bind(word_id)
        .execute(db)
        .await
        .unwrap();
    forget(db, &[], &[word_id]).await;
    clean_up(&rig.state, &[&owner, &other], &[]).await;
}
