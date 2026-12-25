//! The graphic captcha.
//!
//! Four characters, drawn as pixels with a small built-in font, each one
//! nudged and tilted, over a few noise lines. The code is never written into
//! the image as text and never appears anywhere in the response: it exists in
//! Redis for [`CaptchaStore::ttl`] and, as pixels, in the image.
//!
//! An issued captcha is good for exactly one answer, right or wrong.

use std::{sync::LazyLock, time::Duration};

use redis::{Script, aio::ConnectionManager};
use uuid::Uuid;

use crate::error::AppError;

/// The characters a code is made of. `0`, `O`, `1` and `I` are left out: too
/// easy to misread, and a misread captcha is a refused login.
pub const ALPHABET: &str = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

const CODE_LENGTH: usize = 4;

static TAKE_AND_COMPARE: LazyLock<Script> = LazyLock::new(|| {
    // Fetching and deleting in one step is what makes the captcha single-use:
    // two requests presenting the same captcha cannot both pass.
    Script::new(
        r#"
        local answer = redis.call('GET', KEYS[1])
        if not answer then return 0 end
        redis.call('DEL', KEYS[1])
        if answer == ARGV[1] then return 1 end
        return 0
        "#,
    )
});

/// An issued captcha, ready to send to a client.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
pub struct Captcha {
    pub id: String,
    /// The image, as an SVG document.
    pub image: String,
    /// Seconds until the captcha can no longer be answered.
    pub expires_in: i64,
}

#[derive(Clone)]
pub struct CaptchaStore {
    redis: ConnectionManager,
    prefix: String,
    ttl: Duration,
}

impl CaptchaStore {
    pub fn new(redis: ConnectionManager, prefix: &str, ttl_secs: i64) -> Self {
        Self {
            redis,
            prefix: prefix.to_owned(),
            ttl: Duration::from_secs(ttl_secs.max(1).unsigned_abs()),
        }
    }

    /// A new captcha: its lower-cased answer goes to Redis for the TTL.
    pub async fn issue(&self) -> Result<Captcha, AppError> {
        let code = random_code();
        let id = Uuid::now_v7().to_string();
        let ttl = self.ttl.as_secs().max(1) as i64;
        let _: () = redis::cmd("SET")
            .arg(self.key(&id))
            .arg(normalize(&code))
            .arg("EX")
            .arg(ttl)
            .query_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(Captcha {
            id,
            image: render_svg(&code),
            expires_in: ttl,
        })
    }

    /// Whether `code` answers the captcha `id`. The captcha is spent either
    /// way. Case does not matter.
    pub async fn verify(&self, id: &str, code: &str) -> Result<bool, AppError> {
        let mut invocation = TAKE_AND_COMPARE.prepare_invoke();
        invocation.key(self.key(id)).arg(normalize(code));
        let accepted: i64 = invocation
            .invoke_async(&mut self.redis.clone())
            .await
            .map_err(AppError::upstream)?;
        Ok(accepted == 1)
    }

    fn key(&self, id: &str) -> String {
        format!("{}auth:captcha:{id}", self.prefix)
    }
}

/// The answer as stored and compared, with case and surrounding space
/// removed: what the user reads off the image is what counts.
fn normalize(code: &str) -> String {
    code.trim().to_lowercase()
}

/// Four characters of the alphabet, each equally likely.
pub fn random_code() -> String {
    let characters: Vec<char> = ALPHABET.chars().collect();
    (0..CODE_LENGTH)
        .map(|_| characters[rand::random_range(0..characters.len())])
        .collect()
}

