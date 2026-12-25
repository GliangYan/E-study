//! SQL for `sys_permission` and `sys_role_permission`.

use sqlx::{MySql, MySqlPool, Transaction};

use super::domain::{NewPermission, Permission, PermissionKind};
use crate::error::AppError;

const COLUMNS: &str =
    "`id`, `parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`";

/// The same columns, each tied to `sys_permission p`, for a query that joins
/// other tables with columns of the same names.
const COLUMNS_OF_P: &str = "p.`id`, p.`parent_id`, p.`name`, p.`code`, p.`kind`, p.`path`, \
                            p.`icon`, p.`sort_order`, p.`enabled`";

/// Every permission, switched on or not. What the tree is built from.
pub async fn all(db: &MySqlPool) -> Result<Vec<Permission>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_permission` ORDER BY `sort_order`, `id`"
    ))
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// Every permission that is switched on.
pub async fn all_enabled(db: &MySqlPool) -> Result<Vec<Permission>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_permission` WHERE `enabled` = 1 ORDER BY `sort_order`, `id`"
    ))
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

pub async fn find_by_id(db: &MySqlPool, id: i64) -> Result<Option<Permission>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_permission` WHERE `id` = ?"
    ))
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)
}

/// Every permission that is switched on and of the given kind.
pub async fn enabled_of_kind(
    db: &MySqlPool,
    kind: PermissionKind,
) -> Result<Vec<Permission>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_permission`
         WHERE `enabled` = 1 AND `kind` = ?
         ORDER BY `sort_order`, `id`"
    ))
    .bind(kind)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// The permissions granted to any of `role_ids`, through roles that are
/// switched on. A disabled role or a disabled permission grants nothing.
pub async fn granted_to_roles(
    db: &MySqlPool,
    role_ids: &[i64],
) -> Result<Vec<Permission>, AppError> {
    if role_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; role_ids.len()].join(", ");
    let sql = format!(
        "SELECT DISTINCT {COLUMNS_OF_P} FROM `sys_permission` p \
         JOIN `sys_role_permission` rp ON rp.`permission_id` = p.`id` \
         JOIN `sys_role` r ON r.`id` = rp.`role_id` AND r.`enabled` = 1 \
         WHERE p.`enabled` = 1 AND r.`id` IN ({placeholders}) \
         ORDER BY p.`sort_order`, p.`id`"
    );
    let mut query = sqlx::query_as::<_, Permission>(&sql);
    for id in role_ids {
        query = query.bind(id);
    }
    query.fetch_all(db).await.map_err(AppError::upstream)
}

/// The switched-on permissions whose codes are in `codes`.
pub async fn enabled_by_codes(db: &MySqlPool, codes: &[&str]) -> Result<Vec<Permission>, AppError> {
    if codes.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; codes.len()].join(", ");
    let sql = format!(
        "SELECT {COLUMNS} FROM `sys_permission`
         WHERE `enabled` = 1 AND `code` IN ({placeholders})
         ORDER BY `id`"
    );
    let mut query = sqlx::query_as::<_, Permission>(&sql);
    for code in codes {
        query = query.bind(code);
    }
    query.fetch_all(db).await.map_err(AppError::upstream)
}

/// Insert the permission and give back its id. A code that is taken is
/// refused by the unique key; the caller maps that error.
pub async fn insert(
    db: &mut Transaction<'_, MySql>,
    permission: &NewPermission<'_>,
) -> Result<i64, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO `sys_permission`
            (`parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`)
         VALUES (?, ?, ?, ?, ?, ?, ?, 1)",
    )
    .bind(permission.parent_id)
    .bind(permission.name)
    .bind(permission.code)
    .bind(permission.kind)
    .bind(permission.path)
    .bind(permission.icon)
    .bind(permission.sort_order)
    .execute(&mut **db)
    .await?;
    Ok(i64::try_from(done.last_insert_id()).expect("an auto-increment id fits in i64"))
}

/// Change everything about a permission but its code and what it stands for.
pub async fn update(
    db: &mut Transaction<'_, MySql>,
    permission: &Permission,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE `sys_permission`
         SET `parent_id` = ?, `name` = ?, `path` = ?, `icon` = ?, `sort_order` = ?, `enabled` = ?
         WHERE `id` = ?",
    )
    .bind(permission.parent_id)
    .bind(&permission.name)
    .bind(&permission.path)
    .bind(&permission.icon)
    .bind(permission.sort_order)
    .bind(permission.enabled)
    .bind(permission.id)
    .execute(&mut **db)
    .await?;
    Ok(())
}

pub async fn delete(db: &mut Transaction<'_, MySql>, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM `sys_permission` WHERE `id` = ?")
        .bind(id)
        .execute(&mut **db)
        .await?;
    Ok(())
}

/// How many permissions name this one as their parent.
pub async fn children(db: &MySqlPool, id: i64) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM `sys_permission` WHERE `parent_id` = ?")
        .bind(id)
        .fetch_one(db)
        .await
        .map_err(AppError::upstream)
}

/// How many roles are linked to the permission.
pub async fn roles_using(db: &MySqlPool, id: i64) -> Result<i64, AppError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM `sys_role_permission` WHERE `permission_id` = ?")
        .bind(id)
        .fetch_one(db)
        .await
        .map_err(AppError::upstream)
}
