//! One practice session of the dialogue game: a scene, the other person, and
//! four to eight turns of choosing the right thing to say.
//!
//! - [`domain`] is what a session is, as the browser sees it.
//! - [`scoring`] is what a turn is worth.
//! - [`repository`] keeps sessions and turns in MySQL.
//! - [`quota`] is how many sessions a player may start in a day.
//! - [`service`] is what starting, playing and looking back on one does.
//! - [`handler`] is the HTTP surface.

pub mod domain;
pub mod handler;
pub mod quota;
pub mod repository;
pub mod scoring;
pub mod service;

pub mod speech;
