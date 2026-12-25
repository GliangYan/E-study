//! Vocabulary study: the pool of words, the dictionaries, the task of a day,
//! the results of studying and the statistics made of them.
//!
//! Layers, as everywhere in this service: handler → service → repository →
//! domain. `words` is the pool every dictionary draws on; `import` fills it
//! from ECDICT.

pub mod catalog;
pub mod create_limit;
pub mod detail;
pub mod dictionaries;
pub mod domain;
pub mod elapsed;
pub mod handler;
pub mod import;
pub mod repository;
pub mod results;
pub mod sm2;
pub mod stats;
pub mod task;
pub mod typewords;
pub mod voice;
pub mod words;
