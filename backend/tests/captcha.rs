//! The graphic captcha: what it draws and how it is checked.

#[allow(dead_code)]
mod common;

use common::business_state;
use estudy_backend::{
    auth::{captcha, service::AuthService},
    state::AppState,
};

#[test]
fn svg_contains_no_readable_text() {
    for code in ["AB23", "QX9K", "7HJM", "zzzz", "2345"] {
        let svg = captcha::render_svg(code);

        assert!(svg.starts_with("<svg"), "{svg}");
        // The code exists as pixels only: nowhere as characters, and no
        // element a browser or a screen reader would read out.
        assert!(
            !svg.to_lowercase().contains(&code.to_lowercase()),
            "{code} appears in the image: {svg}"
        );
        assert!(!svg.contains("<text"), "{svg}");
        assert!(!svg.contains("title"), "{svg}");
        assert!(!svg.contains("alt="), "{svg}");
        // Every glyph is drawn from filled rectangles.
        assert!(
            svg.matches("<rect").count() >= 4 * 8,
            "four glyphs of at least eight pixels each: {svg}"
        );
    }
}

#[test]
fn every_character_of_the_alphabet_has_a_shape() {
    for character in captcha::ALPHABET.chars() {
        let svg = captcha::render_svg(&character.to_string());
        assert!(
            svg.matches("<rect").count() >= 8,
            "{character} is drawn with too few pixels: {svg}"
        );
    }
}

#[test]
fn the_alphabet_leaves_out_what_is_easy_to_confuse() {
    for ambiguous in ['0', 'O', '1', 'I'] {
        assert!(!captcha::ALPHABET.contains(ambiguous), "{ambiguous}");
    }
    // Eight digits and twenty-four letters.
    assert_eq!(captcha::ALPHABET.len(), 32);
    assert!(
        captcha::ALPHABET
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    );
}

#[test]
fn codes_are_random_and_four_characters_long() {
    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        let code = captcha::random_code();
        assert_eq!(code.chars().count(), 4, "{code}");
        assert!(
            code.chars().all(|c| captcha::ALPHABET.contains(c)),
            "{code}"
        );
        seen.insert(code);
    }
    // 31^4 is about a million: 200 draws must not repeat much.
    assert!(seen.len() > 150, "codes repeat too often: {}", seen.len());
}

#[tokio::test]
async fn code_is_case_insensitive() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let store = service.captchas();

    let first = store.issue().await.expect("issue");
    let second = store.issue().await.expect("issue");
    assert_ne!(first.id, second.id, "every captcha has its own id");
    assert_eq!(first.expires_in, state.config.auth.captcha_ttl_secs);
    assert!(first.image.starts_with("<svg"));
    let (answer_a, answer_b) = (
        answer_of(&state, &first.id).await,
        answer_of(&state, &second.id).await,
    );

    // Whatever case the answer comes back in.
    assert!(
        store
            .verify(&first.id, &answer_a.to_lowercase())
            .await
            .expect("redis")
    );
    assert!(
        store
            .verify(&second.id, &answer_b.to_uppercase())
            .await
            .expect("redis")
    );
}

#[tokio::test]
async fn a_wrong_answer_spends_the_captcha() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let store = service.captchas();
    let captcha = store.issue().await.expect("issue");
    let answer = answer_of(&state, &captcha.id).await;

    assert!(
        !store.verify(&captcha.id, "0000").await.expect("redis"),
        "a wrong code"
    );
    // Even the right answer is refused now: one captcha, one attempt.
    assert!(
        !store.verify(&captcha.id, &answer).await.expect("redis"),
        "it was used"
    );
}

#[tokio::test]
async fn an_unknown_captcha_is_refused() {
    let state = business_state().await;
    let service = AuthService::new(state.clone());
    let store = service.captchas();

    assert!(!store.verify("never-issued", "AB23").await.expect("redis"));
    assert!(!store.verify("", "AB23").await.expect("redis"));
}

/// The answer, read from Redis: the one place it exists.
async fn answer_of(state: &AppState, id: &str) -> String {
    let key = format!("{}auth:captcha:{}", state.config.redis.key_prefix, id);
    let mut connection = state.redis.clone();
    redis::cmd("GET")
        .arg(key)
        .query_async(&mut connection)
        .await
        .expect("the captcha is stored")
}
