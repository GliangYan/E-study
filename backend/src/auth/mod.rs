//! Login: who someone is, and whether they still are.
//!
//! - [`domain`]: the rules for names and passwords, and what the service
//!   hands back.
//! - [`session`]: login sessions in Redis. An access token only counts while
//!   its session exists, which is what makes logout immediate.
//! - [`lockout`]: failed-attempt counters, account locks and rate limits.
//! - [`captcha`]: the graphic captcha.
//! - [`service`]: registration, login, refresh, logout, password change.
//! - [`cookie`]: the refresh cookie, the only place the refresh token
//!   travels.
//! - [`extract`]: what a handler asks for to know who is calling.
//! - [`guard`]: the route layer that asks for a permission on top.
//! - [`handler`]: the endpoints.
//!
//! The module keeps no tables of its own beyond the logs: it reads users
//! through `user::repository` and writes through `audit`.

pub mod captcha;
pub mod cookie;
pub mod domain;
pub mod extract;
pub mod guard;
pub mod handler;
pub mod lockout;
pub mod service;
pub mod session;
