//! SQL for the two log tables.

use sqlx::{MySql, MySqlPool, QueryBuilder};

use super::domain::{
    LoginFilter, LoginLog, LoginLogView, OperationFilter, OperationLog, OperationLogView, Outcome,
    TimeRange,
};
use crate::{error::AppError, shared::pagination::PageRequest};

/// Insert every row in one statement. An empty slice is not a query.
pub async fn insert_login_logs(db: &MySqlPool, rows: &[LoginLog]) -> Result<u64, sqlx::Error> {
    if rows.is_empty() {
        return Ok(0);
    }
    let sql = values_statement(
        "INSERT INTO `sys_login_log` (`username`, `user_id`, `success`, `reason`, `ip`, `user_agent`, `created_at`) VALUES ",
        "(?, ?, ?, ?, ?, ?, ?)",
        rows.len(),
    );
    let mut query = sqlx::query(&sql);
    for row in rows {
        query = query
            .bind(&row.username)
            .bind(row.user_id)
            .bind(row.success)
            .bind(row.reason.as_str())
            .bind(ip_text(row.ip))
            .bind(&row.user_agent)
            .bind(row.at);
    }
    Ok(query.execute(db).await?.rows_affected())
}

/// Insert every row in one statement. An empty slice is not a query.
pub async fn insert_operation_logs(
    db: &MySqlPool,
    rows: &[OperationLog],
) -> Result<u64, sqlx::Error> {
    if rows.is_empty() {
        return Ok(0);
    }
    let sql = values_statement(
        "INSERT INTO `sys_operation_log` (`user_id`, `username`, `module`, `action`, `target`, `params`, \
         `success`, `error_message`, `duration_ms`, `ip`, `request_id`, `created_at`) VALUES ",
        "(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        rows.len(),
    );
    let mut query = sqlx::query(&sql);
    for row in rows {
        query = query
            .bind(row.user_id)
            .bind(&row.username)
            .bind(&row.module)
            .bind(&row.action)
            .bind(&row.target)
            .bind(row.params.as_ref().map(serde_json::Value::to_string))
            .bind(row.success)
            .bind(&row.error_message)
            .bind(row.duration_ms)
            .bind(ip_text(row.ip))
            .bind(&row.request_id)
            .bind(row.at);
    }
    Ok(query.execute(db).await?.rows_affected())
}

/// `head`, then `row` repeated `count` times, separated by commas.
fn values_statement(head: &str, row: &str, count: usize) -> String {
    let mut sql = String::with_capacity(head.len() + count * (row.len() + 2));
    sql.push_str(head);
    for index in 0..count {
        if index > 0 {
            sql.push_str(", ");
        }
        sql.push_str(row);
    }
    sql
}

fn ip_text(ip: Option<std::net::IpAddr>) -> Option<String> {
    ip.map(|ip| ip.to_string())
}

/// One page of login attempts, the latest first, and how many there are in
/// all.
///
/// `scope` is the one name the attempts must be about, when the reader may
/// see only their own; `None` is everybody's.
pub async fn page_login_logs(
    db: &MySqlPool,
    scope: Option<&str>,
    filter: &LoginFilter,
    request: &PageRequest,
) -> Result<(Vec<LoginLogView>, i64), AppError> {
    let mut count = QueryBuilder::<MySql>::new("SELECT COUNT(*) FROM `sys_login_log` WHERE ");
    login_conditions(&mut count, scope, filter);
    let total: i64 = count
        .build_query_scalar()
        .fetch_one(db)
        .await
        .map_err(AppError::upstream)?;

    let mut rows = QueryBuilder::<MySql>::new(
        "SELECT `id`, `username`, `user_id`, `success`, `reason`, `ip`, `user_agent`, `created_at`
         FROM `sys_login_log` WHERE ",
    );
    login_conditions(&mut rows, scope, filter);
    rows.push(" ORDER BY `id` DESC LIMIT ")
        .push_bind(i64::from(request.page_size))
        .push(" OFFSET ")
        .push_bind(request.offset());
    let rows = rows
        .build_query_as::<LoginLogView>()
        .fetch_all(db)
        .await
        .map_err(AppError::upstream)?;
    Ok((rows, total))
}

/// One page of writes, the latest first, and how many there are in all.
///
/// `scope` is the one user the writes must be by, when the reader may see
/// only their own; `None` is everybody's.
pub async fn page_operation_logs(
    db: &MySqlPool,
    scope: Option<i64>,
    filter: &OperationFilter,
    request: &PageRequest,
) -> Result<(Vec<OperationLogView>, i64), AppError> {
    let mut count = QueryBuilder::<MySql>::new("SELECT COUNT(*) FROM `sys_operation_log` WHERE ");
    operation_conditions(&mut count, scope, filter);
    let total: i64 = count
        .build_query_scalar()
        .fetch_one(db)
        .await
        .map_err(AppError::upstream)?;

    let mut rows = QueryBuilder::<MySql>::new(
        "SELECT `id`, `user_id`, `username`, `module`, `action`, `target`, `params`, `success`,
                `error_message`, `duration_ms`, `ip`, `request_id`, `created_at`
         FROM `sys_operation_log` WHERE ",
    );
    operation_conditions(&mut rows, scope, filter);
    rows.push(" ORDER BY `id` DESC LIMIT ")
        .push_bind(i64::from(request.page_size))
        .push(" OFFSET ")
        .push_bind(request.offset());
    let rows = rows
        .build_query_as::<OperationLogView>()
        .fetch_all(db)
        .await
        .map_err(AppError::upstream)?;
    Ok((rows, total))
}

/// The `WHERE` of a list of attempts, without the keyword. The same for
/// counting and for reading, so that the two can never disagree.
fn login_conditions<'a>(
    query: &mut QueryBuilder<'a, MySql>,
    scope: Option<&'a str>,
    filter: &'a LoginFilter,
) {
    query.push("1 = 1");
    if let Some(scope) = scope {
        query.push(" AND `username` = ").push_bind(scope);
    }
    if let Some(username) = filter.username.as_deref() {
        query.push(" AND `username` = ").push_bind(username);
    }
    common_conditions(query, filter.outcome, filter.time);
}

fn operation_conditions<'a>(
    query: &mut QueryBuilder<'a, MySql>,
    scope: Option<i64>,
    filter: &'a OperationFilter,
) {
    query.push("1 = 1");
    if let Some(scope) = scope {
        query.push(" AND `user_id` = ").push_bind(scope);
    }
    if let Some(username) = filter.username.as_deref() {
        query.push(" AND `username` = ").push_bind(username);
    }
    if let Some(module) = filter.module.as_deref() {
        query.push(" AND `module` = ").push_bind(module);
    }
    common_conditions(query, filter.outcome, filter.time);
}

/// What the two lists share: by result, and in time.
fn common_conditions(
    query: &mut QueryBuilder<'_, MySql>,
    outcome: Option<Outcome>,
    time: TimeRange,
) {
    if let Some(outcome) = outcome {
        query.push(" AND `success` = ").push_bind(outcome.success());
    }
    // Both ends count.
    if let Some(from) = time.from {
        query.push(" AND `created_at` >= ").push_bind(from);
    }
    if let Some(to) = time.to {
        query.push(" AND `created_at` <= ").push_bind(to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_has_one_placeholder_group_per_row() {
        let sql = values_statement("INSERT VALUES ", "(?, ?)", 3);
        assert_eq!(sql, "INSERT VALUES (?, ?), (?, ?), (?, ?)");
        assert_eq!(values_statement("HEAD ", "(?)", 1), "HEAD (?)");
    }
}
