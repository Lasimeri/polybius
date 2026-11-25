# Lane o6: public API of `zc_schema::zod3` (for lanes o4, o5 and every port of `packages/contracts`)

`zc_schema::zod3` parses with the semantics, issue codes, issue keys, key order and English
messages of zod 3.25.76 (the zod that `apps/zcode-cli/packages/contracts` validates with). The
schema is the ordinary `zc_schema::Schema`, built with the same combinators as for zod 4.

```rust
use zc_schema::zod3;

pub fn zod3::parse(schema: &Schema, input: &serde_json::Value) -> Result<serde_json::Value, zod3::SchemaError>;
pub fn zod3::safe_parse(schema: &Schema, input: &serde_json::Value) -> zod3::SafeParse;
pub fn zod3::parse_opt(schema: &Schema, input: Option<&Value>) -> Result<Option<Value>, zod3::SchemaError>; // None = undefined
pub fn zod3::safe_parse_opt(schema: &Schema, input: Option<&Value>) -> zod3::SafeParse;

pub struct zod3::SafeParse { pub success: bool, pub data: Option<Value>, pub error: Option<zod3::SchemaError> }
impl SafeParse { pub fn into_result(self) -> Result<Value, zod3::SchemaError> }

pub struct zod3::SchemaError { pub issues: Vec<zod3::Issue> }   // Clone, Debug, PartialEq, Display, std::error::Error
impl SchemaError {
    pub fn issues_json(&self) -> Value;   // JSON.stringify(error.issues) as a Value, zod 3 key order
    pub fn message(&self) -> String;      // ZodError.message: the issues as JSON, indent 2 (also Display)
}

pub struct zod3::Issue {
    pub code: zod3::Code,                 // zod 3 names: invalid_type, invalid_literal, custom, invalid_union,
                                          // invalid_union_discriminator, invalid_enum_value, unrecognized_keys,
                                          // invalid_date, invalid_string, too_small, too_big,
                                          // invalid_intersection_types, not_multiple_of, not_finite, ...
    pub path: Vec<zc_schema::PathSegment>, // FULL path from the root (zod 3 has no relative paths in unions)
    pub message: String,
    pub extra: serde_json::Map<String, Value>, // expected, received, minimum, type, inclusive, exact, keys, options, validation, ...
    pub union_errors: Vec<Vec<zod3::Issue>>,   // invalid_union only (JSON key `unionErrors`)
}
impl Issue { pub fn to_json(&self) -> Value; pub fn path_string(&self) -> String }
impl Code  { pub fn as_str(&self) -> &'static str }
```

Why a separate `SchemaError` type and not `zc_schema::SchemaError`: `zc_schema::issue::IssueCode` is a
closed enum of zod 4 codes (no `invalid_literal`, `invalid_string`, `invalid_enum_value`, ...), so a
zod 3 issue cannot be expressed in it. `zod3::SchemaError` has the same surface (`issues`,
`issues_json()`, `message()`, `Display`, `Error`), so `map_err(|e| e.to_string())`,
`e.issues[0].message` and `e.issues[0].path` read the same. A crate error enum that wraps
`zc_schema::SchemaError` needs one more `From<zc_schema::zod3::SchemaError>` arm.

`SafeParse` mirrors `zc_schema::SafeParse` (`success`, `data`, `error`, `into_result`), with the zod 3
error type.

Semantics that differ from `Schema::parse` (zod 4) and that `zod3::parse` follows:
`.default(v)` validates `v` through the inner schema; `.optional()` around a default returns
`undefined` for `undefined`; array length checks run before the elements and report first;
refinements run on "dirty" values (a failed length check) but not after a type error;
`.transform` does not run after any issue; a failing union reports the issues of the first "dirty"
option instead of `invalid_union`; `.int()` is `Number.isInteger` (no safe range); string lengths
count UTF-16 units; missing keys are `Required`. Full list in lanes/o6/STATUS.md.
