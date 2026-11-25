//! The schema tree: the port of zod 4.6.5's classic API (`zod/v4/classic/schemas.js`).
//!
//! There is no TypeScript file behind this module. A [`Schema`] is an immutable, cheaply
//! cloneable tree of [`Node`]s; every combinator returns a new schema, like zod. The tree is
//! public and inspectable (kind, checks, description, wrapped schemas) because the JSON Schema
//! emitter walks it; parsing lives in `parse.rs`, `object.rs` and `union.rs`.
//!
//! Deviations from zod: no async parsing, no codecs, no maps, sets, files, template literals,
//! bigint, symbols or functions (none exist in JSON); `undefined` is `None` internally and is
//! shown to user closures as `Value::Null`; a `z.date()` yields an ISO string.

use std::fmt;
use std::sync::{Arc, OnceLock};

use serde_json::Value;
use zc_regex::js_regex::JsRegex;

use crate::issue::PathSegment;
use crate::object::{ObjectDef, RecordDef, TupleDef};
use crate::parse::{CatchCtx, RefineCtx};
use crate::string::{Overwrite, StringFormat};
use crate::union::{DiscriminatedUnionDef, UnionDef};

pub use crate::object::{
    array, loose_object, object, partial_record, record, strict_object, tuple, tuple_with_rest,
};
pub use crate::parse::{IssueSpec, RefineParams, SafeParse};
pub use crate::union::{discriminated_union, intersection, union};

/// A shared closure: cloning shares it, `Debug` hides it.
pub struct Func<F: ?Sized>(pub Arc<F>);

impl<F: ?Sized> Clone for Func<F> {
    fn clone(&self) -> Self {
        Func(Arc::clone(&self.0))
    }
}

impl<F: ?Sized> fmt::Debug for Func<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<fn>")
    }
}

type SuperRefineArc = Arc<dyn Fn(&Value, &mut RefineCtx) + Send + Sync>;
type TransformArc = Arc<dyn Fn(&Value, &mut RefineCtx) -> Option<Value> + Send + Sync>;

/// `refine` predicate: true when the value is valid.
pub type RefineFn = Func<dyn Fn(&Value) -> bool + Send + Sync>;
/// `superRefine` callback: adds issues to the context.
pub type SuperRefineFn = Func<dyn Fn(&Value, &mut RefineCtx) + Send + Sync>;
/// `transform` callback; `None` is `undefined`.
pub type TransformFn = Func<dyn Fn(&Value, &mut RefineCtx) -> Option<Value> + Send + Sync>;
/// `catch` callback.
pub type CatchFn = Func<dyn Fn(&CatchCtx) -> Value + Send + Sync>;
/// `lazy` getter.
pub type LazyFn = Func<dyn Fn() -> Schema + Send + Sync>;
/// A default supplier closure.
pub type SupplyFn = Func<dyn Fn() -> Value + Send + Sync>;

/// Where a `default` / `prefault` value comes from: a constant or a closure.
#[derive(Debug, Clone)]
pub enum Supplier {
    /// `.default(value)`.
    Constant(Value),
    /// `.default(() => value)`.
    Dynamic(SupplyFn),
}

impl Supplier {
    /// The value to substitute (a fresh clone for a constant).
    pub fn get(&self) -> Value {
        match self {
            Supplier::Constant(value) => value.clone(),
            Supplier::Dynamic(supply) => (supply.0)(),
        }
    }
}

/// What `catch` substitutes: a constant or a callback.
#[derive(Debug, Clone)]
pub enum CatchValue {
    /// `.catch(value)`.
    Constant(Value),
    /// `.catch((ctx) => value)`.
    Dynamic(CatchFn),
}

/// A compiled JavaScript regular expression used by `.regex(..)`.
#[derive(Clone)]
pub struct RegexCheck(pub Arc<JsRegex>);

impl fmt::Debug for RegexCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_js_string())
    }
}

impl RegexCheck {
    /// `RegExp.prototype.toString()`: `/source/flags`.
    pub fn to_js_string(&self) -> String {
        format!("/{}/{}", self.0.source(), self.0.flags())
    }
}

