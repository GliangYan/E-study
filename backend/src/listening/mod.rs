//! Single-speaker listening. Only a fresh generated session calls the AI service.
pub mod domain;
pub(crate) mod generate;
pub mod handler;
mod repository;
mod service;
