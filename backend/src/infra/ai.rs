//! Talking to the AI service: four calls, each with a deadline of its own.
//!
//! The service is on this machine and holds the model keys; it is reached
//! with the internal token both sides share. It answers with the envelope for
//! a dialogue or for a word's sentence, and with the file itself for a picture
//! or a line of speech — or, when it cannot, with the envelope saying which of
//! its failures it was.
//!
//! What is sent is what the player is practising with — or a word a learner
//! pasted — so none of it goes into the log. Why a call failed does: that is
//! about transports, status codes and the service's own codes.

use std::time::{Duration, Instant};

use axum::http::{StatusCode, header};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    ai::contract::{
        Dialogue, DialogueRequest, IllustrationRequest, SpeechRequest, WordDetail,
        WordDetailRequest,
    },
    config::{AiConfig, Secret},
    error::AppError,
};

/// The header the AI service knows this side by.
const TOKEN_HEADER: &str = "x-internal-token";

/// More than any picture or line of speech could be. The AI service allows
/// as much; what is larger than this is not a file of ours.
pub const FILE_LIMIT: usize = 12 * 1024 * 1024;

/// How much of a code from the other side is worth a line in the log.
const CODE_LIMIT: usize = 64;

/// Why the AI service could not do what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiFailure {
    /// Nothing is configured to answer this kind of request: no key, or the
    /// kind is switched off. For a picture or a line of speech this only
    /// means that there is none.
    NotConfigured,
    /// The topic was declined.
    TopicNotAllowed,
    /// The model is busy; worth asking again in a while.
    RateLimited,
    /// The model answered with what cannot be used.
    Unusable,
    /// Unreachable, too slow, or unable to serve.
    Unavailable,
}

/// Every call answers with this, or with the failure it was.
pub type AiResult<T> = Result<T, AiFailure>;

/// What the AI service answers with when it does not answer with a file.
#[derive(Deserialize)]
struct Envelope {
    code: String,
    #[serde(default)]
    data: serde_json::Value,
}

/// The four calls. Cheap to clone: one HTTP client is shared by all of them.
#[derive(Clone)]
pub struct AiClient {
    http: Client,
    readiness: Url,
    compiler: Url,
    graph: Url,
    dialogue: Url,
    listening: Url,
    illustration: Url,
    speech: Url,
    word: Url,
    internal_token: Secret,
    dialogue_timeout: Duration,
    illustration_timeout: Duration,
    speech_timeout: Duration,
    word_timeout: Duration,
}

impl AiClient {
    pub fn new(config: &AiConfig) -> Result<Self, AppError> {
        let base = config.base_url.trim_end_matches('/');
        let address = |call: &str| {
            Url::parse(&format!("{base}/internal/v1/{call}"))
                .map_err(|_| AppError::bug("the AI service's address is not a URL"))
        };
        let http = Client::builder()
            // The AI service is on this machine, so no proxy may stand between:
            // `HTTP_PROXY` in the shell would be followed by default, and that
            // proxy would see every call, internal token included. Proven by
            // a test that fails the moment this line is gone.
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .build()
            .map_err(AppError::internal)?;
        Ok(Self {
            http,
            readiness: Url::parse(&format!("{base}/readyz"))
                .map_err(|_| AppError::bug("the AI readiness address is not a URL"))?,
            graph: address("compiler/graph")?,
            compiler: address("compiler")?,
            dialogue: address("dialogue")?,
            listening: address("listening")?,
            illustration: address("illustration")?,
            speech: address("speech")?,
            word: address("word")?,
            internal_token: config.internal_token.clone(),
            dialogue_timeout: config.dialogue_timeout(),
            illustration_timeout: config.illustration_timeout(),
            speech_timeout: config.speech_timeout(),
            // Until the vocabulary study says how long it waits for a word.
            word_timeout: Duration::from_secs(30),
        })
    }

    /// How long a call for a word may take. It is the vocabulary study's own
    /// setting, and this is where it reaches the client.
    pub fn waiting_for_words(mut self, timeout: Duration) -> Self {
        self.word_timeout = timeout;
        self
    }

