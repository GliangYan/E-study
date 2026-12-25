//! Pictures and spoken lines: kept under the hash of what is in them, and
//! served to the browser.

#[allow(dead_code)]
mod common;

use axum::http::{HeaderValue, StatusCode, header};
use common::{
    fake_ai::{Scratch, png, wav},
    state_with,
};
use estudy_backend::{
    ai::contract::Speaker,
    media::{MediaKind, store::audio_key},
    routes::build_router,
};
use http_body_util::BodyExt;

/// An application whose files go to a directory of this test's own, and the
/// store it keeps them with.
async fn an_app() -> (
    axum::Router,
    std::sync::Arc<estudy_backend::state::AppState>,
    Scratch,
) {
    let scratch = Scratch::new("media");
    let root = scratch.path().to_path_buf();
    let state = state_with(move |config| {
        config.storage.data_dir = root.to_string_lossy().into_owned();
    })
    .await;
    let app = build_router(state.clone());
    (app, state, scratch)
}

async fn get(app: axum::Router, uri: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let response = common::get(app, uri).await;
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("the body")
        .to_bytes();
    (status, headers, bytes.to_vec())
}

async fn get_json(app: axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = common::get(app, uri).await;
    let status = response.status();
    (status, common::json_body(response).await)
}

#[tokio::test]
async fn an_image_is_kept_under_the_hash_of_its_bytes() {
    let (_app, state, _scratch) = an_app().await;

    let first = state.media.put_image(&png()).await.expect("keep a picture");
    let again = state.media.put_image(&png()).await.expect("keep it again");
    let other = state
        .media
        .put_image(b"another picture".as_slice())
        .await
        .expect("keep another");

    assert_eq!(first, again, "the same bytes are the same file");
    assert_ne!(first, other);
    assert_eq!(first.len(), 64);
    assert!(
        first
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    );
}

#[tokio::test]
async fn a_line_is_kept_under_the_hash_of_its_voice_and_its_words() {
    let (_app, state, _scratch) = an_app().await;

    let line = state
        .media
        .put_audio(Speaker::Player, "Good evening!", &wav())
        .await
        .expect("keep a line");
    let same = state
        .media
        .put_audio(Speaker::Player, "Good evening!", &wav())
        .await
        .expect("keep it again");
    let another_voice = state
        .media
        .put_audio(Speaker::OtherFemale, "Good evening!", &wav())
        .await
        .expect("another voice");
    let other_words = state
        .media
        .put_audio(Speaker::Player, "Good morning!", &wav())
        .await
        .expect("other words");

    assert_eq!(line, same);
    assert_eq!(line, audio_key(Speaker::Player, "Good evening!"));
    assert_ne!(line, another_voice);
    assert_ne!(line, other_words);
    assert!(state.media.has_audio(Speaker::Player, "Good evening!"));
    assert!(!state.media.has_audio(Speaker::OtherMale, "Good evening!"));
}

#[tokio::test]
async fn a_stored_file_is_served_to_anybody_for_as_long_as_the_browser_likes() {
    let (app, state, _scratch) = an_app().await;
    let image = state.media.put_image(&png()).await.expect("keep a picture");
    let audio = state
        .media
        .put_audio(Speaker::Player, "Hello.", &wav())
        .await
        .expect("keep a line");

    // No token: these addresses are open to whoever holds one.
    let (status, headers, body) = get(app.clone(), &format!("/media/images/{image}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, png());
    assert_eq!(
        headers[header::CONTENT_TYPE],
        HeaderValue::from_static("image/png")
    );
    assert_eq!(
        headers[header::CACHE_CONTROL],
        HeaderValue::from_static("public, max-age=31536000, immutable")
    );
    assert_eq!(
        headers[header::X_CONTENT_TYPE_OPTIONS],
        HeaderValue::from_static("nosniff")
    );

    let (status, headers, body) = get(app, &format!("/media/audio/{audio}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, wav());
    assert_eq!(
        headers[header::CONTENT_TYPE],
        HeaderValue::from_static("audio/wav")
    );
    assert_eq!(
        headers[header::CACHE_CONTROL],
        HeaderValue::from_static("public, max-age=31536000, immutable")
    );
}

#[tokio::test]
async fn a_key_nobody_stored_is_not_found_in_the_envelope() {
    let (app, _state, _scratch) = an_app().await;
    let nobody = "0".repeat(64);

    for uri in [
        format!("/media/images/{nobody}"),
        format!("/media/audio/{nobody}"),
    ] {
        let (status, body) = get_json(app.clone(), &uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(body["code"], "NOT_FOUND", "{uri}");
        assert!(
            body["request_id"].as_str().is_some_and(|id| !id.is_empty()),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn only_a_key_shaped_like_ours_is_looked_up() {
    let (app, state, _scratch) = an_app().await;
    // A file is there, so that a path that slipped through would be served.
    let stored = state.media.put_image(&png()).await.expect("keep a picture");
    let mut odd = stored.clone();
    odd.replace_range(0..1, "A");

    for key in [
        "..".to_owned(),
        "../etc/passwd".to_owned(),
        "abc".to_owned(),
        odd,
        format!("{stored}.png"),
        format!("{stored}%00"),
        stored.to_uppercase(),
        "f".repeat(65),
    ] {
        let (status, body) = get_json(
            app.clone(),
            &format!("/media/images/{}", key.replace('/', "%2F")),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{key}");
        assert_eq!(body["code"], "NOT_FOUND", "{key}");
    }
    assert!(state.media.file_of(MediaKind::Image, &stored).is_some());
    for kind in [MediaKind::Image, MediaKind::Audio] {
        for key in [
            "",
            "..",
            "abc",
            &stored.to_uppercase(),
            &format!("{stored}/../{stored}"),
        ] {
            assert!(state.media.file_of(kind, key).is_none(), "{key}");
        }
    }
}

#[tokio::test]
async fn the_wrong_address_for_a_file_is_not_found() {
    let (app, state, _scratch) = an_app().await;
    // An audio file asked for at the images' address.
    let audio = state
        .media
        .put_audio(Speaker::Player, "Hello.", &wav())
        .await
        .expect("keep a line");

    let (status, _) = get_json(app, &format!("/media/images/{audio}")).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn files_are_kept_under_the_data_directory_the_configuration_names() {
    let (_app, state, scratch) = an_app().await;

    let key = state.media.put_image(&png()).await.expect("keep a picture");

    let kept = scratch
        .path()
        .join("media")
        .join("images")
        .join(format!("{key}.png"));
    assert!(kept.is_file(), "{}", kept.display());
    assert_eq!(state.media.file_of(MediaKind::Image, &key), Some(kept));

    let line = state
        .media
        .put_audio(Speaker::Player, "Hello.", &wav())
        .await
        .expect("keep a line");
    let spoken = scratch
        .path()
        .join("media")
        .join("audio")
        .join(format!("{line}.wav"));
    assert!(spoken.is_file(), "{}", spoken.display());
}

#[tokio::test]
async fn nothing_is_left_beside_the_files() {
    let (_app, state, scratch) = an_app().await;

    state.media.put_image(&png()).await.expect("keep a picture");

    let images = scratch.path().join("media").join("images");
    let kept: Vec<String> = std::fs::read_dir(&images)
        .expect("the directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(kept.len(), 1, "only the file itself: {kept:?}");
    assert!(
        kept[0].ends_with(".png") && !kept[0].starts_with('.'),
        "{kept:?}"
    );
}
