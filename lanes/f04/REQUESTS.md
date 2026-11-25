# Requests from lane f04 (for the coordinator)

1. `crates/zc-schema/src/lib.rs` re-exports, so that ported code can write `zc_schema::Schema`
   as docs/PORTING.md section 3 promises (modules stay `pub mod`, the re-exports only add names):

   ```rust
   pub use issue::{Issue, IssueCode, PathSegment, SchemaError};
   pub use parse::{CatchCtx, IssueSpec, RefineCtx, RefineParams, SafeParse};
   pub use schema::{
       Check, CheckKind, Kind, Node, NumberFormat, OptIn, Schema, Supplier, any, array, boolean,
       coerce_date, custom, date, discriminated_union, enum_, intersection, json, lazy, literal,
       literal_of, loose_object, never, null, number, object, partial_record, preprocess, record,
       strict_object, string, tuple, tuple_with_rest, undefined, union, unknown,
   };
   pub use string::{Bound, StringFormat};
   ```

   (`schema.rs` already re-exports the object and union constructors, so `zc_schema::schema::object`
   works today.)
2. No dependency request. `zc_regex::js_regex::JsRegex` must be `Send + Sync` (it holds a
   `regex::Regex`, so it is) because a `Schema` lives in `static` items and crosses threads.
