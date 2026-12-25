//! Render native speech to a file instead of depending on Web Speech voices.
use axum::{Json, http::StatusCode, response::Response};
use std::{path::PathBuf, time::Duration};
use tokio::{process::Command, sync::Semaphore};

static SLOTS: Semaphore = Semaphore::const_new(3);
#[derive(serde::Deserialize, utoipa::ToSchema)]
pub struct Reading {
    pub text: String,
    pub voice: String,
}

struct Wave(PathBuf);
impl Drop for Wave {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
async fn render(input: Reading) -> Result<Vec<u8>, StatusCode> {
    if !matches!(
        input.voice.as_str(),
        "Daniel" | "Samantha" | "Fred" | "Kathy"
    ) || input.text.trim().is_empty()
        || input.text.chars().count() > 600
        || input.text.contains(['[', ']', '\0'])
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let _slot = SLOTS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let file = Wave(std::env::temp_dir().join(format!("estudy-{}.wav", uuid::Uuid::now_v7())));
    let mut say = Command::new("/usr/bin/say");
    say.kill_on_drop(true)
        .args(["-v", &input.voice, "-o"])
        .arg(&file.0)
        .args([
            "--file-format=WAVE",
            "--data-format=LEI16@22050",
            "--",
            &input.text,
        ]);
    let status = tokio::time::timeout(Duration::from_secs(8), say.status())
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if !status.success() {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let bytes = tokio::fs::read(&file.0)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if bytes.len() < 1000 || !bytes.starts_with(b"RIFF") {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    Ok(bytes)
}
use crate::response::{Api, ApiEnvelope};
use base64::{Engine, engine::general_purpose::STANDARD};

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct Clip {
    pub wav: String,
}
#[utoipa::path(
 post,path="/api/v1/vocab/voice",operation_id="read_vocab_text",tag="vocab",
 summary="系统语音朗读单词或例句",description="使用系统语音合成音频，最多 600 字符。返回 Base64 编码的 WAV。",
 request_body=Reading,extensions(("x-required-permission" = json!("vocab:study:view"))),
 responses((status=200,description="WAV 音频",body=ApiEnvelope<Clip>))
)]
pub(crate) async fn read(api: Api, Json(input): Json<Reading>) -> Response {
    match render(input).await {
        Ok(data) => api.ok(Clip {
            wav: STANDARD.encode(data),
        }),
        Err(status) => api.error(crate::error::AppError::rejected(
            "VOICE_UNAVAILABLE",
            status,
            "系统语音不可用",
        )),
    }
}
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn renders_real_speech() {
        for voice in ["Samantha", "Daniel", "Kathy", "Fred"] {
            let wave = render(Reading {
                text: "The customer called to cancel.".into(),
                voice: voice.into(),
            })
            .await
            .unwrap();
            assert!(
                wave[100..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]).unsigned_abs() > 300)
                    .count()
                    > 1000
            );
        }
    }
}