/// The formats of `z.number().int()`, `z.int32()`, ... (`util.NUMBER_FORMAT_RANGES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberFormat {
    /// `z.number().int()`: an integer within the safe range.
    SafeInt,
    /// `z.int32()`.
    Int32,
    /// `z.uint32()`.
    Uint32,
    /// `z.float32()`.
    Float32,
    /// `z.float64()`.
    Float64,
}

/// Parameters of a `refine` check (path, params) beside its function.
#[derive(Debug, Clone)]
pub struct Refine {
    /// The predicate.
    pub f: RefineFn,
    /// `path` option: where the custom issue is reported (relative to the refined value).
    pub path: Vec<PathSegment>,
    /// `params` option: copied into the issue as `params`.
    pub params: Option<Value>,
}

/// One check attached to a schema, run after the schema's own type test.
#[derive(Debug, Clone)]
pub enum CheckKind {
    /// String or array length at least `n` (strings count code points).
    MinLength(usize),
    /// String or array length at most `n`.
    MaxLength(usize),
    /// String or array length exactly `n`.
    Length(usize),
    /// `gt` / `gte` / `min` / `positive` / `nonnegative`.
    Greater {
        /// The bound.
        value: f64,
        /// True for `>=`.
        inclusive: bool,
    },
    /// `lt` / `lte` / `max` / `negative` / `nonpositive`.
    Less {
        /// The bound.
        value: f64,
        /// True for `<=`.
        inclusive: bool,
    },
    /// `multipleOf(n)`.
    MultipleOf(f64),
    /// `.int()` and the sized integer formats.
    NumberFormat(NumberFormat),
    /// `.regex(re)`.
    Regex(RegexCheck),
    /// `.includes(text, position)`.
    Includes {
        /// The required substring.
        text: String,
        /// Optional start offset in UTF-16 units.
        position: Option<usize>,
    },
    /// `.startsWith(prefix)`.
    StartsWith(String),
    /// `.endsWith(suffix)`.
    EndsWith(String),
    /// `.lowercase()`: fails when the string has an uppercase ASCII letter.
    Lowercase,
    /// `.uppercase()`: fails when the string has a lowercase ASCII letter.
    Uppercase,
    /// `.email()`, `.url()`, `.uuid()`, `.datetime()`, ...
    Format(StringFormat),
    /// `.trim()`, `.toLowerCase()`, `.toUpperCase()`: rewrite the value.
    Overwrite(Overwrite),
    /// `.refine(..)`.
    Refine(Refine),
    /// `.superRefine(..)`.
    SuperRefine(SuperRefineFn),
}

/// A check with its custom message and abort flag.
#[derive(Debug, Clone)]
pub struct Check {
    /// What is checked.
    pub kind: CheckKind,
    /// A message overriding zod's default text (`.min(1, "msg")`).
    pub message: Option<String>,
    /// `abort: true`: stop running later checks when this one fails.
    pub abort: bool,
}

impl Check {
    /// A check with no custom message that does not abort.
    pub fn new(kind: CheckKind) -> Check {
        Check {
            kind,
            message: None,
            abort: false,
        }
    }
}

/// The `catch` wrapper.
#[derive(Debug, Clone)]
pub struct CatchDef {
    /// The wrapped schema.
    pub inner: Schema,
    /// The replacement value.
    pub value: CatchValue,
}

/// A `pipe`: `input` runs first, `output` receives its result.
#[derive(Debug, Clone)]
pub struct PipeDef {
    /// The first stage.
    pub input: Schema,
    /// The second stage.
    pub output: Schema,
    /// True for `z.preprocess(fn, schema)` (the first stage is a bare transform).
    pub preprocess: bool,
}

/// `z.lazy(getter)`: the getter runs at most once.
#[derive(Debug, Clone)]
pub struct LazyDef {
    getter: LazyFn,
    cell: Arc<OnceLock<Schema>>,
}

