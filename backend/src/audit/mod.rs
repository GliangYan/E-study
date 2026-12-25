//! The two logs: every login attempt, and every write an administrator makes.
//!
//! [`domain`] says what a record holds, [`writer`] writes them in batches
//! after the fact, [`middleware`] is what puts an administrative write into
//! it, [`repository`] holds the SQL, [`query`] and [`handler`] read them back.

pub mod domain;
pub mod handler;
pub mod middleware;
pub mod query;
pub mod repository;
pub mod writer;
