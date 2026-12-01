//! The parsing engine: the port of zod 4.6.5's `$ZodType` run loop (`core/schemas.js`,
//! `core/parse.js`).
//!
//! A schema run takes the input (`None` is `undefined`) and a [`Payload`] that already carries
//! issues (a pipe forwards `unrecognized_keys` issues into its second stage), runs the node's own
//! type test, then its checks in chaining order, exactly like zod: a check is skipped once an
//! earlier issue lacks `continue: true` (an implicit abort), length checks still run unless an
//! issue says `continue: false` explicitly.
//!
//! Deviation: parsing is synchronous and has no `abortEarly`, `reportInput` or memoizer; user
//! closures see `undefined` as `Value::Null`.

use serde_json::{Map, Value};

use crate::issue::{
    Issue, IssueCode, PathSegment, SchemaError, as_number, default_message, parsed_type,
};
use crate::schema::{CatchValue, Check, CheckKind, Kind, OptIn, Schema};

/// The text of an issue without a message of its own.
const INVALID_INPUT: &str = "Invalid input";

/// An issue together with zod's `continue` flag (`None` is "not set", which aborts later checks).
#[derive(Debug, Clone)]
pub(crate) struct Raw {
    pub issue: Issue,
    pub cont: Option<bool>,
}

/// The state threaded through a run: the current value (`None` is `undefined`), the issues so far
/// and whether a pipe stopped the checks.
#[derive(Debug, Default)]
pub(crate) struct Payload {
    pub value: Option<Value>,
    pub issues: Vec<Raw>,
    pub aborted: bool,
}

impl Payload {
    pub(crate) fn new() -> Payload {
        Payload::default()
    }

    /// zod's `util.aborted(payload, start)`.
    pub(crate) fn is_aborted(&self, start: usize) -> bool {
        self.aborted
            || self
                .issues
                .iter()
                .skip(start)
                .any(|raw| raw.cont != Some(true))
    }

    /// zod's `util.explicitlyAborted`.
    pub(crate) fn is_explicitly_aborted(&self) -> bool {
        self.aborted || self.issues.iter().any(|raw| raw.cont == Some(false))
    }

    /// Adds `issues` below `segment` (zod: `prefixIssues`).
    pub(crate) fn extend_prefixed(&mut self, segment: &PathSegment, issues: Vec<Raw>) {
        for mut raw in issues {
            raw.issue.prefix(segment.clone());
            self.issues.push(raw);
        }
    }
}

/// Where a check reads its message override and abort flag.
pub(crate) struct CheckEnv<'a> {
    pub check: &'a Check,
    pub schema_error: Option<&'a str>,
}

impl CheckEnv<'_> {
    /// Wraps a check's issue: applies the custom message and sets `continue: !abort`.
    pub(crate) fn raw(&self, mut issue: Issue) -> Raw {
        if let Some(message) = self.check.message.as_deref().or(self.schema_error) {
            issue.message = message.to_string();
        }
        Raw {
            issue,
            cont: Some(!self.check.abort),
        }
    }
}

/// The `invalid_type` issue of a schema's own type test: `{ expected, code, ... }`.
pub(crate) fn invalid_type(expected: &str, input: Option<&Value>) -> Issue {
    let mut extra = Map::new();
    extra.insert("expected".to_string(), Value::from(expected));
    let message = default_message(IssueCode::InvalidType, &extra, parsed_type(input));
    Issue::new(IssueCode::InvalidType, message)
        .with("expected", expected)
        .code_at(1)
}

