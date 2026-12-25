//! The user as the rest of the code sees it.

use std::fmt;

use chrono::{DateTime, Utc};

use crate::error::{AppError, AppResult};

crate::varchar_enum! {
    /// Only an active user may log in. A deleted user is kept, renamed, so
    /// that the name can register again and the logs still make sense.
    pub enum UserStatus {
        Active = "active",
        Disabled = "disabled",
        Deleted = "deleted",
    }
}

impl UserStatus {
    pub fn can_login(self) -> bool {
        self == Self::Active
    }
}

/// A row of `sys_user`. The password is present as its hash only. The hash
/// is never sent out, and [`fmt::Debug`] leaves it out too: a log line is the
/// easiest place for one to end up in, and a hash can be cracked offline.
#[derive(Clone, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub display_name: String,
    pub email: Option<String>,
    pub status: UserStatus,
    pub must_change_password: bool,
    pub is_builtin_admin: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl fmt::Debug for User {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("User")
            .field("id", &self.id)
            .field("username", &self.username)
            .field("password_hash", &"[redacted]")
            .field("display_name", &self.display_name)
            .field("email", &self.email)
            .field("status", &self.status)
            .field("must_change_password", &self.must_change_password)
            .field("is_builtin_admin", &self.is_builtin_admin)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl User {
    pub fn can_login(&self) -> bool {
        self.status.can_login()
    }

    /// A deleted user is kept for the logs, and is nobody an administrator
    /// can do anything more to.
    pub fn is_gone(&self) -> bool {
        self.status == UserStatus::Deleted
    }
}

/// A user as an administrator sees them: everything but the password.
#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, utoipa::ToSchema)]
pub struct UserView {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub email: Option<String>,
    pub status: UserStatus,
    pub must_change_password: bool,
    pub is_builtin_admin: bool,
    pub created_at: DateTime<Utc>,
    /// Codes of every role the user holds, switched on or not.
    #[sqlx(skip)]
    pub roles: Vec<String>,
}

/// What a list of users is narrowed to. Left out means "all of them".
#[derive(Debug, Clone, Default)]
pub struct UserFilter {
    /// A part of a username.
    pub username: Option<String>,
    /// Asked for by name, deleted users are listed too.
    pub status: Option<UserStatus>,
}

/// A user as the service creates one: everything but the id.
pub struct NewUser<'a> {
    pub username: &'a str,
    pub password_hash: &'a str,
    pub display_name: &'a str,
    pub email: Option<&'a str>,
    pub must_change_password: bool,
    pub is_builtin_admin: bool,
}

/// As with [`User`]: the hash is not for a log line.
impl fmt::Debug for NewUser<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewUser")
            .field("username", &self.username)
            .field("password_hash", &"[redacted]")
            .field("display_name", &self.display_name)
            .field("email", &self.email)
            .field("must_change_password", &self.must_change_password)
            .field("is_builtin_admin", &self.is_builtin_admin)
            .finish()
    }
}

/// The longest an email address may be, on any wire (RFC 5321).
const EMAIL_MAX_LEN: usize = 254;
/// The longest the part before the `@` may be (RFC 5321).
const EMAIL_LOCAL_MAX_LEN: usize = 64;
const DISPLAY_NAME_MAX_LEN: usize = 64;

/// What a user may change about their own account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileUpdate {
    pub display_name: String,
    /// `None` clears it.
    pub email: Option<String>,
}

impl ProfileUpdate {
    /// Check both against their rules. Surrounding space is forgiven.
    pub fn parse(display_name: &str, email: Option<&str>) -> AppResult<Self> {
        let name = display_name.trim();
        if name.is_empty() || name.chars().count() > DISPLAY_NAME_MAX_LEN {
            return Err(AppError::validation(
                "display_name",
                "显示名须为 1 到 64 个字符",
            ));
        }
        let email = match email.map(str::trim).filter(|email| !email.is_empty()) {
            Some(email) if is_plausible_email(email) => Some(email.to_owned()),
            // Left out, empty or blank: there is no email.
            None => None,
            Some(_) => return Err(AppError::validation("email", "邮箱格式不正确")),
        };
        Ok(Self {
            display_name: name.to_owned(),
            email,
        })
    }
}

/// Whether `email` is shaped like an address. It says nothing about whether
/// the box exists: nothing here sends mail and nothing is ever verified, so
/// the address is never trusted with anything.
pub fn is_plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    let local_ok =
        !local.is_empty() && local.len() <= EMAIL_LOCAL_MAX_LEN && local.bytes().all(plain);
    // `something.tld`: labels of letters, digits and hyphens, and a top
    // level that is spelled out in letters.
    let labels: Vec<&str> = domain.split('.').collect();
    let domain_ok = labels.len() >= 2
        && labels
            .iter()
            .all(|label| !label.is_empty() && label.bytes().all(plain))
        && labels.last().is_some_and(|top| {
            top.len() >= 2 && top.bytes().all(|byte| byte.is_ascii_alphabetic())
        });
    email.len() <= EMAIL_MAX_LEN && local_ok && domain_ok
}

