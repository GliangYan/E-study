//! Pictures and spoken lines: kept on this machine, each named by what is in
//! it, and served to the browser.
//!
//! Nothing in here reaches a model. The AI service makes a file
//! ([`crate::infra::ai`]); [`store`] keeps it; [`handler`] gives it out.

pub mod handler;
pub mod store;

pub use store::{MediaKind, MediaStore};
