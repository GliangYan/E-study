//! `GET /media/images/{key}` and `GET /media/audio/{key}`: the files the
//! browser shows and plays.
//!
//! Open to whoever holds the address. A name is the hash of what it names, so
//! nothing here can be listed or guessed, and what is in the files — a drawn
//! scene, lines of dialogue — is nobody's own. A name never changes what it
//! names, so the browser is told it may keep a file for good.
//!
//! These answer with the file, not with the envelope. When there is no file,
//! the envelope says so like everywhere else.

use std::sync::Arc;

use axum::{
    extract::{Path, Request, State},
    http::{Method, header},
    response::{IntoResponse, Response},
};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::{
    error::{AppError, RefusalDetail},
    media::{MediaKind, MediaStore},
    response::{Api, ApiEnvelope},
    routes::Routes,
    state::AppState,
};

/// A name never changes what it names: a browser may keep a file for a year,
/// and after that for good without asking again.
pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";

pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .open(Method::GET, "/media/images/{key}", image)
        .open(Method::GET, "/media/audio/{key}", audio)
}

#[utoipa::path(
    get,
    path = "/media/images/{key}",
    operation_id = "media_image",
    tag = "media",
    summary = "取一张插画",
    description = "不用登录。名字是文件内容的 SHA-256，猜不出来，也列不出来。\
        响应是图片本身，不是应答包；可以长期缓存。",
    params(("key" = String, Path, description = "图片的名字：64 位小写十六进制。")),
    responses(
        (status = OK, description = "PNG 图片本身。", body = Vec<u8>, content_type = "image/png"),
        (status = NOT_FOUND, description = "没有这个名字的图片。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub async fn image(
    api: Api,
    State(state): State<Arc<AppState>>,
    Path(key): Path<String>,
    request: Request,
) -> Response {
    served(api, &state.media, MediaKind::Image, &key, request).await
}

#[utoipa::path(
    get,
    path = "/media/audio/{key}",
    operation_id = "media_audio",
    tag = "media",
    summary = "取一段朗读",
    description = "不用登录。名字是“谁读的 + 读的这句话”的 SHA-256，同一句话只合成一次。\
        响应是音频本身，不是应答包；可以长期缓存。",
    params(("key" = String, Path, description = "音频的名字：64 位小写十六进制。")),
    responses(
        (status = OK, description = "WAV 音频本身。", body = Vec<u8>, content_type = "audio/wav"),
        (status = NOT_FOUND, description = "没有这个名字的音频。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub async fn audio(
    api: Api,
    State(state): State<Arc<AppState>>,
    Path(key): Path<String>,
    request: Request,
) -> Response {
    served(api, &state.media, MediaKind::Audio, &key, request).await
}

/// The file `key` names, sent the way a static file is — ranges and all.
async fn served(
    api: Api,
    store: &MediaStore,
    kind: MediaKind,
    key: &str,
    request: Request,
) -> Response {
    // Only a name shaped like ours reaches the disk: this is what keeps an
    // address from naming any file but one of the two kinds kept here.
    let not_found = || api.error(AppError::not_found("文件不存在"));
    let Some(path) = store.file_of(kind, key) else {
        return not_found();
    };
    match ServeFile::new(path).oneshot(request).await {
        Ok(mut response) => {
            // The type comes from the file's extension, which is the kind's own.
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                IMMUTABLE.parse().expect("a valid header value"),
            );
            response.into_response()
        }
        // Opened a moment ago and gone now, or not a file after all.
        Err(_) => not_found(),
    }
}