impl LazyDef {
    /// The resolved schema (runs the getter on first use).
    pub fn get(&self) -> &Schema {
        self.cell.get_or_init(|| (self.getter.0)())
    }
}

/// What a schema node is.
#[derive(Debug, Clone)]
pub enum Kind {
    /// `z.string()`.
    String,
    /// `z.number()`.
    Number,
    /// `z.boolean()`.
    Boolean,
    /// `z.null()`.
    Null,
    /// `z.undefined()` (matches only an absent value).
    Undefined,
    /// `z.any()`.
    Any,
    /// `z.unknown()`.
    Unknown,
    /// `z.never()`.
    Never,
    /// `z.nan()` (never matches a JSON value).
    NaN,
    /// `z.date()` / `z.coerce.date()`.
    Date {
        /// True for `z.coerce.date()`.
        coerce: bool,
    },
    /// `z.literal(v)` / `z.literal([a, b])`.
    Literal(Vec<Value>),
    /// `z.enum([...])`.
    Enum(Vec<String>),
    /// `z.array(element)`.
    Array(Schema),
    /// `z.tuple([...])`.
    Tuple(TupleDef),
    /// `z.object({...})` and its strict / passthrough forms.
    Object(ObjectDef),
    /// `z.record(key, value)`.
    Record(RecordDef),
    /// `z.union([...])`.
    Union(UnionDef),
    /// `z.discriminatedUnion(key, [...])`.
    DiscriminatedUnion(DiscriminatedUnionDef),
    /// `z.intersection(a, b)`.
    Intersection(Schema, Schema),
    /// `.optional()`.
    Optional(Schema),
    /// `.nullable()`.
    Nullable(Schema),
    /// `.default(v)`: substitutes `v` for an absent value without validating it.
    Default(Schema, Supplier),
    /// `.prefault(v)`: substitutes `v` for an absent value and validates it.
    Prefault(Schema, Supplier),
    /// `.nonoptional()`.
    NonOptional(Schema),
    /// `.catch(v)`.
    Catch(CatchDef),
    /// `.readonly()`.
    Readonly(Schema),
    /// `.pipe(..)`, `.transform(..)`, `z.preprocess(..)`.
    Pipe(PipeDef),
    /// A bare `transform` stage (only inside a [`Kind::Pipe`]).
    Transform(TransformFn),
    /// `z.lazy(..)`.
    Lazy(LazyDef),
    /// `z.custom(..)`: accepts anything, its checks decide.
    Custom,
}

/// One node of the tree: a kind, its checks and its metadata.
#[derive(Debug, Clone)]
pub struct Node {
    /// What the node is.
    pub kind: Kind,
    /// Checks in the order they were chained.
    pub checks: Vec<Check>,
    /// `.describe(..)` text.
    pub description: Option<String>,
    /// Schema level custom message (`z.string({ error: "..." })`).
    pub error: Option<String>,
}

/// An immutable, cheaply cloneable zod-like schema.
#[derive(Clone)]
pub struct Schema {
    node: Arc<Node>,
}

impl fmt::Debug for Schema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.node.fmt(f)
    }
}

/// `optin` of zod's internals: how an object field of this schema reacts to a missing key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptIn {
    /// A missing key is an error.
    Required,
    /// A missing key is accepted and stays missing.
    Optional,
    /// A missing key is replaced by a default.
    Defaulted,
}

/// A value of `_zod.values`: a JSON value or `None` for `undefined`.
pub type ValueSet = Vec<Option<Value>>;

/// How deep the structural queries (`optin`, `values`, ...) follow wrappers and lazies.
const MAX_DEPTH: usize = 24;

impl Schema {
    /// A schema of the given kind with no checks.
    pub fn new(kind: Kind) -> Schema {
        Schema::from_node(Node {
            kind,
            checks: Vec::new(),
            description: None,
            error: None,
        })
    }

    /// A schema around an already built node.
    pub fn from_node(node: Node) -> Schema {
        Schema {
            node: Arc::new(node),
        }
    }

