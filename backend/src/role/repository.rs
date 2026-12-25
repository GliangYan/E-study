//! SQL for `sys_role` and `sys_role_permission`.

use std::collections::HashMap;

use sqlx::{MySql, MySqlPool, Transaction};

use super::domain::{DataScope, Role};
use crate::error::AppError;

const COLUMNS: &str = "`id`, `name`, `code`, `description`, `data_scope`, `is_builtin`, `enabled`";

pub async fn find_by_code(db: &MySqlPool, code: &str) -> Result<Option<Role>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_role` WHERE `code` = ?"
    ))
    .bind(code)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)
}

pub async fn find_by_id(db: &MySqlPool, id: i64) -> Result<Option<Role>, AppError> {
    sqlx::query_as(&format!("SELECT {COLUMNS} FROM `sys_role` WHERE `id` = ?"))
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(AppError::upstream)
}

/// Every role, switched on or not: an administrator has to see what is off.
pub async fn all(db: &MySqlPool) -> Result<Vec<Role>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_role` ORDER BY `is_builtin` DESC, `id`"
    ))
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// Insert the role and give back its id. A code that is taken is refused by
/// the unique key; the caller maps that error.
pub async fn insert(
    db: &mut Transaction<'_, MySql>,
    name: &str,
    code: &str,
    description: &str,
    data_scope: DataScope,
) -> Result<i64, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO `sys_role` (`name`, `code`, `description`, `data_scope`, `is_builtin`, `enabled`)
         VALUES (?, ?, ?, ?, 0, 1)",
    )
    .bind(name)
    .bind(code)
    .bind(description)
    .bind(data_scope)
    .execute(&mut **db)
    .await?;
    Ok(i64::try_from(done.last_insert_id()).expect("an auto-increment id fits in i64"))
}

/// Change everything about a role but its code.
pub async fn update(
    db: &mut Transaction<'_, MySql>,
    id: i64,
    name: &str,
    description: &str,
    data_scope: DataScope,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE `sys_role`
         SET `name` = ?, `description` = ?, `data_scope` = ?, `enabled` = ?
         WHERE `id` = ?",
    )
    .bind(name)
    .bind(description)
    .bind(data_scope)
    .bind(enabled)
    .bind(id)
    .execute(&mut **db)
    .await?;
    Ok(())
}

/// Hold every change to the role until the transaction ends, and say whether
/// it is still there. Taken first, it makes the changes to one role — its
/// links, its going — one after another, each made on what the one before
/// it left.
pub async fn lock_row(db: &mut Transaction<'_, MySql>, id: i64) -> Result<bool, sqlx::Error> {
    let row = sqlx::query("SELECT `id` FROM `sys_role` WHERE `id` = ? FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **db)
        .await?;
    Ok(row.is_some())
}

/// Delete the role and its links to permissions. The caller has made sure
/// that nobody holds it. Its row is held first, as every change to its links
/// holds it. Gone already, there is nothing left to do.
pub async fn delete(db: &mut Transaction<'_, MySql>, id: i64) -> Result<(), sqlx::Error> {
    if !lock_row(db, id).await? {
        return Ok(());
    }
    sqlx::query("DELETE FROM `sys_role_permission` WHERE `role_id` = ?")
        .bind(id)
        .execute(&mut **db)
        .await?;
    sqlx::query("DELETE FROM `sys_role` WHERE `id` = ?")
        .bind(id)
        .execute(&mut **db)
        .await?;
    Ok(())
}

/// How many users that are not deleted hold the role.
pub async fn holders(db: &MySqlPool, role_id: i64) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM `sys_user` u
         JOIN `sys_user_role` ur ON ur.`user_id` = u.`id`
         WHERE ur.`role_id` = ? AND u.`status` <> 'deleted'",
    )
    .bind(role_id)
    .fetch_one(db)
    .await
    .map_err(AppError::upstream)
}