    /// Check the local service without spending a model call or sending a token.
    pub async fn ready(&self) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Probe {
            status: String,
        }
        let response = self
            .http
            .get(self.readiness.clone())
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .map_err(|_| "AI service is unreachable or too slow".to_owned())?;
        if !response.status().is_success() {
            return Err("AI service is not ready".to_owned());
        }
        let probe: Probe = response
            .json()
            .await
            .map_err(|_| "AI service returned an invalid readiness answer".to_owned())?;
        if probe.status != "ok" {
            return Err("AI service is not ready".to_owned());
        }
        Ok(())
    }

    pub async fn graph(&self, request: &serde_json::Value) -> AiResult<serde_json::Value> {
        self.answered(
            &self.graph,
            request,
            Duration::from_secs(12),
            "compiler_graph",
            "a workflow checkpoint",
        )
        .await
    }

    pub async fn compiler(&self, request: &serde_json::Value) -> AiResult<serde_json::Value> {
        self.answered(
            &self.compiler,
            request,
            self.dialogue_timeout,
            "compiler",
            "a compiler result",
        )
        .await
    }

    pub(crate) async fn listening(
        &self,
        request: &serde_json::Value,
    ) -> AiResult<crate::listening::generate::Task> {
        self.answered(
            &self.listening,
            request,
            self.dialogue_timeout,
            "listening",
            "a listening task",
        )
        .await
    }

    /// A complete dialogue for one practice session.
    pub async fn dialogue(&self, request: &DialogueRequest) -> AiResult<Dialogue> {
        self.answered(
            &self.dialogue,
            request,
            self.dialogue_timeout,
            "dialogue",
            "a dialogue",
        )
        .await
    }

    /// A sentence for a word, and its meanings when the dictionary has none.
    pub async fn word_detail(&self, request: &WordDetailRequest) -> AiResult<WordDetail> {
        self.answered(
            &self.word,
            request,
            self.word_timeout,
            "word",
            "a word's detail",
        )
        .await
    }

    /// A picture of the scene, as PNG.
    pub async fn illustration(&self, request: &IllustrationRequest) -> AiResult<Vec<u8>> {
        self.file(
            &self.illustration,
            request,
            self.illustration_timeout,
            "illustration",
            "image/png",
        )
        .await
    }

    /// A line read aloud, as WAV.
    pub async fn speech(&self, request: &SpeechRequest) -> AiResult<Vec<u8>> {
        self.file(
            &self.speech,
            request,
            self.speech_timeout,
            "speech",
            "audio/wav",
        )
        .await
    }

    /// One call, with the token and no longer than `timeout`.
    async fn post<Request: Serialize>(
        &self,
        url: &Url,
        request: &Request,
        timeout: Duration,
        call: &'static str,
    ) -> AiResult<reqwest::Response> {
        let started = Instant::now();
        let sent = self
            .http
            .post(url.clone())
            .timeout(timeout)
            .header(TOKEN_HEADER, self.internal_token.expose())
            .json(request)
            .send()
            .await;
        match sent {
            Ok(response) => Ok(response),
            Err(error) => {
                // reqwest's own message carries the address, so it stays out.
                let why = if error.is_timeout() {
                    "it did not answer in time"
                } else if error.is_connect() {
                    "it cannot be reached"
                } else {
                    "the call did not go through"
                };
                tracing::warn!(
                    call,
                    why,
                    elapsed_ms = elapsed_ms(started),
                    "the AI service could not be asked"
                );
                Err(AiFailure::Unavailable)
            }
        }
    }

    /// A call answered with the envelope: the `data` of a success read as
    /// `T`, or the failure the envelope names.
    async fn answered<Request: Serialize, T: DeserializeOwned>(
        &self,
        url: &Url,
        request: &Request,
        timeout: Duration,
        call: &'static str,
        what: &'static str,
    ) -> AiResult<T> {
        let response = self.post(url, request, timeout, call).await?;
        let envelope = self.envelope_of(response, call).await?;
        match envelope.code.as_str() {
            "OK" => serde_json::from_value::<T>(envelope.data).map_err(|error| {
                // The reader's own message quotes what it stumbled on, and
                // what it stumbled on is content: only its kind is logged.
                self.said(
                    call,
                    AiFailure::Unusable,
                    format!("what came back is not {what} ({:?})", error.classify()),
                )
            }),
            code => Err(self.refused(call, code)),
        }
    }

    /// A file, or the failure in the envelope that came instead of it.
    async fn file<Request: Serialize>(
        &self,
        url: &Url,
        request: &Request,
        timeout: Duration,
        call: &'static str,
        expected: &'static str,
    ) -> AiResult<Vec<u8>> {
        let response = self.post(url, request, timeout, call).await?;
        if response.status().is_success() {
            let given = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !given.starts_with(expected) {
                tracing::warn!(
                    call,
                    content_type = given.chars().take(CODE_LIMIT).collect::<String>(),
                    "the AI service answered a request for a file with something else"
                );
                return Err(AiFailure::Unavailable);
            }
            if response
                .content_length()
                .is_some_and(|length| length > FILE_LIMIT as u64)
            {
                tracing::warn!(
                    call,
                    "the AI service's file is larger than any file should be"
                );
                return Err(AiFailure::Unavailable);
            }
            return response
                .bytes()
                .await
                .map(|bytes| bytes.to_vec())
                .map_err(|_| {
                    self.said(
                        call,
                        AiFailure::Unavailable,
                        "the file did not arrive whole".to_owned(),
                    )
                });
        }
        let envelope = self.envelope_of(response, call).await?;
        Err(self.refused(call, &envelope.code))
    }

    /// The envelope of a failure — or of a success whose `data` is read by the
    /// caller.
    async fn envelope_of(
        &self,
        response: reqwest::Response,
        call: &'static str,
    ) -> AiResult<Envelope> {
        let status = response.status();
        let text = response.text().await.map_err(|_| {
            self.said(
                call,
                AiFailure::Unavailable,
                "the answer did not arrive whole".to_owned(),
            )
        })?;
        serde_json::from_str(&text).map_err(|_| {
            // What came is some other server's error page: not the envelope,
            // and not for the log either.
            self.said(
                call,
                AiFailure::Unavailable,
                format!("no envelope in an answer with status {}", status.as_u16()),
            )
        })
    }

    /// The failure a code of the AI service amounts to.
    fn refused(&self, call: &'static str, code: &str) -> AiFailure {
        let failure = match code {
            "NOT_CONFIGURED" => AiFailure::NotConfigured,
            "TOPIC_NOT_ALLOWED" => AiFailure::TopicNotAllowed,
            "MODEL_RATE_LIMITED" => AiFailure::RateLimited,
            "MODEL_ERROR" => AiFailure::Unusable,
            // Its own "unavailable", a token it does not know, a code this
            // side has not heard of: one answer serves them all.
            _ => AiFailure::Unavailable,
        };
        if failure == AiFailure::NotConfigured {
            tracing::info!(
                call,
                code = brief(code),
                "nothing is configured to answer in the AI service"
            );
        } else {
            self.said(
                call,
                failure,
                format!("it answered with the code {}", brief(code)),
            );
        }
        failure
    }

    /// Log why a call came to `failure`, and give `failure` back.
    fn said(&self, call: &'static str, failure: AiFailure, why: String) -> AiFailure {
        tracing::warn!(
            call,
            failure = format!("{failure:?}"),
            why,
            "the AI service could not do what was asked"
        );
        failure
    }
}

