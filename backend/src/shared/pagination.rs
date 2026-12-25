//! List endpoints answer one page at a time.
//!
//! Every list in the API takes `page` (from 1) and `page_size` and answers
//! with `items`, `total`, `page` and `page_size`, so a client can show how
//! many pages there are without fetching them.

use axum::{
    extract::FromRequestParts,
    http::request::Parts,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, AppResult},
    middleware::request_id::RequestId,
    response::error_response,
};

pub const DEFAULT_PAGE_SIZE: u32 = 20;
pub const MAX_PAGE_SIZE: u32 = 100;

/// The largest `page` that is accepted. Beyond this the offset would not fit
/// what MySQL can address, and nobody is reading that far anyway: the answer
/// is a validation error, not a database failure.
pub const MAX_PAGE: u32 = 1_000_000;

/// `?page=3&page_size=50`. An extractor: a handler lists it among its
/// arguments and gets either a page request or a field-level validation error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    pub page: u32,
    pub page_size: u32,
}

impl PageRequest {
    /// The query values as sent, `None` when absent.
    pub fn parse(page: Option<&str>, page_size: Option<&str>) -> AppResult<Self> {
        // Parsed as `i64` first: a negative number must come back as a
        // validation error, not as a parsing accident.
        let page = match page.map(str::trim) {
            None | Some("") => 1,
            Some(value) => parse_whole(value, "page")?,
        };
        if page < 1 {
            return Err(AppError::validation("page", "页码从 1 开始"));
        }
        if page > i64::from(MAX_PAGE) {
            return Err(AppError::validation(
                "page",
                format!("页码不能超过 {MAX_PAGE}"),
            ));
        }
        let page_size = match page_size.map(str::trim) {
            None | Some("") => i64::from(DEFAULT_PAGE_SIZE),
            Some(value) => parse_whole(value, "page_size")?,
        };
        if page_size < 1 {
            return Err(AppError::validation("page_size", "每页条数不能小于 1"));
        }
        // Asking for more than the maximum is clamped, not refused: the client
        // still gets a useful answer.
        Ok(Self {
            // Both are inside `1..=MAX` here.
            page: page as u32,
            page_size: page_size.min(i64::from(MAX_PAGE_SIZE)) as u32,
        })
    }

    /// How many rows to skip.
    pub fn offset(&self) -> i64 {
        i64::from(self.page - 1) * i64::from(self.page_size)
    }
}

/// Parses an `i64`; a blank, a fraction or a sign in front of zero are errors
/// that name the field.
fn parse_whole(value: &str, field: &'static str) -> AppResult<i64> {
    value
        .parse::<i64>()
        .map_err(|_| AppError::validation(field, "必须是一个整数"))
}

impl<S: Send + Sync> FromRequestParts<S> for PageRequest {
    /// Always a finished response in the standard envelope.
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        // Only the two paging keys are read; the endpoint's own filters in the
        // same query string are none of this extractor's business.
        let raw = axum::extract::Query::<RawPaging>::from_request_parts(parts, state)
            .await
            .map_err(|_| reject(parts, AppError::validation("query", "查询参数的格式有误")))?;
        PageRequest::parse(
            raw.page.as_deref().map(str::trim),
            raw.page_size.as_deref().map(str::trim),
        )
        .map_err(|error| reject(parts, error))
    }
}

/// The query string as `PageRequest` sees it.
#[derive(Debug, Default, Deserialize)]
struct RawPaging {
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    page_size: Option<String>,
}

/// The validation error as a response in the standard envelope, with the
/// request's own ID.
fn reject(parts: &Parts, error: AppError) -> Response {
    let request_id = parts
        .extensions
        .get::<RequestId>()
        .map(|id| id.0.as_str())
        .unwrap_or("");
    error_response(request_id, &error).into_response()
}

/// One page of a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct PageResponse<T> {
    pub items: Vec<T>,
    /// Rows in the whole list, not just on this page.
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

impl<T> PageResponse<T> {
    pub fn new(items: Vec<T>, total: i64, request: &PageRequest) -> Self {
        Self {
            items,
            total,
            page: request.page,
            page_size: request.page_size,
        }
    }
}