    /// The node.
    pub fn node(&self) -> &Node {
        &self.node
    }

    /// The kind of the node.
    pub fn kind(&self) -> &Kind {
        &self.node.kind
    }

    /// The checks of the node, in chaining order.
    pub fn checks(&self) -> &[Check] {
        &self.node.checks
    }

    /// The `.describe(..)` text.
    pub fn description(&self) -> Option<&str> {
        self.node.description.as_deref()
    }

    /// A copy of the node, for the builder methods.
    pub(crate) fn to_node(&self) -> Node {
        (*self.node).clone()
    }

    /// This schema with one more check.
    pub(crate) fn with_check(&self, check: Check) -> Schema {
        let mut node = self.to_node();
        node.checks.push(check);
        Schema::from_node(node)
    }

    /// The schema wrapped by `optional`, `nullable`, `default`, `prefault`, `nonoptional`,
    /// `catch`, `readonly` and `lazy` (resolving the getter), or the input of a pipe.
    pub fn inner(&self) -> Option<&Schema> {
        match &self.node.kind {
            Kind::Optional(inner)
            | Kind::Nullable(inner)
            | Kind::Default(inner, _)
            | Kind::Prefault(inner, _)
            | Kind::NonOptional(inner)
            | Kind::Readonly(inner) => Some(inner),
            Kind::Catch(def) => Some(&def.inner),
            Kind::Lazy(def) => Some(def.get()),
            Kind::Pipe(def) => Some(&def.input),
            _ => None,
        }
    }

    /// `.unwrap()` of zod: the inner schema of a wrapper, the element of an array.
    pub fn unwrap_schema(&self) -> Option<&Schema> {
        match &self.node.kind {
            Kind::Array(element) => Some(element),
            _ => self.inner(),
        }
    }

    /// The `optin` of zod's internals.
    pub fn optin(&self) -> OptIn {
        self.optin_at(0)
    }

    fn optin_at(&self, depth: usize) -> OptIn {
        if depth > MAX_DEPTH {
            return OptIn::Required;
        }
        match &self.node.kind {
            Kind::Optional(inner) | Kind::Catch(CatchDef { inner, .. }) => {
                if inner.optin_at(depth + 1) == OptIn::Defaulted {
                    OptIn::Defaulted
                } else {
                    OptIn::Optional
                }
            }
            Kind::Nullable(inner) | Kind::Readonly(inner) => inner.optin_at(depth + 1),
            Kind::Default(..) | Kind::Prefault(..) => OptIn::Defaulted,
            Kind::Transform(_) => OptIn::Optional,
            Kind::Pipe(def) => def.input.optin_at(depth + 1),
            Kind::Lazy(def) => def.get().optin_at(depth + 1),
            Kind::Union(def) => union_optin(&def.options, depth),
            Kind::DiscriminatedUnion(def) => union_optin(&def.options, depth),
            _ => OptIn::Required,
        }
    }

    /// The `optout` of zod's internals: true when the parsed value may be absent.
    pub fn optout(&self) -> bool {
        self.optout_at(0)
    }

    fn optout_at(&self, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        match &self.node.kind {
            Kind::Optional(_) => true,
            Kind::Nullable(inner) | Kind::Readonly(inner) | Kind::Catch(CatchDef { inner, .. }) => {
                inner.optout_at(depth + 1)
            }
            Kind::Pipe(def) => def.output.optout_at(depth + 1),
            Kind::Lazy(def) => def.get().optout_at(depth + 1),
            Kind::Union(def) => def.options.iter().any(|option| option.optout_at(depth + 1)),
            Kind::DiscriminatedUnion(def) => {
                def.options.iter().any(|option| option.optout_at(depth + 1))
            }
            _ => false,
        }
    }

    /// True when an object field of this schema may be missing from the input
    /// (what zod-to-json-schema calls "not required").
    pub fn is_optional_in(&self) -> bool {
        self.optin() != OptIn::Required
    }

    /// True when the parsed value may be absent.
    pub fn is_optional_out(&self) -> bool {
        self.optout()
    }

