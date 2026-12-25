//! Rules that more than one module must agree on.
//!
//! The configuration, the first-start routine and the business modules all
//! check input against them. Keeping each rule in one place is what stops two
//! checks from drifting apart.

use std::{collections::HashSet, sync::LazyLock};

pub const USERNAME_MIN_LEN: usize = 3;
pub const USERNAME_MAX_LEN: usize = 32;
pub const PASSWORD_MIN_LEN: usize = 8;
pub const PASSWORD_MAX_LEN: usize = 64;

/// The passwords people choose most often, lowercase, one per line.
const COMMON_PASSWORDS: &str = include_str!("weak_passwords.txt");

static COMMON: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    COMMON_PASSWORDS
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
});

/// 3 to 32 characters, starting with an ASCII letter, then letters, digits
/// and `_`. Deliberately narrow: a username is typed, remembered, read aloud
/// and put in log lines.
pub fn is_valid_username(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && (USERNAME_MIN_LEN..=USERNAME_MAX_LEN).contains(&value.chars().count())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether `password` is acceptable for the account `username`. The error is
/// a message written for the user; there is nothing to hide here.
pub fn check_password(password: &str, username: &str) -> Result<(), &'static str> {
    let length = password.chars().count();
    if !(PASSWORD_MIN_LEN..=PASSWORD_MAX_LEN).contains(&length) {
        return Err("密码长度须在 8 到 64 位之间");
    }
    if password.eq_ignore_ascii_case(username) {
        return Err("密码不能与用户名相同");
    }
    if COMMON.contains(password.to_ascii_lowercase().as_str()) {
        return Err("这个密码太常见，请换一个");
    }
    // A word on its own, and a run of digits on its own, are what password
    // guessing tries before anything else.
    if !password.chars().any(char::is_alphabetic) || password.chars().all(char::is_alphabetic) {
        return Err("密码需要同时包含字母，以及数字、符号或空格");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_common_list_is_well_formed() {
        // The lookup lower-cases what the user typed, so an entry that is not
        // lowercase could never match; a duplicate is a sign of a slip.
        for entry in COMMON.iter() {
            assert_eq!(*entry, entry.to_lowercase(), "{entry}");
            assert!(
                entry.len() >= PASSWORD_MIN_LEN,
                "{entry} is too short to matter"
            );
        }
        assert!(COMMON.len() > 500, "the list has shrunk: {}", COMMON.len());
    }

    #[test]
    fn usernames_follow_one_rule() {
        for valid in ["abc", "Ada", "user_1", "a1b", "System_Admin_2026"] {
            assert!(is_valid_username(valid), "{valid:?}");
        }
        for invalid in [
            "",
            "ab",
            "a1",
            &"a".repeat(33),
            "1admin",
            "_admin",
            "has space",
            "has-dash",
            "has.dot",
            "中文",
            "ad min",
        ] {
            assert!(!is_valid_username(invalid), "{invalid:?}");
        }
    }

    #[test]
    fn a_sound_password_is_accepted() {
        for password in [
            "correct horse battery",
            "Initial-password-9f3a",
            "Tr0ub4dor&3",
            "星期一Monday1",
            "aaaaaaaa1",
        ] {
            check_password(password, "ada").expect(password);
        }
        // Both boundaries are inclusive.
        check_password(&"a1".repeat(4), "ada").expect("8 characters");
        check_password(&"a1".repeat(32), "ada").expect("64 characters");
    }

    #[test]
    fn password_length_is_bounded() {
        for short in ["", "a1a1a", "abcdefg"] {
            assert!(check_password(short, "ada").is_err(), "{short:?}");
        }
        let long = "a1".repeat(33);
        assert!(check_password(&long, "ada").is_err());
    }

    #[test]
    fn the_username_is_not_a_password() {
        assert!(check_password("adaLovelace", "adalovelace").is_err());
        assert!(check_password("adalovelace", "adalovelace").is_err());
    }

    #[test]
    fn common_passwords_are_refused() {
        for weak in [
            "password",
            "Password1",
            "password123",
            "P@ssw0rd",
            "qwerty123",
            "1qaz2wsx",
            "woaini1314",
            "admin123",
            "1234567890",
        ] {
            let problem = check_password(weak, "ada").expect_err(weak);
            assert!(problem.contains("常见"), "{weak}: {problem}");
        }
    }

    #[test]
    fn a_password_needs_letters_and_something_else() {
        // Only digits, only symbols, or only letters: shapes that password
        // guessing tries before anything else.
        // None of these is on the common list; the shape alone refuses them.
        for narrow in ["24681357", "!@#$%^&*", "abcdefgh", "ABCDEFGH"] {
            let problem = check_password(narrow, "ada").expect_err(narrow);
            assert!(problem.contains("字母"), "{narrow}: {problem}");
        }
    }

    #[test]
    fn the_problem_is_written_for_the_user() {
        let problem = check_password("short", "ada").unwrap_err();
        assert!(problem.contains('8') && problem.contains("64"), "{problem}");
    }

    #[test]
    fn the_admin_username_in_the_defaults_follows_the_rule() {
        assert!(is_valid_username("admin"));
    }
}
