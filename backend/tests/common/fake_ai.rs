//! A stand-in for the AI service, served from inside the test process.
//!
//! It answers the four calls the way the real one does — the envelope for a
//! dialogue or for a word's sentence, the file itself for a picture or a line
//! of speech — and it remembers what it was asked, token included. What it
//! answers is scripted per test. A word is answered as a service with no key
//! would answer it until a test says otherwise: nothing is configured.
//!
//! No test reaches the real service: that one holds model keys and would
//! spend money.

use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{any, post},
};
use estudy_backend::ai::contract::Dialogue;

/// One answer of the service, whatever the call was.
#[derive(Clone)]
pub struct Answer {
    pub status: StatusCode,
    /// `application/json` for the envelope, or what a file is.
    pub content_type: &'static str,
    /// The envelope as text, or the file.
    pub body: Vec<u8>,
    /// Where a redirect says to ask instead.
    pub location: Option<String>,
    pub delay: Duration,
}

impl Answer {
    /// The envelope of a success whose `data` is `value`.
    pub fn json(value: &serde_json::Value) -> Self {
        Self {
            status: StatusCode::OK,
            content_type: "application/json",
            body: serde_json::to_vec(&serde_json::json!({
                "code": "OK", "message": "ok", "data": value, "request_id": "req-fake",
            }))
            .expect("the envelope is JSON"),
            location: None,
            delay: Duration::ZERO,
        }
    }

    /// The envelope of a failure with this code.
    pub fn refusal(status: StatusCode, code: &str) -> Self {
        Self {
            status,
            content_type: "application/json",
            body: serde_json::to_vec(&serde_json::json!({
                "code": code, "message": "fake refusal", "data": null, "request_id": "req-fake",
            }))
            .expect("the envelope is JSON"),
            location: None,
            delay: Duration::ZERO,
        }
    }

    /// "Ask there instead": a redirect to `to`, on the same stand-in.
    pub fn redirecting(to: &str) -> Self {
        Self {
            status: StatusCode::TEMPORARY_REDIRECT,
            content_type: "application/json",
            body: serde_json::to_vec(&serde_json::json!({
                "code": "MOVED", "message": "ask elsewhere", "data": null, "request_id": "req-fake",
            }))
            .expect("the envelope is JSON"),
            location: Some(to.to_owned()),
            delay: Duration::ZERO,
        }
    }

    pub fn file(content_type: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            content_type,
            body: bytes,
            location: None,
            delay: Duration::ZERO,
        }
    }

    pub fn delayed(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

/// The bytes of a file, as the AI service checks them.
pub fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend(std::iter::repeat_n(7u8, 64));
    bytes
}

pub fn wav() -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&36u32.to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend(std::iter::repeat_n(0u8, 24));
    bytes
}

/// A dialogue bundled for when no model is configured: real content, and the
/// same on every run.
pub fn demo_dialogue() -> Dialogue {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../contracts/ai/scripted/01-restaurant.json");
    serde_json::from_slice(&std::fs::read(path).expect("the bundled dialogue"))
        .expect("the bundled dialogue is a dialogue")
}

/// What the service was asked, once.
#[derive(Clone, Debug)]
pub struct Call {
    pub path: String,
    pub token: Option<String>,
    pub body: serde_json::Value,
}

#[derive(Clone)]
pub struct FakeAi {
    pub address: SocketAddr,
    /// What the backend is pointed at.
    pub base_url: String,
    script: Arc<Mutex<Script>>,
}

#[derive(Clone)]
struct Script {
    readiness: Answer,
    dialogue: Answer,
    illustration: Answer,
    speech: Answer,
    word: Answer,
    calls: Vec<Call>,
}

impl FakeAi {
    /// Start it on a free port. It answers with the bundled dialogue and with
    /// files that look right, until a test says otherwise.
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("bind a free port");
        let address = listener.local_addr().expect("the port it bound");
        let script = Arc::new(Mutex::new(Script {
            readiness: Answer::file("application/json", br#"{"status":"ok"}"#.to_vec()),
            dialogue: Answer::json(&serde_json::to_value(demo_dialogue()).expect("a dialogue")),
            illustration: Answer::file("image/png", png()),
            speech: Answer::file("audio/wav", wav()),
            word: Answer::refusal(StatusCode::SERVICE_UNAVAILABLE, "NOT_CONFIGURED"),
            calls: Vec::new(),
        }));
        let router = Router::new()
            .route("/readyz", any(answer))
            .route("/internal/v1/{call}", post(answer))
            .with_state(script.clone());
        tokio::spawn(async move {
            axum::serve(listener, router)
                .await
                .expect("the stand-in serves");
        });
        Self {
            address,
            base_url: format!("http://{address}"),
            script,
        }
    }

    /// Say what the next call of each kind is answered with.
    pub fn will_answer(&self, dialogue: Answer, illustration: Answer, speech: Answer) {
        let mut script = self.script.lock().expect("the script is not held");
        script.dialogue = dialogue;
        script.illustration = illustration;
        script.speech = speech;
    }

    /// Say what the next call for a word's sentence is answered with.
    pub fn will_answer_words(&self, word: Answer) {
        self.script.lock().expect("the script is not held").word = word;
    }

    /// What it has been asked so far.
    pub fn calls(&self) -> Vec<Call> {
        self.script
            .lock()
            .expect("the script is not held")
            .calls
            .clone()
    }

    pub fn readiness(&self, answer: Answer) {
        self.script
            .lock()
            .expect("the script is not held")
            .readiness = answer;
    }
}

async fn answer(State(script): State<Arc<Mutex<Script>>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = axum::body::to_bytes(body, 1024 * 1024)
        .await
        .expect("a request body");
    let answer = {
        let mut script = script.lock().expect("the script is not held");
        script.calls.push(Call {
            path: parts.uri.path().to_owned(),
            token: parts
                .headers
                .get("x-internal-token")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned),
            body: serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        });
        match parts.uri.path() {
            "/readyz" => script.readiness.clone(),
            "/internal/v1/dialogue" | "/internal/v1/listening" => script.dialogue.clone(),
            "/internal/v1/illustration" => script.illustration.clone(),
            "/internal/v1/speech" => script.speech.clone(),
            "/internal/v1/word" => script.word.clone(),
            _ => Answer::refusal(StatusCode::NOT_FOUND, "NOT_FOUND"),
        }
    };
    tokio::time::sleep(answer.delay).await;
    let mut response = (
        answer.status,
        [(header::CONTENT_TYPE, answer.content_type)],
        answer.body,
    )
        .into_response();
    if let Some(location) = answer.location {
        response.headers_mut().insert(
            header::LOCATION,
            location
                .parse()
                .expect("a test gives an address that is a header value"),
        );
    }
    response
}

/// A directory for a test's files, removed when the test is done with it.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "estudy-{label}-{}",
            estudy_backend::shared::random::hex(8)
        )))
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
