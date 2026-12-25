//! Database migrations: how schema changes are applied and verified.
//!
//! A migration is a file in `backend/migrations` named `<timestamp>_<name>.sql`.
//! They are compiled into the binary, applied in order by `estudy-backend migrate`
//! (which connects with the DDL-only account), and never edited afterwards.
//!
//! `serve` refuses to start when the database is behind the binary: running
//! code against a schema it does not expect is how silent data corruption starts.

use sqlx::{MySqlPool, migrate::Migrator};

use crate::{config::Config, error::AppError, infra::db};

/// The migrations in `backend/migrations`, compiled into the binary.
pub static MIGRATOR: Migrator = sqlx::migrate!();

#[derive(Debug)]
pub enum MigrationState {
    UpToDate,
    /// Migrations in the binary that were never applied to the database.
    Pending(Vec<String>),
    /// Migrations recorded in the database that this binary does not know:
    /// the database was migrated by a newer version of the service.
    NewerThanBinary(Vec<String>),
    /// Migrations recorded as failed.
    Failed(Vec<String>),
}

impl MigrationState {
    pub fn is_up_to_date(&self) -> bool {
        matches!(self, Self::UpToDate)
    }
}

impl std::fmt::Display for MigrationState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UpToDate => f.write_str("数据库迁移已是最新"),
            Self::Pending(list) => write!(
                f,
                "数据库迁移落后，缺少 {}。请先执行 make migrate",
                list.join("、")
            ),
            Self::NewerThanBinary(list) => write!(
                f,
                "数据库里有当前版本不认识的迁移：{}。数据库比代码新，请更新服务而不是回退数据库",
                list.join("、")
            ),
            Self::Failed(list) => write!(
                f,
                "以下迁移执行失败过：{}。查看迁移日志后修复",
                list.join("、")
            ),
        }
    }
}

impl std::error::Error for MigrationState {}

struct Applied {
    version: i64,
    success: bool,
    description: String,
}

/// Compare the database's migration history with `migrator`.
pub async fn verify(pool: &MySqlPool, migrator: &Migrator) -> Result<(), MigrationState> {
    // A missing `_sqlx_migrations` table simply means "nothing applied yet".
    let applied = applied(pool).await.unwrap_or_default();

    let mut pending = Vec::new();
    let mut failed = Vec::new();
    for migration in migrator.iter() {
        let label = format!("{} ({})", migration.version, migration.description);
        match applied.iter().find(|row| row.version == migration.version) {
            None => pending.push(label),
            Some(row) if !row.success => failed.push(label),
            Some(_) => {}
        }
    }

    let known: Vec<i64> = migrator.iter().map(|migration| migration.version).collect();
    let newer: Vec<String> = applied
        .iter()
        .filter(|row| !known.contains(&row.version))
        .map(|row| format!("{} ({})", row.version, row.description))
        .collect();

    if !failed.is_empty() {
        Err(MigrationState::Failed(failed))
    } else if !pending.is_empty() {
        Err(MigrationState::Pending(pending))
    } else if !newer.is_empty() {
        Err(MigrationState::NewerThanBinary(newer))
    } else {
        Ok(())
    }
}

async fn applied(pool: &MySqlPool) -> Result<Vec<Applied>, sqlx::Error> {
    let rows: Vec<(i64, bool, String)> = sqlx::query_as(
        "SELECT version, success, description FROM `_sqlx_migrations` ORDER BY version",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(version, success, description)| Applied {
            version,
            success,
            description,
        })
        .collect())
}

/// Apply every pending migration to the database named in `config.migration`.
/// Returns how many were applied, so the caller can say so.
pub async fn run(config: &Config) -> Result<usize, AppError> {
    let target = config.migration.describe();
    let pool = db::connect(&config.migration).await.map_err(|error| {
        AppError::internal(std::io::Error::other(format!(
            "cannot connect to MySQL at {target}: {error}"
        )))
    })?;
    let connect = |error: sqlx::Error| {
        AppError::internal(std::io::Error::other(format!(
            "cannot read the migration history of {target}: {error}"
        )))
    };
    // SQLx creates its history table on the first run. Only a missing
    // table (MySQL ER_NO_SUCH_TABLE) means we can start counting at zero.
    let before = match applied(&pool).await {
        Ok(rows) => rows.len(),
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("42S02") => 0,
        Err(error) => return Err(connect(error)),
    };

    MIGRATOR.run(&pool).await.map_err(|error| {
        AppError::internal(std::io::Error::other(format!(
            "migration of {target} failed: {error}"
        )))
    })?;
    verify(&pool, &MIGRATOR).await.map_err(AppError::internal)?;

    let after = applied(&pool).await.map_err(connect)?.len();
    Ok(after.saturating_sub(before))
}
