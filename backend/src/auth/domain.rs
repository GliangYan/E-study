//! What the auth module works with: the rules a name and a password must
//! pass, and what the service hands back.

use std::{fmt, net::IpAddr};

use serde::Serialize;

use crate::{
    error::{AppError, AppResult},
    infra::password::PasswordHasher,
    permission::domain::MenuNode,
    role::domain::DataScope,
    shared::rules,
};

const DISPLAY_NAME_MAX_LEN: usize = 64;

/// A login name that passed the rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Username(String);

impl Username {
    /// Surrounding whitespace is forgiven; nothing else is.
    pub fn parse(value: &str) -> AppResult<Self> {
        let trimmed = value.trim();
        if !rules::is_valid_username(trimmed) {
            return Err(AppError::validation(
                "username",
                "用户名须为 3 到 32 位，以字母开头，只含字母、数字和下划线",
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A password that passed the rules. Neither `Debug` nor `Display` shows it,
/// so a struct holding one can still be logged.
#[derive(Clone)]
pub struct Password(String);

impl Password {
    /// The rules, with the username they are checked against.
    pub fn parse(value: &str, username: &str) -> AppResult<Self> {
        rules::check_password(value, username)
            .map_err(|reason| AppError::validation("password", reason))?;
        Ok(Self(value.to_owned()))
    }

    /// The password itself. Only where it is hashed or verified.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn verify(&self, hasher: &PasswordHasher, stored_hash: &str) -> bool {
        hasher.verify(&self.0, stored_hash)
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password([redacted])")
    }
}

impl fmt::Display for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// What the service is told about the caller's connection.
#[derive(Debug, Clone)]
pub struct ClientInfo {
    /// `None` when the server was not told the peer address.
    pub ip: Option<IpAddr>,
    pub user_agent: String,
}

/// The answer to a request that carried no access token.
pub const NOT_SIGNED_IN: &str = "请先登录";

/// The answer to a request whose access token cannot be used any more.
/// The same words every time: which of the reasons applies is not the
/// client's business.
pub const SESSION_OVER: &str = "登录已失效，请重新登录";

/// Who is logged in, as far as this request has established: the access
/// token was valid and its session is alive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub user_id: i64,
    pub username: String,
    pub session_id: String,
    /// The user is on a password they must change before doing anything else.
    pub must_change_password: bool,
}

#[derive(Clone)]
pub struct RegisterInput {
    pub username: String,
    pub password: String,
    /// Defaults to the username.
    pub display_name: Option<String>,
}

#[derive(Clone)]
pub struct LoginInput {
    pub username: String,
    pub password: String,
    /// Needed once the account has failed a few times.
    pub captcha_id: Option<String>,
    pub captcha_code: Option<String>,
}

// These arrive straight from a request: a debug line must not repeat what
// the user typed in a password field.
impl fmt::Debug for RegisterInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisterInput")
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .field("display_name", &self.display_name)
            .finish()
    }
}

impl fmt::Debug for LoginInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginInput")
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .field("captcha_id", &self.captcha_id)
            .field("captcha_code", &"[redacted]")
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct RegisteredUser {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

/// A user as the client sees them: who they are and what they may do.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Profile {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub email: Option<String>,
    pub must_change_password: bool,
    /// Role codes.
    pub roles: Vec<String>,
    /// Permission codes, sorted. `[ "*" ]` for the super administrator.
    pub permissions: Vec<String>,
    pub is_superuser: bool,
    pub data_scope: DataScope,
    /// The sidebar this user gets.
    pub menus: Vec<MenuNode>,
}

/// The tokens of one login.
#[derive(Clone)]
pub struct AuthTokens {
    pub access_token: String,
    /// Seconds until the access token expires.
    pub expires_in: i64,
    pub token_type: &'static str,
    /// The value for the refresh cookie: `<session id>.<secret>`.
    pub refresh_cookie: String,
}

// The tokens are exactly what an attacker wants; a debug line must not hand
// them over.
impl fmt::Debug for AuthTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthTokens")
            .field("expires_in", &self.expires_in)
            .field("token_type", &self.token_type)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct LoginResult {
    pub tokens: AuthTokens,
    pub user: Profile,
}

/// The display name to store: what was given, or the username.
pub fn display_name(given: Option<&str>, username: &str) -> AppResult<String> {
    let trimmed = given.map(str::trim).unwrap_or_default();
    if trimmed.is_empty() {
        return Ok(username.to_owned());
    }
    if trimmed.chars().count() > DISPLAY_NAME_MAX_LEN {
        return Err(AppError::validation(
            "display_name",
            format!("显示名不能超过 {DISPLAY_NAME_MAX_LEN} 个字符"),
        ));
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_passes_only_with_the_rules() {
        assert_eq!(Username::parse("  ada_1 ").unwrap().as_str(), "ada_1");
        for bad in ["", "ab", "1ada", "ada lovelace", "ada-lovelace"] {
            let error = Username::parse(bad).unwrap_err();
            assert!(
                matches!(&error, AppError::Validation { field, .. } if field == "username"),
                "{bad:?}: {error}"
            );
        }
    }

    #[test]
    fn a_password_passes_only_with_the_rules() {
        assert!(Password::parse("Test-only-127", "ada").is_ok());
        for bad in ["password123", "short", "ada"] {
            let error = Password::parse(bad, "ada").unwrap_err();
            assert!(
                matches!(&error, AppError::Validation { field, .. } if field == "password"),
                "{bad:?}: {error}"
            );
        }
    }

    #[test]
    fn a_password_never_shows_itself() {
        let password = Password::parse("Test-only-127", "ada").unwrap();
        let input = RegisterInput {
            username: "ada".to_owned(),
            password: "Test-only-127".to_owned(),
            display_name: None,
        };
        let login = LoginInput {
            username: "ada".to_owned(),
            password: "Test-only-127".to_owned(),
            captcha_id: Some("captcha-1".to_owned()),
            captcha_code: Some("ab23".to_owned()),
        };
        for rendered in [
            format!("{password:?}"),
            format!("{password}"),
            format!("{input:?}"),
            format!("{login:?}"),
        ] {
            assert!(!rendered.contains("Test-only-"), "{rendered}");
        }
        assert!(!format!("{login:?}").contains("ab23"));
        // What is not secret is still there, which is what makes the debug
        // output worth having.
        assert!(format!("{login:?}").contains("captcha-1"));
    }

    #[test]
    fn tokens_never_show_themselves() {
        let tokens = AuthTokens {
            access_token: "header.payload.signature".to_owned(),
            expires_in: 900,
            token_type: "Bearer",
            refresh_cookie: "session.secret".to_owned(),
        };
        let rendered = format!("{tokens:?}");
        assert!(!rendered.contains("signature"), "{rendered}");
        assert!(!rendered.contains("session.secret"), "{rendered}");
    }

    #[test]
    fn the_display_name_defaults_to_the_username_and_is_bounded() {
        assert_eq!(display_name(None, "ada").unwrap(), "ada");
        assert_eq!(display_name(Some("  "), "ada").unwrap(), "ada");
        assert_eq!(
            display_name(Some(" Ada Lovelace "), "ada").unwrap(),
            "Ada Lovelace"
        );
        let long = "n".repeat(65);
        let error = display_name(Some(&long), "ada").unwrap_err();
        assert!(
            matches!(&error, AppError::Validation { field, .. } if field == "display_name"),
            "{error}"
        );
    }
}