/// The permission codes each role in `ids` is linked to, by role id.
pub async fn permission_codes_of(
    db: &MySqlPool,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<String>>, AppError> {
    let mut by_role = HashMap::new();
    if ids.is_empty() {
        return Ok(by_role);
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let sql = format!(
        "SELECT rp.`role_id`, p.`code` FROM `sys_role_permission` rp
         JOIN `sys_permission` p ON p.`id` = rp.`permission_id`
         WHERE rp.`role_id` IN ({placeholders})
         ORDER BY rp.`role_id`, p.`code`"
    );
    let mut query = sqlx::query_as::<_, (i64, String)>(&sql);
    for id in ids {
        query = query.bind(id);
    }
    for (role_id, code) in query.fetch_all(db).await.map_err(AppError::upstream)? {
        by_role.entry(role_id).or_default().push(code);
    }
    Ok(by_role)
}

/// The role is linked to exactly these permissions afterwards.
///
/// The caller holds the role's row ([`lock_row`]), or has just made the
/// role. So what it holds is read first, and only the links that must go
/// are deleted, each by its own key. Deleting every link the role has would
/// find none for a role that holds nothing, and a delete that finds nothing
/// locks the gap where the row would have been: two such changes at once,
/// each for its own role, would hold the same lock, and each insert would
/// wait for the other's.
pub async fn replace_permissions(
    db: &mut Transaction<'_, MySql>,
    role_id: i64,
    permission_ids: &[i64],
) -> Result<(), sqlx::Error> {
    let mut kept = permission_ids.to_vec();
    kept.sort_unstable();
    kept.dedup();
    let held: Vec<i64> = sqlx::query_scalar(
        "SELECT `permission_id` FROM `sys_role_permission` WHERE `role_id` = ? ORDER BY `permission_id`",
    )
    .bind(role_id)
    .fetch_all(&mut **db)
    .await?;
    for gone in held
        .iter()
        .copied()
        .filter(|permission| kept.binary_search(permission).is_err())
    {
        sqlx::query(
            "DELETE FROM `sys_role_permission` WHERE `role_id` = ? AND `permission_id` = ?",
        )
        .bind(role_id)
        .bind(gone)
        .execute(&mut **db)
        .await?;
    }
    for added in kept
        .iter()
        .copied()
        .filter(|permission| held.binary_search(permission).is_err())
    {
        sqlx::query("INSERT INTO `sys_role_permission` (`role_id`, `permission_id`) VALUES (?, ?)")
            .bind(role_id)
            .bind(added)
            .execute(&mut **db)
            .await?;
    }
    Ok(())
}

/// The roles the user holds and that are switched on. A disabled role grants
/// nothing, so it is not even returned.
pub async fn enabled_of_user(db: &MySqlPool, user_id: i64) -> Result<Vec<Role>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_role` r
         JOIN `sys_user_role` ur ON ur.`role_id` = r.`id`
         WHERE ur.`user_id` = ? AND r.`enabled` = 1
         ORDER BY r.`id`"
    ))
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// Every role in `ids` that exists and is switched on, by id.
pub async fn enabled_by_ids(db: &MySqlPool, ids: &[i64]) -> Result<Vec<Role>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let sql = format!(
        "SELECT {COLUMNS} FROM `sys_role` WHERE `enabled` = 1 AND `id` IN ({placeholders}) ORDER BY `id`"
    );
    let mut query = sqlx::query_as::<_, Role>(&sql);
    for id in ids {
        query = query.bind(id);
    }
    query.fetch_all(db).await.map_err(AppError::upstream)
}

/// Whether the user holds the switched-on role that `code` names.
pub async fn holds(db: &MySqlPool, user_id: i64, code: &str) -> Result<bool, AppError> {
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT ur.`role_id` FROM `sys_user_role` ur
         JOIN `sys_role` r ON r.`id` = ur.`role_id` AND r.`enabled` = 1
         WHERE ur.`user_id` = ? AND r.`code` = ? LIMIT 1",
    )
    .bind(user_id)
    .bind(code)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)?;
    Ok(found.is_some())
}

/// How many switched-on super administrators there are, besides `except`.
///
/// A locking read, to be made inside the transaction that would reduce them:
/// two changes that each leave "one more" then take turns, and the second
/// one sees what the first did.
pub async fn other_super_administrators(
    db: &mut Transaction<'_, MySql>,
    except: i64,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM `sys_user` u
         JOIN `sys_user_role` ur ON ur.`user_id` = u.`id`
         JOIN `sys_role` r ON r.`id` = ur.`role_id`
         WHERE r.`code` = 'super_admin' AND r.`enabled` = 1
           AND u.`status` = 'active' AND u.`id` <> ?
         FOR UPDATE",
    )
    .bind(except)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)
}