/// JavaScript `===` / `SameValueZero` on JSON primitives (`None` is `undefined`).
pub(crate) fn js_equal(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

static NULL: Value = Value::Null;

/// Which keys of a zod issue come in which order for a user supplied issue.
#[derive(Debug, Clone)]
pub(crate) enum SpecKey {
    Message,
    Path,
    Extra,
}

/// An issue added by `superRefine` or a `transform` callback (zod: `ctx.addIssue({...})`).
///
/// The JSON key order of the produced issue follows the order of the builder calls, like the key
/// order of the object literal in TypeScript: `IssueSpec::custom("m").path(p)` prints
/// `code, message, path`, `IssueSpec::new(IssueCode::Custom).path(p).message("m")` prints
/// `code, path, message`. A missing message is zod's default for the code.
#[derive(Debug, Clone)]
pub struct IssueSpec {
    pub(crate) code: IssueCode,
    pub(crate) message: Option<String>,
    pub(crate) path: Vec<PathSegment>,
    pub(crate) extra: Map<String, Value>,
    pub(crate) fatal: bool,
    pub(crate) code_pos: usize,
    pub(crate) order: Vec<SpecKey>,
}

impl IssueSpec {
    /// A spec with the given code and nothing else.
    pub fn new(code: IssueCode) -> IssueSpec {
        IssueSpec {
            code,
            message: None,
            path: Vec::new(),
            extra: Map::new(),
            fatal: false,
            code_pos: 0,
            order: Vec::new(),
        }
    }

    /// `{ code: "custom", message }`.
    pub fn custom(message: impl Into<String>) -> IssueSpec {
        IssueSpec::new(IssueCode::Custom).message(message)
    }

    /// `{ ...issue }`: every key of a finalized issue, in the issue's own JSON key order (the
    /// spread that `ctx.addIssue({ ...issue, path: [...] })` re-raises). A later `.path(p)` or
    /// `.message(m)` replaces the value and keeps the key's place, like a key written after the
    /// spread in the object literal.
    pub fn from_issue(issue: &Issue) -> IssueSpec {
        let mut spec = IssueSpec::new(issue.code);
        if let Value::Object(fields) = issue.to_json() {
            for (key, value) in fields {
                match key.as_str() {
                    "code" => spec.code_pos = spec.order.len(),
                    "path" => spec = spec.path(issue.path.clone()),
                    "message" => spec = spec.message(issue.message.clone()),
                    _ => spec = spec.with(&key, value),
                }
            }
        }
        spec
    }

    /// Places `code` after the first `pos` keys given so far (default: first), for an object
    /// literal that writes `code` after other keys.
    pub fn code_at(mut self, pos: usize) -> IssueSpec {
        self.code_pos = pos;
        self
    }

    /// Sets the message.
    pub fn message(mut self, message: impl Into<String>) -> IssueSpec {
        if self.message.is_none() {
            self.order.push(SpecKey::Message);
        }
        self.message = Some(message.into());
        self
    }

    /// Sets the path.
    pub fn path(mut self, path: Vec<PathSegment>) -> IssueSpec {
        if !self.order.iter().any(|key| matches!(key, SpecKey::Path)) {
            self.order.push(SpecKey::Path);
        }
        self.path = path;
        self
    }

    /// Adds another key of the issue (`maximum`, `origin`, `params`, ...).
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> IssueSpec {
        self.order.push(SpecKey::Extra);
        self.extra.insert(key.to_string(), value.into());
        self
    }

    /// `fatal: true`: later checks do not run. Like zod, the issue keeps the `fatal` key.
    pub fn fatal(mut self) -> IssueSpec {
        self.fatal = true;
        self.with("fatal", true)
    }

    fn into_raw(self, received: &str, default_cont: Option<bool>) -> Raw {
        let message = match self.message {
            Some(message) => message,
            None => default_message(self.code, &self.extra, received),
        };
        let mut slots: Vec<&'static str> = Vec::new();
        for key in &self.order {
            slots.push(match key {
                SpecKey::Message => "message",
                SpecKey::Path => "path",
                SpecKey::Extra => "extra",
            });
        }
        slots.insert(self.code_pos.min(slots.len()), "code");
        for name in ["path", "message"] {
            if !slots.contains(&name) {
                slots.push(name);
            }
        }
        let at = |name: &str| slots.iter().position(|slot| *slot == name).unwrap_or(0);
        let mut issue = Issue::new(self.code, message)
            .at(self.path)
            .code_at(at("code"))
            .path_at(at("path"))
            .message_at(at("message"));
        issue.extra = self.extra;
        let cont = if self.fatal {
            Some(false)
        } else {
            default_cont
        };
        Raw { issue, cont }
    }
}

/// The `ctx` given to `superRefine` and `transform` callbacks.
#[derive(Debug)]
pub struct RefineCtx {
    pub(crate) issues: Vec<Raw>,
    /// The specs as given, before zod 4 finalizes them (`zod3.rs` builds zod 3 issues from them).
    pub(crate) specs: Vec<IssueSpec>,
    received: &'static str,
    default_cont: Option<bool>,
}

impl RefineCtx {
    pub(crate) fn new(input: Option<&Value>, default_cont: Option<bool>) -> RefineCtx {
        RefineCtx {
            issues: Vec::new(),
            specs: Vec::new(),
            received: parsed_type(input),
            default_cont,
        }
    }

    /// `ctx.addIssue({ ... })`.
    pub fn add_issue(&mut self, spec: IssueSpec) {
        self.specs.push(spec.clone());
        self.issues
            .push(spec.into_raw(self.received, self.default_cont));
    }

    /// `ctx.addIssue("message")`: a `custom` issue printed as `message, code, path`. zod builds
    /// it with `util.issue(message, ...)`, which sets no `continue` flag, so the issue aborts
    /// (an enclosing union reports it nested under `invalid_union` instead of passing it
    /// through), unlike the object form whose `continue` defaults to `!abort`.
    pub fn add_message(&mut self, message: &str) {
        let mut spec = IssueSpec::new(IssueCode::Custom).message(message);
        spec.code_pos = 1;
        self.specs.push(spec.clone());
        self.issues.push(spec.into_raw(self.received, None));
    }
}

/// The argument of a `catch` callback (zod: `{ error, input }`).
#[derive(Debug, Clone)]
pub struct CatchCtx {
    /// The issues of the failed inner parse.
    pub issues: Vec<Issue>,
    /// The rejected input (`None` is `undefined`).
    pub input: Option<Value>,
}

/// The second argument of `refine`: message, path, params and abort.
#[derive(Debug, Clone, Default)]
pub struct RefineParams {
    /// The message of the custom issue.
    pub message: Option<String>,
    /// The `path` option.
    pub path: Vec<PathSegment>,
    /// The `params` option, copied into the issue.
    pub params: Option<Value>,
    /// `abort: true`.
    pub abort: bool,
}

impl RefineParams {
    /// Empty parameters.
    pub fn new() -> RefineParams {
        RefineParams::default()
    }

    /// Sets the message.
    pub fn message(mut self, message: &str) -> RefineParams {
        self.message = Some(message.to_string());
        self
    }

    /// Sets the path.
    pub fn path(mut self, path: Vec<PathSegment>) -> RefineParams {
        self.path = path;
        self
    }

    /// Sets the params.
    pub fn params(mut self, params: Value) -> RefineParams {
        self.params = Some(params);
        self
    }

    /// Sets `abort: true`.
    pub fn abort(mut self) -> RefineParams {
        self.abort = true;
        self
    }
}

impl From<&str> for RefineParams {
    fn from(message: &str) -> Self {
        RefineParams::new().message(message)
    }
}

impl From<String> for RefineParams {
    fn from(message: String) -> Self {
        RefineParams {
            message: Some(message),
            ..RefineParams::default()
        }
    }
}

impl From<Option<&str>> for RefineParams {
    fn from(message: Option<&str>) -> Self {
        RefineParams {
            message: message.map(str::to_string),
            ..RefineParams::default()
        }
    }
}

/// The result of `safeParse`.
#[derive(Debug, Clone, PartialEq)]
pub struct SafeParse {
    /// True when no issue was found.
    pub success: bool,
    /// The parsed output when `success`.
    pub data: Option<Value>,
    /// All issues when not `success`.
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

impl Schema {
    /// Parses `input`; returns the output (defaults applied, unknown keys stripped unless
    /// `passthrough`, transforms run) or every issue. An `undefined` output is `Value::Null`.
    pub fn parse(&self, input: &Value) -> Result<Value, SchemaError> {
        self.parse_opt(Some(input))
            .map(|value| value.unwrap_or(Value::Null))
    }

    /// Like [`Schema::parse`] but `None` stands for `undefined` on both sides.
    pub fn parse_opt(&self, input: Option<&Value>) -> Result<Option<Value>, SchemaError> {
        let payload = self.run(input);
        if payload.issues.is_empty() {
            Ok(payload.value)
        } else {
            Err(SchemaError::new(
                payload.issues.into_iter().map(|raw| raw.issue).collect(),
            ))
        }
    }

    /// `safeParse`: never fails, returns both forms.
    pub fn safe_parse(&self, input: &Value) -> SafeParse {
        self.safe_parse_opt(Some(input))
    }

    /// `safeParse` with `None` for `undefined`.
    pub fn safe_parse_opt(&self, input: Option<&Value>) -> SafeParse {
        match self.parse_opt(input) {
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

    /// zod's `isOptional()`: `safeParse(undefined).success`.
    pub fn accepts_undefined(&self) -> bool {
        self.run(None).issues.is_empty()
    }

    /// zod's `isNullable()`: `safeParse(null).success`.
    pub fn accepts_null(&self) -> bool {
        self.run(Some(&NULL)).issues.is_empty()
    }

    /// Runs the schema on a fresh payload.
    pub(crate) fn run(&self, input: Option<&Value>) -> Payload {
        self.run_into(input, Payload::new())
    }

    /// Runs the schema on a payload that may already carry issues.
    pub(crate) fn run_into(&self, input: Option<&Value>, payload: Payload) -> Payload {
        let mut payload = self.parse_step(input, payload);
        if !self.node().checks.is_empty() {
            self.run_checks(&mut payload);
        }
        payload
    }

    /// Wraps an issue raised by this node itself, applying the node's custom error message.
    pub(crate) fn own_issue(&self, issue: Issue) -> Raw {
        let mut issue = issue;
        if let Some(message) = self.node().error.as_deref() {
            issue.message = message.to_string();
        }
        Raw { issue, cont: None }
    }

    /// Reports a failed type test: `invalid_type`, and the input stays the current value.
    pub(crate) fn type_error(
        &self,
        mut payload: Payload,
        expected: &str,
        input: Option<&Value>,
    ) -> Payload {
        payload
            .issues
            .push(self.own_issue(invalid_type(expected, input)));
        payload.value = input.cloned();
        payload
    }

    fn parse_step(&self, input: Option<&Value>, mut payload: Payload) -> Payload {
        match &self.node().kind {
            Kind::String => match input {
                Some(Value::String(_)) => {
                    payload.value = input.cloned();
                    payload
                }
                _ => self.type_error(payload, "string", input),
            },
            Kind::Number => match input {
                Some(Value::Number(_)) => {
                    payload.value = input.cloned();
                    payload
                }
                _ => self.type_error(payload, "number", input),
            },
            Kind::Boolean => match input {
                Some(Value::Bool(_)) => {
                    payload.value = input.cloned();
                    payload
                }
                _ => self.type_error(payload, "boolean", input),
            },
            Kind::Null => match input {
                Some(Value::Null) => {
                    payload.value = Some(Value::Null);
                    payload
                }
                _ => self.type_error(payload, "null", input),
            },
            Kind::Undefined => match input {
                None => payload,
                Some(_) => self.type_error(payload, "undefined", input),
            },
            Kind::Any | Kind::Unknown | Kind::Custom => {
                payload.value = input.map(crate::object::js_value);
                payload
            }
            Kind::Never => self.type_error(payload, "never", input),
            Kind::NaN => self.type_error(payload, "nan", input),
            Kind::Date { coerce } => self.parse_date(*coerce, input, payload),
            Kind::Literal(values) => {
                if values.iter().any(|value| js_equal(Some(value), input)) {
                    payload.value = input.cloned();
                    return payload;
                }
                let issue = value_issue(Value::Array(values.clone()));
                payload.issues.push(self.own_issue(issue));
                payload.value = input.cloned();
                payload
            }
            Kind::Enum(values) => {
                if let Some(Value::String(text)) = input
                    && values.iter().any(|value| value == text)
                {
                    payload.value = input.cloned();
                    return payload;
                }
                let listed = Value::Array(values.iter().map(|v| Value::from(v.as_str())).collect());
                payload.issues.push(self.own_issue(value_issue(listed)));
                payload.value = input.cloned();
                payload
            }
            Kind::Array(element) => crate::object::parse_array(self, element, input, payload),
            Kind::Tuple(def) => crate::object::parse_tuple(self, def, input, payload),
            Kind::Object(def) => crate::object::parse_object(self, def, input, payload),
            Kind::Record(def) => crate::object::parse_record(self, def, input, payload),
            Kind::Union(def) => crate::union::parse_union(self, &def.options, input, payload),
            Kind::DiscriminatedUnion(def) => {
                crate::union::parse_discriminated_union(self, def, input, payload)
            }
            Kind::Intersection(left, right) => {
                crate::union::parse_intersection(left, right, input, payload)
            }
            Kind::Optional(inner) => match input {
                None => {
                    if inner.optin() != OptIn::Defaulted {
                        payload.value = None;
                        return payload;
                    }
                    let result = inner.run(None);
                    payload.value = if result.issues.is_empty() {
                        result.value
                    } else {
                        None
                    };
                    payload
                }
                Some(_) => inner.run_into(input, payload),
            },
            Kind::Nullable(inner) => match input {
                Some(Value::Null) => {
                    payload.value = Some(Value::Null);
                    payload
                }
                _ => inner.run_into(input, payload),
            },
            Kind::Default(inner, supplier) => {
                if input.is_none() {
                    payload.value = Some(supplier.get());
                    return payload;
                }
                let mut result = inner.run_into(input, payload);
                if result.value.is_none() {
                    result.value = Some(supplier.get());
                }
                result
            }
            Kind::Prefault(inner, supplier) => {
                let substituted = if input.is_none() {
                    Some(supplier.get())
                } else {
                    None
                };
                inner.run_into(substituted.as_ref().or(input), payload)
            }
            Kind::NonOptional(inner) => {
                let mut result = inner.run_into(input, payload);
                if result.issues.is_empty() && result.value.is_none() {
                    let message = default_message(
                        IssueCode::InvalidType,
                        &nonoptional_extra(),
                        parsed_type(None),
                    );
                    let issue =
                        Issue::new(IssueCode::InvalidType, message).with("expected", "nonoptional");
                    result.issues.push(self.own_issue(issue));
                }
                result
            }
            Kind::Catch(def) => {
                let result = def.inner.run(input);
                if result.issues.is_empty() {
                    payload.value = result.value;
                    return payload;
                }
                payload.value = Some(match &def.value {
                    CatchValue::Constant(value) => value.clone(),
                    CatchValue::Dynamic(f) => {
                        let ctx = CatchCtx {
                            issues: result.issues.into_iter().map(|raw| raw.issue).collect(),
                            input: input.cloned(),
                        };
                        (f.0)(&ctx)
                    }
                });
                payload
            }
            Kind::Readonly(inner) => inner.run_into(input, payload),
            Kind::Pipe(def) => {
                let mut left = def.input.run_into(input, payload);
                if left
                    .issues
                    .iter()
                    .any(|raw| raw.issue.code != IssueCode::UnrecognizedKeys)
                {
                    left.aborted = true;
                    return left;
                }
                // A preprocess closure sees `undefined` as `Value::Null`. The `null` it hands back
                // for an `undefined` input is that `undefined` again, so a default or an optional
                // behind it still applies (zod hands the closure's `undefined` on unchanged).
                let value = match left.value.take() {
                    Some(Value::Null) if def.preprocess && input.is_none() => None,
                    other => other,
                };
                let next = Payload {
                    value: None,
                    issues: left.issues,
                    aborted: false,
                };
                def.output.run_into(value.as_ref(), next)
            }
            Kind::Transform(f) => {
                let mut ctx = RefineCtx::new(input, None);
                let out = (f.0)(input.unwrap_or(&NULL), &mut ctx);
                payload.issues.extend(ctx.issues);
                payload.value = out;
                payload
            }
            Kind::Lazy(def) => def.get().run_into(input, payload),
        }
    }

    fn parse_date(&self, coerce: bool, input: Option<&Value>, mut payload: Payload) -> Payload {
        if !coerce {
            return self.type_error(payload, "date", input);
        }
        let millis = match input {
            Some(Value::Null) => Some(0.0),
            Some(Value::Bool(flag)) => Some(if *flag { 1.0 } else { 0.0 }),
            Some(Value::Number(number)) => as_number(&Value::Number(number.clone())),
            Some(Value::String(text)) => zc_json::date::parse_date(text).map(|ms| ms as f64),
            _ => None,
        };
        match millis.filter(|ms| ms.abs() <= 8.64e15) {
            Some(ms) => {
                payload.value = Some(Value::from(zc_json::date::to_iso(ms as i64)));
                payload
            }
            None => {
                let mut extra = Map::new();
                extra.insert("expected".to_string(), Value::from("date"));
                extra.insert("received".to_string(), Value::from("Invalid Date"));
                let message = default_message(IssueCode::InvalidType, &extra, parsed_type(input));
                let issue = Issue::new(IssueCode::InvalidType, message)
                    .with("expected", "date")
                    .with("received", "Invalid Date")
                    .code_at(1);
                payload.issues.push(self.own_issue(issue));
                payload.value = input.cloned();
                payload
            }
        }
    }

    /// zod's `runChecks`.
    fn run_checks(&self, payload: &mut Payload) {
        let node = self.node();
        let mut aborted = payload.is_aborted(0);
        for check in &node.checks {
            if has_length_guard(&check.kind) {
                if payload.is_explicitly_aborted() || !has_length(payload.value.as_ref()) {
                    continue;
                }
            } else if aborted {
                continue;
            }
            let before = payload.issues.len();
            let env = CheckEnv {
                check,
                schema_error: node.error.as_deref(),
            };
            run_check(&env, payload);
            if payload.issues.len() != before && !aborted {
                aborted = payload.is_aborted(before);
            }
        }
    }
}

fn value_issue(values: Value) -> Issue {
    let mut extra = Map::new();
    extra.insert("values".to_string(), values.clone());
    let message = default_message(IssueCode::InvalidValue, &extra, "");
    Issue::new(IssueCode::InvalidValue, message).with("values", values)
}

fn nonoptional_extra() -> Map<String, Value> {
    let mut extra = Map::new();
    extra.insert("expected".to_string(), Value::from("nonoptional"));
    extra
}

/// Length checks carry zod's `when` guard: they run on anything that has a `length`.
fn has_length_guard(kind: &CheckKind) -> bool {
    matches!(
        kind,
        CheckKind::MinLength(_) | CheckKind::MaxLength(_) | CheckKind::Length(_)
    )
}

fn has_length(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::String(_) | Value::Array(_)))
}

fn run_check(env: &CheckEnv<'_>, payload: &mut Payload) {
    match &env.check.kind {
        CheckKind::MinLength(_)
        | CheckKind::MaxLength(_)
        | CheckKind::Length(_)
        | CheckKind::Regex(_)
        | CheckKind::Includes { .. }
        | CheckKind::StartsWith(_)
        | CheckKind::EndsWith(_)
        | CheckKind::Lowercase
        | CheckKind::Uppercase
        | CheckKind::Format(_)
        | CheckKind::Overwrite(_) => crate::string::run_string_check(env, payload),
        CheckKind::Greater { .. }
        | CheckKind::Less { .. }
        | CheckKind::MultipleOf(_)
        | CheckKind::NumberFormat(_) => crate::number::run_number_check(env, payload),
        CheckKind::Refine(refine) => {
            let valid = (refine.f.0)(payload.value.as_ref().unwrap_or(&NULL));
            if valid {
                return;
            }
            let message = INVALID_INPUT.to_string();
            let mut issue = Issue::custom(message).at(refine.path.clone()).path_at(1);
            if let Some(params) = &refine.params {
                issue = issue.with("params", params.clone());
            }
            payload.issues.push(env.raw(issue));
        }
        CheckKind::SuperRefine(f) => {
            let mut ctx = RefineCtx::new(payload.value.as_ref(), Some(!env.check.abort));
            (f.0)(payload.value.as_ref().unwrap_or(&NULL), &mut ctx);
            for mut raw in ctx.issues {
                if let Some(message) = env.check.message.as_deref()
                    && raw.issue.code == IssueCode::Custom
                    && raw.issue.extra.is_empty()
                {
                    raw.issue.message = message.to_string();
                }
                payload.issues.push(raw);
            }
        }
    }
}

/// The issues as a JSON array: how an `invalid_union` issue embeds the issues of its options.
pub(crate) fn issues_to_json(issues: &[Raw]) -> Value {
    Value::Array(issues.iter().map(|raw| raw.issue.to_json()).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::schema::{enum_, literal, null, number, string};

    fn issues_of(schema: &Schema, input: Value) -> String {
        match schema.parse(&input) {
            Ok(value) => format!("ok:{value}"),
            Err(error) => format!("err:{}", error.issues_json()),
        }
    }

    #[test]
    fn type_errors_name_expected_and_received() {
        assert_eq!(
            issues_of(&string(), json!(1)),
            r#"err:[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received number"}]"#
        );
        assert_eq!(
            issues_of(&number(), json!("x")),
            r#"err:[{"expected":"number","code":"invalid_type","path":[],"message":"Invalid input: expected number, received string"}]"#
        );
        assert_eq!(
            issues_of(&null(), json!(0)),
            r#"err:[{"expected":"null","code":"invalid_type","path":[],"message":"Invalid input: expected null, received number"}]"#
        );
    }

    #[test]
    fn literal_and_enum_report_invalid_value() {
        assert_eq!(
            issues_of(&literal("a"), json!("b")),
            r#"err:[{"code":"invalid_value","values":["a"],"path":[],"message":"Invalid input: expected \"a\""}]"#
        );
        assert_eq!(
            issues_of(&literal(1), json!(2)),
            r#"err:[{"code":"invalid_value","values":[1],"path":[],"message":"Invalid input: expected 1"}]"#
        );
        assert_eq!(
            issues_of(&enum_(&["a", "b"]), json!("c")),
            r#"err:[{"code":"invalid_value","values":["a","b"],"path":[],"message":"Invalid option: expected one of \"a\"|\"b\""}]"#
        );
        assert_eq!(issues_of(&literal(1), json!(1)), "ok:1");
    }

    #[test]
    fn optional_default_catch_and_nonoptional_follow_zod() {
        let schema = string().default_("x");
        assert_eq!(
            schema.parse_opt(None).expect("default applies"),
            Some(json!("x"))
        );
        assert!(
            !string()
                .min(3)
                .default_("x")
                .safe_parse(&json!("a"))
                .success,
            "a present value is validated, only undefined is replaced"
        );
        assert_eq!(string().optional().parse_opt(None).expect("optional"), None);
        assert_eq!(
            number().catch_(7).parse(&json!("q")).expect("catch"),
            json!(7)
        );
        assert_eq!(
            string().optional().nonoptional().safe_parse_opt(None).error.map(|e| e.issues_json().to_string()),
            Some(r#"[{"code":"invalid_type","expected":"nonoptional","path":[],"message":"Invalid input: expected nonoptional, received undefined"}]"#.to_string())
        );
        assert!(string().default_("x").optional().parse_opt(None).is_ok());
    }

    #[test]
    fn refine_and_super_refine_follow_zod_order_and_keys() {
        let schema = string()
            .min(3)
            .refine(|v| v.as_str().is_some_and(|s| s.len() > 5), "r");
        assert_eq!(
            issues_of(&schema, json!("ab")),
            r#"err:[{"origin":"string","code":"too_small","minimum":3,"inclusive":true,"path":[],"message":"Too small: expected string to have >=3 characters"},{"code":"custom","path":[],"message":"r"}]"#
        );
        let params = crate::schema::RefineParams::new()
            .message("m")
            .path(vec!["p".into()])
            .params(json!({"k": 1}));
        assert_eq!(
            issues_of(&string().refine(|_| false, params), json!("ab")),
            r#"err:[{"code":"custom","path":["p"],"params":{"k":1},"message":"m"}]"#
        );
        assert_eq!(
            issues_of(
                &string().refine(|_| false, crate::schema::RefineParams::default()),
                json!("ab")
            ),
            r#"err:[{"code":"custom","path":[],"message":"Invalid input"}]"#
        );
        assert_eq!(
            issues_of(&string().refine(|_| false, "r"), json!(5)),
            r#"err:[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received number"}]"#
        );
        let sup = string().super_refine(|_, ctx| {
            ctx.add_issue(IssueSpec::custom("m1").path(vec!["a".into()]));
            ctx.add_issue(
                IssueSpec::new(IssueCode::Custom)
                    .path(vec!["b".into()])
                    .message("m2"),
            );
            ctx.add_message("str");
            ctx.add_issue(
                IssueSpec::new(IssueCode::TooBig)
                    .with("maximum", 3)
                    .with("origin", "array")
                    .with("inclusive", true),
            );
        });
        assert_eq!(
            issues_of(&sup, json!("x")),
            r#"err:[{"code":"custom","message":"m1","path":["a"]},{"code":"custom","path":["b"],"message":"m2"},{"message":"str","code":"custom","path":[]},{"code":"too_big","maximum":3,"origin":"array","inclusive":true,"path":[],"message":"Too big: expected array to have <=3 items"}]"#
        );
    }

    #[test]
    fn transforms_pipes_and_preprocess_chain_outputs() {
        let length = string().transform(|v| json!(v.as_str().map_or(0, str::len)));
        assert_eq!(issues_of(&length, json!("abc")), "ok:3");
        let piped = length.pipe(number().min(5));
        assert_eq!(
            issues_of(&piped, json!("abc")),
            r#"err:[{"origin":"number","code":"too_small","minimum":5,"inclusive":true,"path":[],"message":"Too small: expected number to be >=5"}]"#
        );
        let pre = crate::schema::preprocess(
            |v| json!(v.as_str().and_then(|s| s.parse::<i64>().ok())),
            number(),
        );
        assert_eq!(issues_of(&pre, json!("12")), "ok:12");
        let failing = string().transform_with(|_, ctx| {
            ctx.add_issue(IssueSpec::custom("tx"));
            None
        });
        assert_eq!(
            issues_of(&failing, json!("abc")),
            r#"err:[{"code":"custom","message":"tx","path":[]}]"#
        );
    }

    #[test]
    fn lazy_readonly_json_and_describe_parse_like_their_inner() {
        assert!(
            crate::schema::lazy(string)
                .safe_parse(&json!(1))
                .error
                .is_some()
        );
        assert_eq!(issues_of(&string().readonly(), json!("a")), r#"ok:"a""#);
        assert_eq!(
            issues_of(
                &crate::schema::json(),
                json!({"a": [1, "x", null, {"b": true}]})
            ),
            r#"ok:{"a":[1,"x",null,{"b":true}]}"#
        );
        assert!(crate::schema::any().accepts_undefined());
        assert!(!string().accepts_undefined());
        assert!(string().nullable().accepts_null());
    }

    #[test]
    fn custom_messages_override_defaults() {
        assert_eq!(
            issues_of(&string().with_error("nope"), json!(1)),
            r#"err:[{"expected":"string","code":"invalid_type","path":[],"message":"nope"}]"#
        );
        assert_eq!(
            issues_of(&string().min(2).with_message("short"), json!("a")),
            r#"err:[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"short"}]"#
        );
    }

    /// Runs every `(input json, expected)` row; the rows were printed by
    /// `lanes/f04/probe3.mjs` from zod 4.6.5 (`./x js lanes/f04/probe3.mjs`).
    fn rows(schema: &Schema, cases: &[(&str, &str)]) {
        for (input, expected) in cases {
            let value: Value = serde_json::from_str(input).expect("test input is JSON");
            assert_eq!(issues_of(schema, value), *expected, "input {input}");
        }
    }

    #[test]
    fn zod_vectors_checks_and_continue_semantics() {
        use crate::schema::{RefineParams, object};
        rows(
            &string().min(3).max(2),
            &[
                (
                    r#""abc""#,
                    r#"err:[{"origin":"string","code":"too_big","maximum":2,"inclusive":true,"path":[],"message":"Too big: expected string to have <=2 characters"}]"#,
                ),
                (
                    r#""""#,
                    r#"err:[{"origin":"string","code":"too_small","minimum":3,"inclusive":true,"path":[],"message":"Too small: expected string to have >=3 characters"}]"#,
                ),
                (
                    r#""ab""#,
                    r#"err:[{"origin":"string","code":"too_small","minimum":3,"inclusive":true,"path":[],"message":"Too small: expected string to have >=3 characters"}]"#,
                ),
            ],
        );
        let refined = object([("a", string().min(3))]).refine(|v| v["a"] == json!("zzz"), "obj");
        rows(
            &refined,
            &[
                (
                    r#"{"a":"x"}"#,
                    r#"err:[{"origin":"string","code":"too_small","minimum":3,"inclusive":true,"path":["a"],"message":"Too small: expected string to have >=3 characters"},{"code":"custom","path":[],"message":"obj"}]"#,
                ),
                (
                    r#"{"a":1}"#,
                    r#"err:[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received number"}]"#,
                ),
                (r#"{"a":"zzz"}"#, r#"ok:{"a":"zzz"}"#),
            ],
        );
        let optional = string().optional().refine(
            |v| v.is_null() || v.as_str().is_some_and(|s| s.len() > 1),
            "r",
        );
        rows(
            &optional,
            &[
                (
                    r#""a""#,
                    r#"err:[{"code":"custom","path":[],"message":"r"}]"#,
                ),
                (r#""ab""#, r#"ok:"ab""#),
            ],
        );
        let strict_then_transform = crate::schema::strict_object([("a", string())])
            .transform(|v| json!(v["a"].as_str().map_or(0, str::len)));
        rows(
            &strict_then_transform,
            &[
                (
                    r#"{"a":"xy","b":1}"#,
                    r#"err:[{"code":"unrecognized_keys","keys":["b"],"path":[],"message":"Unrecognized key: \"b\""}]"#,
                ),
                (r#"{"a":"xy"}"#, r#"ok:2"#),
            ],
        );
        rows(
            &number().int().gt(10),
            &[
                (
                    r#"1.5"#,
                    r#"err:[{"expected":"int","format":"safeint","code":"invalid_type","path":[],"message":"Invalid input: expected int, received number"}]"#,
                ),
                (
                    r#"5"#,
                    r#"err:[{"origin":"number","code":"too_small","minimum":10,"inclusive":false,"path":[],"message":"Too small: expected number to be >10"}]"#,
                ),
                (r#"11"#, r#"ok:11"#),
            ],
        );
        rows(
            &number().gt(10).int(),
            &[
                (
                    r#"1.5"#,
                    r#"err:[{"origin":"number","code":"too_small","minimum":10,"inclusive":false,"path":[],"message":"Too small: expected number to be >10"},{"expected":"int","format":"safeint","code":"invalid_type","path":[],"message":"Invalid input: expected int, received number"}]"#,
                ),
                (
                    r#"5"#,
                    r#"err:[{"origin":"number","code":"too_small","minimum":10,"inclusive":false,"path":[],"message":"Too small: expected number to be >10"}]"#,
                ),
                (r#"11"#, r#"ok:11"#),
            ],
        );
        rows(
            &string().uuid().min(40),
            &[
                (
                    r#""123e4567-e89b-42d3-a456-426614174000""#,
                    r#"err:[{"origin":"string","code":"too_small","minimum":40,"inclusive":true,"path":[],"message":"Too small: expected string to have >=40 characters"}]"#,
                ),
                (
                    r#""zz""#,
                    r#"err:[{"origin":"string","code":"invalid_format","format":"uuid","pattern":"/^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}|00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$/","path":[],"message":"Invalid UUID"},{"origin":"string","code":"too_small","minimum":40,"inclusive":true,"path":[],"message":"Too small: expected string to have >=40 characters"}]"#,
                ),
            ],
        );
        let ordered = object([("a", number()), ("b", number())]).refine(
            |v| v["a"].as_f64() < v["b"].as_f64(),
            RefineParams::new().message("a<b").path(vec!["b".into()]),
        );
        rows(
            &ordered,
            &[
                (
                    r#"{"a":2,"b":1}"#,
                    r#"err:[{"code":"custom","path":["b"],"message":"a<b"}]"#,
                ),
                (r#"{"a":1,"b":2}"#, r#"ok:{"a":1,"b":2}"#),
            ],
        );
        let fatal = string()
            .super_refine(|_, ctx| {
                ctx.add_issue(IssueSpec::custom("first").fatal());
                ctx.add_issue(IssueSpec::custom("second"));
            })
            .refine(|_| false, "late");
        rows(
            &fatal,
            &[(
                r#""x""#,
                r#"err:[{"code":"custom","message":"first","fatal":true,"path":[]},{"code":"custom","message":"second","path":[]}]"#,
            )],
        );
        let aborting = string()
            .refine(|_| false, RefineParams::new().message("one").abort())
            .refine(|_| false, "two");
        rows(
            &aborting,
            &[(
                r#""x""#,
                r#"err:[{"code":"custom","path":[],"message":"one"}]"#,
            )],
        );
        rows(
            &number().min(1).max(5),
            &[
                (
                    r#"0"#,
                    r#"err:[{"origin":"number","code":"too_small","minimum":1,"inclusive":true,"path":[],"message":"Too small: expected number to be >=1"}]"#,
                ),
                (
                    r#"6"#,
                    r#"err:[{"origin":"number","code":"too_big","maximum":5,"inclusive":true,"path":[],"message":"Too big: expected number to be <=5"}]"#,
                ),
                (r#"3"#, r#"ok:3"#),
            ],
        );
        rows(
            &string().starts_with("a").ends_with("z"),
            &[
                (
                    r#""bb""#,
                    r#"err:[{"origin":"string","code":"invalid_format","format":"starts_with","prefix":"a","path":[],"message":"Invalid string: must start with \"a\""},{"origin":"string","code":"invalid_format","format":"ends_with","suffix":"z","path":[],"message":"Invalid string: must end with \"z\""}]"#,
                ),
                (r#""az""#, r#"ok:"az""#),
                (
                    r#""a""#,
                    r#"err:[{"origin":"string","code":"invalid_format","format":"ends_with","suffix":"z","path":[],"message":"Invalid string: must end with \"z\""}]"#,
                ),
            ],
        );
    }

    #[test]
    fn zod_vectors_wrappers_in_objects() {
        use crate::schema::{any, array, boolean, literal, object, record, tuple, unknown};
        let union_default = object([(
            "a",
            crate::schema::union(vec![string().default_("x"), number()]),
        )]);
        rows(
            &union_default,
            &[
                (r#"{}"#, r#"ok:{"a":"x"}"#),
                (r#"{"a":1}"#, r#"ok:{"a":1}"#),
                (
                    r#"{"a":true}"#,
                    r#"err:[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received boolean"}],[{"expected":"number","code":"invalid_type","path":[],"message":"Invalid input: expected number, received boolean"}]],"path":["a"],"message":"Invalid input"}]"#,
                ),
            ],
        );
        let nested_default = object([(
            "a",
            object([("b", string().default_("d"))]).default_(json!({"b": "q"})),
        )]);
        rows(
            &nested_default,
            &[
                (r#"{}"#, r#"ok:{"a":{"b":"q"}}"#),
                (r#"{"a":{}}"#, r#"ok:{"a":{"b":"d"}}"#),
                (r#"{"a":{"b":"z"}}"#, r#"ok:{"a":{"b":"z"}}"#),
                (
                    r#"{"a":null}"#,
                    r#"err:[{"expected":"object","code":"invalid_type","path":["a"],"message":"Invalid input: expected object, received null"}]"#,
                ),
            ],
        );
        let catch_in_union = object([(
            "a",
            crate::schema::union(vec![number().catch_(0), string()]),
        )]);
        rows(
            &catch_in_union,
            &[
                (r#"{"a":"x"}"#, r#"ok:{"a":0}"#),
                (r#"{"a":null}"#, r#"ok:{"a":0}"#),
            ],
        );
        let upper = object([(
            "a",
            string()
                .transform(|v| json!(v.as_str().unwrap_or("").to_uppercase()))
                .optional(),
        )]);
        rows(
            &upper,
            &[
                (r#"{}"#, r#"ok:{}"#),
                (r#"{"a":"x"}"#, r#"ok:{"a":"X"}"#),
                (
                    r#"{"a":1}"#,
                    r#"err:[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received number"}]"#,
                ),
            ],
        );
        rows(
            &object([("a", string().nullish().default_("d"))]),
            &[
                (r#"{}"#, r#"ok:{"a":"d"}"#),
                (r#"{"a":null}"#, r#"ok:{"a":null}"#),
                (r#"{"a":"x"}"#, r#"ok:{"a":"x"}"#),
            ],
        );
        let partial_required = object([("a", string()), ("b", number())])
            .partial()
            .required();
        rows(
            &partial_required,
            &[
                (
                    r#"{}"#,
                    r#"err:[{"code":"invalid_type","expected":"nonoptional","path":["a"],"message":"Invalid input: expected nonoptional, received undefined"},{"code":"invalid_type","expected":"nonoptional","path":["b"],"message":"Invalid input: expected nonoptional, received undefined"}]"#,
                ),
                (r#"{"a":"x","b":1}"#, r#"ok:{"a":"x","b":1}"#),
            ],
        );
        let derived = object([("a", string()), ("b", number())])
            .strict()
            .pick(&["a"])
            .extend([("c", boolean())]);
        rows(
            &derived,
            &[
                (r#"{"a":"x","c":true}"#, r#"ok:{"a":"x","c":true}"#),
                (
                    r#"{"a":"x","c":true,"b":1}"#,
                    r#"err:[{"code":"unrecognized_keys","keys":["b"],"path":[],"message":"Unrecognized key: \"b\""}]"#,
                ),
            ],
        );
        rows(
            &object([("a", array(string()).readonly().optional())]),
            &[
                (r#"{"a":["x"]}"#, r#"ok:{"a":["x"]}"#),
                (r#"{}"#, r#"ok:{}"#),
            ],
        );
        rows(
            &object([("a", any().default_(5)), ("b", unknown())]),
            &[
                (
                    r#"{}"#,
                    r#"err:[{"code":"invalid_type","expected":"nonoptional","path":["b"],"message":"Invalid input: expected nonoptional, received undefined"}]"#,
                ),
                (r#"{"a":null,"b":2}"#, r#"ok:{"a":null,"b":2}"#),
            ],
        );
        rows(
            &object([("a", string().optional().nonoptional())]),
            &[
                (
                    r#"{}"#,
                    r#"err:[{"code":"invalid_type","expected":"nonoptional","path":["a"],"message":"Invalid input: expected nonoptional, received undefined"}]"#,
                ),
                (r#"{"a":"x"}"#, r#"ok:{"a":"x"}"#),
            ],
        );
        rows(
            &object([("a", string().min(3).prefault("xy"))]),
            &[
                (
                    r#"{}"#,
                    r#"err:[{"origin":"string","code":"too_small","minimum":3,"inclusive":true,"path":["a"],"message":"Too small: expected string to have >=3 characters"}]"#,
                ),
                (r#"{"a":"abc"}"#, r#"ok:{"a":"abc"}"#),
            ],
        );
        rows(
            &string().describe("d").default_("x"),
            &[
                (
                    r#"1"#,
                    r#"err:[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received number"}]"#,
                ),
                (r#""y""#, r#"ok:"y""#),
            ],
        );
        rows(
            &object([
                ("a", literal(true)),
                ("b", literal(Value::Null)),
                ("c", literal(0)),
            ]),
            &[
                (
                    r#"{"a":false,"b":1,"c":1}"#,
                    r#"err:[{"code":"invalid_value","values":[true],"path":["a"],"message":"Invalid input: expected true"},{"code":"invalid_value","values":[null],"path":["b"],"message":"Invalid input: expected null"},{"code":"invalid_value","values":[0],"path":["c"],"message":"Invalid input: expected 0"}]"#,
                ),
                (
                    r#"{"a":true,"b":null,"c":0}"#,
                    r#"ok:{"a":true,"b":null,"c":0}"#,
                ),
            ],
        );
        rows(
            &tuple(vec![string(), number().optional()]),
            &[
                (r#"["a"]"#, r#"ok:["a"]"#),
                (r#"["a",1]"#, r#"ok:["a",1]"#),
                (
                    r#"[]"#,
                    r#"err:[{"code":"too_small","minimum":1,"inclusive":true,"origin":"array","path":[],"message":"Too small: expected array to have >=1 items"}]"#,
                ),
                (
                    r#"["a",1,2]"#,
                    r#"err:[{"code":"too_big","maximum":2,"inclusive":true,"origin":"array","path":[],"message":"Too big: expected array to have <=2 items"}]"#,
                ),
                (
                    r#"["a","x"]"#,
                    r#"err:[{"expected":"number","code":"invalid_type","path":[1],"message":"Invalid input: expected number, received string"}]"#,
                ),
            ],
        );
        rows(
            &record(string(), string()),
            &[(
                r#"{"2":"b","1":"a","z":"c"}"#,
                r#"ok:{"1":"a","2":"b","z":"c"}"#,
            )],
        );
    }

    #[test]
    fn zod_vectors_collections_unions_and_dates() {
        use crate::schema::{
            array, coerce_date, discriminated_union, enum_, intersection, literal, object, record,
            strict_object, union,
        };
        rows(
            &array(number()).min(3),
            &[
                (
                    r#"["a"]"#,
                    r#"err:[{"expected":"number","code":"invalid_type","path":[0],"message":"Invalid input: expected number, received string"},{"origin":"array","code":"too_small","minimum":3,"inclusive":true,"path":[],"message":"Too small: expected array to have >=3 items"}]"#,
                ),
                (r#"[1,2,3]"#, r#"ok:[1,2,3]"#),
                (
                    r#"[]"#,
                    r#"err:[{"origin":"array","code":"too_small","minimum":3,"inclusive":true,"path":[],"message":"Too small: expected array to have >=3 items"}]"#,
                ),
            ],
        );
        rows(
            &array(strict_object([("id", string())])).nonempty(),
            &[
                (
                    r#"[]"#,
                    r#"err:[{"origin":"array","code":"too_small","minimum":1,"inclusive":true,"path":[],"message":"Too small: expected array to have >=1 items"}]"#,
                ),
                (
                    r#"[{"id":"a","x":1}]"#,
                    r#"err:[{"code":"unrecognized_keys","keys":["x"],"path":[0],"message":"Unrecognized key: \"x\""}]"#,
                ),
                (
                    r#"[{"id":1}]"#,
                    r#"err:[{"expected":"string","code":"invalid_type","path":[0,"id"],"message":"Invalid input: expected string, received number"}]"#,
                ),
            ],
        );
        rows(
            &record(string(), array(number())),
            &[
                (
                    r#"{"a":[1],"b":["x"]}"#,
                    r#"err:[{"expected":"number","code":"invalid_type","path":["b",0],"message":"Invalid input: expected number, received string"}]"#,
                ),
                (
                    r#"{"a":1}"#,
                    r#"err:[{"expected":"array","code":"invalid_type","path":["a"],"message":"Invalid input: expected array, received number"}]"#,
                ),
            ],
        );
        rows(
            &object([("kind", enum_(&["a", "b"])), ("n", number().optional())]),
            &[
                (
                    r#"{"kind":"c"}"#,
                    r#"err:[{"code":"invalid_value","values":["a","b"],"path":["kind"],"message":"Invalid option: expected one of \"a\"|\"b\""}]"#,
                ),
                (
                    r#"{"kind":"a","n":"q"}"#,
                    r#"err:[{"expected":"number","code":"invalid_type","path":["n"],"message":"Invalid input: expected number, received string"}]"#,
                ),
                (
                    r#"{}"#,
                    r#"err:[{"code":"invalid_value","values":["a","b"],"path":["kind"],"message":"Invalid option: expected one of \"a\"|\"b\""}]"#,
                ),
            ],
        );
        let literals = union(vec![literal("a"), literal("b"), literal(3)]);
        let literal_failure = r#"err:[{"code":"invalid_union","errors":[[{"code":"invalid_value","values":["a"],"path":[],"message":"Invalid input: expected \"a\""}],[{"code":"invalid_value","values":["b"],"path":[],"message":"Invalid input: expected \"b\""}],[{"code":"invalid_value","values":[3],"path":[],"message":"Invalid input: expected 3"}]],"path":[],"message":"Invalid input"}]"#;
        rows(
            &literals,
            &[
                (r#""a""#, r#"ok:"a""#),
                (r#""c""#, literal_failure),
                (r#"3"#, r#"ok:3"#),
                (r#"4"#, literal_failure),
            ],
        );
        let nested = object([(
            "u",
            discriminated_union(
                "k",
                vec![
                    object([("k", literal("x")), ("v", number())]),
                    object([("k", literal("y")), ("w", string())]),
                ],
            ),
        )]);
        rows(
            &nested,
            &[
                (r#"{"u":{"k":"x","v":1}}"#, r#"ok:{"u":{"k":"x","v":1}}"#),
                (
                    r#"{"u":{"k":"z"}}"#,
                    r#"err:[{"code":"invalid_union","errors":[],"note":"No matching discriminator","discriminator":"k","options":["x","y"],"path":["u","k"],"message":"Invalid discriminator value. Expected 'x' | 'y'"}]"#,
                ),
                (
                    r#"{"u":{"k":"y","w":2}}"#,
                    r#"err:[{"expected":"string","code":"invalid_type","path":["u","w"],"message":"Invalid input: expected string, received number"}]"#,
                ),
                (
                    r#"{"u":1}"#,
                    r#"err:[{"code":"invalid_type","expected":"object","path":["u"],"message":"Invalid input: expected object, received number"}]"#,
                ),
            ],
        );
        rows(
            &strict_object([("a", string()), ("b", number())]),
            &[(
                r#"{"c":1,"d":2}"#,
                r#"err:[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received undefined"},{"expected":"number","code":"invalid_type","path":["b"],"message":"Invalid input: expected number, received undefined"},{"code":"unrecognized_keys","keys":["c","d"],"path":[],"message":"Unrecognized keys: \"c\", \"d\""}]"#,
            )],
        );
        let rows_of_cells = object([("rows", array(object([("cells", array(number()))])))]);
        rows(
            &rows_of_cells,
            &[(
                r#"{"rows":[{"cells":[1,"a"]},{"cells":2}]}"#,
                r#"err:[{"expected":"number","code":"invalid_type","path":["rows",0,"cells",1],"message":"Invalid input: expected number, received string"},{"expected":"array","code":"invalid_type","path":["rows",1,"cells"],"message":"Invalid input: expected array, received number"}]"#,
            )],
        );
        rows(
            &coerce_date(),
            &[
                (r#""2020-01-01""#, r#"ok:"2020-01-01T00:00:00.000Z""#),
                (
                    r#""xx""#,
                    r#"err:[{"expected":"date","code":"invalid_type","received":"Invalid Date","path":[],"message":"Invalid input: expected date, received Date"}]"#,
                ),
                (r#"0"#, r#"ok:"1970-01-01T00:00:00.000Z""#),
                (
                    r#""2020-01-01T10:00:00.000Z""#,
                    r#"ok:"2020-01-01T10:00:00.000Z""#,
                ),
                (r#"true"#, r#"ok:"1970-01-01T00:00:00.001Z""#),
                (r#"null"#, r#"ok:"1970-01-01T00:00:00.000Z""#),
            ],
        );
        let records = intersection(record(string(), number()), object([("a", number())]));
        rows(
            &records,
            &[
                (r#"{"a":1,"b":2}"#, r#"ok:{"a":1,"b":2}"#),
                (
                    r#"{"a":1,"b":"x"}"#,
                    r#"err:[{"expected":"number","code":"invalid_type","path":["b"],"message":"Invalid input: expected number, received string"}]"#,
                ),
            ],
        );
        let arrays = union(vec![array(string()), array(number())]);
        rows(
            &arrays,
            &[
                (r#"[1,2]"#, r#"ok:[1,2]"#),
                (r#"["a"]"#, r#"ok:["a"]"#),
                (
                    r#"[true]"#,
                    r#"err:[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":[0],"message":"Invalid input: expected string, received boolean"}],[{"expected":"number","code":"invalid_type","path":[0],"message":"Invalid input: expected number, received boolean"}]],"path":[],"message":"Invalid input"}]"#,
                ),
                (
                    r#""x""#,
                    r#"err:[{"code":"invalid_union","errors":[[{"expected":"array","code":"invalid_type","path":[],"message":"Invalid input: expected array, received string"}],[{"expected":"array","code":"invalid_type","path":[],"message":"Invalid input: expected array, received string"}]],"path":[],"message":"Invalid input"}]"#,
                ),
            ],
        );
        rows(
            &object([("a", object([("b", string())]))]),
            &[(r#"{"a":{"b":"x","c":1},"d":2}"#, r#"ok:{"a":{"b":"x"}}"#)],
        );
    }

    #[test]
    fn preprocess_fills_a_missing_field_like_zod() {
        let schema = crate::schema::object([(
            "a",
            crate::schema::preprocess(|v| if v.is_null() { json!(1) } else { v.clone() }, number()),
        )]);
        rows(
            &schema,
            &[
                (r#"{}"#, r#"ok:{"a":1}"#),
                (r#"{"a":5}"#, r#"ok:{"a":5}"#),
                (
                    r#"{"a":"x"}"#,
                    r#"err:[{"expected":"number","code":"invalid_type","path":["a"],"message":"Invalid input: expected number, received string"}]"#,
                ),
            ],
        );
    }

    #[test]
    fn preprocess_hands_an_absent_field_on_as_absent() {
        // contracts/src/tools/task-output.ts: `semanticBoolean(z.boolean().default(true))`; the
        // original parses `{}` to the default (lanes/t2/task_tools_probe.ts, `parse.defaults`).
        let schema = crate::schema::object([(
            "a",
            crate::schema::preprocess(|v| v.clone(), crate::schema::boolean().default_(true)),
        )]);
        rows(
            &schema,
            &[
                (r#"{}"#, r#"ok:{"a":true}"#),
                (r#"{"a":false}"#, r#"ok:{"a":false}"#),
                (
                    r#"{"a":null}"#,
                    r#"err:[{"expected":"boolean","code":"invalid_type","path":["a"],"message":"Invalid input: expected boolean, received null"}]"#,
                ),
            ],
        );
    }
    #[test]
    fn closures_suppliers_and_recursion_work() {
        let dynamic = crate::schema::object([("a", string().default_with(|| json!("made")))]);
        rows(&dynamic, &[(r#"{}"#, r#"ok:{"a":"made"}"#)]);
        let caught = string().catch_with(|ctx| json!(ctx.issues.len()));
        rows(&caught, &[(r#"5"#, r#"ok:1"#), (r#""s""#, r#"ok:"s""#)]);
        fn tree() -> Schema {
            crate::schema::object([
                ("name", string()),
                ("children", crate::schema::lazy(tree).array().optional()),
            ])
        }
        rows(
            &tree(),
            &[
                (
                    r#"{"name":"a","children":[{"name":"b"},{"name":"c","children":[]}]}"#,
                    r#"ok:{"name":"a","children":[{"name":"b"},{"name":"c","children":[]}]}"#,
                ),
                (
                    r#"{"name":"a","children":[{"name":1}]}"#,
                    r#"err:[{"expected":"string","code":"invalid_type","path":["children",0,"name"],"message":"Invalid input: expected string, received number"}]"#,
                ),
            ],
        );
    }

    #[test]
    fn schemas_are_shareable_across_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Schema>();
        assert_send_sync::<SchemaError>();
        let schema = std::sync::Arc::new(string().min(1));
        let worker = {
            let schema = std::sync::Arc::clone(&schema);
            std::thread::spawn(move || schema.safe_parse(&json!("x")).success)
        };
        assert!(worker.join().expect("worker thread finishes"));
    }
}
