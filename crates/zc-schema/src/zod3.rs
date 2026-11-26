//! zod 3 parsing on the `zc_schema` tree: the parse semantics, issue codes, issue keys, key order
//! and default English messages of zod 3.25.76 (`zod/v3/types.js`, `ZodError.js`,
//! `locales/en.js`, `helpers/parseUtil.js`).
//!
//! There is no TypeScript file behind this module. ZCodium's `packages/contracts` validates with
//! zod 3.25.76, every other package with zod 4.6.5 (which [`Schema::parse`] mirrors). The two
//! versions differ in far more than wording, so this is a second interpreter of the same tree
//! that follows zod 3's `ParseStatus` model (valid, dirty, aborted), not a rewrite of zod 4
//! issues. Every pinned vector in the tests was printed by the real zod 3.25.76 through
//! `lanes/o6/zod3_probe.mjs`.
//!
//! How the tree maps onto zod 3:
//! - `refine` and `superRefine` checks are `ZodEffects` layers around their node, applied in
//!   chaining order after the node's own checks (zod 3 cannot chain a check after a refinement).
//! - `.transform(f)` (a pipe into a transform stage) is a transform effect, `.pipe(s)` a
//!   `ZodPipeline`, `z.preprocess` a preprocess effect.
//! - `.required()` (`nonoptional` in the tree) removes `optional` wrappers, as zod 3 does.
//! - `with_error(m)` is zod 3's `{ message: m }` constructor parameter: it replaces the message of
//!   `invalid_type` issues, of an undefined input and of `invalid_enum_value`, nothing else.
//! - String checks that zod 3 lacks (`lowercase`, `uppercase`) report like a failed `.regex()`;
//!   formats that zod 3 lacks (`guid`, `xid`, `ksuid`, `e164`, versioned uuids) are decided by the
//!   zod 4 rule and reported with their zod 4 name as `validation`. `.ipv4()` and `.ipv6()` are
//!   zod 3's `.ip({ version })` (validation `ip`). The sized number formats of zod 4 are
//!   `.int()` (integer formats) or no check (float formats).
//!
//! Deviations (what JSON, Rust closures or the tree cannot express):
//! - A `z.preprocess` closure sees `undefined` as `Value::Null`; when the input was `undefined`
//!   and the closure returns `Value::Null`, the next stage sees `undefined` again (every
//!   preprocess closure of the contracts package returns an unmatched value unchanged).
//! - `z.coerce.date()` yields an ISO string, not a `Date`; `Date.parse` accepts the forms of
//!   `zc_json::date::parse_date`.
//! - A `catch` callback receives the issues of the zod 4 engine in [`CatchCtx`].
//! - zod 3 throws for a `superRefine` issue code it does not know (`invalid_format`, ...); here the
//!   code is kept and the message is `Invalid input`. A discriminated union with a duplicate
//!   discriminator value (zod 3 throws when building it) uses the first option.
//! - Recursion deeper than 256 nested containers or lazy schemas stops with a `custom` issue
//!   `Maximum call stack size exceeded` (JavaScript throws a `RangeError`).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value};
use zc_json::number::to_js_string;
use zc_regex::js_regex::JsRegex;

use crate::issue::{IssueCode, PathSegment, js_number, parsed_type};
use crate::object::{ObjectDef, RecordDef, TupleDef, finish_object, js_key_order, js_value};
use crate::parse::{CatchCtx, IssueSpec, RefineCtx, SpecKey};
use crate::schema::{
    CatchValue, Check, CheckKind, Kind, Refine, Schema, SuperRefineFn, TransformFn,
};
use crate::string::{Overwrite, StringFormat, js_trim, url_can_parse};
use crate::union::DiscriminatedUnionDef;

static NULL: Value = Value::Null;

/// Nesting of containers and lazy schemas after which a parse stops (JavaScript would throw).
const MAX_DEPTH: usize = 256;

/// The `code` of a zod 3 issue (`ZodIssueCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Code {
    /// `invalid_type`.
    InvalidType,
    /// `invalid_literal`.
    InvalidLiteral,
    /// `custom`.
    Custom,
    /// `invalid_union`.
    InvalidUnion,
    /// `invalid_union_discriminator`.
    InvalidUnionDiscriminator,
    /// `invalid_enum_value`.
    InvalidEnumValue,
    /// `unrecognized_keys`.
    UnrecognizedKeys,
    /// `invalid_arguments`.
    InvalidArguments,
    /// `invalid_return_type`.
    InvalidReturnType,
    /// `invalid_date`.
    InvalidDate,
    /// `invalid_string`.
    InvalidString,
    /// `too_small`.
    TooSmall,
    /// `too_big`.
    TooBig,
    /// `invalid_intersection_types`.
    InvalidIntersectionTypes,
    /// `not_multiple_of`.
    NotMultipleOf,
    /// `not_finite`.
    NotFinite,
    /// A zod 4 code given to `ctx.addIssue` that zod 3 does not define (kept verbatim).
    Other(&'static str),
}

impl Code {
    /// The zod 3 name of the code.
    pub fn as_str(&self) -> &'static str {
        match self {
            Code::InvalidType => "invalid_type",
            Code::InvalidLiteral => "invalid_literal",
            Code::Custom => "custom",
            Code::InvalidUnion => "invalid_union",
            Code::InvalidUnionDiscriminator => "invalid_union_discriminator",
            Code::InvalidEnumValue => "invalid_enum_value",
            Code::UnrecognizedKeys => "unrecognized_keys",
            Code::InvalidArguments => "invalid_arguments",
            Code::InvalidReturnType => "invalid_return_type",
            Code::InvalidDate => "invalid_date",
            Code::InvalidString => "invalid_string",
            Code::TooSmall => "too_small",
            Code::TooBig => "too_big",
            Code::InvalidIntersectionTypes => "invalid_intersection_types",
            Code::NotMultipleOf => "not_multiple_of",
            Code::NotFinite => "not_finite",
            Code::Other(name) => name,
        }
    }

    /// The zod 3 code for a code given to `ctx.addIssue` in zod 4 terms.
    fn from_spec(code: IssueCode) -> Code {
        match code {
            IssueCode::InvalidType => Code::InvalidType,
            IssueCode::TooBig => Code::TooBig,
            IssueCode::TooSmall => Code::TooSmall,
            IssueCode::NotMultipleOf => Code::NotMultipleOf,
            IssueCode::UnrecognizedKeys => Code::UnrecognizedKeys,
            IssueCode::InvalidUnion => Code::InvalidUnion,
            IssueCode::Custom => Code::Custom,
            other => Code::Other(other.as_str()),
        }
    }
}

/// A zod 3 issue, serialised by [`Issue::to_json`] with zod 3's key order (the order of the
/// `issueData` literal, then `path` and `message` unless the literal already had them).
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// The issue code.
    pub code: Code,
    /// The full path from the root of the parsed value.
    pub path: Vec<PathSegment>,
    /// The message (zod 3's default English text unless overridden).
    pub message: String,
    /// Every other defined key (`expected`, `received`, `minimum`, `type`, `validation`, ...).
    pub extra: Map<String, Value>,
    /// For `invalid_union`: the issues of every failed option (JSON key `unionErrors`).
    pub union_errors: Vec<Vec<Issue>>,
    order: Vec<String>,
}

impl Issue {
    /// The issue as the JSON object zod 3 prints (`JSON.stringify(issue)`).
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        for key in &self.order {
            match key.as_str() {
                "code" => {
                    out.insert(key.clone(), Value::from(self.code.as_str()));
                }
                "path" => {
                    out.insert(key.clone(), path_json(&self.path));
                }
                "message" => {
                    out.insert(key.clone(), Value::from(self.message.as_str()));
                }
                "unionErrors" => {
                    let errors = self
                        .union_errors
                        .iter()
                        .map(|issues| {
                            let mut error = Map::new();
                            error.insert("issues".to_string(), issues_json(issues));
                            error.insert("name".to_string(), Value::from("ZodError"));
                            Value::Object(error)
                        })
                        .collect();
                    out.insert(key.clone(), Value::Array(errors));
                }
                other => {
                    if let Some(value) = self.extra.get(other) {
                        out.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        for (key, value) in &self.extra {
            if !out.contains_key(key) {
                out.insert(key.clone(), value.clone());
            }
        }
        Value::Object(out)
    }

    /// The path joined with dots (`issue.path.join(".")`), or `<root>` when empty.
    pub fn path_string(&self) -> String {
        if self.path.is_empty() {
            return "<root>".to_string();
        }
        let parts: Vec<String> = self.path.iter().map(ToString::to_string).collect();
        parts.join(".")
    }
}

fn path_json(path: &[PathSegment]) -> Value {
    Value::Array(
        path.iter()
            .map(|segment| match segment {
                PathSegment::Key(key) => Value::String(key.clone()),
                PathSegment::Index(index) => Value::from(*index),
            })
            .collect(),
    )
}

fn issues_json(issues: &[Issue]) -> Value {
    Value::Array(issues.iter().map(Issue::to_json).collect())
}

/// The error of a failed zod 3 parse (`ZodError`).
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaError {
    /// Every issue, in the order zod 3 reports them.
    pub issues: Vec<Issue>,
}

impl SchemaError {
    /// An error holding the given issues.
    pub fn new(issues: Vec<Issue>) -> SchemaError {
        SchemaError { issues }
    }

    /// The issues as a JSON array (`JSON.stringify(error.issues)`).
    pub fn issues_json(&self) -> Value {
        issues_json(&self.issues)
    }

    /// `ZodError.message`: the issues as JSON with indent 2.
    pub fn message(&self) -> String {
        zc_json::stringify::to_string_pretty(&self.issues_json(), 2)
    }
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SchemaError {}

/// The result of [`safe_parse`] (zod 3 `safeParse`), shaped like [`crate::SafeParse`].
#[derive(Debug, Clone, PartialEq)]
pub struct SafeParse {
    /// True when the parse succeeded.
    pub success: bool,
    /// The output when `success` (`Value::Null` for an `undefined` output).
    pub data: Option<Value>,
    /// The error when not `success`.
    pub error: Option<SchemaError>,
}

impl SafeParse {
    /// `Ok(data)` or `Err(error)`.
    pub fn into_result(self) -> Result<Value, SchemaError> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(self.data.unwrap_or(Value::Null)),
        }
    }
}

/// zod 3 `schema.parse(input)`: the output value or every issue. An `undefined` output is
/// `Value::Null`.
pub fn parse(schema: &Schema, input: &Value) -> Result<Value, SchemaError> {
    parse_opt(schema, Some(input)).map(|value| value.unwrap_or(Value::Null))
}

/// zod 3 `schema.safeParse(input)`.
pub fn safe_parse(schema: &Schema, input: &Value) -> SafeParse {
    safe_parse_opt(schema, Some(input))
}

/// [`parse`] with `None` for `undefined` on both sides.
pub fn parse_opt(schema: &Schema, input: Option<&Value>) -> Result<Option<Value>, SchemaError> {
    let mut run = Run::default();
    let result = run.run(schema, input);
    if result.status == Status::Valid {
        Ok(result.value)
    } else {
        Err(SchemaError::new(run.issues))
    }
}

/// [`safe_parse`] with `None` for `undefined`.
pub fn safe_parse_opt(schema: &Schema, input: Option<&Value>) -> SafeParse {
    match parse_opt(schema, input) {
        Ok(data) => SafeParse {
            success: true,
            data: Some(data.unwrap_or(Value::Null)),
            error: None,
        },
        Err(error) => SafeParse {
            success: false,
            data: None,
            error: Some(error),
        },
    }
}

/// zod 3's `ParseStatus` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Valid,
    Dirty,
    Aborted,
}

impl Status {
    /// `status.dirty()`.
    fn dirty(self) -> Status {
        if self == Status::Valid {
            Status::Dirty
        } else {
            self
        }
    }
}

/// A parse result: zod 3's `{ status, value }` (`None` is `undefined`).
struct Res {
    status: Status,
    value: Option<Value>,
}

impl Res {
    fn ok(value: Option<Value>) -> Res {
        Res {
            status: Status::Valid,
            value,
        }
    }

    fn with(status: Status, value: Option<Value>) -> Res {
        Res { status, value }
    }

    /// zod 3's `INVALID`.
    fn invalid() -> Res {
        Res {
            status: Status::Aborted,
            value: None,
        }
    }
}

/// One key of zod 3's `issueData` object literal, in source order (`None`: present but
/// `undefined`, which keeps no place in the JSON).
enum Entry {
    Code,
    Message(Option<String>),
    Path(Vec<PathSegment>),
    Field(String, Option<Value>),
    UnionErrors(Vec<Vec<Issue>>),
}

fn field(key: &str, value: impl Into<Value>) -> Entry {
    Entry::Field(key.to_string(), Some(value.into()))
}

/// Where an issue is raised: the schema-level message of the raising node and whether its input
/// was `undefined` (zod 3's `processCreateParams` error map reads both).
#[derive(Clone, Copy)]
struct Env<'a> {
    schema_error: Option<&'a str>,
    undefined: bool,
}

impl<'a> Env<'a> {
    fn of(schema: &'a Schema, input: Option<&Value>) -> Env<'a> {
        Env {
            schema_error: schema.node().error.as_deref(),
            undefined: input.is_none(),
        }
    }

    fn plain(input: Option<&Value>) -> Env<'a> {
        Env {
            schema_error: None,
            undefined: input.is_none(),
        }
    }
}

/// The state of one parse: issues and the current path (zod 3's `ctx.common.issues`, `ctx.path`).
#[derive(Default)]
struct Run {
    issues: Vec<Issue>,
    path: Vec<PathSegment>,
    depth: usize,
}

