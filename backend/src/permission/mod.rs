//! Permissions: the codes the API is guarded with, the built-in roles, and
//! what a user ends up being allowed.
//!
//! One permission is one code, `模块:资源:动作`. The same code names a menu, a
//! button and the endpoint behind them, so the three can never disagree.

pub mod domain;
pub mod handler;
pub mod manage;
pub mod repository;
pub mod seed;
pub mod service;
