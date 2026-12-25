//! Talking to the AI service: the Python process that holds the model keys
//! and writes the dialogues, the illustrations and the speech.
//!
//! Nothing here reaches a model directly, and no key is ever on this side.

pub mod contract;