    /// zod's `_zod.values`: the finite set of values the schema accepts, when it is one.
    pub fn values(&self) -> Option<ValueSet> {
        self.values_at(0)
    }

    fn values_at(&self, depth: usize) -> Option<ValueSet> {
        if depth > MAX_DEPTH {
            return None;
        }
        match &self.node.kind {
            Kind::Literal(values) => Some(values.iter().cloned().map(Some).collect()),
            Kind::Enum(values) => Some(
                values
                    .iter()
                    .map(|v| Some(Value::from(v.as_str())))
                    .collect(),
            ),
            Kind::Null => Some(vec![Some(Value::Null)]),
            Kind::Undefined => Some(vec![None]),
            Kind::Optional(inner) => inner.values_at(depth + 1).map(|mut set| {
                set.push(None);
                set
            }),
            Kind::Nullable(inner) => inner.values_at(depth + 1).map(|mut set| {
                set.push(Some(Value::Null));
                set
            }),
            Kind::Default(inner, _)
            | Kind::Prefault(inner, _)
            | Kind::Readonly(inner)
            | Kind::Catch(CatchDef { inner, .. }) => inner.values_at(depth + 1),
            Kind::NonOptional(inner) => inner
                .values_at(depth + 1)
                .map(|set| set.into_iter().filter(Option::is_some).collect()),
            Kind::Pipe(def) => def.input.values_at(depth + 1),
            Kind::Union(def) => union_values(&def.options, depth),
            Kind::DiscriminatedUnion(def) => union_values(&def.options, depth),
            _ => None,
        }
    }

    /// zod's `_zod.propValues`: for an object, the possible values of each field that has a finite
    /// value set (the lookup table of a discriminated union).
    pub fn prop_values(&self) -> Option<Vec<(String, ValueSet)>> {
        self.prop_values_at(0)
    }

    fn prop_values_at(&self, depth: usize) -> Option<Vec<(String, ValueSet)>> {
        if depth > MAX_DEPTH {
            return None;
        }
        match &self.node.kind {
            Kind::Object(def) => {
                let mut out: Vec<(String, ValueSet)> = Vec::new();
                for (key, field) in &def.shape {
                    if let Some(mut set) = field.values_at(depth + 1) {
                        if field.optin_at(depth + 1) != OptIn::Required {
                            set.push(None);
                        }
                        out.push((key.clone(), set));
                    }
                }
                Some(out)
            }
            Kind::Readonly(inner) => inner.prop_values_at(depth + 1),
            Kind::Pipe(def) => def.input.prop_values_at(depth + 1),
            Kind::Lazy(def) => def.get().prop_values_at(depth + 1),
            Kind::DiscriminatedUnion(def) => {
                let mut out: Vec<(String, ValueSet)> = Vec::new();
                let mut undefined_count = 0usize;
                for option in &def.options {
                    let props = option.prop_values_at(depth + 1)?;
                    if props.is_empty() {
                        return None;
                    }
                    if props.iter().any(|(key, set)| {
                        *key == def.discriminator && set.iter().any(Option::is_none)
                    }) {
                        undefined_count += 1;
                    }
                    for (key, set) in props {
                        let slot = match out.iter().position(|(name, _)| *name == key) {
                            Some(at) => at,
                            None => {
                                out.push((key, Vec::new()));
                                out.len() - 1
                            }
                        };
                        for value in set {
                            if !out[slot].1.contains(&value) {
                                out[slot].1.push(value);
                            }
                        }
                    }
                }
                if undefined_count > 1
                    && let Some((_, set)) =
                        out.iter_mut().find(|(key, _)| *key == def.discriminator)
                {
                    set.retain(Option::is_some);
                }
                Some(out)
            }
            _ => None,
        }
    }

    /// `.optional()`.
    pub fn optional(&self) -> Schema {
        Schema::new(Kind::Optional(self.clone()))
    }

    /// `.nullable()`.
    pub fn nullable(&self) -> Schema {
        Schema::new(Kind::Nullable(self.clone()))
    }

