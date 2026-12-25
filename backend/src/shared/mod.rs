//! Helpers that more than one business module needs and that belong to none
//! of them.
//!
//! Nothing in here may depend on a business module: the business modules
//! depend on this.

pub mod client_ip;
pub mod pagination;
pub mod random;
pub mod rules;
pub mod sql_enum;
