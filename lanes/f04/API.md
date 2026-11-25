# zc-schema validation half (lane f04): public API for f05 and the porting lanes

Everything lives in `crates/zc-schema/src/{schema,issue,parse,string,number,object,union}.rs`.
`lib.rs` has no re-exports; use the module paths (`zc_schema::schema::Schema`, ...). `schema.rs`
re-exports every constructor, so `zc_schema::schema::{string, object, union, ...}` is enough.
Requested lib.rs re-exports are in `lanes/f04/REQUESTS.md`. The zod 4.6.5 observation scripts that
produced every pinned vector are `lanes/f04/probe1.mjs` .. `probe4.mjs` (`./x js lanes/f04/probeN.mjs`).

## Inspecting a schema (what f05 walks)

- `schema::Schema` (`Arc<Node>`, cheap `Clone`, `Send + Sync`): `node()`, `kind() -> &Kind`,
  `checks() -> &[Check]`, `description() -> Option<&str>`.
- `schema::Node { pub kind, pub checks: Vec<Check>, pub description: Option<String>, pub error: Option<String> }`.
- `schema::Kind` (all variants public):
  `String | Number | Boolean | Null | Undefined | Any | Unknown | Never | NaN | Date { coerce }`,
  `Literal(Vec<Value>)`, `Enum(Vec<String>)`, `Array(Schema)`, `Tuple(TupleDef { items, rest })`,
  `Object(ObjectDef)`, `Record(RecordDef { key, value, partial, loose })`,
  `Union(UnionDef { options })`,
  `DiscriminatedUnion(DiscriminatedUnionDef { discriminator, options })`,
  `Intersection(Schema, Schema)`, `Optional(Schema)`, `Nullable(Schema)`,
  `Default(Schema, Supplier)`, `Prefault(Schema, Supplier)` (`Supplier::get() -> Value`),
  `NonOptional(Schema)`, `Catch(CatchDef { inner, value: CatchValue })`, `Readonly(Schema)`,
  `Pipe(PipeDef { input, output, preprocess })`, `Transform(TransformFn)`, `Lazy(LazyDef)`
  (`LazyDef::get() -> &Schema`, getter runs once), `Custom`.
  zod shapes are kept: `.transform(f)` is `Pipe { input: self, output: Transform }`,
  `z.preprocess(f, s)` is `Pipe { input: Transform, output: s, preprocess: true }`,
  `.nullish()` is `Optional(Nullable(self))`, `z.json()` is a `Lazy` over a `Union`,
  `.or(b)` is `Union([self, b])`, `.describe(d)` only sets `Node::description` (no wrapper).
- `object::ObjectDef { pub shape: Vec<(String, Schema)>, pub catchall: Option<Schema> }`:
  `strict()` sets `catchall = Some(never())`, `passthrough()` / `loose` set `Some(unknown())`,
  `strip()` sets `None`. Helpers `field(name)`, `is_strict()`, `is_passthrough()`. The shape is in
  JavaScript key order (integer-like keys first).
- `schema::Check { pub kind: CheckKind, pub message: Option<String>, pub abort: bool }`,
  `CheckKind`: `MinLength(usize) | MaxLength(usize) | Length(usize)` (strings and arrays),
  `Greater { value: f64, inclusive }` (gt, gte, min, positive, nonnegative),
  `Less { value, inclusive }`, `MultipleOf(f64)`, `NumberFormat(NumberFormat)` (`.int()` is
  `SafeInt`), `Regex(RegexCheck)` (`to_js_string()` is `/source/flags`), `Includes { text, position }`,
  `StartsWith(String)`, `EndsWith(String)`, `Lowercase`, `Uppercase`, `Format(StringFormat)`
  (email, url, uuid, guid, datetime, date, time, ip, nanoid, cuid, base64, ...; `StringFormat::name()`,
  `pattern_source() -> Option<String>` is zod's regex source), `Overwrite(Overwrite)`
  (`Trim | ToLowerCase | ToUpperCase`), `Refine(Refine { f, path, params })`, `SuperRefine`.
  Checks keep chaining order, exactly like `def.checks`.
- Optionality as zod defines it: `schema.optin() -> OptIn { Required, Optional, Defaulted }`,
  `schema.optout() -> bool`, `is_optional_in()` (what zod-to-json-schema treats as "not required"),
  `is_optional_out()`, `accepts_undefined()` (zod `isOptional()`), `accepts_null()`.
- Wrapper access: `schema.inner()` (optional, nullable, default, prefault, nonoptional, catch,
  readonly, lazy resolved, pipe input), `unwrap_schema()`, `shape()`, `element()`, `options()`
  (union or discriminated union), `enum_values()`, `values()` (zod `_zod.values`),
  `prop_values()`.

```rust
use zc_schema::schema::{Kind, number, object, string};
let s = object([("a", string().min(1)), ("b", number().optional())]);
if let Kind::Object(def) = s.kind() {
    for (name, field) in &def.shape { /* name, field.kind(), field.checks(), field.is_optional_in() */ }
}
```

## Building

Constructors (free functions): `string number int boolean null undefined unknown any never nan date
coerce_date literal literal_of enum_ array tuple tuple_with_rest object strict_object loose_object record
partial_record union discriminated_union intersection lazy custom json preprocess email url uuid`.
Methods: `optional nullable nullish nonoptional default_ default_with prefault catch_ catch_with
readonly describe with_error with_message with_abort array or and pipe transform transform_with refine
super_refine`; strings `min max length nonempty trim to_lower_case to_upper_case lowercase uppercase
regex includes starts_with ends_with email url uuid uuid_version guid datetime datetime_offset
datetime_with iso_date iso_time ipv4 ipv6 nanoid base64 base64url format`; numbers `int safe gt gte lt lte
min max positive nonnegative negative nonpositive finite multiple_of number_format`; objects `strict
passthrough strip catchall extend merge pick omit partial partial_of required required_of keyof`.
Bounds take any primitive number type (`min(1)`, `max(0.5)`).
`refine(f, params)`: `params` is `"message"`, `None`, or `RefineParams::new().message(..).path(..).params(..).abort()`.
Misuse that zod reports by throwing at definition time (`pick` of an unknown key, `.min` on a
boolean schema, ...) panics with zod's message.

## Parsing and issues

`schema.parse(&Value) -> Result<Value, SchemaError>`, `safe_parse(&Value) -> SafeParse { success,
data, error }`, `parse_opt` / `safe_parse_opt` (`None` is `undefined`).
`issue::SchemaError { pub issues: Vec<Issue> }`: `Display` / `message()` is zod's `error.message`
(issues as JSON, indent 2), `issues_json()`.
`issue::Issue { pub code, pub path, pub message, pub extra }`: build only with `Issue::new(code, msg)`,
`Issue::custom(msg)` and the builders `with(key, value)`, `at(path)`, `code_at`, `path_at`,
`message_at` (private layout fields keep zod's JSON key order). `to_json()` is the exact zod
issue object, `Issue::from_json`, `union_errors()` unpacks an `invalid_union`. `PathSegment::{Key, Index}`
(`path_string()` is `issue.path.join(".")`).
User closures see `undefined` as `Value::Null`; `transform_with` and `super_refine` get a
`RefineCtx` (`add_issue(IssueSpec)`, `add_message(&str)`).