    /// `.nullish()`: `optional(nullable(self))`.
    pub fn nullish(&self) -> Schema {
        self.nullable().optional()
    }

    /// `.nonoptional()`.
    pub fn nonoptional(&self) -> Schema {
        Schema::new(Kind::NonOptional(self.clone()))
    }

    /// `.default(value)`.
    pub fn default_(&self, value: impl Into<Value>) -> Schema {
        Schema::new(Kind::Default(
            self.clone(),
            Supplier::Constant(value.into()),
        ))
    }

    /// `.default(() => value)`.
    pub fn default_with(&self, supply: impl Fn() -> Value + Send + Sync + 'static) -> Schema {
        let supply: Arc<dyn Fn() -> Value + Send + Sync> = Arc::new(supply);
        Schema::new(Kind::Default(self.clone(), Supplier::Dynamic(Func(supply))))
    }

    /// `.prefault(value)`.
    pub fn prefault(&self, value: impl Into<Value>) -> Schema {
        Schema::new(Kind::Prefault(
            self.clone(),
            Supplier::Constant(value.into()),
        ))
    }

    /// `.catch(value)`.
    pub fn catch_(&self, value: impl Into<Value>) -> Schema {
        Schema::new(Kind::Catch(CatchDef {
            inner: self.clone(),
            value: CatchValue::Constant(value.into()),
        }))
    }

    /// `.catch((ctx) => value)`.
    pub fn catch_with(&self, f: impl Fn(&CatchCtx) -> Value + Send + Sync + 'static) -> Schema {
        let f: Arc<dyn Fn(&CatchCtx) -> Value + Send + Sync> = Arc::new(f);
        Schema::new(Kind::Catch(CatchDef {
            inner: self.clone(),
            value: CatchValue::Dynamic(Func(f)),
        }))
    }

    /// `.readonly()`.
    pub fn readonly(&self) -> Schema {
        Schema::new(Kind::Readonly(self.clone()))
    }

    /// `.describe(text)`: a copy that carries the description.
    pub fn describe(&self, description: &str) -> Schema {
        let mut node = self.to_node();
        node.description = Some(description.to_string());
        Schema::from_node(node)
    }

    /// A copy whose own issues (type errors and checks without their own message) use `message`
    /// (zod: the `error` / `message` parameter of a schema constructor).
    pub fn with_error(&self, message: &str) -> Schema {
        let mut node = self.to_node();
        node.error = Some(message.to_string());
        Schema::from_node(node)
    }

    /// Sets the custom message of the most recently chained check (zod: the second argument of
    /// `.min(1, "msg")`, `.regex(re, "msg")`). Does nothing when the schema has no check.
    pub fn with_message(&self, message: &str) -> Schema {
        let mut node = self.to_node();
        if let Some(check) = node.checks.last_mut() {
            check.message = Some(message.to_string());
        }
        Schema::from_node(node)
    }

    /// Makes the most recently chained check abort the later checks when it fails
    /// (zod: `abort: true`).
    pub fn with_abort(&self) -> Schema {
        let mut node = self.to_node();
        if let Some(check) = node.checks.last_mut() {
            check.abort = true;
        }
        Schema::from_node(node)
    }

    /// `.array()`: `z.array(self)`.
    pub fn array(&self) -> Schema {
        array(self.clone())
    }

    /// `.or(other)`: `z.union([self, other])`.
    pub fn or(&self, other: Schema) -> Schema {
        union(vec![self.clone(), other])
    }

    /// `.and(other)`: `z.intersection(self, other)`.
    pub fn and(&self, other: Schema) -> Schema {
        intersection(self.clone(), other)
    }

    /// `.pipe(target)`.
    pub fn pipe(&self, target: Schema) -> Schema {
        Schema::new(Kind::Pipe(PipeDef {
            input: self.clone(),
            output: target,
            preprocess: false,
        }))
    }