/// The image for a code. Characters outside the alphabet are skipped, and so
/// are characters beyond four.
pub fn render_svg(code: &str) -> String {
    const SCALE: i64 = 6;
    const GLYPH_WIDTH: i64 = 5 * SCALE;
    const GLYPH_HEIGHT: i64 = 7 * SCALE;
    const CELL: i64 = 44;
    const MARGIN: i64 = 10;
    const WIDTH: i64 = 2 * MARGIN + 4 * CELL;
    const HEIGHT: i64 = 2 * MARGIN + GLYPH_HEIGHT + 8;

    let background = rgb(235, 250);
    let noise = rgb(150, 215);

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDTH}\" height=\"{HEIGHT}\" \
         viewBox=\"0 0 {WIDTH} {HEIGHT}\" role=\"img\">\
         <rect width=\"{WIDTH}\" height=\"{HEIGHT}\" fill=\"{background}\"/>"
    );

    for _ in 0..4 {
        let (x1, y1) = (any(0, WIDTH), any(0, HEIGHT));
        let (x2, y2) = (any(0, WIDTH), any(0, HEIGHT));
        let (cx, cy) = (any(0, WIDTH), any(0, HEIGHT));
        svg.push_str(&format!(
            "<path d=\"M{x1} {y1} Q{cx} {cy} {x2} {y2}\" stroke=\"{noise}\" stroke-width=\"2\" fill=\"none\"/>"
        ));
    }
    for _ in 0..40 {
        svg.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"1\" fill=\"{noise}\"/>",
            any(0, WIDTH),
            any(0, HEIGHT)
        ));
    }

    for (index, character) in code
        .trim()
        .to_ascii_uppercase()
        .chars()
        .take(CODE_LENGTH)
        .enumerate()
    {
        let Some(rows) = glyph(character) else {
            continue;
        };
        let x = MARGIN + index as i64 * CELL + any(-3, 3);
        let y = MARGIN + any(-2, 6);
        let (center_x, center_y) = (x + GLYPH_WIDTH / 2, y + GLYPH_HEIGHT / 2);
        svg.push_str(&format!(
            "<g fill=\"{}\" transform=\"rotate({} {center_x} {center_y})\">",
            rgb(20, 110),
            any(-14, 14)
        ));
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..5 {
                if bits & (1 << (4 - column)) != 0 {
                    svg.push_str(&format!(
                        "<rect x=\"{}\" y=\"{}\" width=\"{SCALE}\" height=\"{SCALE}\"/>",
                        x + column * SCALE,
                        y + row as i64 * SCALE
                    ));
                }
            }
        }
        svg.push_str("</g>");
    }

    svg.push_str("</svg>");
    svg
}

/// A random integer from `low` to `high`, both included.
fn any(low: i64, high: i64) -> i64 {
    rand::random_range(low..=high)
}

/// A grey-ish colour with its three channels drawn between `low` and `high`.
fn rgb(low: u8, high: u8) -> String {
    let channel = || rand::random_range(low..=high);
    format!("rgb({},{},{})", channel(), channel(), channel())
}

/// The font: five columns by seven rows, one bit per pixel, the leftmost
/// column in the highest bit.
const FONT: [(char, [u8; 7]); 32] = [
    (
        '2',
        [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
    ),
    (
        '3',
        [
            0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110,
        ],
    ),
    (
        '4',
        [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
    ),
    (
        '5',
        [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
    ),
    (
        '6',
        [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '7',
        [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
    ),
    (
        '8',
        [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '9',
        [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
    ),
    (
        'A',
        [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'B',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
    ),
    (
        'C',
        [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
    ),
    (
        'D',
        [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
    ),
    (
        'E',
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
    ),
    (
        'F',
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
    ),
    (
        'G',
        [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        'H',
        [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'J',
        [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
    ),
    (
        'K',
        [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
    ),
    (
        'L',
        [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
    ),
    (
        'M',
        [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'N',
        [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'P',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
    ),
    (
        'Q',
        [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
    ),
    (
        'R',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
    ),
    (
        'S',
        [
            0b11110, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b01110,
        ],
    ),
    (
        'T',
        [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
    ),
    (
        'U',
        [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        'V',
        [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
    ),
    (
        'W',
        [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
    ),
    (
        'X',
        [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
    ),
    (
        'Y',
        [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
    ),
    (
        'Z',
        [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
    ),
];

fn glyph(character: char) -> Option<&'static [u8; 7]> {
    FONT.iter()
        .find(|(drawn, _)| *drawn == character)
        .map(|(_, rows)| rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_of_the_alphabet_is_in_the_font_and_no_other_is() {
        for character in ALPHABET.chars() {
            assert!(glyph(character).is_some(), "{character}");
        }
        assert!(glyph('0').is_none());
        assert!(glyph('O').is_none());
        assert!(glyph('I').is_none());
        assert!(glyph('1').is_none());
    }

    #[test]
    fn the_answer_ignores_case_and_surrounding_space() {
        assert_eq!(normalize(" Ab23 "), "ab23");
        assert_ne!(normalize("ab23"), normalize("ab24"));
    }

    #[test]
    fn unknown_characters_are_simply_not_drawn() {
        assert_eq!(render_svg("ab!0").matches("<g ").count(), 2);
        // Four at most.
        assert_eq!(render_svg("abcde").matches("<g ").count(), 4);
    }
}