/// The prefix of a deleted user's name. No real username can start with it:
/// usernames start with a letter.
const DELETED_PREFIX: &str = "deleted~";

/// The name a deleted user keeps, so the original name is free again and the
/// row stays traceable: `deleted~<id>~<original name>`.
pub fn deleted_username(id: i64, username: &str) -> String {
    // 64 characters at most: the prefix and the id come first, so what is
    // left of the original name is what fits.
    let room = 64usize.saturating_sub(DELETED_PREFIX.len() + 1 + id.to_string().len() + 1);
    format!(
        "{DELETED_PREFIX}{id}~{}",
        username.chars().take(room).collect::<String>()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_active_users_log_in() {
        assert!(UserStatus::Active.can_login());
        assert!(!UserStatus::Disabled.can_login());
        assert!(!UserStatus::Deleted.can_login());
    }

    #[test]
    fn the_hash_stays_out_of_what_debug_prints() {
        // A log line is the easiest place for a hash to end up in, and a
        // hash can be cracked offline. Nothing prints a user today; this is
        // so that nothing can start by accident.
        let hash = "$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$abcdefghijklmnop";
        let now = Utc::now();
        let user = User {
            id: 7,
            username: "ada".to_owned(),
            password_hash: hash.to_owned(),
            display_name: "Ada".to_owned(),
            email: None,
            status: UserStatus::Active,
            must_change_password: false,
            is_builtin_admin: false,
            created_at: now,
            updated_at: now,
        };
        let printed = format!("{user:?}");
        assert!(printed.contains("ada"), "{printed}");
        assert!(
            printed.contains("password_hash"),
            "the field is named, its value is not: {printed}"
        );
        assert!(!printed.contains("argon2"), "{printed}");

        let new = NewUser {
            username: "ada",
            password_hash: hash,
            display_name: "Ada",
            email: None,
            must_change_password: false,
            is_builtin_admin: false,
        };
        let printed = format!("{new:?}");
        assert!(printed.contains("ada"), "{printed}");
        assert!(!printed.contains("argon2"), "{printed}");
    }

    #[test]
    fn a_profile_is_accepted_only_in_shape() {
        let update = ProfileUpdate::parse("  Ada Lovelace ", Some(" ada@example.com ")).unwrap();
        assert_eq!(update.display_name, "Ada Lovelace");
        assert_eq!(update.email.as_deref(), Some("ada@example.com"));

        // No email is a fine state: left out, empty, or blank.
        for none in [None, Some(""), Some("   ")] {
            assert_eq!(ProfileUpdate::parse("Ada", none).unwrap().email, None);
        }

        for bad in ["", "   ", &"n".repeat(65)] {
            let error = ProfileUpdate::parse(bad, None).unwrap_err();
            assert!(
                matches!(&error, AppError::Validation { field, .. } if field == "display_name"),
                "{bad:?}: {error}"
            );
        }
        for bad in [
            "not-an-address",
            "a@b c",
            "ada@",
            "@example.com",
            "ada@example",
        ] {
            let error = ProfileUpdate::parse("Ada", Some(bad)).unwrap_err();
            assert!(
                matches!(&error, AppError::Validation { field, .. } if field == "email"),
                "{bad:?}: {error}"
            );
        }
    }

    #[test]
    fn an_address_is_judged_by_its_shape() {
        for good in [
            "ada@example.com",
            "a.b_c-d@sub.example.co",
            "user123@EXAMPLE.ORG",
        ] {
            assert!(is_plausible_email(good), "{good}");
        }
        for bad in [
            "",
            "ada",
            "@example.com",
            "ada@",
            "ada@example",
            "ada@example..com",
            "ada@.example.com",
            "ada@example.com.",
            "ada@example.c",
            "ada@example.c0m",
            "ada lovelace@example.com",
            "ada@exa mple.com",
            "\"quoted\"@example.com",
        ] {
            assert!(!is_plausible_email(bad), "{bad:?}");
        }
        let long_local = format!("{}@example.com", "a".repeat(65));
        assert!(
            !is_plausible_email(&long_local),
            "the local part has a limit"
        );
    }

    #[test]
    fn a_deleted_users_name_fits_the_column_and_cannot_collide() {
        let long = "a".repeat(32);
        let name = deleted_username(42, &long);
        assert_eq!(name, "deleted~42~aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert!(name.chars().count() <= 64);
        // Always inside the column, whatever the id.
        assert!(deleted_username(i64::MAX, &"a".repeat(64)).chars().count() <= 64);
        // Different ids never share a name.
        assert_ne!(deleted_username(1, "ada"), deleted_username(2, "ada"));
        // And no live user can ask for such a name: it does not start with a letter.
        assert!(!crate::shared::rules::is_valid_username(&name));
    }
}
