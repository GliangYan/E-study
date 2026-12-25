//! SQL for `sys_user` and `sys_user_role`. No business rule lives here.

use sqlx::{MySql, MySqlPool, QueryBuilder, Transaction};

use super::domain::{NewUser, ProfileUpdate, User, UserFilter, UserStatus, UserView};
use crate::{error::AppError, role::domain::Audience, shared::pagination::PageRequest};

const COLUMNS: &str = "`id`, `username`, `password_hash`, `display_name`, `email`, `status`, \
                       `must_change_password`, `is_builtin_admin`, `created_at`, `updated_at`";

/// The user who logs in under `username`. MySQL compares names without regard
/// to case, so `Ada` finds `ada`.
pub async fn find_by_username(db: &MySqlPool, username: &str) -> Result<Option<User>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM `sys_user` WHERE `username` = ?"
    ))
    .bind(username)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)
}

pub async fn find_by_id(db: &MySqlPool, id: i64) -> Result<Option<User>, AppError> {
    sqlx::query_as(&format!("SELECT {COLUMNS} FROM `sys_user` WHERE `id` = ?"))
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(AppError::upstream)
}

/// Insert the user and give back its id. A name that is already taken is
/// refused by the unique key; the caller maps that error.
pub async fn insert(
    db: &mut Transaction<'_, MySql>,
    user: &NewUser<'_>,
) -> Result<i64, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO `sys_user`
            (`username`, `password_hash`, `display_name`, `email`, `status`,
             `must_change_password`, `is_builtin_admin`)
         VALUES (?, ?, ?, ?, 'active', ?, ?)",
    )
    .bind(user.username)
    .bind(user.password_hash)
    .bind(user.display_name)
    .bind(user.email)
    .bind(user.must_change_password)
    .bind(user.is_builtin_admin)
    .execute(&mut **db)
    .await?;
    Ok(i64::try_from(done.last_insert_id()).expect("an auto-increment id fits in i64"))
}

/// Give the user every role in `role_ids`. Roles that do not exist are
/// silently skipped by the `SELECT`; the caller has checked them.
pub async fn grant_roles(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    role_ids: &[i64],
) -> Result<(), sqlx::Error> {
    if role_ids.is_empty() {
        return Ok(());
    }
    let placeholders = vec!["?"; role_ids.len()].join(", ");
    let sql = format!(
        "INSERT INTO `sys_user_role` (`user_id`, `role_id`) SELECT ?, `id` FROM `sys_role` \
         WHERE `id` IN ({placeholders})"
    );
    let mut query = sqlx::query(&sql).bind(user_id);
    for id in role_ids {
        query = query.bind(id);
    }
    query.execute(&mut **db).await?;
    Ok(())
}

/// Change what the user may change about themselves. `false` when there is
/// no such user left to change.
pub async fn update_profile(
    db: &MySqlPool,
    id: i64,
    update: &ProfileUpdate,
) -> Result<bool, AppError> {
    let done = sqlx::query("UPDATE `sys_user` SET `display_name` = ?, `email` = ? WHERE `id` = ?")
        .bind(&update.display_name)
        .bind(update.email.as_deref())
        .bind(id)
        .execute(db)
        .await
        .map_err(AppError::upstream)?;
    Ok(done.rows_affected() > 0)
}

/// One page of users, newest first, and how many there are in all.
pub async fn page(
    db: &MySqlPool,
    audience: Audience,
    filter: &UserFilter,
    request: &PageRequest,
) -> Result<(Vec<UserView>, i64), AppError> {
    // The pattern is made here, where it lives as long as the queries need it.
    let pattern = filter
        .username
        .as_deref()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| format!("%{}%", escape_like(part)));

    let mut count = QueryBuilder::<MySql>::new("SELECT COUNT(*) FROM `sys_user` u WHERE ");
    conditions(&mut count, audience, filter.status, pattern.as_deref());
    let total: i64 = count
        .build_query_scalar()
        .fetch_one(db)
        .await
        .map_err(AppError::upstream)?;

    let mut rows = QueryBuilder::<MySql>::new(
        "SELECT u.`id`, u.`username`, u.`display_name`, u.`email`, u.`status`,
                u.`must_change_password`, u.`is_builtin_admin`, u.`created_at`
         FROM `sys_user` u WHERE ",
    );
    conditions(&mut rows, audience, filter.status, pattern.as_deref());
    rows.push(" ORDER BY u.`created_at` DESC, u.`id` DESC LIMIT ")
        .push_bind(i64::from(request.page_size))
        .push(" OFFSET ")
        .push_bind(request.offset());
    let rows = rows
        .build_query_as::<UserView>()
        .fetch_all(db)
        .await
        .map_err(AppError::upstream)?;
    Ok((rows, total))
}

