//! Two clients, real route guards, MySQL row locks and Redis. Generated rounds use a stand-in AI service.
#[allow(dead_code)]
mod common;
use axum::{
    Router,
    http::{Method, StatusCode},
};
use common::*;
use estudy_backend::routes::build_router;
use serde_json::{Value, json};

const PATH: &str = "/api/v1/listening/sessions";
async fn send(app: &Router, actor: &Actor, path: &str, input: Option<Value>) -> Value {
    let method = if input.is_some() {
        Method::POST
    } else {
        Method::GET
    };
    let (status, _, body) = call(
        app,
        json_request(method, path, input.as_ref(), Some(&actor.token)),
    )
    .await;
    assert!(status.is_success(), "{path} {status} {body}");
    body["data"].clone()
}
fn command(s: &Value, action: &str, choice: &str) -> Value {
    json!({"action":action,"step":s["prompt"]["field"]["id"],"revision":s["revision"],
 "request_id":uuid::Uuid::now_v7().to_string(),"choice":choice,"slow":s["revision"]==2,"replays":if s["revision"]==2{1}else{0}})
}
// Sessions made before the role-only generator remain playable. Seed an old receipt
// with its obsolete reward field, without exposing a fixed exercise creation API.
async fn legacy(db: &sqlx::MySqlPool, a: &Actor) -> Value {
    use estudy_backend::listening::domain::{ListeningSession, Snapshot};
    let config: Value =
        serde_json::from_str(include_str!("../../contracts/listening.json")).unwrap();
    let scene = &config[0];
    let script = scene["levels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["level"] == "进阶")
        .unwrap();
    let snapshot: Snapshot = serde_json::from_value(
        json!({"scene":scene,"script":script,"fields":scene["fields"],"marks":10}),
    )
    .unwrap();
    let session = ListeningSession::new(&snapshot, None);
    let mut old = json!(session);
    old["reward"] = json!(50);
    sqlx::query("INSERT INTO biz_listening_session(id,user_id,snapshot,progress,summary_json) VALUES (?,?,?,?,?)")
        .bind(&session.id).bind(a.id).bind(sqlx::types::Json(snapshot)).bind(old).bind(sqlx::types::Json(session.summary()))
        .execute(db).await.unwrap();
    json!(session)
}
async fn play(
    app: &Router,
    db: &sqlx::MySqlPool,
    a: &Actor,
    review: Option<&str>,
    opts: &[&str],
) -> Value {
    let mut s = if let Some(id) = review {
        send(app, a, PATH, Some(json!({"review_of":id}))).await
    } else {
        legacy(db, a).await
    };
    let path = format!("{PATH}/{}", s["id"].as_str().unwrap());
    assert_eq!(s["card"]["total"], opts.len());
    assert!(!s.to_string().contains("chicken"));
    assert!(!s.to_string().contains("correct"));
    let early = send(app, a, &path, Some(command(&s, "answer", "main-2"))).await;
    assert_eq!(early, s);
    for (i, choice) in opts.iter().enumerate() {
        if i == 1 {
            assert_eq!(s["prompt"]["audio"], "listening/restaurant/1/2.wav");
        }
        s = send(app, a, &path, Some(command(&s, "heard", ""))).await;
        let action = command(&s, "answer", choice);
        let (one, two) = tokio::join!(
            send(app, a, &path, Some(action.clone())),
            send(app, a, &path, Some(action))
        );
        assert_eq!(one, two);
        assert_eq!(one["answers"].as_array().unwrap().len(), i + 1);
        assert_eq!(
            send(app, a, &path, Some(command(&s, "answer", "main-3"))).await,
            one
        );
        assert_eq!(send(app, a, &path, None).await, one);
        let next = command(&one, "next", "");
        let (one, two) = tokio::join!(
            send(app, a, &path, Some(next.clone())),
            send(app, a, &path, Some(next))
        );
        assert_eq!(one, two);
        s = one;
    }
    assert_eq!(s["done"], true);
    s
}
#[tokio::test]
async fn personal_receipts_only_score_the_current_round() {
    let state = business_state().await;
    let app = build_router(state.clone());
    let actor = new_user(&state).await;
    let other = new_user(&state).await;
    let mut options = [
        "main-1",
        "side-1",
        "drink-3",
        "ice-2",
        "note-1",
        "service-3",
    ];
    let first = play(&app, &state.db, &actor, None, &options).await;
    assert!(first.get("reward").is_none());
    assert_eq!(first["maximum"], 60);
    assert_eq!(first["score"], 50);
    assert_eq!(first["answers"][0]["selected"], "牛肉汉堡");
    assert_eq!(first["answers"][0]["expected"], "鸡肉汉堡");
    let id = first["id"].as_str().unwrap();
    let path = format!("{PATH}/{id}");
    let (status, _, _) = call(
        &app,
        json_request(Method::GET, &path, None, Some(&other.token)),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let review = play(&app, &state.db, &actor, Some(id), &["main-2"]).await;
    assert_eq!(review["score"], 10);
    assert_eq!(review["score"], 10);
    assert_eq!(review["maximum"], 10);
    assert_eq!(send(&app, &actor, &path, None).await, first);
    options[0] = "main-2";
    let perfect = play(&app, &state.db, &actor, None, &options).await;
    assert!(perfect.get("reward").is_none());
    assert_eq!(perfect["score"], 60);
    assert_eq!(
        play(&app, &state.db, &actor, None, &options).await["score"],
        60
    );
    let home = send(&app, &actor, "/api/v1/listening", None).await;
    assert_eq!(home["records"][0]["first"], 5);
    assert_eq!(home["records"][0]["assisted"], 1);
    assert!(home.get("best").is_none());
    assert!(home.get("cards").is_none());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM biz_listening_best WHERE user_id=?")
        .bind(actor.id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let (status, _, _) = call(
        &app,
        json_request(
            Method::POST,
            PATH,
            Some(&json!({"scene":"restaurant","level":"进阶"})),
            Some(&actor.token),
        ),
    )
    .await;
    assert!(status.is_client_error());
    assert_eq!(
        send(&app, &other, "/api/v1/listening", None).await["records"],
        json!([])
    );
    clean_up(&state, &[&actor, &other], &[]).await;
}

#[tokio::test]
async fn generated_session_is_frozen_and_requires_all_speech() {
    use common::fake_ai::{Answer, FakeAi, Scratch, png, wav};
    let ai = FakeAi::start().await;
    let files = Scratch::new("listening");
    let state = state_with(|config| {
        config.ai.base_url = ai.base_url.clone();
        config.storage.data_dir = files.path().to_string_lossy().into_owned();
        config.practice.daily_session_limit = 2;
    })
    .await;
    let app = build_router(state.clone());
    let actor = new_user(&state).await;
    let path = "/api/v1/listening/generate";
    let brief = json!({"role":"前台","level":"基础"});
    let task = |word: &str| {
        Answer::json(&json!({
            "title":"住宿","role":"前台","speaker":"住客","setting":"hotel",
            "items":(1..=6).map(|n|json!({
                "label":format!("项目{n}"),"answer":"毛巾","distractors":["枕头","毯子"],
                "line":format!("{word}, I need towels in room {n}."),
                "translation":"需要毛巾","phrase":"towels","meaning":"毛巾","tip":"物品"
            })).collect::<Vec<_>>()
        }))
    };
    ai.will_answer(
        task("Hi"),
        Answer::file("image/png", png()),
        Answer::refusal(StatusCode::SERVICE_UNAVAILABLE, "NOT_CONFIGURED"),
    );
    let (status, _, _) = call(
        &app,
        json_request(Method::POST, path, Some(&brief), Some(&actor.token)),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        send(&app, &actor, "/api/v1/listening", None).await["records"],
        json!([])
    );
    let mut key = Value::Null;
    for word in ["Hello", "Hey"] {
        ai.will_answer(
            task(word),
            Answer::file("image/png", png()),
            Answer::file("audio/wav", wav()),
        );
        let s = send(&app, &actor, path, Some(brief.clone())).await;
        assert_eq!(s["card"]["scene"]["brief"], brief);
        assert_eq!(s["card"]["total"], 6);
        assert!(!s.to_string().contains("correct"));
        assert!(!s.to_string().contains("towels"));
        let current = &s["card"]["scene"]["id"];
        if key.is_null() {
            key = current.clone()
        } else {
            assert_eq!(current, &key)
        }
        let url = format!("{PATH}/{}", s["id"].as_str().unwrap());
        let count = ai.calls().len();
        assert_eq!(send(&app, &actor, &url, None).await, s);
        let heard = send(&app, &actor, &url, Some(command(&s, "heard", ""))).await;
        let choice = s["prompt"]["field"]["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["text"] == "毛巾")
            .unwrap()["id"]
            .as_str()
            .unwrap();
        let result = send(&app, &actor, &url, Some(command(&heard, "answer", choice))).await;
        assert_eq!(result["score"], 10);
        assert_eq!(result["answers"][0]["line"]["audio"], s["prompt"]["audio"]);
        assert_eq!(ai.calls().len(), count);
    }
    let calls = ai.calls();
    let last = calls
        .iter()
        .rfind(|c| c.path.ends_with("/listening"))
        .unwrap();
    assert_eq!(last.body["previous"].as_array().unwrap().len(), 6);
    let (status, _, _) = call(
        &app,
        json_request(Method::POST, path, Some(&brief), Some(&actor.token)),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    clean_up(&state, &[&actor], &[]).await;
}
