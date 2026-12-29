//! First-start data: the administrator account, and the roles and
//! permissions the seed migration inserts.
//!
//! The built-in migrations are run on `estudy_sandbox`, so this file always
//! sees the schema this binary was compiled with.

#[allow(dead_code)]
mod common;

use common::{SANDBOX_LOCK, migrate_sandbox, reset_sandbox, sandbox_pool, test_config};
use estudy_backend::{
    bootstrap_data, config::AuthConfig, infra::password::PasswordHasher, permission::seed,
};
use sqlx::MySqlPool;

const INITIAL_PASSWORD: &str = "Initial-password-9f3a";

/// The test configuration's auth section, with the initial administrator's
/// account set to `username` and `password`.
fn auth(username: &str, password: &str) -> AuthConfig {
    let mut auth = test_config().auth.clone();
    auth.admin_username = username.to_owned();
    auth.admin_initial_password = password.to_owned().into();
    auth
}

fn hasher(auth: &AuthConfig) -> PasswordHasher {
    PasswordHasher::new(
        auth.argon2_memory_kib,
        auth.argon2_iterations,
        auth.argon2_parallelism,
    )
    .expect("the configured hashing parameters")
}

/// The sandbox, emptied and brought to the current schema.
async fn empty_database() -> MySqlPool {
    let pool = sandbox_pool().await;
    reset_sandbox(&pool).await;
    migrate_sandbox(&pool).await;
    pool
}

async fn user_count(pool: &MySqlPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM `sys_user`")
        .fetch_one(pool)
        .await
        .expect("counting users")
}

#[tokio::test]
async fn creates_the_administrator_when_there_are_no_users() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = empty_database().await;
    let config = auth("admin", INITIAL_PASSWORD);

    let report = bootstrap_data::run(&pool, &config, &hasher(&config))
        .await
        .expect("bootstrap");

    assert!(report.admin_created, "the report must say what happened");
    let (id, username, stored_hash, must_change, is_builtin, status): (
        i64,
        String,
        String,
        bool,
        bool,
        String,
    ) = sqlx::query_as(
        "SELECT `id`, `username`, `password_hash`, `must_change_password`, `is_builtin_admin`, `status`
         FROM `sys_user`",
    )
    .fetch_one(&pool)
    .await
    .expect("exactly one user");
    assert_eq!(username, "admin");
    assert_eq!(status, "active");
    assert!(
        must_change,
        "the initial password must be changed at first login"
    );
    assert!(is_builtin, "the built-in administrator cannot be deleted");
    assert!(hasher(&config).verify(INITIAL_PASSWORD, &stored_hash));
    assert!(
        !stored_hash.contains(INITIAL_PASSWORD),
        "only the hash is stored"
    );

    let roles: Vec<String> = sqlx::query_scalar(
        "SELECT r.`code` FROM `sys_user_role` ur
         JOIN `sys_role` r ON r.`id` = ur.`role_id`
         WHERE ur.`user_id` = ?",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .expect("the administrator's roles");
    assert_eq!(roles, vec!["super_admin"]);
}

#[tokio::test]
async fn does_nothing_when_a_user_exists() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = empty_database().await;
    // Any user at all means the database was initialised before.
    let first = auth("first_admin", INITIAL_PASSWORD);
    bootstrap_data::run(&pool, &first, &hasher(&first))
        .await
        .expect("first start");
    assert_eq!(user_count(&pool).await, 1);

    // A later start with a different configured account must not touch it.
    let later = auth("someone_else", "Another-password-7c1d");
    let report = bootstrap_data::run(&pool, &later, &hasher(&later))
        .await
        .expect("later start");

    assert!(!report.admin_created);
    assert_eq!(user_count(&pool).await, 1);
    let usernames: Vec<String> = sqlx::query_scalar("SELECT `username` FROM `sys_user`")
        .fetch_all(&pool)
        .await
        .expect("usernames");
    assert_eq!(usernames, vec!["first_admin"]);
}

#[tokio::test]
async fn refuses_without_an_initial_password() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = empty_database().await;
    let config = auth("admin", "");

    let error = match bootstrap_data::run(&pool, &config, &hasher(&config)).await {
        Ok(_) => panic!("an empty user table needs an initial password"),
        Err(error) => error.to_string(),
    };

    assert!(
        error.contains("ESTUDY_AUTH__ADMIN_INITIAL_PASSWORD"),
        "{error}"
    );
    assert_eq!(user_count(&pool).await, 0, "nothing may be half-created");
}

#[tokio::test]
async fn refuses_an_initial_password_that_breaks_the_rule() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = empty_database().await;

    for (username, password) in [
        ("admin", "password123"),
        ("admin", "admin"),
        ("1nvalid", INITIAL_PASSWORD),
    ] {
        let config = auth(username, password);
        let error = match bootstrap_data::run(&pool, &config, &hasher(&config)).await {
            Ok(_) => panic!("{username}/{password} must be refused"),
            Err(error) => error.to_string(),
        };
        assert!(
            error.contains("ESTUDY_AUTH__ADMIN_"),
            "the message must name the setting to fix: {error}"
        );
    }
    assert_eq!(user_count(&pool).await, 0);
}