/// `?page=3&page_size=50`, as a query string is read. What every list
/// takes on top of its own filters.
#[derive(utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Paging {
    /// From 1. Left out: 1.
    #[param(minimum = 1, example = 1)]
    pub page: Option<u32>,
    /// Left out: 20. More than 100 is taken as 100.
    #[param(minimum = 1, maximum = 100, example = 20)]
    pub page_size: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Request, http::StatusCode};
    use serde_json::Value;

    fn parse(page: Option<&str>, page_size: Option<&str>) -> AppResult<PageRequest> {
        PageRequest::parse(page, page_size)
    }

    #[test]
    fn defaults_to_the_first_page_of_twenty() {
        let request = parse(None, None).expect("defaults");
        assert_eq!((request.page, request.page_size), (1, 20));
        assert_eq!(request.offset(), 0);

        // An empty value means "not given".
        assert_eq!(parse(Some(""), Some("  ")).expect("defaults"), request);
    }

    #[test]
    fn offset_follows_the_page_and_its_size() {
        let request = parse(Some("4"), Some("25")).expect("valid");
        assert_eq!(request.offset(), 75);
    }

    #[test]
    fn rejects_page_zero() {
        for page in ["0", "-1"] {
            let error = parse(Some(page), None).expect_err(page);
            assert_eq!(error.code(), "VALIDATION_ERROR", "{page}");
            assert_eq!(error.status(), StatusCode::BAD_REQUEST);
            assert!(
                matches!(&error, AppError::Validation { field, .. } if field == "page"),
                "name the offending field: {error}"
            );
        }
    }

    #[test]
    fn rejects_page_above_max() {
        let last = MAX_PAGE.to_string();
        let beyond = (MAX_PAGE + 1).to_string();
        assert!(parse(Some(&last), None).is_ok());
        let error = parse(Some(&beyond), None).expect_err("too large");
        assert!(
            matches!(&error, AppError::Validation { field, .. } if field == "page"),
            "name the offending field: {error}"
        );
    }

    #[test]
    fn caps_page_size_at_one_hundred() {
        let request = parse(None, Some("500")).expect("capped");
        assert_eq!(request.page_size, 100);

        let request = parse(None, Some("100")).expect("at the cap");
        assert_eq!(request.page_size, 100);

        let request = parse(None, Some("7")).expect("below the cap");
        assert_eq!(request.page_size, 7);
    }

    #[test]
    fn rejects_a_page_size_below_one() {
        for page_size in ["0", "-5"] {
            let error = parse(None, Some(page_size)).expect_err(page_size);
            assert!(
                matches!(&error, AppError::Validation { field, .. } if field == "page_size"),
                "name the offending field: {error}"
            );
        }
    }

    #[test]
    fn rejects_values_that_are_not_whole_numbers() {
        for value in ["abc", "1.5", "1e3", "１"] {
            for (page, page_size) in [(Some(value), None), (None, Some(value))] {
                let error = parse(page, page_size).expect_err(value);
                assert_eq!(error.code(), "VALIDATION_ERROR", "{value}");
            }
        }
    }

    async fn extract(uri: &str) -> Result<PageRequest, Response> {
        let mut parts = Request::builder()
            .uri(uri)
            .body(())
            .expect("request")
            .into_parts()
            .0;
        parts
            .extensions
            .insert(crate::middleware::request_id::RequestId("req-1".to_owned()));
        PageRequest::from_request_parts(&mut parts, &()).await
    }

    #[tokio::test]
    async fn the_extractor_reads_the_query_string() {
        let request = extract("/api/v1/system/users?page=3&page_size=5&username=ada")
            .await
            .expect("valid query");
        // Other parameters belong to the endpoint and are left alone.
        assert_eq!((request.page, request.page_size), (3, 5));
    }

    #[tokio::test]
    async fn the_extractor_answers_with_the_envelope() {
        let response = extract("/api/v1/system/users?page=0")
            .await
            .expect_err("invalid query");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_slice(
            &axum::body::to_bytes(response.into_body(), 4096)
                .await
                .expect("body"),
        )
        .expect("JSON");
        assert_eq!(body["code"], "VALIDATION_ERROR");
        assert_eq!(body["data"]["field"], "page");
        assert_eq!(body["request_id"], "req-1");
    }
}