/// The `WHERE` of a list, without the keyword. The same for counting and
/// for reading, so that the two can never disagree.
fn conditions<'a>(
    query: &mut QueryBuilder<'a, MySql>,
    audience: Audience,
    status: Option<UserStatus>,
    pattern: Option<&'a str>,
) {
    query.push("1 = 1");
    if let Audience::Only(id) = audience {
        query.push(" AND u.`id` = ").push_bind(id);
    }
    if let Some(pattern) = pattern {
        query.push(" AND u.`username` LIKE ").push_bind(pattern);
    }
    match status {
        Some(status) => query.push(" AND u.`status` = ").push_bind(status),
        // Deleted users are asked for by name; they are not in the way
        // otherwise.
        None => query.push(" AND u.`status` <> 'deleted'"),
    };
}

/// `%`, `_` and `\` as themselves inside a `LIKE` pattern.
fn escape_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// The roles every user in `ids` holds, by user id, switched on or not.
pub async fn roles_of(
    db: &MySqlPool,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, Vec<String>>, AppError> {
    let mut by_user = std::collections::HashMap::new();
    if ids.is_empty() {
        return Ok(by_user);
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let sql = format!(
        "SELECT ur.`user_id`, r.`code` FROM `sys_user_role` ur
         JOIN `sys_role` r ON r.`id` = ur.`role_id`
         WHERE ur.`user_id` IN ({placeholders})
         ORDER BY ur.`user_id`, r.`id`"
    );
    let mut query = sqlx::query_as::<_, (i64, String)>(&sql);
    for id in ids {
        query = query.bind(id);
    }
    for (user_id, code) in query.fetch_all(db).await.map_err(AppError::upstream)? {
        by_user.entry(user_id).or_default().push(code);
    }
    Ok(by_user)
}

/// Switch a user on or off.
pub async fn set_status(
    db: &mut Transaction<'_, MySql>,
    id: i64,
    status: UserStatus,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE `sys_user` SET `status` = ? WHERE `id` = ?")
        .bind(status)
        .bind(id)
        .execute(&mut **db)
        .await?;
    Ok(())
}

/// Change what an administrator may change, in the same transaction as the
/// roles.
pub async fn update_fields(
    db: &mut Transaction<'_, MySql>,
    id: i64,
    display_name: &str,
    email: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE `sys_user` SET `display_name` = ?, `email` = ? WHERE `id` = ?")
        .bind(display_name)
        .bind(email)
        .bind(id)
        .execute(&mut **db)
        .await?;
    Ok(())
}

/// Delete the user: the row stays for the logs, under a name that says so,
/// and the name it had is free again.
pub async fn soft_delete(
    db: &mut Transaction<'_, MySql>,
    id: i64,
    name_after: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE `sys_user` SET `status` = 'deleted', `username` = ? WHERE `id` = ?")
        .bind(name_after)
        .bind(id)
        .execute(&mut **db)
        .await?;
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(id)
        .execute(&mut **db)
        .await?;
    Ok(())
}

/// Hold every change to the user until the transaction ends, and say whether
/// they are still there to be changed. It makes the changes to one user one
/// after another, each made on what the one before it left. Taken after the
/// other super administrators, whose number a change may keep — as disabling
/// a user and deleting one take them, before the user's own row — so that
/// every change to a user holds these rows in the same order.
pub async fn lock_row(db: &mut Transaction<'_, MySql>, user_id: i64) -> Result<bool, sqlx::Error> {
    let row = sqlx::query(
        "SELECT `id` FROM `sys_user` WHERE `id` = ? AND `status` <> 'deleted' FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut **db)
    .await?;
    Ok(row.is_some())
}

/// The user holds exactly `role_ids` afterwards.
///
/// The caller holds the user's row ([`lock_row`]), or has just made the
/// user. So what they hold is read first, and only the links that must go
/// are deleted, each by its own key. Deleting every link the user has would
/// find none for a user who holds nothing, and a delete that finds nothing
/// locks the gap where the row would have been: two such changes at once,
/// each for its own user, would hold the same lock, and each insert would
/// wait for the other's.
pub async fn replace_roles(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    role_ids: &[i64],
) -> Result<(), sqlx::Error> {
    let mut kept = role_ids.to_vec();
    kept.sort_unstable();
    kept.dedup();
    let held: Vec<i64> = sqlx::query_scalar(
        "SELECT `role_id` FROM `sys_user_role` WHERE `user_id` = ? ORDER BY `role_id`",
    )
    .bind(user_id)
    .fetch_all(&mut **db)
    .await?;
    for gone in held
        .iter()
        .copied()
        .filter(|role| kept.binary_search(role).is_err())
    {
        sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ? AND `role_id` = ?")
            .bind(user_id)
            .bind(gone)
            .execute(&mut **db)
            .await?;
    }
    let added: Vec<i64> = kept
        .iter()
        .copied()
        .filter(|role| held.binary_search(role).is_err())
        .collect();
    grant_roles(db, user_id, &added).await
}

/// Set a new password hash, and say whether it must be changed again.
pub async fn set_password(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    password_hash: &str,
    must_change_password: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE `sys_user` SET `password_hash` = ?, `must_change_password` = ? WHERE `id` = ?",
    )
    .bind(password_hash)
    .bind(must_change_password)
    .bind(user_id)
    .execute(&mut **db)
    .await?;
    Ok(())
}