#[tokio::test]
async fn refuses_when_the_seed_is_missing() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = sandbox_pool().await;
    reset_sandbox(&pool).await;
    // Only the tables, not the seed: what a database looks like if someone
    // applied the schema by hand.
    migrate_sandbox(&pool).await;
    sqlx::query("DELETE FROM `sys_role` WHERE `code` = ?")
        .bind(seed::SUPER_ADMIN_ROLE)
        .execute(&pool)
        .await
        .expect("removing the role");

    let config = auth("admin", INITIAL_PASSWORD);
    let error = match bootstrap_data::run(&pool, &config, &hasher(&config)).await {
        Ok(_) => panic!("no super_admin role, no administrator"),
        Err(error) => error.to_string(),
    };

    assert!(error.contains("make migrate"), "{error}");
    assert_eq!(
        user_count(&pool).await,
        0,
        "the user row must be rolled back"
    );
}

#[tokio::test]
async fn seeded_roles_and_permissions_are_complete() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = empty_database().await;

    let roles: Vec<(String, String, bool, bool)> = sqlx::query_as(
        "SELECT `code`, `data_scope`, `is_builtin`, `enabled` FROM `sys_role` ORDER BY `id`",
    )
    .fetch_all(&pool)
    .await
    .expect("roles");
    assert_eq!(roles.len(), 3, "three built-in roles");
    for (code, data_scope, is_builtin, enabled) in &roles {
        assert!(*is_builtin && *enabled, "{code}");
        match code.as_str() {
            seed::SUPER_ADMIN_ROLE | seed::CONTENT_ADMIN_ROLE => {
                assert_eq!(data_scope, "ALL", "{code}");
            }
            seed::LEARNER_ROLE => assert_eq!(data_scope, "SELF"),
            other => panic!("an unexpected role was seeded: {other}"),
        }
    }

    let permissions: Vec<(String, String, String, Option<i64>)> = sqlx::query_as(
        "SELECT `code`, `kind`, `path`, `parent_id` FROM `sys_permission` ORDER BY `id`",
    )
    .fetch_all(&pool)
    .await
    .expect("permissions");
    for (code, kind, path, parent_id) in &permissions {
        let is_top_level = parent_id.is_none();
        let parts: Vec<&str> = code.split(':').collect();
        assert_eq!(parts.len(), 3, "{code} must read 模块:资源:动作");
        for part in parts {
            assert!(
                !part.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{code} must be lower snake case"
            );
        }
        match kind.as_str() {
            "menu" => assert!(!path.is_empty(), "{code} is a menu and needs a route"),
            "button" => assert!(path.is_empty(), "{code} is a button, not a page"),
            other => panic!("unknown kind {other} for {code}"),
        }
        // Only menus without a parent may sit at the top.
        assert!(
            !is_top_level
                || matches!(
                    code.as_str(),
                    "system:manage:view"
                        | seed::PRACTICE_DIALOGUE
                        | seed::PRACTICE_LISTENING
                        | seed::VOCAB_STUDY_VIEW
                ),
            "{code}"
        );
    }
    let codes: Vec<&str> = permissions.iter().map(|row| row.0.as_str()).collect();
    for expected in seed::SYSTEM_PERMISSIONS
        .iter()
        .chain(seed::PRACTICE_PERMISSIONS)
        .chain(seed::VOCAB_PERMISSIONS)
    {
        assert!(codes.contains(expected), "{expected} is not seeded");
    }
    assert_eq!(
        codes.len(),
        seed::SYSTEM_PERMISSIONS.len()
            + seed::PRACTICE_PERMISSIONS.len()
            + seed::VOCAB_PERMISSIONS.len(),
        "the constants list every seeded permission"
    );

    // No association may point at a row that does not exist. There are no
    // foreign keys, so only a test can guarantee this.
    let dangling: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `sys_role_permission` rp
         LEFT JOIN `sys_role` r ON r.`id` = rp.`role_id`
         LEFT JOIN `sys_permission` p ON p.`id` = rp.`permission_id`
         WHERE r.`id` IS NULL OR p.`id` IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("checking associations");
    assert_eq!(dangling, 0);
    let orphaned_menus: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM `sys_permission` child
         LEFT JOIN `sys_permission` parent ON parent.`id` = child.`parent_id`
         WHERE child.`parent_id` IS NOT NULL AND parent.`id` IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("checking the tree");
    assert_eq!(orphaned_menus, 0, "every child names an existing parent");
}

#[tokio::test]
async fn running_the_migrations_twice_changes_nothing() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = empty_database().await;

    migrate_sandbox(&pool).await;

    let roles: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `sys_role`")
        .fetch_one(&pool)
        .await
        .expect("counting roles");
    assert_eq!(roles, 3, "a migration that already ran is not run again");
}

#[tokio::test]
async fn the_migrated_schema_is_what_the_service_expects() {
    // `serve` runs this check before it listens; on a freshly migrated
    // database it must pass.
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = empty_database().await;

    estudy_backend::infra::migrate::verify(&pool, &estudy_backend::infra::migrate::MIGRATOR)
        .await
        .expect("the database matches the built-in migrations");
}