/// A word from the other side, cut short: a code is a few characters, and
/// what is longer is not a code.
fn brief(code: &str) -> String {
    code.chars().take(CODE_LIMIT).collect()
}

fn elapsed_ms(since: Instant) -> u128 {
    since.elapsed().as_millis()
}

// What the player is told. One code says "the AI service could not", and
// whether to try again later, to try another topic, or to ask whoever runs
// the service; which of those is in the status and in the message.
impl From<AiFailure> for AppError {
    fn from(failure: AiFailure) -> Self {
        const UNAVAILABLE: &str = "AI_UNAVAILABLE";
        match failure {
            AiFailure::NotConfigured => Self::rejected(
                UNAVAILABLE,
                StatusCode::SERVICE_UNAVAILABLE,
                "对话功能还没有配置好，请联系管理员",
            ),
            AiFailure::TopicNotAllowed => Self::rejected(
                "TOPIC_NOT_SUPPORTED",
                StatusCode::UNPROCESSABLE_ENTITY,
                "这个主题暂时不支持，换一个试试",
            ),
            AiFailure::RateLimited => Self::rejected(
                UNAVAILABLE,
                StatusCode::TOO_MANY_REQUESTS,
                "模型正忙，请稍后再试",
            ),
            AiFailure::Unusable => Self::rejected(
                UNAVAILABLE,
                StatusCode::SERVICE_UNAVAILABLE,
                "模型这次写得不对，再试一次",
            ),
            AiFailure::Unavailable => Self::rejected(
                UNAVAILABLE,
                StatusCode::SERVICE_UNAVAILABLE,
                "AI 服务暂时不可用，请稍后再试",
            ),
        }
    }
}