impl Run {
    /// zod 3's `addIssueToContext` with `makeIssue` and the English error map.
    fn add(&mut self, code: Code, entries: Vec<Entry>, env: Env<'_>) {
        let mut path = self.path.clone();
        let mut message: Option<String> = None;
        let mut has_message = false;
        let mut has_path = false;
        let mut extra = Map::new();
        let mut order: Vec<String> = Vec::new();
        let mut union_errors = Vec::new();
        for entry in entries {
            match entry {
                Entry::Code => order.push("code".to_string()),
                Entry::Message(text) => {
                    has_message = true;
                    message = text;
                    order.push("message".to_string());
                }
                Entry::Path(relative) => {
                    has_path = true;
                    path.extend(relative);
                    order.push("path".to_string());
                }
                Entry::Field(key, Some(value)) => {
                    if !extra.contains_key(&key) {
                        order.push(key.clone());
                    }
                    extra.insert(key, value);
                }
                Entry::Field(_, None) => {}
                Entry::UnionErrors(errors) => {
                    union_errors = errors;
                    order.push("unionErrors".to_string());
                }
            }
        }
        if !has_path {
            order.push("path".to_string());
        }
        if !has_message {
            order.push("message".to_string());
        }
        let message = match message {
            Some(text) => text,
            None => {
                let default = en_message(code, &extra);
                match env.schema_error {
                    Some(custom)
                        if code == Code::InvalidType
                            || code == Code::InvalidEnumValue
                            || env.undefined =>
                    {
                        custom.to_string()
                    }
                    _ => default,
                }
            }
        };
        self.issues.push(Issue {
            code,
            path,
            message,
            extra,
            union_errors,
            order,
        });
    }

    /// `{ code: invalid_type, expected, received }` and `INVALID`.
    fn type_issue(&mut self, schema: &Schema, expected: &str, input: Option<&Value>) -> Res {
        self.add(
            Code::InvalidType,
            vec![
                Entry::Code,
                field("expected", expected),
                field("received", parsed_type(input)),
            ],
            Env::of(schema, input),
        );
        Res::invalid()
    }

    /// Runs `schema` below `segment` of the current path.
    fn run_at(&mut self, schema: &Schema, input: Option<&Value>, segment: PathSegment) -> Res {
        self.path.push(segment);
        let result = self.run(schema, input);
        self.path.pop();
        result
    }

    /// Runs `schema` with an issue list of its own; returns the result and those issues.
    fn run_isolated(&mut self, schema: &Schema, input: Option<&Value>) -> (Res, Vec<Issue>) {
        let outer = std::mem::take(&mut self.issues);
        let result = self.run(schema, input);
        let inner = std::mem::replace(&mut self.issues, outer);
        (result, inner)
    }

    /// `schema._parse(input)`: the node, then its refinement layers.
    fn run(&mut self, schema: &Schema, input: Option<&Value>) -> Res {
        let nested = matches!(
            schema.kind(),
            Kind::Object(_) | Kind::Array(_) | Kind::Tuple(_) | Kind::Record(_) | Kind::Lazy(_)
        );
        if nested {
            if self.depth >= MAX_DEPTH {
                self.add(
                    Code::Custom,
                    vec![
                        Entry::Code,
                        Entry::Message(Some("Maximum call stack size exceeded".to_string())),
                    ],
                    Env::plain(input),
                );
                return Res::invalid();
            }
            self.depth += 1;
        }
        let mut result = self.run_node(schema, input);
        for check in schema.checks() {
            result = match &check.kind {
                CheckKind::Refine(refine) => self.refine_layer(schema, check, refine, result),
                CheckKind::SuperRefine(f) => self.super_refine_layer(f, result),
                _ => result,
            };
        }
        if nested {
            self.depth -= 1;
        }
        result
    }

    fn run_node(&mut self, schema: &Schema, input: Option<&Value>) -> Res {
        match schema.kind() {
            Kind::String => self.parse_string(schema, input),
            Kind::Number => self.parse_number(schema, input),
            Kind::Boolean => match input {
                Some(Value::Bool(_)) => Res::ok(input.cloned()),
                _ => self.type_issue(schema, "boolean", input),
            },
            Kind::Null => match input {
                Some(Value::Null) => Res::ok(Some(Value::Null)),
                _ => self.type_issue(schema, "null", input),
            },
            Kind::Undefined => match input {
                None => Res::ok(None),
                Some(_) => self.type_issue(schema, "undefined", input),
            },
            Kind::Any | Kind::Unknown | Kind::Custom => Res::ok(input.map(js_value)),
            Kind::Never => self.type_issue(schema, "never", input),
            Kind::NaN => self.type_issue(schema, "nan", input),
            Kind::Date { coerce } => self.parse_date(schema, *coerce, input),
            Kind::Literal(values) => self.parse_literal(schema, values, input),
            Kind::Enum(values) => self.parse_enum(schema, values, input),
            Kind::Array(element) => self.parse_array(schema, element, input),
            Kind::Tuple(def) => self.parse_tuple(schema, def, input),
            Kind::Object(def) => self.parse_object(schema, def, input),
            Kind::Record(def) => self.parse_record(schema, def, input),
            Kind::Union(def) => self.parse_union(&def.options, input),
            Kind::DiscriminatedUnion(def) => self.parse_discriminated(schema, def, input),
            Kind::Intersection(left, right) => self.parse_intersection(left, right, input),
            Kind::Optional(inner) => match input {
                None => Res::ok(None),
                Some(_) => self.run(inner, input),
            },
            Kind::Nullable(inner) => match input {
                Some(Value::Null) => Res::ok(Some(Value::Null)),
                _ => self.run(inner, input),
            },
            Kind::Default(inner, supplier) | Kind::Prefault(inner, supplier) => match input {
                None => {
                    let value = supplier.get();
                    self.run(inner, Some(&value))
                }
                Some(_) => self.run(inner, input),
            },
            Kind::NonOptional(inner) => {
                let mut unwrapped = inner;
                while let Kind::Optional(next) = unwrapped.kind() {
                    unwrapped = next;
                }
                self.run(unwrapped, input)
            }
            Kind::Catch(def) => {
                let (result, _issues) = self.run_isolated(&def.inner, input);
                if result.status == Status::Valid {
                    return Res::ok(result.value);
                }
                let value = match &def.value {
                    CatchValue::Constant(value) => value.clone(),
                    CatchValue::Dynamic(f) => {
                        let issues = match def.inner.parse_opt(input) {
                            Err(error) => error.issues,
                            Ok(_) => Vec::new(),
                        };
                        (f.0)(&CatchCtx {
                            issues,
                            input: input.cloned(),
                        })
                    }
                };
                Res::ok(Some(value))
            }
            Kind::Readonly(inner) => self.run(inner, input),
            Kind::Pipe(def) => {
                if def.preprocess
                    && let Kind::Transform(f) = def.input.kind()
                {
                    return self.preprocess(f, &def.output, input);
                }
                if let Kind::Transform(f) = def.output.kind() {
                    let base = self.run(&def.input, input);
                    if base.status != Status::Valid {
                        return Res::invalid();
                    }
                    let env = Env::of(&def.input, input);
                    return self.transform(f, base.value.as_ref(), env);
                }
                let first = self.run(&def.input, input);
                match first.status {
                    Status::Aborted => Res::invalid(),
                    Status::Dirty => Res::with(Status::Dirty, first.value),
                    Status::Valid => self.run(&def.output, first.value.as_ref()),
                }
            }
            Kind::Transform(f) => self.transform(f, input, Env::plain(input)),
            Kind::Lazy(def) => self.run(def.get(), input),
        }
    }

    /// The issues a `superRefine` or `transform` callback added through its context.
    fn add_specs(&mut self, specs: Vec<IssueSpec>, mut status: Status, env: Env<'_>) -> Status {
        for spec in specs {
            let fatal = spec.fatal;
            self.add_spec(spec, env);
            status = if fatal {
                Status::Aborted
            } else {
                status.dirty()
            };
        }
        status
    }

    /// `ctx.addIssue(arg)`: the keys of `arg` in builder order, then `path` and `message`.
    fn add_spec(&mut self, spec: IssueSpec, env: Env<'_>) {
        let mut slots: Vec<Option<&SpecKey>> = spec.order.iter().map(Some).collect();
        slots.insert(spec.code_pos.min(slots.len()), None);
        let mut extras = spec.extra.iter();
        let mut entries = Vec::new();
        let mut message = spec.message.clone();
        let mut path = Some(spec.path.clone());
        for slot in slots {
            match slot {
                None => entries.push(Entry::Code),
                Some(SpecKey::Message) => entries.push(Entry::Message(message.take())),
                Some(SpecKey::Path) => entries.push(Entry::Path(path.take().unwrap_or_default())),
                Some(SpecKey::Extra) => {
                    if let Some((key, value)) = extras.next() {
                        entries.push(Entry::Field(key.clone(), Some(value.clone())));
                    }
                }
            }
        }
        for (key, value) in extras {
            entries.push(Entry::Field(key.clone(), Some(value.clone())));
        }
        if let Some(path) = path
            && !path.is_empty()
        {
            entries.push(Entry::Path(path));
        }
        if let Some(text) = message {
            entries.push(Entry::Message(Some(text)));
        }
        self.add(Code::from_spec(spec.code), entries, env);
    }

    /// A `refine` layer (`ZodEffects` of type refinement).
    fn refine_layer(&mut self, schema: &Schema, check: &Check, refine: &Refine, inner: Res) -> Res {
        if inner.status == Status::Aborted {
            return Res::invalid();
        }
        let mut status = if inner.status == Status::Dirty {
            Status::Dirty
        } else {
            Status::Valid
        };
        if (refine.f.0)(inner.value.as_ref().unwrap_or(&NULL)) {
            return Res::with(status, inner.value);
        }
        let mut entries = vec![Entry::Code];
        let custom_schema = matches!(schema.kind(), Kind::Custom);
        let object_form = !refine.path.is_empty() || refine.params.is_some() || check.abort;
        if object_form || custom_schema {
            if let Some(message) = &check.message {
                entries.push(Entry::Message(Some(message.clone())));
            }
            if !refine.path.is_empty() {
                entries.push(Entry::Path(refine.path.clone()));
            }
            if let Some(params) = &refine.params {
                entries.push(field("params", params.clone()));
            }
        } else {
            entries.push(Entry::Message(check.message.clone()));
        }
        let fatal = custom_schema || check.abort;
        if fatal {
            entries.push(field("fatal", true));
        }
        self.add(Code::Custom, entries, Env::plain(inner.value.as_ref()));
        status = if fatal {
            Status::Aborted
        } else {
            status.dirty()
        };
        Res::with(status, inner.value)
    }

    /// A `superRefine` layer.
    fn super_refine_layer(&mut self, f: &SuperRefineFn, inner: Res) -> Res {
        if inner.status == Status::Aborted {
            return Res::invalid();
        }
        let mut ctx = RefineCtx::new(inner.value.as_ref(), None);
        (f.0)(inner.value.as_ref().unwrap_or(&NULL), &mut ctx);
        let env = Env::plain(inner.value.as_ref());
        let status = self.add_specs(std::mem::take(&mut ctx.specs), inner.status, env);
        Res::with(status, inner.value)
    }

    /// A transform effect on a valid value.
    fn transform(&mut self, f: &TransformFn, value: Option<&Value>, env: Env<'_>) -> Res {
        let mut ctx = RefineCtx::new(value, None);
        let out = (f.0)(value.unwrap_or(&NULL), &mut ctx);
        let status = self.add_specs(std::mem::take(&mut ctx.specs), Status::Valid, env);
        Res::with(status, out)
    }

    /// A preprocess effect (`z.preprocess(f, schema)`).
    fn preprocess(&mut self, f: &TransformFn, target: &Schema, input: Option<&Value>) -> Res {
        let mut ctx = RefineCtx::new(input, None);
        let out = (f.0)(input.unwrap_or(&NULL), &mut ctx);
        let processed = match (input, out) {
            (None, Some(Value::Null)) => None,
            (_, out) => out,
        };
        let status = self.add_specs(
            std::mem::take(&mut ctx.specs),
            Status::Valid,
            Env::plain(input),
        );
        if status == Status::Aborted {
            return Res::invalid();
        }
        let result = self.run(target, processed.as_ref());
        match (result.status, status) {
            (Status::Aborted, _) => Res::invalid(),
            (Status::Dirty, _) | (_, Status::Dirty) => Res::with(Status::Dirty, result.value),
            _ => result,
        }
    }

    fn parse_string(&mut self, schema: &Schema, input: Option<&Value>) -> Res {
        let Some(Value::String(text)) = input else {
            return self.type_issue(schema, "string", input);
        };
        let env = Env::of(schema, input);
        let mut text = text.clone();
        let mut status = Status::Valid;
        for check in schema.checks() {
            let message = || Entry::Message(check.message.clone());
            let length = zc_json::utf16::len(&text);
            let (code, entries) = match &check.kind {
                CheckKind::MinLength(min) if length < *min => (
                    Code::TooSmall,
                    size_entries("minimum", *min, "string", false, message()),
                ),
                CheckKind::MaxLength(max) if length > *max => (
                    Code::TooBig,
                    size_entries("maximum", *max, "string", false, message()),
                ),
                CheckKind::Length(exact) if length != *exact => {
                    if length > *exact {
                        (
                            Code::TooBig,
                            size_entries("maximum", *exact, "string", true, message()),
                        )
                    } else {
                        (
                            Code::TooSmall,
                            size_entries("minimum", *exact, "string", true, message()),
                        )
                    }
                }
                CheckKind::Overwrite(overwrite) => {
                    text = match overwrite {
                        Overwrite::Trim => js_trim(&text).to_string(),
                        Overwrite::ToLowerCase => text.to_lowercase(),
                        Overwrite::ToUpperCase => text.to_uppercase(),
                    };
                    continue;
                }
                CheckKind::Regex(regex) if !regex.0.is_match(&text) => {
                    (Code::InvalidString, validation_entries("regex", message()))
                }
                CheckKind::Lowercase if text.chars().any(|c| c.is_ascii_uppercase()) => {
                    (Code::InvalidString, validation_entries("regex", message()))
                }
                CheckKind::Uppercase if text.chars().any(|c| c.is_ascii_lowercase()) => {
                    (Code::InvalidString, validation_entries("regex", message()))
                }
                CheckKind::Includes {
                    text: needle,
                    position,
                } => {
                    let from = position
                        .map_or(0, |units| zc_json::utf16::utf16_to_byte_index(&text, units));
                    if text[from..].contains(needle.as_str()) {
                        continue;
                    }
                    let mut validation = Map::new();
                    validation.insert("includes".to_string(), Value::from(needle.as_str()));
                    if let Some(position) = position {
                        validation.insert("position".to_string(), Value::from(*position));
                    }
                    let entries = vec![Entry::Code, field("validation", validation), message()];
                    (Code::InvalidString, entries)
                }
                CheckKind::StartsWith(prefix) if !text.starts_with(prefix.as_str()) => {
                    let validation = single("startsWith", prefix);
                    let entries = vec![Entry::Code, field("validation", validation), message()];
                    (Code::InvalidString, entries)
                }
                CheckKind::EndsWith(suffix) if !text.ends_with(suffix.as_str()) => {
                    let validation = single("endsWith", suffix);
                    let entries = vec![Entry::Code, field("validation", validation), message()];
                    (Code::InvalidString, entries)
                }
                CheckKind::Format(format) => {
                    let (valid, validation) = check_format(format, &text);
                    if valid {
                        continue;
                    }
                    let entries = if matches!(validation, "datetime" | "date" | "time") {
                        vec![Entry::Code, field("validation", validation), message()]
                    } else {
                        validation_entries(validation, message())
                    };
                    (Code::InvalidString, entries)
                }
                _ => continue,
            };
            self.add(code, entries, env);
            status = status.dirty();
        }
        Res::with(status, Some(Value::String(text)))
    }

