//! `zc-schema`: runtime schemas that validate values and emit JSON Schema (the zod replacement).
//!
//! Written for the ZCodium Rust port; the public contract is in docs/FOUNDATIONS.md.

pub mod describe;
pub mod issue;
pub mod json_schema;
pub mod number;
pub mod object;
pub mod parse;
pub mod schema;
pub mod string;
pub mod typed;
pub mod union;
pub mod zod3;

// Re-exports requested by lane f04 (lanes/f04/REQUESTS.md).
pub use issue::{Issue, IssueCode, PathSegment, SchemaError};
pub use parse::{CatchCtx, IssueSpec, RefineCtx, RefineParams, SafeParse};
pub use schema::{
    Check, CheckKind, Kind, Node, NumberFormat, OptIn, Schema, Supplier, any, array, boolean,
    coerce_date, custom, date, discriminated_union, enum_, intersection, json, lazy, literal,
    literal_of, loose_object, never, null, number, object, partial_record, preprocess, record,
    strict_object, string, tuple, tuple_with_rest, undefined, union, unknown,
};
pub use string::{Bound, StringFormat};