    /// `.transform(f)`: `pipe(self, transform(f))`.
    pub fn transform(&self, f: impl Fn(&Value) -> Value + Send + Sync + 'static) -> Schema {
        self.transform_with(move |value, _ctx| Some(f(value)))
    }

    /// `.transform((value, ctx) => ...)`: the callback may add issues; `None` is `undefined`.
    pub fn transform_with(
        &self,
        f: impl Fn(&Value, &mut RefineCtx) -> Option<Value> + Send + Sync + 'static,
    ) -> Schema {
        self.pipe(transform_stage(f))
    }

    /// `.refine(f, params)`: `f` returns true for a valid value. `params` is a message
    /// (`"msg"`, `None`) or a [`RefineParams`] with path, params and abort.
    pub fn refine(
        &self,
        f: impl Fn(&Value) -> bool + Send + Sync + 'static,
        params: impl Into<RefineParams>,
    ) -> Schema {
        let params = params.into();
        let f: Arc<dyn Fn(&Value) -> bool + Send + Sync> = Arc::new(f);
        self.with_check(Check {
            kind: CheckKind::Refine(Refine {
                f: Func(f),
                path: params.path,
                params: params.params,
            }),
            message: params.message,
            abort: params.abort,
        })
    }

    /// `.superRefine((value, ctx) => ...)`.
    pub fn super_refine(
        &self,
        f: impl Fn(&Value, &mut RefineCtx) + Send + Sync + 'static,
    ) -> Schema {
        let f: SuperRefineArc = Arc::new(f);
        self.with_check(Check::new(CheckKind::SuperRefine(Func(f))))
    }
}

fn union_optin(options: &[Schema], depth: usize) -> OptIn {
    if options
        .iter()
        .any(|option| option.optin_at(depth + 1) == OptIn::Defaulted)
    {
        OptIn::Defaulted
    } else if options
        .iter()
        .any(|option| option.optin_at(depth + 1) != OptIn::Required)
    {
        OptIn::Optional
    } else {
        OptIn::Required
    }
}

fn union_values(options: &[Schema], depth: usize) -> Option<ValueSet> {
    let mut out: ValueSet = Vec::new();
    for option in options {
        out.extend(option.values_at(depth + 1)?);
    }
    Some(out)
}

fn transform_stage(
    f: impl Fn(&Value, &mut RefineCtx) -> Option<Value> + Send + Sync + 'static,
) -> Schema {
    let f: TransformArc = Arc::new(f);
    Schema::new(Kind::Transform(Func(f)))
}

/// `z.string()`.
pub fn string() -> Schema {
    Schema::new(Kind::String)
}

/// `z.number()`.
pub fn number() -> Schema {
    Schema::new(Kind::Number)
}

/// `z.int()`: a number checked by `.int()`.
pub fn int() -> Schema {
    number().int()
}

/// `z.boolean()`.
pub fn boolean() -> Schema {
    Schema::new(Kind::Boolean)
}

/// `z.null()`.
pub fn null() -> Schema {
    Schema::new(Kind::Null)
}

/// `z.undefined()`.
pub fn undefined() -> Schema {
    Schema::new(Kind::Undefined)
}

/// `z.unknown()`.
pub fn unknown() -> Schema {
    Schema::new(Kind::Unknown)
}

/// `z.any()`.
pub fn any() -> Schema {
    Schema::new(Kind::Any)
}

/// `z.never()`.
pub fn never() -> Schema {
    Schema::new(Kind::Never)
}

/// `z.nan()`.
pub fn nan() -> Schema {
    Schema::new(Kind::NaN)
}

/// `z.date()`: JSON input never is a `Date`, so this only matches through [`coerce_date`].
pub fn date() -> Schema {
    Schema::new(Kind::Date { coerce: false })
}

/// `z.coerce.date()`: accepts epoch milliseconds and ISO date strings, yields an ISO string.
pub fn coerce_date() -> Schema {
    Schema::new(Kind::Date { coerce: true })
}

/// `z.literal(value)`.
pub fn literal(value: impl Into<Value>) -> Schema {
    Schema::new(Kind::Literal(vec![value.into()]))
}