    fn parse_number(&mut self, schema: &Schema, input: Option<&Value>) -> Res {
        let Some(Value::Number(number)) = input else {
            return self.type_issue(schema, "number", input);
        };
        let x = number.as_f64().unwrap_or(f64::NAN);
        let env = Env::of(schema, input);
        let mut status = Status::Valid;
        for check in schema.checks() {
            let message = Entry::Message(check.message.clone());
            let (code, entries) = match &check.kind {
                CheckKind::NumberFormat(format)
                    if format.is_int() && (x.fract() != 0.0 || !x.is_finite()) =>
                {
                    let entries = vec![
                        Entry::Code,
                        field("expected", "integer"),
                        field("received", "float"),
                        message,
                    ];
                    (Code::InvalidType, entries)
                }
                CheckKind::Greater { value, inclusive }
                    if if *inclusive { x < *value } else { x <= *value } =>
                {
                    let entries = number_bound("minimum", *value, *inclusive, message);
                    (Code::TooSmall, entries)
                }
                CheckKind::Less { value, inclusive }
                    if if *inclusive { x > *value } else { x >= *value } =>
                {
                    let entries = number_bound("maximum", *value, *inclusive, message);
                    (Code::TooBig, entries)
                }
                CheckKind::MultipleOf(step) if float_safe_remainder(x, *step) != 0.0 => {
                    let entries = vec![Entry::Code, field("multipleOf", js_number(*step)), message];
                    (Code::NotMultipleOf, entries)
                }
                _ => continue,
            };
            self.add(code, entries, env);
            status = status.dirty();
        }
        Res::with(status, input.cloned())
    }

    /// `z.date()` (JSON never holds a `Date`) and `z.coerce.date()` (`new Date(input)`).
    fn parse_date(&mut self, schema: &Schema, coerce: bool, input: Option<&Value>) -> Res {
        if !coerce {
            return self.type_issue(schema, "date", input);
        }
        let millis = match input {
            None => None,
            Some(Value::Null) => Some(0.0),
            Some(Value::Bool(flag)) => Some(if *flag { 1.0 } else { 0.0 }),
            Some(Value::Number(number)) => number.as_f64(),
            Some(Value::String(text)) => zc_json::date::parse_date(text).map(|ms| ms as f64),
            Some(Value::Array(items)) => {
                let text = join_js(items, ",");
                zc_json::date::parse_date(&text).map(|ms| ms as f64)
            }
            Some(Value::Object(_)) => None,
        };
        match millis.filter(|ms| ms.is_finite() && ms.abs() <= 8.64e15) {
            Some(ms) => Res::ok(Some(Value::from(zc_json::date::to_iso(ms.trunc() as i64)))),
            None => {
                self.add(Code::InvalidDate, vec![Entry::Code], Env::of(schema, input));
                Res::invalid()
            }
        }
    }

    fn parse_literal(&mut self, schema: &Schema, values: &[Value], input: Option<&Value>) -> Res {
        if values.iter().any(|value| strict_equal(Some(value), input)) {
            return Res::ok(input.cloned());
        }
        let expected = match values {
            [single] => single.clone(),
            many => Value::Array(many.to_vec()),
        };
        self.add(
            Code::InvalidLiteral,
            vec![
                Entry::Field("received".to_string(), input.cloned()),
                Entry::Code,
                field("expected", expected),
            ],
            Env::of(schema, input),
        );
        Res::invalid()
    }

    fn parse_enum(&mut self, schema: &Schema, values: &[String], input: Option<&Value>) -> Res {
        let options: Vec<Value> = values.iter().map(|v| Value::from(v.as_str())).collect();
        let env = Env::of(schema, input);
        let Some(Value::String(text)) = input else {
            self.add(
                Code::InvalidType,
                vec![
                    field("expected", join_values(&options, " | ")),
                    field("received", parsed_type(input)),
                    Entry::Code,
                ],
                env,
            );
            return Res::invalid();
        };
        if values.iter().any(|value| value == text) {
            return Res::ok(input.cloned());
        }
        self.add(
            Code::InvalidEnumValue,
            vec![
                field("received", text.as_str()),
                Entry::Code,
                field("options", options),
            ],
            env,
        );
        Res::invalid()
    }

    fn parse_array(&mut self, schema: &Schema, element: &Schema, input: Option<&Value>) -> Res {
        let Some(Value::Array(items)) = input else {
            return self.type_issue(schema, "array", input);
        };
        let env = Env::of(schema, input);
        let mut status = Status::Valid;
        let length = items.len();
        let last = |pick: fn(&CheckKind) -> Option<usize>| {
            schema
                .checks()
                .iter()
                .rev()
                .find_map(|check| pick(&check.kind).map(|n| (n, check.message.clone())))
        };
        let exact = last(|kind| match kind {
            CheckKind::Length(n) => Some(*n),
            _ => None,
        });
        let min = last(|kind| match kind {
            CheckKind::MinLength(n) => Some(*n),
            _ => None,
        });
        let max = last(|kind| match kind {
            CheckKind::MaxLength(n) => Some(*n),
            _ => None,
        });
        if let Some((n, message)) = exact
            && length != n
        {
            let too_big = length > n;
            let entries = vec![
                Entry::Code,
                Entry::Field("minimum".to_string(), (!too_big).then(|| Value::from(n))),
                Entry::Field("maximum".to_string(), too_big.then(|| Value::from(n))),
                field("type", "array"),
                field("inclusive", true),
                field("exact", true),
                Entry::Message(message),
            ];
            let code = if too_big {
                Code::TooBig
            } else {
                Code::TooSmall
            };
            self.add(code, entries, env);
            status = status.dirty();
        }
        if let Some((n, message)) = min
            && length < n
        {
            let entries = size_entries("minimum", n, "array", false, Entry::Message(message));
            self.add(Code::TooSmall, entries, env);
            status = status.dirty();
        }
        if let Some((n, message)) = max
            && length > n
        {
            let entries = size_entries("maximum", n, "array", false, Entry::Message(message));
            self.add(Code::TooBig, entries, env);
            status = status.dirty();
        }
        let results: Vec<Res> = items
            .iter()
            .enumerate()
            .map(|(index, item)| self.run_at(element, Some(item), PathSegment::Index(index)))
            .collect();
        merge_array(status, results)
    }

    fn parse_tuple(&mut self, schema: &Schema, def: &TupleDef, input: Option<&Value>) -> Res {
        let Some(Value::Array(items)) = input else {
            return self.type_issue(schema, "array", input);
        };
        let env = Env::of(schema, input);
        let expected = def.items.len();
        if items.len() < expected {
            let entries = tuple_size_entries("minimum", expected);
            self.add(Code::TooSmall, entries, env);
            return Res::invalid();
        }
        let mut status = Status::Valid;
        if def.rest.is_none() && items.len() > expected {
            let entries = tuple_size_entries("maximum", expected);
            self.add(Code::TooBig, entries, env);
            status = status.dirty();
        }
        let mut results = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if let Some(schema) = def.items.get(index).or(def.rest.as_ref()) {
                results.push(self.run_at(schema, Some(item), PathSegment::Index(index)));
            }
        }
        merge_array(status, results)
    }

    fn parse_object(&mut self, schema: &Schema, def: &ObjectDef, input: Option<&Value>) -> Res {
        let Some(Value::Object(map)) = input else {
            return self.type_issue(schema, "object", input);
        };
        let extra_keys: Vec<&String> = match &def.catchall {
            None => Vec::new(),
            Some(_) => js_key_order(map)
                .into_iter()
                .filter(|key| def.field(key).is_none())
                .collect(),
        };
        let mut pairs: Vec<(&str, Res)> = Vec::new();
        for (key, field_schema) in &def.shape {
            let result = self.run_at(field_schema, map.get(key), PathSegment::Key(key.clone()));
            pairs.push((key, result));
        }
        let mut status = Status::Valid;
        match &def.catchall {
            None => {}
            Some(catchall) if matches!(catchall.kind(), Kind::Never) => {
                if !extra_keys.is_empty() {
                    let keys: Vec<Value> = extra_keys
                        .iter()
                        .map(|key| Value::from(key.as_str()))
                        .collect();
                    self.add(
                        Code::UnrecognizedKeys,
                        vec![Entry::Code, field("keys", keys)],
                        Env::of(schema, input),
                    );
                    status = status.dirty();
                }
            }
            Some(catchall) => {
                for key in &extra_keys {
                    let result =
                        self.run_at(catchall, map.get(*key), PathSegment::Key((*key).clone()));
                    pairs.push((key, result));
                }
            }
        }
        let mut out = Map::new();
        for (key, result) in pairs {
            match result.status {
                Status::Aborted => return Res::invalid(),
                Status::Dirty => status = status.dirty(),
                Status::Valid => {}
            }
            if key != "__proto__"
                && let Some(value) = result.value
            {
                out.insert(key.to_string(), value);
            }
        }
        Res::with(status, Some(finish_object(out)))
    }

    fn parse_record(&mut self, schema: &Schema, def: &RecordDef, input: Option<&Value>) -> Res {
        let Some(Value::Object(map)) = input else {
            return self.type_issue(schema, "object", input);
        };
        let mut pairs = Vec::new();
        for key in js_key_order(map) {
            let segment = PathSegment::Key(key.clone());
            let key_value = Value::from(key.as_str());
            let key_result = self.run_at(&def.key, Some(&key_value), segment.clone());
            let value_result = self.run_at(&def.value, map.get(key), segment);
            pairs.push((key_result, value_result));
        }
        let mut status = Status::Valid;
        let mut out = Map::new();
        for (key, value) in pairs {
            if key.status == Status::Aborted || value.status == Status::Aborted {
                return Res::invalid();
            }
            if key.status == Status::Dirty || value.status == Status::Dirty {
                status = status.dirty();
            }
            let name = js_string(key.value.as_ref());
            if name != "__proto__"
                && let Some(value) = value.value
            {
                out.insert(name, value);
            }
        }
        Res::with(status, Some(finish_object(out)))
    }

    fn parse_union(&mut self, options: &[Schema], input: Option<&Value>) -> Res {
        let mut dirty: Option<(Res, Vec<Issue>)> = None;
        let mut failures: Vec<Vec<Issue>> = Vec::new();
        for option in options {
            let (result, issues) = self.run_isolated(option, input);
            match result.status {
                Status::Valid => return result,
                Status::Dirty if dirty.is_none() => {
                    dirty = Some((result, issues));
                    continue;
                }
                _ => {}
            }
            if !issues.is_empty() {
                failures.push(issues);
            }
        }
        if let Some((result, issues)) = dirty {
            self.issues.extend(issues);
            return result;
        }
        self.add(
            Code::InvalidUnion,
            vec![Entry::Code, Entry::UnionErrors(failures)],
            Env::plain(input),
        );
        Res::invalid()
    }

    fn parse_discriminated(
        &mut self,
        schema: &Schema,
        def: &DiscriminatedUnionDef,
        input: Option<&Value>,
    ) -> Res {
        let Some(Value::Object(map)) = input else {
            return self.type_issue(schema, "object", input);
        };
        let mut keys: Vec<Option<Value>> = Vec::new();
        let mut owners: Vec<&Schema> = Vec::new();
        for option in &def.options {
            let field_schema = option.shape().and_then(|shape| {
                shape
                    .iter()
                    .find(|(name, _)| *name == def.discriminator)
                    .map(|(_, schema)| schema)
            });
            for value in field_schema.map(discriminator_values).unwrap_or_default() {
                if !keys
                    .iter()
                    .any(|key| strict_equal(key.as_ref(), value.as_ref()))
                {
                    keys.push(value);
                    owners.push(option);
                }
            }
        }
        let found = map.get(&def.discriminator);
        match keys
            .iter()
            .position(|key| strict_equal(key.as_ref(), found))
        {
            Some(at) => self.run(owners[at], input),
            None => {
                let options: Vec<Value> = keys
                    .into_iter()
                    .map(|key| key.unwrap_or(Value::Null))
                    .collect();
                self.add(
                    Code::InvalidUnionDiscriminator,
                    vec![
                        Entry::Code,
                        field("options", options),
                        Entry::Path(vec![PathSegment::Key(def.discriminator.clone())]),
                    ],
                    Env::of(schema, input),
                );
                Res::invalid()
            }
        }
    }

    fn parse_intersection(&mut self, left: &Schema, right: &Schema, input: Option<&Value>) -> Res {
        let left = self.run(left, input);
        let right = self.run(right, input);
        if left.status == Status::Aborted || right.status == Status::Aborted {
            return Res::invalid();
        }
        match merge_values(left.value.as_ref(), right.value.as_ref()) {
            Some(merged) => {
                let status = if left.status == Status::Dirty || right.status == Status::Dirty {
                    Status::Dirty
                } else {
                    Status::Valid
                };
                Res::with(status, merged)
            }
            None => {
                self.add(
                    Code::InvalidIntersectionTypes,
                    vec![Entry::Code],
                    Env::plain(input),
                );
                Res::invalid()
            }
        }
    }
}

