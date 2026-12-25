//! The migration machinery: applying, and refusing to run against the wrong schema.

#[allow(dead_code)]
mod common;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use estudy_backend::{
    config::Config,
    infra::{db, migrate},
};
use sqlx::{MySqlPool, migrate::Migrator};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/migrations_fixture")
}

async fn fixture() -> Migrator {
    Migrator::new(fixture_dir())
        .await
        .expect("the fixture directory holds valid migrations")
}

async fn applied_versions(pool: &MySqlPool) -> Vec<(i64, bool)> {
    sqlx::query_as("SELECT version, success FROM `_sqlx_migrations` ORDER BY version")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn applies_migrations_in_order() {
    common::init_tracing();
    let _turn = common::SANDBOX_LOCK.lock().await;
    let pool = common::sandbox_pool().await;
    common::reset_sandbox(&pool).await;

    fixture().await.run(&pool).await.unwrap();

    assert_eq!(applied_versions(&pool).await, vec![(1, true)]);
    // The table the migration creates is there and usable.
    sqlx::query("INSERT INTO `migrate_probe` (id) VALUES (1)")
        .execute(&pool)
        .await
        .unwrap();
    migrate::verify(&pool, &fixture().await)
        .await
        .expect("the database matches the migrations");
}

#[tokio::test]
async fn detects_pending_migration() {
    common::init_tracing();
    let _turn = common::SANDBOX_LOCK.lock().await;
    let pool = common::sandbox_pool().await;
    common::reset_sandbox(&pool).await;
    let fixture = fixture().await;
    fixture.run(&pool).await.unwrap();
    sqlx::query("DELETE FROM `_sqlx_migrations` WHERE version = 1")
        .execute(&pool)
        .await
        .unwrap();

    let state = migrate::verify(&pool, &fixture).await.unwrap_err();

    let text = state.to_string();
    assert!(text.contains('1'), "{text}");
    assert!(text.contains("make migrate"), "{text}");
    assert!(!state.is_up_to_date());
}

#[tokio::test]
async fn detects_migration_newer_than_the_binary() {
    common::init_tracing();
    let _turn = common::SANDBOX_LOCK.lock().await;
    let pool = common::sandbox_pool().await;
    common::reset_sandbox(&pool).await;
    let fixture = fixture().await;
    fixture.run(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO `_sqlx_migrations` (version, description, success, checksum, execution_time)
         VALUES (999, 'from the future', 1, X'00', 0)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let state = migrate::verify(&pool, &fixture).await.unwrap_err();

    let text = state.to_string();
    assert!(text.contains("999"), "{text}");
    assert!(text.contains("比代码新"), "{text}");
}

#[tokio::test]
async fn detects_failed_migration() {
    common::init_tracing();
    let _turn = common::SANDBOX_LOCK.lock().await;
    let pool = common::sandbox_pool().await;
    common::reset_sandbox(&pool).await;
    let fixture = fixture().await;
    fixture.run(&pool).await.unwrap();
    sqlx::query("UPDATE `_sqlx_migrations` SET success = 0 WHERE version = 1")
        .execute(&pool)
        .await
        .unwrap();

    let state = migrate::verify(&pool, &fixture).await.unwrap_err();

    assert!(state.to_string().contains("执行失败"), "{state}");
}

#[tokio::test]
async fn an_untouched_database_is_behind_until_the_migrator_catches_up() {
    // A fresh database has no tables and no history. `serve` must refuse it
    // (running against a schema that does not exist corrupts nothing but
    // fails every request) until `make migrate` has run.
    common::init_tracing();
    let _turn = common::SANDBOX_LOCK.lock().await;
    let pool = common::sandbox_pool().await;
    common::reset_sandbox(&pool).await;

    let state = migrate::verify(&pool, &migrate::MIGRATOR)
        .await
        .expect_err("a fresh database is behind");
    assert!(state.to_string().contains("make migrate"), "{state}");

    // Exercise the CLI's counting and verification path, including its
    // initial read before SQLx creates the history table.
    let mut config = (*common::test_config()).clone();
    config.migration.name = "estudy_sandbox".to_owned();
    assert_eq!(
        migrate::run(&config).await.unwrap(),
        migrate::MIGRATOR.iter().count()
    );
    assert_eq!(migrate::run(&config).await.unwrap(), 0);
    migrate::verify(&pool, &migrate::MIGRATOR)
        .await
        .expect("up to date once the built-in migrations have run");
}

#[tokio::test]
async fn the_runtime_account_cannot_change_the_schema() {
    // Least privilege is only real if the database enforces it, not the code.
    common::init_tracing();
    let config: Arc<Config> = common::test_config();
    let pool = db::connect(&config.database)
        .await
        .expect("estudy_test reachable");

    let attempt = sqlx::query("CREATE TABLE `should_not_exist` (id BIGINT PRIMARY KEY)")
        .execute(&pool)
        .await;

    let error = attempt.expect_err("the runtime account must not be allowed to run DDL");
    // MySQL refuses the statement itself ("... command denied ..."), whichever
    // of its two error codes the driver surfaces.
    let message = error
        .as_database_error()
        .map(|database| database.message().to_owned())
        .expect("a database error");
    assert!(message.contains("command denied"), "{message}");
}
