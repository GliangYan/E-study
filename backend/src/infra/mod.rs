//! Connections to the things outside the process: MySQL, Redis, the AI
//! service, and the migrations that keep the database schema in step with the
//! code.

pub mod ai;
pub mod db;
pub mod jwt;
pub mod migrate;
pub mod password;
pub mod redis;