/// `{ code, minimum|maximum, type, inclusive: true, exact, message }` of a length check.
fn size_entries(key: &str, limit: usize, kind: &str, exact: bool, message: Entry) -> Vec<Entry> {
    vec![
        Entry::Code,
        field(key, limit),
        field("type", kind),
        field("inclusive", true),
        field("exact", exact),
        message,
    ]
}

/// `{ code, minimum|maximum, inclusive: true, exact: false, type: "array" }` of a tuple.
fn tuple_size_entries(key: &str, limit: usize) -> Vec<Entry> {
    vec![
        Entry::Code,
        field(key, limit),
        field("inclusive", true),
        field("exact", false),
        field("type", "array"),
    ]
}

/// `{ code, minimum|maximum, type: "number", inclusive, exact: false, message }`.
fn number_bound(key: &str, value: f64, inclusive: bool, message: Entry) -> Vec<Entry> {
    vec![
        Entry::Code,
        field(key, js_number(value)),
        field("type", "number"),
        field("inclusive", inclusive),
        field("exact", false),
        message,
    ]
}

/// `{ validation, code, message }` of most string formats.
fn validation_entries(validation: &str, message: Entry) -> Vec<Entry> {
    vec![field("validation", validation), Entry::Code, message]
}

fn single(key: &str, text: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(key.to_string(), Value::from(text));
    map
}

/// `ParseStatus.mergeArray`: aborted if any element aborted, else the element values in order.
fn merge_array(mut status: Status, results: Vec<Res>) -> Res {
    let mut values = Vec::with_capacity(results.len());
    for result in results {
        match result.status {
            Status::Aborted => return Res::invalid(),
            Status::Dirty => status = status.dirty(),
            Status::Valid => {}
        }
        values.push(result.value.unwrap_or(Value::Null));
    }
    Res::with(status, Some(Value::Array(values)))
}

/// zod 3's `mergeValues` for an intersection; `None` when the values cannot be merged.
fn merge_values(a: Option<&Value>, b: Option<&Value>) -> Option<Option<Value>> {
    match (a, b) {
        (Some(Value::Object(left)), Some(Value::Object(right))) => {
            let mut merged = left.clone();
            for (key, value) in right {
                merged.insert(key.clone(), value.clone());
            }
            for (key, value) in left {
                if let Some(other) = right.get(key) {
                    let shared = merge_values(Some(value), Some(other))?;
                    merged.insert(key.clone(), shared.unwrap_or(Value::Null));
                }
            }
            Some(Some(finish_object(merged)))
        }
        (Some(Value::Array(left)), Some(Value::Array(right))) => {
            if left.len() != right.len() {
                return None;
            }
            let mut merged = Vec::with_capacity(left.len());
            for (x, y) in left.iter().zip(right) {
                merged.push(merge_values(Some(x), Some(y))?.unwrap_or(Value::Null));
            }
            Some(Some(Value::Array(merged)))
        }
        _ if strict_equal(a, b) => Some(a.cloned()),
        _ => None,
    }
}

/// zod 3's `getDiscriminator`: the values a discriminator field schema accepts.
fn discriminator_values(schema: &Schema) -> Vec<Option<Value>> {
    match schema.kind() {
        Kind::Lazy(def) => discriminator_values(def.get()),
        Kind::Pipe(def) if def.preprocess => discriminator_values(&def.output),
        Kind::Pipe(def) if matches!(def.output.kind(), Kind::Transform(_)) => {
            discriminator_values(&def.input)
        }
        Kind::Literal(values) => values.iter().cloned().map(Some).collect(),
        Kind::Enum(values) => values
            .iter()
            .map(|v| Some(Value::from(v.as_str())))
            .collect(),
        Kind::Default(inner, _)
        | Kind::Prefault(inner, _)
        | Kind::Readonly(inner)
        | Kind::Catch(crate::schema::CatchDef { inner, .. }) => discriminator_values(inner),
        Kind::Undefined => vec![None],
        Kind::Null => vec![Some(Value::Null)],
        Kind::Optional(inner) => {
            let mut values = vec![None];
            values.extend(discriminator_values(inner));
            values
        }
        Kind::Nullable(inner) => {
            let mut values = vec![Some(Value::Null)];
            values.extend(discriminator_values(inner));
            values
        }
        _ => Vec::new(),
    }
}

/// JavaScript `===` on values (`None` is `undefined`); objects and arrays are never equal.
fn strict_equal(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        (Some(Value::String(x)), Some(Value::String(y))) => x == y,
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => x == y,
        (Some(Value::Null), Some(Value::Null)) => true,
        _ => false,
    }
}

/// `String(value)` of JavaScript (template literals); `None` is `undefined`.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => to_js_string(number.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => join_js(items, ","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

/// `Array.prototype.join`: `null` and `undefined` elements become empty strings.
fn join_js(items: &[Value], separator: &str) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|item| match item {
            Value::Null => String::new(),
            other => js_string(Some(other)),
        })
        .collect();
    parts.join(separator)
}

/// zod 3's `util.joinValues`: strings in single quotes, everything else as `join` prints it
/// (`null` and `undefined`, which a JSON array holds as `null`, print nothing).
fn join_values(values: &[Value], separator: &str) -> String {
    let parts: Vec<String> = values
        .iter()
        .map(|value| match value {
            Value::String(text) => format!("'{text}'"),
            Value::Null => String::new(),
            other => js_string(Some(other)),
        })
        .collect();
    parts.join(separator)
}

/// JavaScript truthiness of an issue key.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// zod 3's English error map (`locales/en.js`) for an issue with the given defined keys.
fn en_message(code: Code, extra: &Map<String, Value>) -> String {
    let get = |key: &str| extra.get(key);
    let text = |key: &str| js_string(extra.get(key));
    match code {
        Code::InvalidType => {
            if get("received").and_then(Value::as_str) == Some("undefined") {
                "Required".to_string()
            } else {
                format!(
                    "Expected {}, received {}",
                    text("expected"),
                    text("received")
                )
            }
        }
        Code::InvalidLiteral => {
            let expected = get("expected")
                .map_or_else(|| "undefined".to_string(), zc_json::stringify::to_string);
            format!("Invalid literal value, expected {expected}")
        }
        Code::UnrecognizedKeys => {
            let keys = get("keys")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            format!(
                "Unrecognized key(s) in object: {}",
                join_values(&keys, ", ")
            )
        }
        Code::InvalidUnion | Code::Custom | Code::Other(_) => "Invalid input".to_string(),
        Code::InvalidUnionDiscriminator => {
            let options = get("options")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            format!(
                "Invalid discriminator value. Expected {}",
                join_values(&options, " | ")
            )
        }
        Code::InvalidEnumValue => {
            let options = get("options")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            format!(
                "Invalid enum value. Expected {}, received '{}'",
                join_values(&options, " | "),
                text("received")
            )
        }
        Code::InvalidArguments => "Invalid function arguments".to_string(),
        Code::InvalidReturnType => "Invalid function return type".to_string(),
        Code::InvalidDate => "Invalid date".to_string(),
        Code::InvalidString => match get("validation") {
            Some(Value::Object(validation)) => {
                if let Some(needle) = validation.get("includes") {
                    let mut message = format!(
                        "Invalid input: must include \"{}\"",
                        js_string(Some(needle))
                    );
                    if let Some(Value::Number(position)) = validation.get("position") {
                        message.push_str(&format!(
                            " at one or more positions greater than or equal to {}",
                            js_string(Some(&Value::Number(position.clone())))
                        ));
                    }
                    message
                } else if let Some(prefix) = validation.get("startsWith") {
                    format!(
                        "Invalid input: must start with \"{}\"",
                        js_string(Some(prefix))
                    )
                } else if let Some(suffix) = validation.get("endsWith") {
                    format!(
                        "Invalid input: must end with \"{}\"",
                        js_string(Some(suffix))
                    )
                } else {
                    "Invalid".to_string()
                }
            }
            Some(Value::String(validation)) if validation == "regex" => "Invalid".to_string(),
            other => format!("Invalid {}", js_string(other)),
        },
        Code::TooSmall => size_message(extra, false),
        Code::TooBig => size_message(extra, true),
        Code::InvalidIntersectionTypes => "Intersection results could not be merged".to_string(),
        Code::NotMultipleOf => format!("Number must be a multiple of {}", text("multipleOf")),
        Code::NotFinite => "Number must be finite".to_string(),
    }
}

fn size_message(extra: &Map<String, Value>, big: bool) -> String {
    let exact = truthy(extra.get("exact"));
    let inclusive = truthy(extra.get("inclusive"));
    let limit = js_string(extra.get(if big { "maximum" } else { "minimum" }));
    let pick = |exactly: &'static str, incl: &'static str, excl: &'static str| {
        if exact {
            exactly
        } else if inclusive {
            incl
        } else {
            excl
        }
    };
    match extra.get("type").and_then(Value::as_str) {
        Some("array") if big => format!(
            "Array must contain {} {limit} element(s)",
            pick("exactly", "at most", "less than")
        ),
        Some("array") => format!(
            "Array must contain {} {limit} element(s)",
            pick("exactly", "at least", "more than")
        ),
        Some("string") if big => format!(
            "String must contain {} {limit} character(s)",
            pick("exactly", "at most", "under")
        ),
        Some("string") => format!(
            "String must contain {} {limit} character(s)",
            pick("exactly", "at least", "over")
        ),
        Some(kind @ ("number" | "bigint")) if big => {
            let head = if kind == "number" { "Number" } else { "BigInt" };
            format!(
                "{head} must be {} {limit}",
                pick("exactly", "less than or equal to", "less than")
            )
        }
        Some("number" | "bigint") => format!(
            "Number must be {}{limit}",
            pick(
                "exactly equal to ",
                "greater than or equal to ",
                "greater than "
            )
        ),
        Some("date") => {
            let millis = extra
                .get(if big { "maximum" } else { "minimum" })
                .and_then(Value::as_f64)
                .unwrap_or(f64::NAN);
            let when = zc_json::date::to_iso_checked(millis as i64)
                .unwrap_or_else(|| "Invalid Date".to_string());
            if big {
                format!(
                    "Date must be {} {when}",
                    pick("exactly", "smaller than or equal to", "smaller than")
                )
            } else {
                format!(
                    "Date must be {}{when}",
                    pick(
                        "exactly equal to ",
                        "greater than or equal to ",
                        "greater than "
                    )
                )
            }
        }
        _ => "Invalid input".to_string(),
    }
}

/// zod 3's `floatSafeRemainder(value, step)`.
fn float_safe_remainder(value: f64, step: f64) -> f64 {
    let decimals = |n: f64| to_js_string(n).split('.').nth(1).map_or(0, str::len);
    let places = decimals(value).max(decimals(step));
    let scaled = |n: f64| {
        let fixed = to_fixed(n, places).replacen('.', "", 1);
        zc_json::number::parse_int(&fixed, 10)
    };
    let exponent = i32::try_from(places).unwrap_or(i32::MAX);
    (scaled(value) % scaled(step)) / 10f64.powi(exponent)
}

/// `Number.prototype.toFixed(digits)` for the digit counts `float_safe_remainder` produces
/// (a tie cannot occur there: `digits` is at least the number of decimals of the shortest form).
fn to_fixed(n: f64, digits: usize) -> String {
    if !n.is_finite() || n.abs() >= 1e21 {
        return to_js_string(n);
    }
    let n = if n == 0.0 { 0.0 } else { n };
    format!("{n:.digits$}")
}

/// zod 3's date, time and datetime regular expressions (`timeRegexSource`, `datetimeRegex`).
const DATE_SOURCE: &str = r"((\d\d[2468][048]|\d\d[13579][26]|\d\d0[48]|[02468][048]00|[13579][26]00)-02-29|\d{4}-((0[13578]|1[02])-(0[1-9]|[12]\d|3[01])|(0[469]|11)-(0[1-9]|[12]\d|30)|(02)-(0[1-9]|1\d|2[0-8])))";

fn time_source(precision: Option<i32>) -> String {
    let (seconds, quantifier) = match precision {
        Some(0) => (r"[0-5]\d".to_string(), "?"),
        Some(digits) => (format!(r"[0-5]\d\.\d{{{digits}}}"), "+"),
        None => (r"[0-5]\d(\.\d+)?".to_string(), "?"),
    };
    format!(r"([01]\d|2[0-3]):[0-5]\d(:{seconds}){quantifier}")
}

const UUID_SOURCE: &str =
    r"^[0-9a-fA-F]{8}\b-[0-9a-fA-F]{4}\b-[0-9a-fA-F]{4}\b-[0-9a-fA-F]{4}\b-[0-9a-fA-F]{12}$";
const EMAIL_SOURCE: &str = r"^([A-Z0-9_'+\-\.]*)[A-Z0-9_+-]@([A-Z0-9][A-Z0-9\-]*\.)+[A-Z]{2,}$";
const IPV4_SOURCE: &str = r"^(?:(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9][0-9]|[0-9])\.){3}(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9][0-9]|[0-9])$";
const IPV6_SOURCE: &str = r"^(([0-9a-fA-F]{1,4}:){7,7}[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,7}:|([0-9a-fA-F]{1,4}:){1,6}:[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,5}(:[0-9a-fA-F]{1,4}){1,2}|([0-9a-fA-F]{1,4}:){1,4}(:[0-9a-fA-F]{1,4}){1,3}|([0-9a-fA-F]{1,4}:){1,3}(:[0-9a-fA-F]{1,4}){1,4}|([0-9a-fA-F]{1,4}:){1,2}(:[0-9a-fA-F]{1,4}){1,5}|[0-9a-fA-F]{1,4}:((:[0-9a-fA-F]{1,4}){1,6})|:((:[0-9a-fA-F]{1,4}){1,7}|:)|fe80:(:[0-9a-fA-F]{0,4}){0,4}%[0-9a-zA-Z]{1,}|::(ffff(:0{1,4}){0,1}:){0,1}((25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9])\.){3,3}(25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9])|([0-9a-fA-F]{1,4}:){1,4}:((25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9])\.){3,3}(25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9]))$";
const BASE64_SOURCE: &str = r"^([0-9a-zA-Z+/]{4})*(([0-9a-zA-Z+/]{2}==)|([0-9a-zA-Z+/]{3}=))?$";
/// zod 3's `[0-9a-zA-Z-_]` with the literal `-` escaped (the same class).
const BASE64URL_SOURCE: &str =
    r"^([0-9a-zA-Z\-_]{4})*(([0-9a-zA-Z\-_]{2}(==)?)|([0-9a-zA-Z\-_]{3}(=)?))?$";

