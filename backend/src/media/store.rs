//! Keeping pictures and spoken lines as files, each named by what is in it.
//!
//! A picture is named by the hash of its bytes. A line read aloud is named by
//! the hash of its voice and its words — so the same line in the same voice
//! is asked for once, whatever session it belongs to and whoever meets it.
//!
//! A name is the hash and nothing else: [`KEY_LEN`] lowercase hex characters.
//! That is what makes [`MediaStore::file_of`] safe to hand an address to:
//! anything not shaped like a name names no file.

use std::{
    io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::{ai::contract::Speaker, shared::random};

/// How many characters a name has: the SHA-256 of the content, in hex.
pub const KEY_LEN: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Audio,
}

impl MediaKind {
    /// As the address says it: `/media/images/…`, `/media/audio/…`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "images",
            Self::Audio => "audio",
        }
    }

    /// What the file is called on disk, and what makes the browser read it right.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Image => "png",
            Self::Audio => "wav",
        }
    }
}

/// The files, under `images/` and `audio/` of one directory.
#[derive(Debug, Clone)]
pub struct MediaStore {
    images: PathBuf,
    audio: PathBuf,
}

impl MediaStore {
    /// `root` is where this service keeps its files; they go under `media/` in it.
    pub fn new(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().join("media");
        Self {
            images: root.join(MediaKind::Image.as_str()),
            audio: root.join(MediaKind::Audio.as_str()),
        }
    }

    /// Keep a picture and give the name it is kept under: the hash of its bytes.
    pub async fn put_image(&self, bytes: &[u8]) -> io::Result<String> {
        let key = hex(&Sha256::digest(bytes));
        self.write(MediaKind::Image, &key, bytes).await?;
        Ok(key)
    }

    /// Keep a line read aloud under the name of that line in that voice.
    pub async fn put_audio(
        &self,
        speaker: Speaker,
        text: &str,
        bytes: &[u8],
    ) -> io::Result<String> {
        let key = audio_key(speaker, text);
        self.write(MediaKind::Audio, &key, bytes).await?;
        Ok(key)
    }

    /// Whether that line in that voice has been kept already.
    pub fn has_audio(&self, speaker: Speaker, text: &str) -> bool {
        self.path_of(MediaKind::Audio, &audio_key(speaker, text))
            .is_some_and(|path| path.is_file())
    }

    /// The file a request for `key` asks for — only when `key` is shaped like
    /// one of ours. A name cannot contain a slash, a dot, or anything upper
    /// case, so no address can be made to reach past the two directories.
    pub fn file_of(&self, kind: MediaKind, key: &str) -> Option<PathBuf> {
        self.path_of(kind, key).filter(|path| path.is_file())
    }

    /// Where a file of this kind with this name would be.
    fn path_of(&self, kind: MediaKind, key: &str) -> Option<PathBuf> {
        if !is_a_key(key) {
            return None;
        }
        let directory = match kind {
            MediaKind::Image => &self.images,
            MediaKind::Audio => &self.audio,
        };
        Some(directory.join(format!("{key}.{}", kind.extension())))
    }

    /// Write the bytes beside their place and move them in, so that nobody
    /// ever reads half a file. What is kept already is left alone.
    async fn write(&self, kind: MediaKind, key: &str, bytes: &[u8]) -> io::Result<()> {
        let place = self
            .path_of(kind, key)
            .ok_or_else(|| io::Error::other("not a name a file can have"))?;
        if place.is_file() {
            return Ok(());
        }
        let directory = place.parent().expect("a file has a directory");
        tokio::fs::create_dir_all(directory).await?;
        let beside = directory.join(format!(".{key}.{}.part", random::hex(8)));
        let written = async {
            let mut file = tokio::fs::File::create(&beside).await?;
            file.write_all(bytes).await?;
            file.sync_all().await?;
            drop(file);
            tokio::fs::rename(&beside, &place).await
        }
        .await;
        if written.is_err() {
            let _ = tokio::fs::remove_file(&beside).await;
        }
        written
    }
}

/// The name of a line read aloud: the hash of the voice and the words.
pub fn audio_key(speaker: Speaker, text: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(speaker.as_str().as_bytes());
    // So that no voice and no words can be read as another pair of them.
    hash.update([0]);
    hash.update(text.as_bytes());
    hex(&hash.finalize())
}

fn is_a_key(key: &str) -> bool {
    key.len() == KEY_LEN
        && key
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_sixty_four_lowercase_hex_characters_and_nothing_else() {
        assert!(is_a_key(&"0".repeat(KEY_LEN)));
        assert!(is_a_key(&"f".repeat(KEY_LEN)));
        for odd in [
            "",
            "abc",
            &"0".repeat(KEY_LEN - 1),
            &"0".repeat(KEY_LEN + 1),
            &format!("{}.png", "0".repeat(KEY_LEN)),
            &format!("{}/", "0".repeat(KEY_LEN)),
            "..",
        ] {
            assert!(!is_a_key(odd), "{odd}");
        }
        let upper = "A".repeat(KEY_LEN);
        assert!(!is_a_key(&upper));
        let spaced = format!(" {}", "0".repeat(KEY_LEN - 1));
        assert!(!is_a_key(&spaced));
    }

    #[test]
    fn a_line_s_name_depends_on_the_voice_and_on_every_word() {
        let line = audio_key(Speaker::Player, "Good evening!");
        assert_eq!(line.len(), KEY_LEN);
        assert_eq!(line, audio_key(Speaker::Player, "Good evening!"));
        assert_ne!(line, audio_key(Speaker::OtherFemale, "Good evening!"));
        assert_ne!(line, audio_key(Speaker::Player, "Good evening"));
    }

    #[test]
    fn no_file_is_named_by_something_that_is_not_a_name() {
        let store = MediaStore::new("/nowhere/estudy-test");
        let name = "0".repeat(KEY_LEN);
        let odd = [
            "".to_owned(),
            "..".to_owned(),
            "abc".to_owned(),
            "A".repeat(KEY_LEN),
            format!("{name}.png"),
            format!("{name}/x"),
            format!("../{name}"),
        ];

        // `path_of` is where the shape is judged; `file_of` would also say
        // none for a name nobody kept, which proves nothing.
        for key in &odd {
            assert_eq!(store.path_of(MediaKind::Image, key), None, "{key}");
            assert_eq!(store.path_of(MediaKind::Audio, key), None, "{key}");
        }

        // A name names a file in its kind's directory, with its kind's extension.
        let place = store.path_of(MediaKind::Audio, &name).expect("a place");
        assert!(place.ends_with(format!("media/audio/{name}.wav")));
        let place = store.path_of(MediaKind::Image, &name).expect("a place");
        assert!(place.ends_with(format!("media/images/{name}.png")));
    }
}
