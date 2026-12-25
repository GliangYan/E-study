//! Data the service cannot run without: the administrator account.
//!
//! Runs on every start and does nothing once the user table has a row. Only
//! `serve` calls it; the `migrate` command must never create accounts.

use sqlx::MySqlPool;

use crate::{
    config::AuthConfig, error::AppError, infra::password::PasswordHasher, permission::seed,
    shared::rules,
};

/// What the first-start routine did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedReport {
    /// Whether this call created the administrator.
    pub admin_created: bool,
    /// The administrator's username when this call created it.
    pub admin_username: Option<String>,
}

/// Why the service could not be given its administrator. Each message says
/// which setting to change.
#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    #[error(
        "用户表是空的，但没有配置初始管理员的密码。\
         请在 .env 里设置 ESTUDY_AUTH__ADMIN_INITIAL_PASSWORD（8 到 64 位）后再启动"
    )]
    MissingInitialPassword,

    #[error("初始管理员的{field}不合规：{reason}。请修改 ESTUDY_AUTH__ADMIN_{variable}")]
    InvalidInitialAccount {
        field: &'static str,
        variable: &'static str,
        reason: &'static str,
    },

    #[error("数据库里没有内置角色 super_admin。请先执行 make migrate")]
    MissingSuperAdminRole,

    #[error("无法为初始管理员计算密码哈希")]
    Hashing(#[source] AppError),

    #[error("创建初始管理员失败")]
    Database(#[from] sqlx::Error),
}

/// Create the administrator when, and only when, there are no users yet.
///
/// The account is created with `must_change_password`: until it has changed
/// its password, only the endpoints needed to do so are open to it.
pub async fn run(
    db: &MySqlPool,
    auth: &AuthConfig,
    hasher: &PasswordHasher,
) -> Result<SeedReport, BootstrapError> {
    let (users,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM `sys_user`")
        .fetch_one(db)
        .await?;
    let unchanged = SeedReport {
        admin_created: false,
        admin_username: None,
    };
    if users > 0 {
        return Ok(unchanged);
    }

    let password = auth.admin_initial_password.expose();
    if password.is_empty() {
        return Err(BootstrapError::MissingInitialPassword);
    }
    // The same rules as for everybody else; a privileged account is the last
    // place to accept a weaker password.
    if !rules::is_valid_username(&auth.admin_username) {
        return Err(BootstrapError::InvalidInitialAccount {
            field: "用户名",
            variable: "USERNAME",
            reason: "必须是 3 到 32 位，以字母开头，只含字母、数字和下划线",
        });
    }
    if let Err(reason) = rules::check_password(password, &auth.admin_username) {
        return Err(BootstrapError::InvalidInitialAccount {
            field: "密码",
            variable: "INITIAL_PASSWORD",
            reason,
        });
    }
    let password_hash = hasher.hash(password).map_err(BootstrapError::Hashing)?;

    let mut tx = db.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO `sys_user`
            (`username`, `password_hash`, `display_name`, `status`, `must_change_password`, `is_builtin_admin`)
         VALUES (?, ?, '系统管理员', 'active', 1, 1)",
    )
    .bind(&auth.admin_username)
    .bind(&password_hash)
    .execute(&mut *tx)
    .await;
    let user_id = match inserted {
        Ok(done) => i64::try_from(done.last_insert_id())
            .expect("an auto-increment id is years away from i64::MAX"),
        // Another instance of the service started at the same moment and got
        // there first. Its administrator is as good as ours.
        Err(sqlx::Error::Database(error))
            if error.kind() == sqlx::error::ErrorKind::UniqueViolation =>
        {
            return Ok(unchanged);
        }
        Err(error) => return Err(error.into()),
    };
    let role = sqlx::query(
        "INSERT INTO `sys_user_role` (`user_id`, `role_id`)
         SELECT ?, `id` FROM `sys_role` WHERE `code` = ?",
    )
    .bind(user_id)
    .bind(seed::SUPER_ADMIN_ROLE)
    .execute(&mut *tx)
    .await?;
    if role.rows_affected() == 0 {
        // Dropping the transaction takes the user row with it.
        return Err(BootstrapError::MissingSuperAdminRole);
    }
    tx.commit().await?;

    Ok(SeedReport {
        admin_created: true,
        admin_username: Some(auth.admin_username.clone()),
    })
}