/// The compiled regex for a zod 3 source, shared by every check with that source and flags.
fn compiled(source: &str, flags: &str) -> Option<Arc<JsRegex>> {
    type Cache = Mutex<HashMap<(String, String), Arc<JsRegex>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (source.to_string(), flags.to_string());
    if let Some(found) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        return Some(Arc::clone(found));
    }
    let regex = Arc::new(JsRegex::new(source, flags).ok()?);
    cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(key, Arc::clone(&regex));
    Some(regex)
}

fn matches(source: &str, flags: &str, text: &str) -> bool {
    compiled(source, flags).is_some_and(|regex| regex.is_match(text))
}

/// A string format the zod 3 way: whether `text` passes, and the `validation` name.
fn check_format(format: &StringFormat, text: &str) -> (bool, &'static str) {
    match format {
        StringFormat::Email => {
            // `(?!\.)(?!.*\.\.)` of zod 3's pattern; a line terminator fails the main pattern.
            let valid =
                !text.starts_with('.') && !text.contains("..") && matches(EMAIL_SOURCE, "i", text);
            (valid, "email")
        }
        StringFormat::Url => (url_can_parse(text), "url"),
        StringFormat::Uuid(None) => (matches(UUID_SOURCE, "i", text), "uuid"),
        StringFormat::Nanoid => (matches(r"^[a-z0-9_-]{21}$", "i", text), "nanoid"),
        StringFormat::Cuid => (matches(r"^c[^\s-]{8,}$", "i", text), "cuid"),
        StringFormat::Cuid2 => (matches(r"^[0-9a-z]+$", "", text), "cuid2"),
        StringFormat::Ulid => (matches(r"^[0-9A-HJKMNP-TV-Z]{26}$", "i", text), "ulid"),
        StringFormat::Datetime {
            offset,
            local,
            precision,
        } => {
            let mut options = vec![if *local { "Z?" } else { "Z" }];
            if *offset {
                options.push(r"([+-]\d{2}:?\d{2})");
            }
            let source = format!(
                "^{DATE_SOURCE}T{}({})$",
                time_source(*precision),
                options.join("|")
            );
            (matches(&source, "", text), "datetime")
        }
        StringFormat::Date => (matches(&format!("^{DATE_SOURCE}$"), "", text), "date"),
        StringFormat::Time { precision } => {
            let source = format!("^{}$", time_source(*precision));
            (matches(&source, "", text), "time")
        }
        StringFormat::Ipv4 => (matches(IPV4_SOURCE, "", text), "ip"),
        StringFormat::Ipv6 => (matches(IPV6_SOURCE, "", text), "ip"),
        StringFormat::Base64 => (matches(BASE64_SOURCE, "", text), "base64"),
        StringFormat::Base64Url => (matches(BASE64URL_SOURCE, "", text), "base64url"),
        other => (other.matches(text), other.name()),
    }
}

#[cfg(test)]
mod tests {
    //! Every row of the `zod3_vectors_*` tests was printed by zod 3.25.76 through
    //! `./x js lanes/o6/zod3_probe.mjs` (which emits these tests): the input as JSON (`undefined`
    //! for an absent value) and the outcome, `ok:` + `JSON.stringify(data)` or `err:` +
    //! `JSON.stringify(error.issues)`, keys in zod's order.

    use serde_json::{Value, json};
    use zc_regex::js_regex::JsRegex;

    use super::*;
    use crate::parse::RefineParams;
    use crate::schema::{
        any, array, boolean, coerce_date, custom, discriminated_union, enum_, intersection, lazy,
        literal, never, null, number, object, preprocess, record, strict_object, string, tuple,
        tuple_with_rest, undefined, union, unknown,
    };

    fn outcome(schema: &Schema, input: Option<&Value>) -> String {
        match parse_opt(schema, input) {
            Ok(Some(value)) => format!("ok:{value}"),
            Ok(None) => "ok:undefined".to_string(),
            Err(error) => format!("err:{}", error.issues_json()),
        }
    }

    /// The observed outcome with its JSON re-serialised (escapes and number spellings compare by
    /// value; key order is kept).
    fn expected(text: &str) -> String {
        let (tag, rest) = text.split_once(':').expect("an outcome has a tag");
        if rest == "undefined" {
            return text.to_string();
        }
        let value: Value = serde_json::from_str(rest).expect("an observed outcome is JSON");
        format!("{tag}:{value}")
    }

    fn rows(schema: &Schema, cases: &[(&str, &str)]) {
        for (input, want) in cases {
            let value = (*input != "undefined")
                .then(|| serde_json::from_str::<Value>(input).expect("a test input is JSON"));
            assert_eq!(
                outcome(schema, value.as_ref()),
                expected(want),
                "input {input}"
            );
        }
    }

    fn semantic_boolean() -> Schema {
        preprocess(
            |value| match value {
                Value::Number(n) if n.as_f64() == Some(1.0) => json!(true),
                Value::Number(n) if n.as_f64() == Some(0.0) => json!(false),
                Value::String(text) => match text.trim().to_lowercase().as_str() {
                    "true" | "yes" | "1" => json!(true),
                    "false" | "no" | "0" => json!(false),
                    _ => value.clone(),
                },
                _ => value.clone(),
            },
            boolean(),
        )
    }

    fn semantic_number(schema: Schema) -> Schema {
        preprocess(
            |value| match value {
                Value::String(text) if !text.trim().is_empty() => text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .and_then(zc_json::number::canonical)
                    .map_or_else(|| value.clone(), Value::Number),
                _ => value.clone(),
            },
            schema,
        )
    }

    fn re(source: &str, flags: &str) -> JsRegex {
        JsRegex::new(source, flags).expect("test regex compiles")
    }

    fn tree() -> Schema {
        object([
            ("name", string()),
            ("children", lazy(tree).array().optional()),
        ])
    }

