//! The role as the rest of the code sees it.

crate::varchar_enum! {
    /// Whose data a role lets its holders see. A user's scope is the widest
    /// one among the user's roles.
    pub enum DataScope {
        /// Every user's data.
        All = "ALL",
        /// Only the user's own data.
        SelfOnly = "SELF",
    }
}

impl DataScope {
    pub fn widest(self, other: Self) -> Self {
        if self == Self::All || other == Self::All {
            Self::All
        } else {
            Self::SelfOnly
        }
    }

    /// Whose rows somebody with this scope is shown by a list.
    pub fn audience(self, user_id: i64) -> Audience {
        match self {
            Self::All => Audience::Everyone,
            Self::SelfOnly => Audience::Only(user_id),
        }
    }
}

/// Whose rows a list may show. A list is given this as a condition, in the
/// open; nothing rewrites its queries for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    /// Only this user: the scope of somebody who may see themselves.
    Only(i64),
}

/// A row of `sys_role`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Role {
    pub id: i64,
    pub name: String,
    /// What the code refers to the role by, for example `learner`.
    pub code: String,
    pub description: String,
    pub data_scope: DataScope,
    pub is_builtin: bool,
    pub enabled: bool,
}

/// Column widths, in characters.
pub const NAME_MAX_LEN: usize = 32;
pub const CODE_MAX_LEN: usize = 32;
pub const DESCRIPTION_MAX_LEN: usize = 255;
const CODE_MIN_LEN: usize = 3;

/// A role as an administrator sees it: the row, and every permission it is
/// linked to. The super administrator is linked to none and holds them all.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct RoleView {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub description: String,
    pub data_scope: DataScope,
    pub is_builtin: bool,
    pub enabled: bool,
    /// Permission codes, sorted.
    pub permissions: Vec<String>,
}

impl From<Role> for RoleView {
    fn from(role: Role) -> Self {
        Self {
            id: role.id,
            name: role.name,
            code: role.code,
            description: role.description,
            data_scope: role.data_scope,
            is_builtin: role.is_builtin,
            enabled: role.enabled,
            permissions: Vec::new(),
        }
    }
}

/// A role code: 3 to 32 characters, a lowercase letter first, then lowercase
/// letters, digits and underscores. Short, and easy to type where the code
/// is what a program looks a role up by.
pub fn is_valid_role_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    (CODE_MIN_LEN..=CODE_MAX_LEN).contains(&bytes.len())
        && first.is_ascii_lowercase()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widest_scope_wins() {
        assert_eq!(DataScope::SelfOnly.widest(DataScope::All), DataScope::All);
        assert_eq!(DataScope::All.widest(DataScope::SelfOnly), DataScope::All);
        assert_eq!(
            DataScope::SelfOnly.widest(DataScope::SelfOnly),
            DataScope::SelfOnly
        );
    }

    #[test]
    fn scopes_are_stored_as_written_in_the_schema() {
        assert_eq!(DataScope::All.as_str(), "ALL");
        assert_eq!(DataScope::SelfOnly.as_str(), "SELF");
        // And they come back from the same text.
        assert_eq!(DataScope::parse("ALL"), Some(DataScope::All));
        assert_eq!(DataScope::parse("SELF"), Some(DataScope::SelfOnly));
        assert_eq!(DataScope::parse("all"), None);
        assert_eq!(
            serde_json::to_string(&DataScope::SelfOnly).unwrap(),
            "\"SELF\""
        );
    }

    #[test]
    fn a_role_code_passes_only_with_the_rules() {
        for good in [
            "abc",
            "content_admin",
            "role_2",
            "a2345678901234567890123456789012",
        ] {
            assert!(is_valid_role_code(good), "{good}");
        }
        for bad in [
            "",
            "ab",
            "Content_admin",
            "content-admin",
            "content admin",
            "内容管理员",
            "1admin",
            "_admin",
            "a23456789012345678901234567890123",
        ] {
            assert!(!is_valid_role_code(bad), "{bad:?}");
        }
    }
}