/// `z.literal([a, b, ...])`.
pub fn literal_of(values: Vec<Value>) -> Schema {
    Schema::new(Kind::Literal(values))
}

/// `z.enum([...])`.
pub fn enum_(values: &[&str]) -> Schema {
    Schema::new(Kind::Enum(
        values.iter().map(|value| value.to_string()).collect(),
    ))
}

/// `z.lazy(getter)`.
pub fn lazy(getter: impl Fn() -> Schema + Send + Sync + 'static) -> Schema {
    let getter: Arc<dyn Fn() -> Schema + Send + Sync> = Arc::new(getter);
    Schema::new(Kind::Lazy(LazyDef {
        getter: Func(getter),
        cell: Arc::new(OnceLock::new()),
    }))
}

/// `z.custom(f)`: accepts every value for which `f` is true.
pub fn custom(f: impl Fn(&Value) -> bool + Send + Sync + 'static) -> Schema {
    Schema::new(Kind::Custom).refine(f, RefineParams::default())
}

/// `z.json()`: any JSON value (`z.lazy` over a union of the JSON types).
pub fn json() -> Schema {
    static JSON: OnceLock<Schema> = OnceLock::new();
    JSON.get_or_init(|| {
        lazy(|| {
            union(vec![
                string(),
                number(),
                boolean(),
                null(),
                array(json()),
                record(string(), json()),
            ])
        })
    })
    .clone()
}

/// `z.preprocess(f, schema)`: `f` rewrites the input before `schema` sees it.
pub fn preprocess(f: impl Fn(&Value) -> Value + Send + Sync + 'static, schema: Schema) -> Schema {
    Schema::new(Kind::Pipe(PipeDef {
        input: transform_stage(move |value, _ctx| Some(f(value))),
        output: schema,
        preprocess: true,
    }))
}

/// `z.email()`.
pub fn email() -> Schema {
    string().email()
}

/// `z.url()`.
pub fn url() -> Schema {
    string().url()
}

/// `z.uuid()`.
pub fn uuid() -> Schema {
    string().uuid()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrappers_report_optionality_like_zod() {
        assert_eq!(string().optin(), OptIn::Required);
        assert_eq!(string().optional().optin(), OptIn::Optional);
        assert!(string().optional().optout());
        assert_eq!(string().default_("x").optin(), OptIn::Defaulted);
        assert!(!string().default_("x").optout());
        assert_eq!(string().default_("x").optional().optin(), OptIn::Defaulted);
        assert_eq!(string().catch_("x").optin(), OptIn::Optional);
        assert_eq!(string().nullable().optin(), OptIn::Required);
        assert_eq!(string().nullish().optin(), OptIn::Optional);
        assert_eq!(string().transform(|v| v.clone()).optin(), OptIn::Required);
        assert_eq!(preprocess(|v| v.clone(), string()).optin(), OptIn::Optional);
    }

    #[test]
    fn value_sets_follow_wrappers() {
        let set = enum_(&["a", "b"])
            .optional()
            .values()
            .expect("enum has values");
        assert_eq!(
            set,
            vec![Some(Value::from("a")), Some(Value::from("b")), None]
        );
        assert!(string().values().is_none());
        assert_eq!(
            literal(1).nullable().values(),
            Some(vec![Some(Value::from(1)), Some(Value::Null)])
        );
    }

    #[test]
    fn describe_keeps_the_kind_and_sets_the_description() {
        let described = string().describe("a name");
        assert_eq!(described.description(), Some("a name"));
        assert!(matches!(described.kind(), Kind::String));
        assert_eq!(string().description(), None);
    }

    #[test]
    fn inner_unwraps_every_wrapper() {
        let wrapped = string().optional().nullable().readonly();
        let inner = wrapped.inner().expect("readonly wraps");
        assert!(matches!(inner.kind(), Kind::Nullable(_)));
        assert!(matches!(
            lazy(string).inner().expect("lazy resolves").kind(),
            Kind::String
        ));
        assert!(string().inner().is_none());
    }
}
