//! `zc-json`: JSON with JavaScript semantics (key order, number printing, UTF-16 lengths, ISO dates).
//!
//! Written for the ZCodium Rust port; the public contract is in docs/FOUNDATIONS.md.

pub mod date;
pub mod js_parse;
pub mod maybe;
pub mod merge;
pub mod number;
pub mod stringify;
pub mod utf16;
pub mod value;

// Re-exports requested by lane f03 (lanes/f03/REQUESTS.md).
pub use maybe::Maybe;
pub use value::{Map, Value, json};