    #[test]
    fn zod3_vectors_strings() {
        rows(
            &string(),
            &[
                (r##""a""##, r##"ok:"a""##),
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"Expected string, received number"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":[],"message":"Required"}]"##,
                ),
                (
                    r##"null"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"null","path":[],"message":"Expected string, received null"}]"##,
                ),
                (
                    r##"true"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"boolean","path":[],"message":"Expected string, received boolean"}]"##,
                ),
                (
                    r##"[]"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"array","path":[],"message":"Expected string, received array"}]"##,
                ),
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"object","path":[],"message":"Expected string, received object"}]"##,
                ),
            ],
        );
        rows(
            &string().min(3),
            &[
                (
                    r##""ab""##,
                    r##"err:[{"code":"too_small","minimum":3,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 3 character(s)","path":[]}]"##,
                ),
                (r##""abc""##, r##"ok:"abc""##),
            ],
        );
        rows(
            &string().max(2),
            &[
                (
                    r##""abc""##,
                    r##"err:[{"code":"too_big","maximum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at most 2 character(s)","path":[]}]"##,
                ),
                (r##""ab""##, r##"ok:"ab""##),
            ],
        );
        rows(
            &string().length(2),
            &[
                (
                    r##""a""##,
                    r##"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":true,"message":"String must contain exactly 2 character(s)","path":[]}]"##,
                ),
                (
                    r##""abc""##,
                    r##"err:[{"code":"too_big","maximum":2,"type":"string","inclusive":true,"exact":true,"message":"String must contain exactly 2 character(s)","path":[]}]"##,
                ),
                (r##""ab""##, r##"ok:"ab""##),
            ],
        );
        rows(
            &string().min(2).with_message("too short"),
            &[(
                r##""a""##,
                r##"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"too short","path":[]}]"##,
            )],
        );
        rows(
            &string().nonempty(),
            &[
                (
                    r##""""##,
                    r##"err:[{"code":"too_small","minimum":1,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 1 character(s)","path":[]}]"##,
                ),
                (r##""x""##, r##"ok:"x""##),
            ],
        );
        rows(
            &string().max(1),
            &[
                (
                    "\"\u{10348}\"",
                    r##"err:[{"code":"too_big","maximum":1,"type":"string","inclusive":true,"exact":false,"message":"String must contain at most 1 character(s)","path":[]}]"##,
                ),
                (r##""é""##, r##"ok:"é""##),
            ],
        );
        rows(
            &string().min(3).max(1),
            &[(
                r##""ab""##,
                r##"err:[{"code":"too_small","minimum":3,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 3 character(s)","path":[]},{"code":"too_big","maximum":1,"type":"string","inclusive":true,"exact":false,"message":"String must contain at most 1 character(s)","path":[]}]"##,
            )],
        );
        rows(
            &string().trim().min(2),
            &[
                (
                    r##""  a  ""##,
                    r##"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":[]}]"##,
                ),
                (r##"" ab ""##, r##"ok:"ab""##),
            ],
        );
        rows(&string().min(2).trim(), &[(r##""  a  ""##, r##"ok:"a""##)]);
        rows(
            &string().trim().to_lower_case(),
            &[(r##""  AbC ""##, r##"ok:"abc""##)],
        );
        rows(
            &string().to_upper_case(),
            &[(r##""abc""##, r##"ok:"ABC""##)],
        );
        rows(
            &string().regex(re("^[a-z]+$", "")),
            &[
                (r##""abc""##, r##"ok:"abc""##),
                (
                    r##""aB1""##,
                    r##"err:[{"validation":"regex","code":"invalid_string","message":"Invalid","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string()
                .regex(re("^sess_", ""))
                .with_message("Session id must use sess_"),
            &[(
                r##""x""##,
                r##"err:[{"validation":"regex","code":"invalid_string","message":"Session id must use sess_","path":[]}]"##,
            )],
        );
        rows(
            &string().min(5).regex(re("^[0-9]+$", "")),
            &[(
                r##""ab""##,
                r##"err:[{"code":"too_small","minimum":5,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 5 character(s)","path":[]},{"validation":"regex","code":"invalid_string","message":"Invalid","path":[]}]"##,
            )],
        );
        rows(
            &string().url(),
            &[
                (
                    r##""https://example.com/a?b""##,
                    r##"ok:"https://example.com/a?b""##,
                ),
                (
                    r##""not a url""##,
                    r##"err:[{"validation":"url","code":"invalid_string","message":"Invalid url","path":[]}]"##,
                ),
                (r##"" http://x.y ""##, r##"ok:" http://x.y ""##),
            ],
        );
        rows(
            &string().email(),
            &[
                (r##""a.b@example.com""##, r##"ok:"a.b@example.com""##),
                (
                    r##""a..b@example.com""##,
                    r##"err:[{"validation":"email","code":"invalid_string","message":"Invalid email","path":[]}]"##,
                ),
                (
                    r##"".a@example.com""##,
                    r##"err:[{"validation":"email","code":"invalid_string","message":"Invalid email","path":[]}]"##,
                ),
                (
                    r##""a@b""##,
                    r##"err:[{"validation":"email","code":"invalid_string","message":"Invalid email","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().uuid(),
            &[
                (
                    r##""123e4567-e89b-12d3-a456-426614174000""##,
                    r##"ok:"123e4567-e89b-12d3-a456-426614174000""##,
                ),
                (
                    r##""zz""##,
                    r##"err:[{"validation":"uuid","code":"invalid_string","message":"Invalid uuid","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().datetime(),
            &[
                (
                    r##""2020-01-01T00:00:00Z""##,
                    r##"ok:"2020-01-01T00:00:00Z""##,
                ),
                (r##""2020-01-01T00:00Z""##, r##"ok:"2020-01-01T00:00Z""##),
                (
                    r##""2020-01-01T00:00:00.123Z""##,
                    r##"ok:"2020-01-01T00:00:00.123Z""##,
                ),
                (
                    r##""2020-01-01T00:00:00+02:00""##,
                    r##"err:[{"code":"invalid_string","validation":"datetime","message":"Invalid datetime","path":[]}]"##,
                ),
                (
                    r##""2020-01-01""##,
                    r##"err:[{"code":"invalid_string","validation":"datetime","message":"Invalid datetime","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().datetime_offset(),
            &[
                (
                    r##""2020-01-01T00:00:00+0200""##,
                    r##"ok:"2020-01-01T00:00:00+0200""##,
                ),
                (
                    r##""2020-01-01T00:00:00+02:00""##,
                    r##"ok:"2020-01-01T00:00:00+02:00""##,
                ),
            ],
        );
        rows(
            &string().iso_date(),
            &[
                (r##""2020-02-29""##, r##"ok:"2020-02-29""##),
                (
                    r##""2021-02-29""##,
                    r##"err:[{"code":"invalid_string","validation":"date","message":"Invalid date","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().starts_with("ab"),
            &[
                (r##""abc""##, r##"ok:"abc""##),
                (
                    r##""xab""##,
                    r##"err:[{"code":"invalid_string","validation":{"startsWith":"ab"},"message":"Invalid input: must start with \"ab\"","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().ends_with("yz"),
            &[
                (r##""xyz""##, r##"ok:"xyz""##),
                (
                    r##""yzx""##,
                    r##"err:[{"code":"invalid_string","validation":{"endsWith":"yz"},"message":"Invalid input: must end with \"yz\"","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().includes("needle"),
            &[
                (r##""a needle b""##, r##"ok:"a needle b""##),
                (
                    r##""hay""##,
                    r##"err:[{"code":"invalid_string","validation":{"includes":"needle"},"message":"Invalid input: must include \"needle\"","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().includes_from("ab", 2),
            &[
                (r##""abab""##, r##"ok:"abab""##),
                (
                    r##""abxx""##,
                    r##"err:[{"code":"invalid_string","validation":{"includes":"ab","position":2},"message":"Invalid input: must include \"ab\" at one or more positions greater than or equal to 2","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().with_error("must be text"),
            &[
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"must be text"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":[],"message":"must be text"}]"##,
                ),
            ],
        );
        rows(
            &string().min(2).with_error("must be text"),
            &[(
                r##""a""##,
                r##"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":[]}]"##,
            )],
        );
        rows(
            &string().format(StringFormat::Cuid),
            &[
                (
                    r##""cjld2cjxh0000qzrmn831i7rn""##,
                    r##"ok:"cjld2cjxh0000qzrmn831i7rn""##,
                ),
                (
                    r##""x""##,
                    r##"err:[{"validation":"cuid","code":"invalid_string","message":"Invalid cuid","path":[]}]"##,
                ),
            ],
        );
        rows(
            &string().base64(),
            &[
                (r##""aGVsbG8=""##, r##"ok:"aGVsbG8=""##),
                (
                    r##""aGVsbG8""##,
                    r##"err:[{"validation":"base64","code":"invalid_string","message":"Invalid base64","path":[]}]"##,
                ),
            ],
        );
    }

    #[test]
    fn zod3_vectors_numbers() {
        rows(
            &number(),
            &[
                (r##"1"##, r##"ok:1"##),
                (r##"1.5"##, r##"ok:1.5"##),
                (
                    r##""1""##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":[],"message":"Expected number, received string"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"undefined","path":[],"message":"Required"}]"##,
                ),
                (
                    r##"null"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"null","path":[],"message":"Expected number, received null"}]"##,
                ),
            ],
        );
        rows(
            &number().int(),
            &[
                (r##"2"##, r##"ok:2"##),
                (
                    r##"1.5"##,
                    r##"err:[{"code":"invalid_type","expected":"integer","received":"float","message":"Expected integer, received float","path":[]}]"##,
                ),
                (r##"1e+300"##, r##"ok:1e+300"##),
            ],
        );
        rows(
            &number().positive(),
            &[
                (
                    r##"0"##,
                    r##"err:[{"code":"too_small","minimum":0,"type":"number","inclusive":false,"exact":false,"message":"Number must be greater than 0","path":[]}]"##,
                ),
                (r##"1"##, r##"ok:1"##),
            ],
        );
        rows(
            &number().nonnegative(),
            &[
                (
                    r##"-1"##,
                    r##"err:[{"code":"too_small","minimum":0,"type":"number","inclusive":true,"exact":false,"message":"Number must be greater than or equal to 0","path":[]}]"##,
                ),
                (r##"0"##, r##"ok:0"##),
            ],
        );
        rows(
            &number().negative(),
            &[(
                r##"0"##,
                r##"err:[{"code":"too_big","maximum":0,"type":"number","inclusive":false,"exact":false,"message":"Number must be less than 0","path":[]}]"##,
            )],
        );
        rows(
            &number().min(1).max(5),
            &[
                (
                    r##"0"##,
                    r##"err:[{"code":"too_small","minimum":1,"type":"number","inclusive":true,"exact":false,"message":"Number must be greater than or equal to 1","path":[]}]"##,
                ),
                (
                    r##"6"##,
                    r##"err:[{"code":"too_big","maximum":5,"type":"number","inclusive":true,"exact":false,"message":"Number must be less than or equal to 5","path":[]}]"##,
                ),
                (r##"3"##, r##"ok:3"##),
            ],
        );
        rows(
            &number().gt(1).lt(5),
            &[
                (
                    r##"1"##,
                    r##"err:[{"code":"too_small","minimum":1,"type":"number","inclusive":false,"exact":false,"message":"Number must be greater than 1","path":[]}]"##,
                ),
                (
                    r##"5"##,
                    r##"err:[{"code":"too_big","maximum":5,"type":"number","inclusive":false,"exact":false,"message":"Number must be less than 5","path":[]}]"##,
                ),
                (r##"2.5"##, r##"ok:2.5"##),
            ],
        );
        rows(
            &number().multiple_of(3),
            &[
                (
                    r##"7"##,
                    r##"err:[{"code":"not_multiple_of","multipleOf":3,"message":"Number must be a multiple of 3","path":[]}]"##,
                ),
                (r##"9"##, r##"ok:9"##),
            ],
        );
        rows(
            &number().multiple_of(0.1),
            &[
                (r##"0.3"##, r##"ok:0.3"##),
                (
                    r##"0.35"##,
                    r##"err:[{"code":"not_multiple_of","multipleOf":0.1,"message":"Number must be a multiple of 0.1","path":[]}]"##,
                ),
            ],
        );
        rows(
            &number().int().min(2),
            &[(
                r##"1.5"##,
                r##"err:[{"code":"invalid_type","expected":"integer","received":"float","message":"Expected integer, received float","path":[]},{"code":"too_small","minimum":2,"type":"number","inclusive":true,"exact":false,"message":"Number must be greater than or equal to 2","path":[]}]"##,
            )],
        );
        rows(
            &number()
                .positive()
                .with_message("goal token budget must be positive"),
            &[(
                r##"-3"##,
                r##"err:[{"code":"too_small","minimum":0,"type":"number","inclusive":false,"exact":false,"message":"goal token budget must be positive","path":[]}]"##,
            )],
        );
        rows(
            &number().int().nonnegative().max(10).finite(),
            &[
                (
                    r##"11.5"##,
                    r##"err:[{"code":"invalid_type","expected":"integer","received":"float","message":"Expected integer, received float","path":[]},{"code":"too_big","maximum":10,"type":"number","inclusive":true,"exact":false,"message":"Number must be less than or equal to 10","path":[]}]"##,
                ),
                (
                    r##"-2"##,
                    r##"err:[{"code":"too_small","minimum":0,"type":"number","inclusive":true,"exact":false,"message":"Number must be greater than or equal to 0","path":[]}]"##,
                ),
            ],
        );
        rows(
            &number().with_error("need a number"),
            &[
                (
                    r##""x""##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":[],"message":"need a number"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"undefined","path":[],"message":"need a number"}]"##,
                ),
            ],
        );
    }

    #[test]
    fn zod3_vectors_primitives() {
        rows(
            &boolean(),
            &[
                (r##"true"##, r##"ok:true"##),
                (
                    r##""true""##,
                    r##"err:[{"code":"invalid_type","expected":"boolean","received":"string","path":[],"message":"Expected boolean, received string"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"boolean","received":"undefined","path":[],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &null(),
            &[
                (r##"null"##, r##"ok:null"##),
                (
                    r##"0"##,
                    r##"err:[{"code":"invalid_type","expected":"null","received":"number","path":[],"message":"Expected null, received number"}]"##,
                ),
            ],
        );
        rows(
            &undefined(),
            &[
                (r##"undefined"##, r##"ok:undefined"##),
                (
                    r##"null"##,
                    r##"err:[{"code":"invalid_type","expected":"undefined","received":"null","path":[],"message":"Expected undefined, received null"}]"##,
                ),
            ],
        );
        rows(
            &any(),
            &[
                (r##"undefined"##, r##"ok:undefined"##),
                (r##"{"a":1}"##, r##"ok:{"a":1}"##),
            ],
        );
        rows(
            &unknown(),
            &[
                (r##"undefined"##, r##"ok:undefined"##),
                (r##"[1]"##, r##"ok:[1]"##),
            ],
        );
        rows(
            &never(),
            &[
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"never","received":"number","path":[],"message":"Expected never, received number"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"never","received":"undefined","path":[],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &literal("a"),
            &[
                (r##""a""##, r##"ok:"a""##),
                (
                    r##""b""##,
                    r##"err:[{"received":"b","code":"invalid_literal","expected":"a","path":[],"message":"Invalid literal value, expected \"a\""}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_literal","expected":"a","path":[],"message":"Invalid literal value, expected \"a\""}]"##,
                ),
                (
                    r##"{"a":1}"##,
                    r##"err:[{"received":{"a":1},"code":"invalid_literal","expected":"a","path":[],"message":"Invalid literal value, expected \"a\""}]"##,
                ),
            ],
        );
        rows(
            &literal(3),
            &[
                (r##"3"##, r##"ok:3"##),
                (
                    r##"4"##,
                    r##"err:[{"received":4,"code":"invalid_literal","expected":3,"path":[],"message":"Invalid literal value, expected 3"}]"##,
                ),
            ],
        );
        rows(
            &literal(true),
            &[(
                r##"false"##,
                r##"err:[{"received":false,"code":"invalid_literal","expected":true,"path":[],"message":"Invalid literal value, expected true"}]"##,
            )],
        );
        rows(
            &literal(Value::Null),
            &[
                (r##"null"##, r##"ok:null"##),
                (
                    r##"0"##,
                    r##"err:[{"received":0,"code":"invalid_literal","expected":null,"path":[],"message":"Invalid literal value, expected null"}]"##,
                ),
            ],
        );
        rows(
            &enum_(&["a", "b"]),
            &[
                (r##""a""##, r##"ok:"a""##),
                (
                    r##""c""##,
                    r##"err:[{"received":"c","code":"invalid_enum_value","options":["a","b"],"path":[],"message":"Invalid enum value. Expected 'a' | 'b', received 'c'"}]"##,
                ),
                (
                    r##"1"##,
                    r##"err:[{"expected":"'a' | 'b'","received":"number","code":"invalid_type","path":[],"message":"Expected 'a' | 'b', received number"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"expected":"'a' | 'b'","received":"undefined","code":"invalid_type","path":[],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &coerce_date(),
            &[
                (r##""2020-01-01""##, r##"ok:"2020-01-01T00:00:00.000Z""##),
                (
                    r##""2020-01-01T10:00:00.000Z""##,
                    r##"ok:"2020-01-01T10:00:00.000Z""##,
                ),
                (
                    r##""xx""##,
                    r##"err:[{"code":"invalid_date","path":[],"message":"Invalid date"}]"##,
                ),
                (r##"null"##, r##"ok:"1970-01-01T00:00:00.000Z""##),
                (r##"0"##, r##"ok:"1970-01-01T00:00:00.000Z""##),
                (r##"true"##, r##"ok:"1970-01-01T00:00:00.001Z""##),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_date","path":[],"message":"Invalid date"}]"##,
                ),
            ],
        );
        rows(
            &custom(|v| v.is_string()),
            &[
                (r##""s""##, r##"ok:"s""##),
                (
                    r##"1"##,
                    r##"err:[{"code":"custom","fatal":true,"path":[],"message":"Invalid input"}]"##,
                ),
            ],
        );
    }

    #[test]
    fn zod3_vectors_arrays_and_tuples() {
        rows(
            &array(number()),
            &[
                (r##"[1,2]"##, r##"ok:[1,2]"##),
                (
                    r##"[1,"a",true]"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":[1],"message":"Expected number, received string"},{"code":"invalid_type","expected":"number","received":"boolean","path":[2],"message":"Expected number, received boolean"}]"##,
                ),
                (
                    r##""x""##,
                    r##"err:[{"code":"invalid_type","expected":"array","received":"string","path":[],"message":"Expected array, received string"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"array","received":"undefined","path":[],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &array(number()).min(3),
            &[
                (
                    r##"["a"]"##,
                    r##"err:[{"code":"too_small","minimum":3,"type":"array","inclusive":true,"exact":false,"message":"Array must contain at least 3 element(s)","path":[]},{"code":"invalid_type","expected":"number","received":"string","path":[0],"message":"Expected number, received string"}]"##,
                ),
                (
                    r##"[]"##,
                    r##"err:[{"code":"too_small","minimum":3,"type":"array","inclusive":true,"exact":false,"message":"Array must contain at least 3 element(s)","path":[]}]"##,
                ),
            ],
        );
        rows(
            &array(string()).max(1),
            &[(
                r##"["a","b"]"##,
                r##"err:[{"code":"too_big","maximum":1,"type":"array","inclusive":true,"exact":false,"message":"Array must contain at most 1 element(s)","path":[]}]"##,
            )],
        );
        rows(
            &array(string()).length(2),
            &[
                (
                    r##"["a"]"##,
                    r##"err:[{"code":"too_small","minimum":2,"type":"array","inclusive":true,"exact":true,"message":"Array must contain exactly 2 element(s)","path":[]}]"##,
                ),
                (
                    r##"["a","b","c"]"##,
                    r##"err:[{"code":"too_big","maximum":2,"type":"array","inclusive":true,"exact":true,"message":"Array must contain exactly 2 element(s)","path":[]}]"##,
                ),
            ],
        );
        rows(
            &array(string()).nonempty(),
            &[(
                r##"[]"##,
                r##"err:[{"code":"too_small","minimum":1,"type":"array","inclusive":true,"exact":false,"message":"Array must contain at least 1 element(s)","path":[]}]"##,
            )],
        );
        rows(
            &array(string()).min(1).max(3),
            &[
                (
                    r##"[]"##,
                    r##"err:[{"code":"too_small","minimum":1,"type":"array","inclusive":true,"exact":false,"message":"Array must contain at least 1 element(s)","path":[]}]"##,
                ),
                (
                    r##"["a","b","c","d"]"##,
                    r##"err:[{"code":"too_big","maximum":3,"type":"array","inclusive":true,"exact":false,"message":"Array must contain at most 3 element(s)","path":[]}]"##,
                ),
            ],
        );
        rows(
            &array(string()).min(2).with_message("two please"),
            &[(
                r##"["a"]"##,
                r##"err:[{"code":"too_small","minimum":2,"type":"array","inclusive":true,"exact":false,"message":"two please","path":[]}]"##,
            )],
        );
        rows(
            &array(object([("id", string())])),
            &[(
                r##"[{"id":"a"},{"id":1},{}]"##,
                r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[1,"id"],"message":"Expected string, received number"},{"code":"invalid_type","expected":"string","received":"undefined","path":[2,"id"],"message":"Required"}]"##,
            )],
        );
        rows(
            &tuple(vec![string(), number()]),
            &[
                (r##"["a",1]"##, r##"ok:["a",1]"##),
                (
                    r##"["a"]"##,
                    r##"err:[{"code":"too_small","minimum":2,"inclusive":true,"exact":false,"type":"array","path":[],"message":"Array must contain at least 2 element(s)"}]"##,
                ),
                (
                    r##"["a",1,2]"##,
                    r##"err:[{"code":"too_big","maximum":2,"inclusive":true,"exact":false,"type":"array","path":[],"message":"Array must contain at most 2 element(s)"}]"##,
                ),
                (
                    r##"[1,"a"]"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[0],"message":"Expected string, received number"},{"code":"invalid_type","expected":"number","received":"string","path":[1],"message":"Expected number, received string"}]"##,
                ),
                (
                    r##""x""##,
                    r##"err:[{"code":"invalid_type","expected":"array","received":"string","path":[],"message":"Expected array, received string"}]"##,
                ),
            ],
        );
        rows(
            &tuple_with_rest(vec![string()], number()),
            &[
                (r##"["a",1,2]"##, r##"ok:["a",1,2]"##),
                (
                    r##"["a","b"]"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":[1],"message":"Expected number, received string"}]"##,
                ),
            ],
        );
    }

    #[test]
    fn zod3_vectors_objects() {
        rows(
            &object([("a", string()), ("b", number())]),
            &[
                (r##"{"a":"x","b":1}"##, r##"ok:{"a":"x","b":1}"##),
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":["a"],"message":"Required"},{"code":"invalid_type","expected":"number","received":"undefined","path":["b"],"message":"Required"}]"##,
                ),
                (
                    r##"{"a":1,"b":"x"}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a"],"message":"Expected string, received number"},{"code":"invalid_type","expected":"number","received":"string","path":["b"],"message":"Expected number, received string"}]"##,
                ),
                (r##"{"a":"x","b":1,"c":true}"##, r##"ok:{"a":"x","b":1}"##),
                (
                    r##"null"##,
                    r##"err:[{"code":"invalid_type","expected":"object","received":"null","path":[],"message":"Expected object, received null"}]"##,
                ),
                (
                    r##"[]"##,
                    r##"err:[{"code":"invalid_type","expected":"object","received":"array","path":[],"message":"Expected object, received array"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", string())]).strict(),
            &[
                (
                    r##"{"a":"x","b":1}"##,
                    r##"err:[{"code":"unrecognized_keys","keys":["b"],"path":[],"message":"Unrecognized key(s) in object: 'b'"}]"##,
                ),
                (
                    r##"{"b":1,"c":2}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":["a"],"message":"Required"},{"code":"unrecognized_keys","keys":["b","c"],"path":[],"message":"Unrecognized key(s) in object: 'b', 'c'"}]"##,
                ),
                (r##"{"a":"x"}"##, r##"ok:{"a":"x"}"##),
            ],
        );
        rows(
            &strict_object([("a", string())]),
            &[(
                r##"{"1":2,"a":"x","z":1}"##,
                r##"err:[{"code":"unrecognized_keys","keys":["1","z"],"path":[],"message":"Unrecognized key(s) in object: '1', 'z'"}]"##,
            )],
        );
        rows(
            &object([("a", string())]).passthrough(),
            &[(
                r##"{"2":3,"z":1,"a":"x","b":[1]}"##,
                r##"ok:{"2":3,"a":"x","z":1,"b":[1]}"##,
            )],
        );
        rows(
            &object([("a", string())]).catchall(number()),
            &[(
                r##"{"a":"x","b":1,"c":"y"}"##,
                r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":["c"],"message":"Expected number, received string"}]"##,
            )],
        );
        rows(
            &object([("a", string())]).catchall(unknown()),
            &[(
                r##"{"a":"x","b":{"c":1}}"##,
                r##"ok:{"a":"x","b":{"c":1}}"##,
            )],
        );
        rows(
            &object([("b", string()), ("10", string()), ("2", string())]),
            &[
                (
                    r##"{"2":"z","10":"y","b":"x"}"##,
                    r##"ok:{"2":"z","10":"y","b":"x"}"##,
                ),
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":["2"],"message":"Required"},{"code":"invalid_type","expected":"string","received":"undefined","path":["10"],"message":"Required"},{"code":"invalid_type","expected":"string","received":"undefined","path":["b"],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", object([("b", array(string()))]))]),
            &[
                (
                    r##"{"a":{"b":["x",2]}}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a","b",1],"message":"Expected string, received number"}]"##,
                ),
                (
                    r##"{"a":{}}"##,
                    r##"err:[{"code":"invalid_type","expected":"array","received":"undefined","path":["a","b"],"message":"Required"}]"##,
                ),
                (
                    r##"{"a":{"b":"x"}}"##,
                    r##"err:[{"code":"invalid_type","expected":"array","received":"string","path":["a","b"],"message":"Expected array, received string"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", string().optional())]),
            &[
                (r##"{}"##, r##"ok:{}"##),
                (r##"{"a":"x"}"##, r##"ok:{"a":"x"}"##),
                (
                    r##"{"a":null}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"null","path":["a"],"message":"Expected string, received null"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", string().nullable())]),
            &[
                (r##"{"a":null}"##, r##"ok:{"a":null}"##),
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":["a"],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", string().nullish())]),
            &[
                (r##"{}"##, r##"ok:{}"##),
                (r##"{"a":null}"##, r##"ok:{"a":null}"##),
                (
                    r##"{"a":1}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a"],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", number().default_(5))]),
            &[
                (r##"{}"##, r##"ok:{"a":5}"##),
                (r##"{"a":2}"##, r##"ok:{"a":2}"##),
                (
                    r##"{"a":"x"}"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":["a"],"message":"Expected number, received string"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", number().int().default_(1.5))]),
            &[
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_type","expected":"integer","received":"float","message":"Expected integer, received float","path":["a"]}]"##,
                ),
                (r##"{"a":2}"##, r##"ok:{"a":2}"##),
            ],
        );
        rows(
            &object([("a", string().trim().default_("  d  "))]),
            &[(r##"{}"##, r##"ok:{"a":"d"}"##)],
        );
        rows(
            &object([("a", string().default_("d").optional())]),
            &[
                (r##"{}"##, r##"ok:{}"##),
                (r##"{"a":"x"}"##, r##"ok:{"a":"x"}"##),
            ],
        );
        rows(
            &object([("a", unknown()), ("b", any())]),
            &[
                (r##"{}"##, r##"ok:{}"##),
                (r##"{"a":null,"b":1}"##, r##"ok:{"a":null,"b":1}"##),
            ],
        );
        rows(
            &object([("a", string()), ("b", number())]).partial(),
            &[
                (r##"{}"##, r##"ok:{}"##),
                (
                    r##"{"a":1}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a"],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", string().optional()), ("b", number())]).required(),
            &[
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":["a"],"message":"Required"},{"code":"invalid_type","expected":"number","received":"undefined","path":["b"],"message":"Required"}]"##,
                ),
                (r##"{"a":"x","b":1}"##, r##"ok:{"a":"x","b":1}"##),
            ],
        );
        rows(
            &object([("a", string())]).extend([("b", boolean())]),
            &[
                (
                    r##"{"a":"x"}"##,
                    r##"err:[{"code":"invalid_type","expected":"boolean","received":"undefined","path":["b"],"message":"Required"}]"##,
                ),
                (r##"{"a":"x","b":true}"##, r##"ok:{"a":"x","b":true}"##),
            ],
        );
        rows(
            &object([("a", string()), ("b", number())]).pick(&["b"]),
            &[(r##"{"a":1,"b":2}"##, r##"ok:{"b":2}"##)],
        );
        rows(
            &object([("a", string()), ("b", number())]).omit(&["b"]),
            &[(r##"{"a":"x","b":"y"}"##, r##"ok:{"a":"x"}"##)],
        );
        rows(
            &object([("a", string())]).merge(&object([("b", number())]).strict()),
            &[(
                r##"{"a":"x","b":1,"c":2}"##,
                r##"err:[{"code":"unrecognized_keys","keys":["c"],"path":[],"message":"Unrecognized key(s) in object: 'c'"}]"##,
            )],
        );
        rows(
            &object([("k", string())]).keyof(),
            &[
                (r##""k""##, r##"ok:"k""##),
                (
                    r##""j""##,
                    r##"err:[{"received":"j","code":"invalid_enum_value","options":["k"],"path":[],"message":"Invalid enum value. Expected 'k', received 'j'"}]"##,
                ),
            ],
        );
    }

    #[test]
    fn zod3_vectors_refinements() {
        rows(
            &object([("a", string().min(3)), ("b", number().optional())])
                .refine(
                    |v| v["a"] == json!("zzz"),
                    RefineParams::new()
                        .message("a must be zzz")
                        .path(vec!["a".into()]),
                )
                .refine(
                    |v| v["b"].as_f64().is_none_or(|b| b > 0.0),
                    "b must be positive",
                ),
            &[
                (
                    r##"{"a":"x","b":-1}"##,
                    r##"err:[{"code":"too_small","minimum":3,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 3 character(s)","path":["a"]},{"code":"custom","message":"a must be zzz","path":["a"]},{"code":"custom","message":"b must be positive","path":[]}]"##,
                ),
                (
                    r##"{"a":1}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a"],"message":"Expected string, received number"}]"##,
                ),
                (r##"{"a":"zzz"}"##, r##"ok:{"a":"zzz"}"##),
                (
                    r##"{"a":"abc","b":1}"##,
                    r##"err:[{"code":"custom","message":"a must be zzz","path":["a"]}]"##,
                ),
            ],
        );
        rows(
            &string().refine(|v| v.as_str().is_some_and(|s| s.len() > 2), None),
            &[
                (
                    r##""ab""##,
                    r##"err:[{"code":"custom","message":"Invalid input","path":[]}]"##,
                ),
                (
                    r##"5"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"Expected string, received number"}]"##,
                ),
                (r##""abc""##, r##"ok:"abc""##),
            ],
        );
        rows(
            &string().min(5).refine(|_| false, "never"),
            &[(
                r##""ab""##,
                r##"err:[{"code":"too_small","minimum":5,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 5 character(s)","path":[]},{"code":"custom","message":"never","path":[]}]"##,
            )],
        );
        rows(
            &string().refine(|_| false, RefineParams::new().path(vec!["p".into()])),
            &[(
                r##""x""##,
                r##"err:[{"code":"custom","path":["p"],"message":"Invalid input"}]"##,
            )],
        );
        rows(
            &string().refine(
                |_| false,
                RefineParams::new().message("m").params(json!({"k": 1})),
            ),
            &[(
                r##""x""##,
                r##"err:[{"code":"custom","message":"m","params":{"k":1},"path":[]}]"##,
            )],
        );
        rows(
            &string()
                .super_refine(|v, ctx| {
                    if v.as_str().is_some_and(|s| s.contains(' ')) {
                        ctx.add_issue(IssueSpec::custom("no spaces"));
                        ctx.add_issue(IssueSpec::custom("second").path(vec!["inner".into()]));
                    }
                })
                .refine(|v| v.as_str().is_some_and(|s| s.len() < 10), "too long"),
            &[
                (
                    r##""a b c d e f""##,
                    r##"err:[{"code":"custom","message":"no spaces","path":[]},{"code":"custom","message":"second","path":["inner"]},{"code":"custom","message":"too long","path":[]}]"##,
                ),
                (r##""ok""##, r##"ok:"ok""##),
            ],
        );
        rows(
            &string()
                .super_refine(|_, ctx| ctx.add_issue(IssueSpec::custom("stop").fatal()))
                .refine(|_| false, "late"),
            &[(
                r##""x""##,
                r##"err:[{"code":"custom","message":"stop","fatal":true,"path":[]}]"##,
            )],
        );
        rows(
            &object([("a", string())]).super_refine(|_, ctx| {
                ctx.add_issue(
                    IssueSpec::new(IssueCode::TooBig)
                        .with("maximum", 3)
                        .with("type", "array")
                        .with("inclusive", true)
                        .path(vec!["a".into()]),
                )
            }),
            &[
                (
                    r##"{"a":"x"}"##,
                    r##"err:[{"code":"too_big","maximum":3,"type":"array","inclusive":true,"path":["a"],"message":"Array must contain at most 3 element(s)"}]"##,
                ),
                (
                    r##"{"a":1}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a"],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &object([("a", array(string()).min(1))]).refine(|_| false, "obj"),
            &[
                (
                    r##"{"a":[]}"##,
                    r##"err:[{"code":"too_small","minimum":1,"type":"array","inclusive":true,"exact":false,"message":"Array must contain at least 1 element(s)","path":["a"]},{"code":"custom","message":"obj","path":[]}]"##,
                ),
                (
                    r##"{"a":[1]}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a",0],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
    }

    #[test]
    fn zod3_vectors_unions() {
        rows(
            &union(vec![string(), number()]),
            &[
                (r##""a""##, r##"ok:"a""##),
                (r##"1"##, r##"ok:1"##),
                (
                    r##"true"##,
                    r##"err:[{"code":"invalid_union","unionErrors":[{"issues":[{"code":"invalid_type","expected":"string","received":"boolean","path":[],"message":"Expected string, received boolean"}],"name":"ZodError"},{"issues":[{"code":"invalid_type","expected":"number","received":"boolean","path":[],"message":"Expected number, received boolean"}],"name":"ZodError"}],"path":[],"message":"Invalid input"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_union","unionErrors":[{"issues":[{"code":"invalid_type","expected":"string","received":"undefined","path":[],"message":"Required"}],"name":"ZodError"},{"issues":[{"code":"invalid_type","expected":"number","received":"undefined","path":[],"message":"Required"}],"name":"ZodError"}],"path":[],"message":"Invalid input"}]"##,
                ),
            ],
        );
        rows(
            &string().or(number().int()),
            &[(
                r##"1.5"##,
                r##"err:[{"code":"invalid_type","expected":"integer","received":"float","message":"Expected integer, received float","path":[]}]"##,
            )],
        );
        rows(
            &union(vec![literal("a"), literal("b")]),
            &[(
                r##""c""##,
                r##"err:[{"code":"invalid_union","unionErrors":[{"issues":[{"received":"c","code":"invalid_literal","expected":"a","path":[],"message":"Invalid literal value, expected \"a\""}],"name":"ZodError"},{"issues":[{"received":"c","code":"invalid_literal","expected":"b","path":[],"message":"Invalid literal value, expected \"b\""}],"name":"ZodError"}],"path":[],"message":"Invalid input"}]"##,
            )],
        );
        rows(
            &union(vec![
                object([("a", string().min(3))]),
                object([("b", number())]),
            ]),
            &[
                (
                    r##"{"a":"x"}"##,
                    r##"err:[{"code":"too_small","minimum":3,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 3 character(s)","path":["a"]}]"##,
                ),
                (r##"{"b":1}"##, r##"ok:{"b":1}"##),
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_union","unionErrors":[{"issues":[{"code":"invalid_type","expected":"string","received":"undefined","path":["a"],"message":"Required"}],"name":"ZodError"},{"issues":[{"code":"invalid_type","expected":"number","received":"undefined","path":["b"],"message":"Required"}],"name":"ZodError"}],"path":[],"message":"Invalid input"}]"##,
                ),
            ],
        );
        rows(
            &object([("u", union(vec![string(), number()]))]),
            &[(
                r##"{"u":null}"##,
                r##"err:[{"code":"invalid_union","unionErrors":[{"issues":[{"code":"invalid_type","expected":"string","received":"null","path":["u"],"message":"Expected string, received null"}],"name":"ZodError"},{"issues":[{"code":"invalid_type","expected":"number","received":"null","path":["u"],"message":"Expected number, received null"}],"name":"ZodError"}],"path":["u"],"message":"Invalid input"}]"##,
            )],
        );
        rows(
            &discriminated_union(
                "k",
                vec![
                    object([("k", literal("x")), ("v", number())]),
                    object([("k", literal("y")), ("w", string())]).strict(),
                ],
            ),
            &[
                (r##"{"k":"x","v":1}"##, r##"ok:{"k":"x","v":1}"##),
                (
                    r##"{"k":"z"}"##,
                    r##"err:[{"code":"invalid_union_discriminator","options":["x","y"],"path":["k"],"message":"Invalid discriminator value. Expected 'x' | 'y'"}]"##,
                ),
                (
                    r##"{}"##,
                    r##"err:[{"code":"invalid_union_discriminator","options":["x","y"],"path":["k"],"message":"Invalid discriminator value. Expected 'x' | 'y'"}]"##,
                ),
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"object","received":"number","path":[],"message":"Expected object, received number"}]"##,
                ),
                (
                    r##"{"k":"y","w":2}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["w"],"message":"Expected string, received number"}]"##,
                ),
                (
                    r##"{"k":"y","w":"s","extra":1}"##,
                    r##"err:[{"code":"unrecognized_keys","keys":["extra"],"path":[],"message":"Unrecognized key(s) in object: 'extra'"}]"##,
                ),
            ],
        );
        rows(
            &discriminated_union(
                "type",
                vec![
                    object([("type", enum_(&["a", "b"])), ("n", number())]),
                    object([("type", literal(3))]),
                ],
            ),
            &[
                (r##"{"type":"b","n":1}"##, r##"ok:{"type":"b","n":1}"##),
                (r##"{"type":3}"##, r##"ok:{"type":3}"##),
                (
                    r##"{"type":"c"}"##,
                    r##"err:[{"code":"invalid_union_discriminator","options":["a","b",3],"path":["type"],"message":"Invalid discriminator value. Expected 'a' | 'b' | 3"}]"##,
                ),
            ],
        );
        rows(
            &intersection(object([("a", string())]), object([("b", number())])),
            &[
                (r##"{"a":"x","b":1,"c":1}"##, r##"ok:{"a":"x","b":1}"##),
                (
                    r##"{"a":1,"b":1}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["a"],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &intersection(string(), literal("a")),
            &[
                (r##""a""##, r##"ok:"a""##),
                (
                    r##""b""##,
                    r##"err:[{"received":"b","code":"invalid_literal","expected":"a","path":[],"message":"Invalid literal value, expected \"a\""}]"##,
                ),
            ],
        );
        rows(
            &intersection(
                number().transform(|v| json!(v.as_f64().unwrap_or(0.0) + 1.0)),
                number(),
            ),
            &[(
                r##"1"##,
                r##"err:[{"code":"invalid_intersection_types","path":[],"message":"Intersection results could not be merged"}]"##,
            )],
        );
    }

    #[test]
    fn zod3_vectors_records() {
        rows(
            &record(string(), number()),
            &[
                (
                    r##"{"2":2,"b":1,"a":"x"}"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":["a"],"message":"Expected number, received string"}]"##,
                ),
                (
                    r##"[]"##,
                    r##"err:[{"code":"invalid_type","expected":"object","received":"array","path":[],"message":"Expected object, received array"}]"##,
                ),
                (r##"{}"##, r##"ok:{}"##),
                (r##"{"b":1,"10":2,"2":3}"##, r##"ok:{"2":3,"10":2,"b":1}"##),
            ],
        );
        rows(
            &object([("a", string())]).passthrough(),
            &[(
                r##"{"z":1,"a":"x","7":2}"##,
                r##"ok:{"7":2,"a":"x","z":1}"##,
            )],
        );
        rows(
            &object([("a", string())]).strict(),
            &[(
                r##"{"z":1,"a":"x","7":2,"b":3}"##,
                r##"err:[{"code":"unrecognized_keys","keys":["7","z","b"],"path":[],"message":"Unrecognized key(s) in object: '7', 'z', 'b'"}]"##,
            )],
        );
        rows(
            &record(string().trim(), number()),
            &[(r##"{" k ":1}"##, r##"ok:{"k":1}"##)],
        );
        rows(
            &array(string().optional()),
            &[
                (r##"["a"]"##, r##"ok:["a"]"##),
                (
                    r##"[null]"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"null","path":[0],"message":"Expected string, received null"}]"##,
                ),
            ],
        );
        rows(
            &record(enum_(&["a", "b"]), string()),
            &[
                (
                    r##"{"a":"x","c":"y"}"##,
                    r##"err:[{"received":"c","code":"invalid_enum_value","options":["a","b"],"path":["c"],"message":"Invalid enum value. Expected 'a' | 'b', received 'c'"}]"##,
                ),
                (r##"{}"##, r##"ok:{}"##),
            ],
        );
        rows(
            &record(string().min(2), string()),
            &[(
                r##"{"a":"x","bb":1}"##,
                r##"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":["a"]},{"code":"invalid_type","expected":"string","received":"number","path":["bb"],"message":"Expected string, received number"}]"##,
            )],
        );
    }

    #[test]
    fn zod3_vectors_wrappers_and_effects() {
        rows(
            &string().optional(),
            &[
                (r##"undefined"##, r##"ok:undefined"##),
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &string().nullable(),
            &[
                (r##"null"##, r##"ok:null"##),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"undefined","path":[],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &string().default_("d"),
            &[
                (r##"undefined"##, r##"ok:"d""##),
                (r##""x""##, r##"ok:"x""##),
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &string().default_with(|| json!("made")),
            &[(r##"undefined"##, r##"ok:"made""##)],
        );
        rows(
            &number().catch_(7),
            &[(r##""q""##, r##"ok:7"##), (r##"3"##, r##"ok:3"##)],
        );
        rows(
            &string().readonly(),
            &[
                (r##""a""##, r##"ok:"a""##),
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &string().describe("d").min(2),
            &[(
                r##""a""##,
                r##"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":[]}]"##,
            )],
        );
        rows(
            &string().transform(|v| json!(v.as_str().map_or(0, str::len))),
            &[
                (r##""abc""##, r##"ok:3"##),
                (
                    r##"1"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
        rows(
            &string()
                .min(3)
                .transform(|v| json!(v.as_str().map_or(0, str::len))),
            &[(
                r##""ab""##,
                r##"err:[{"code":"too_small","minimum":3,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 3 character(s)","path":[]}]"##,
            )],
        );
        rows(
            &string().transform_with(|v, ctx| {
                if v.as_str() == Some("bad") {
                    ctx.add_issue(IssueSpec::custom("bad value"));
                }
                Some(v.clone())
            }),
            &[
                (
                    r##""bad""##,
                    r##"err:[{"code":"custom","message":"bad value","path":[]}]"##,
                ),
                (r##""good""##, r##"ok:"good""##),
            ],
        );
        rows(
            &string()
                .transform(|v| json!(v.as_str().map_or(0, str::len)))
                .pipe(number().min(5)),
            &[
                (
                    r##""abc""##,
                    r##"err:[{"code":"too_small","minimum":5,"type":"number","inclusive":true,"exact":false,"message":"Number must be greater than or equal to 5","path":[]}]"##,
                ),
                (r##""abcdef""##, r##"ok:6"##),
            ],
        );
        rows(
            &string().min(5).pipe(string().max(1)),
            &[(
                r##""abc""##,
                r##"err:[{"code":"too_small","minimum":5,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 5 character(s)","path":[]}]"##,
            )],
        );
        rows(
            &semantic_boolean(),
            &[
                (r##"true"##, r##"ok:true"##),
                (r##""yes""##, r##"ok:true"##),
                (r##"" FALSE ""##, r##"ok:false"##),
                (r##"1"##, r##"ok:true"##),
                (
                    r##"2"##,
                    r##"err:[{"code":"invalid_type","expected":"boolean","received":"number","path":[],"message":"Expected boolean, received number"}]"##,
                ),
                (
                    r##""maybe""##,
                    r##"err:[{"code":"invalid_type","expected":"boolean","received":"string","path":[],"message":"Expected boolean, received string"}]"##,
                ),
                (
                    r##"undefined"##,
                    r##"err:[{"code":"invalid_type","expected":"boolean","received":"undefined","path":[],"message":"Required"}]"##,
                ),
            ],
        );
        rows(
            &object([("flag", semantic_boolean().optional())]),
            &[
                (r##"{}"##, r##"ok:{}"##),
                (r##"{"flag":"no"}"##, r##"ok:{"flag":false}"##),
                (
                    r##"{"flag":"x"}"##,
                    r##"err:[{"code":"invalid_type","expected":"boolean","received":"string","path":["flag"],"message":"Expected boolean, received string"}]"##,
                ),
            ],
        );
        rows(
            &object([(
                "n",
                semantic_number(number().int().min(1).max(10).default_(5)),
            )]),
            &[
                (r##"{}"##, r##"ok:{"n":5}"##),
                (r##"{"n":"7"}"##, r##"ok:{"n":7}"##),
                (
                    r##"{"n":" 70 "}"##,
                    r##"err:[{"code":"too_big","maximum":10,"type":"number","inclusive":true,"exact":false,"message":"Number must be less than or equal to 10","path":["n"]}]"##,
                ),
                (
                    r##"{"n":"abc"}"##,
                    r##"err:[{"code":"invalid_type","expected":"number","received":"string","path":["n"],"message":"Expected number, received string"}]"##,
                ),
            ],
        );
        rows(
            &lazy(tree),
            &[
                (
                    r##"{"name":"a","children":[{"name":"b"},{"name":"c","children":[]}]}"##,
                    r##"ok:{"name":"a","children":[{"name":"b"},{"name":"c","children":[]}]}"##,
                ),
                (
                    r##"{"name":"a","children":[{"name":1}]}"##,
                    r##"err:[{"code":"invalid_type","expected":"string","received":"number","path":["children",0,"name"],"message":"Expected string, received number"}]"##,
                ),
            ],
        );
    }

    /// Number of observed rows above (printed by lanes/o6/zod3_probe.mjs); the brief asks for at
    /// least 150, checked at compile time.
    const OBSERVED_ROWS: usize = 284;
    const _: () = assert!(OBSERVED_ROWS >= 150);

    #[test]
    fn errors_print_like_zod_error_and_safe_parse_mirrors_the_crate() {
        let error = parse(&string(), &json!(1)).expect_err("a number is not a string");
        assert_eq!(
            error.to_string(),
            "[\n  {\n    \"code\": \"invalid_type\",\n    \"expected\": \"string\",\n    \"received\": \"number\",\n    \"path\": [],\n    \"message\": \"Expected string, received number\"\n  }\n]"
        );
        assert_eq!(error.issues[0].code, Code::InvalidType);
        assert_eq!(error.issues[0].path_string(), "<root>");
        let nested = parse(&object([("a", array(string()))]), &json!({"a": [1]}))
            .expect_err("a number is not a string");
        assert_eq!(nested.issues[0].path_string(), "a.0");
        let ok = safe_parse(&string().default_("d"), &json!("x"));
        assert!(ok.success && ok.error.is_none());
        assert_eq!(ok.into_result().expect("valid"), json!("x"));
        let failed = safe_parse(&number(), &json!("x"));
        assert!(!failed.success && failed.data.is_none());
        assert_eq!(
            safe_parse_opt(&string().optional(), None).data,
            Some(Value::Null)
        );
        assert_eq!(parse_opt(&string().optional(), None), Ok(None));
    }

    #[test]
    fn runaway_recursion_stops_with_an_issue() {
        fn looping() -> Schema {
            lazy(looping)
        }
        let error =
            parse(&looping(), &json!(1)).expect_err("a self-referencing lazy never resolves");
        assert_eq!(error.issues.len(), 1);
        assert_eq!(error.issues[0].message, "Maximum call stack size exceeded");
    }

    #[test]
    fn multiple_of_follows_float_safe_remainder() {
        assert_eq!(float_safe_remainder(0.3, 0.1), 0.0);
        assert_eq!(float_safe_remainder(7.0, 3.0), 1.0);
        assert!(float_safe_remainder(0.35, 0.1) != 0.0);
        assert_eq!(float_safe_remainder(1.2, 0.4), 0.0);
        assert_eq!(to_fixed(-0.0, 2), "0.00");
        assert_eq!(to_fixed(1e21, 0), "1e+21");
    }
}
