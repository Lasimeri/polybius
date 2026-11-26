//! `zc-regex`: JavaScript regular expressions on top of the regex crate, with a documented dialect.
//!
//! Written for the ZCodium Rust port; the public contract is in docs/FOUNDATIONS.md.

pub mod backtrack;
pub mod js_regex;
pub mod replace;
pub mod translate;

// Re-exports requested by lane f03 (lanes/f03/REQUESTS.md).
pub use js_regex::{Captures, JsRegex, Match, RegexError};
pub use translate::Flags;
