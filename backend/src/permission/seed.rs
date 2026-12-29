//! What the migrations put into `sys_role` and `sys_permission`.
//!
//! The migrations are the source of truth — `*_seed_roles_and_permissions.sql`
//! for the system module, `*_practice_tables.sql` for the dialogue practice,
//! `*_vocab_tables.sql` for the vocabulary study — and these constants are what
//! the code needs to know about them. Tests in `tests/bootstrap_data.rs`,
//! `tests/practice_tables.rs` and `tests/vocab_tables.rs` check that the two
//! agree.

/// The role that has every permission, present and future. It cannot be
/// deleted, and its data scope and permissions cannot be changed.
pub const SUPER_ADMIN_ROLE: &str = "super_admin";
pub const CONTENT_ADMIN_ROLE: &str = "content_admin";

/// The role every self-registered user gets.
pub const LEARNER_ROLE: &str = "learner";

/// Stands for "every permission" inside a permission set. Never stored.
pub const WILDCARD: &str = "*";

/// Every permission the system module defines, in the order the seed inserts
/// them: the folder, then each page followed by its buttons.
pub const SYSTEM_PERMISSIONS: &[&str] = &[
    "system:manage:view",
    "system:user:view",
    "system:user:create",
    "system:user:update",
    "system:user:delete",
    "system:role:view",
    "system:role:create",
    "system:role:update",
    "system:role:delete",
    "system:permission:view",
    "system:permission:create",
    "system:permission:update",
    "system:permission:delete",
    "system:online:view",
    "system:online:logout",
    "system:log:view",
];

/// The menu of the dialogue practice, and the permission every practice
/// endpoint asks for. Every learner is given it by the migration.
pub const PRACTICE_DIALOGUE: &str = "practice:dialogue:view";

pub const PRACTICE_LISTENING: &str = "practice:listening:view";
pub const PRACTICE_PERMISSIONS: &[&str] = &[PRACTICE_DIALOGUE, PRACTICE_LISTENING];

/// The folder of the vocabulary study, and the permission its study page, the
/// results it sends and the home page's overview ask for. Like every code it
/// reads module:resource:action.
pub const VOCAB_STUDY_VIEW: &str = "vocab:study:view";
/// The catalogue of dictionaries, where a dictionary is added to mine.
pub const VOCAB_DICTIONARY_VIEW: &str = "vocab:dictionary:view";
/// Building a dictionary of one's own, and deleting it.
pub const VOCAB_DICTIONARY_MANAGE: &str = "vocab:dictionary:manage";
/// The statistics of one's study.
pub const VOCAB_STATS_VIEW: &str = "vocab:stats:view";

/// Every permission the vocabulary study defines, in the order the migration
/// inserts them: the folder, then the pages and the button below it. Every
/// learner is given all four.
pub const VOCAB_PERMISSIONS: &[&str] = &[
    VOCAB_STUDY_VIEW,
    VOCAB_DICTIONARY_VIEW,
    VOCAB_DICTIONARY_MANAGE,
    VOCAB_STATS_VIEW,
];
