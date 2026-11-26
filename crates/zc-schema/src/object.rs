//! Arrays, tuples, objects and records: the port of zod 4.6.5's `$ZodArray`, `$ZodTuple`,
//! `$ZodObject`, `$ZodRecord` (`core/schemas.js`) and the object builders of `core/util.js`
//! (`pick`, `omit`, `extend`, `merge`, `partial`, `required`).
//!
//! The builders and combinators live in `impl Schema`; `parse_*` are the run side called from
//! `parse.rs`. Key order follows JavaScript objects: integer-like keys come first in ascending
//! order, then the other keys in insertion order (see [`js_key_order`]); the output of an object
//! parse follows its shape, then the catchall keys.
//!
//! Deviations: a key whose parsed value is `undefined` is left out of the output (JSON has no
//! `undefined`); `"x" in input` is a plain key lookup (no prototype chain); misuse that zod
//! reports by throwing while the schema is built (`pick` of an unknown key, `extend` of a refined
//! object over an existing key, ...) panics here with the same message.

use serde_json::{Map, Value};

use crate::issue::{Issue, IssueCode, PathSegment, default_message, js_number, number_string};
use crate::parse::{Payload, Raw, issues_to_json};
use crate::schema::{Kind, Node, OptIn, Schema, enum_, never, unknown};

/// The shape of an object schema and its policy for unknown keys.
#[derive(Debug, Clone)]
pub struct ObjectDef {
    /// The fields in JavaScript key order.
    pub shape: Vec<(String, Schema)>,
    /// `None` strips unknown keys, `Some(never)` rejects them (strict), `Some(unknown)` keeps
    /// them (passthrough), any other schema validates them.
    pub catchall: Option<Schema>,
    /// True when the catchall came from `.passthrough()` / `z.looseObject` rather than from
    /// `.catchall(z.unknown())`. Parsing treats both alike; zod 3's JSON Schema emitter does not
    /// (`additionalProperties: true` versus `{}`). Cleared by `strict`, `strip` and `catchall`,
    /// kept by `extend`, `pick`, `omit`, `partial`, `required`, taken from the argument of `merge`.
    pub passthrough: bool,
}

impl ObjectDef {
    /// The schema of a field.
    pub fn field(&self, name: &str) -> Option<&Schema> {
        self.shape
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, schema)| schema)
    }

    /// True for `.strict()` objects.
    pub fn is_strict(&self) -> bool {
        matches!(self.catchall.as_ref().map(Schema::kind), Some(Kind::Never))
    }

    /// True for `.passthrough()` / `.loose()` objects.
    pub fn is_passthrough(&self) -> bool {
        matches!(
            self.catchall.as_ref().map(Schema::kind),
            Some(Kind::Unknown)
        )
    }
}

/// `z.tuple([...], rest?)`.
#[derive(Debug, Clone)]
pub struct TupleDef {
    /// The positional schemas.
    pub items: Vec<Schema>,
    /// The schema of every further element.
    pub rest: Option<Schema>,
}

/// `z.record(key, value)`.
#[derive(Debug, Clone)]
pub struct RecordDef {
    /// The key schema (strings; an enum or literal key makes the record exhaustive).
    pub key: Schema,
    /// The value schema.
    pub value: Schema,
    /// `z.partialRecord`: an enum key schema no longer demands every key.
    pub partial: bool,
    /// `z.looseRecord`: keys that fail the key schema pass through unchanged.
    pub loose: bool,
}

/// The canonical array index of a property name (`"0"`, `"17"`), if it is one.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    if !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

/// The keys of an object in the order JavaScript enumerates them.
pub(crate) fn js_key_order(map: &Map<String, Value>) -> Vec<&String> {
    let mut indexed: Vec<(u32, &String)> = Vec::new();
    let mut named: Vec<&String> = Vec::new();
    for key in map.keys() {
        match array_index(key) {
            Some(index) => indexed.push((index, key)),
            None => named.push(key),
        }
    }
    if indexed.is_empty() {
        return named;
    }
    indexed.sort_by_key(|entry| entry.0);
    indexed
        .into_iter()
        .map(|entry| entry.1)
        .chain(named)
        .collect()
}

/// An object value whose keys follow JavaScript's enumeration order.
pub(crate) fn finish_object(map: Map<String, Value>) -> Value {
    if map.keys().all(|key| array_index(key).is_none()) {
        return Value::Object(map);
    }
    let mut ordered = Map::new();
    for key in js_key_order(&map) {
        if let Some(value) = map.get(key) {
            ordered.insert(key.clone(), value.clone());
        }
    }
    Value::Object(ordered)
}

/// A deep copy of `value` whose objects enumerate their keys the way JavaScript does (integer-like
/// keys first). zod hands an `unknown` / `any` / `custom` value back unchanged, and a JavaScript
/// object can only be in that order; a `serde_json` value parsed from text keeps text order, so
/// the port reorders where it hands an input value back.
pub(crate) fn js_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for key in js_key_order(map) {
                if let Some(entry) = map.get(key) {
                    out.insert(key.clone(), js_value(entry));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(js_value).collect()),
        other => other.clone(),
    }
}

fn ordered_shape(fields: Vec<(String, Schema)>) -> Vec<(String, Schema)> {
    let mut merged: Vec<(String, Schema)> = Vec::new();
    for (key, schema) in fields {
        match merged.iter_mut().find(|(existing, _)| *existing == key) {
            Some(slot) => slot.1 = schema,
            None => merged.push((key, schema)),
        }
    }
    let probe: Map<String, Value> = merged
        .iter()
        .map(|(key, _)| (key.clone(), Value::Null))
        .collect();
    let order: Vec<String> = js_key_order(&probe).into_iter().cloned().collect();
    let mut sorted = Vec::with_capacity(merged.len());
    for key in order {
        if let Some(at) = merged.iter().position(|(name, _)| *name == key) {
            sorted.push(merged.remove(at));
        }
    }
    sorted
}

fn object_schema(
    fields: Vec<(String, Schema)>,
    catchall: Option<Schema>,
    passthrough: bool,
) -> Schema {
    Schema::new(Kind::Object(ObjectDef {
        shape: ordered_shape(fields),
        catchall,
        passthrough,
    }))
}

/// `z.object({...})`: unknown keys are stripped.
pub fn object<K: Into<String>>(fields: impl IntoIterator<Item = (K, Schema)>) -> Schema {
    object_schema(
        fields
            .into_iter()
            .map(|(key, schema)| (key.into(), schema))
            .collect(),
        None,
        false,
    )
}

/// `z.strictObject({...})`: unknown keys are an error.
pub fn strict_object<K: Into<String>>(fields: impl IntoIterator<Item = (K, Schema)>) -> Schema {
    object_schema(
        fields
            .into_iter()
            .map(|(key, schema)| (key.into(), schema))
            .collect(),
        Some(never()),
        false,
    )
}

/// `z.looseObject({...})`: unknown keys pass through.
pub fn loose_object<K: Into<String>>(fields: impl IntoIterator<Item = (K, Schema)>) -> Schema {
    object_schema(
        fields
            .into_iter()
            .map(|(key, schema)| (key.into(), schema))
            .collect(),
        Some(unknown()),
        true,
    )
}

/// `z.record(key, value)`.
pub fn record(key: Schema, value: Schema) -> Schema {
    Schema::new(Kind::Record(RecordDef {
        key,
        value,
        partial: false,
        loose: false,
    }))
}

/// `z.partialRecord(key, value)`.
pub fn partial_record(key: Schema, value: Schema) -> Schema {
    Schema::new(Kind::Record(RecordDef {
        key,
        value,
        partial: true,
        loose: false,
    }))
}

/// `z.array(element)`.
pub fn array(element: Schema) -> Schema {
    Schema::new(Kind::Array(element))
}

/// `z.tuple([...])`.
pub fn tuple(items: Vec<Schema>) -> Schema {
    Schema::new(Kind::Tuple(TupleDef { items, rest: None }))
}

/// `z.tuple([...], rest)`.
pub fn tuple_with_rest(items: Vec<Schema>, rest: Schema) -> Schema {
    Schema::new(Kind::Tuple(TupleDef {
        items,
        rest: Some(rest),
    }))
}

impl Schema {
    fn object_def(&self, method: &str) -> &ObjectDef {
        match self.kind() {
            Kind::Object(def) => def,
            _ => panic!("zc_schema: {method}() is only defined on object schemas"),
        }
    }

    /// The fields of an object schema (zod: `.shape`).
    pub fn shape(&self) -> Option<&[(String, Schema)]> {
        match self.kind() {
            Kind::Object(def) => Some(&def.shape),
            _ => None,
        }
    }

    /// The element schema of an array (zod: `.element`).
    pub fn element(&self) -> Option<&Schema> {
        match self.kind() {
            Kind::Array(element) => Some(element),
            _ => None,
        }
    }

    /// A node of the same object with the shape and catchall of `def`; metadata that zod keeps
    /// on a derived object (checks, error) stays, the description does not.
    fn derived_object(&self, def: ObjectDef, checks: Option<Vec<crate::schema::Check>>) -> Schema {
        let mut node: Node = self.to_node();
        node.kind = Kind::Object(def);
        node.description = None;
        if let Some(checks) = checks {
            node.checks = checks;
        }
        Schema::from_node(node)
    }

    fn with_catchall(&self, method: &str, catchall: Option<Schema>, passthrough: bool) -> Schema {
        let def = self.object_def(method);
        self.derived_object(
            ObjectDef {
                shape: def.shape.clone(),
                catchall,
                passthrough,
            },
            None,
        )
    }

    /// `.strict()`: unknown keys are an `unrecognized_keys` issue.
    pub fn strict(&self) -> Schema {
        self.with_catchall("strict", Some(never()), false)
    }

    /// `.passthrough()` / `.loose()`: unknown keys are kept.
    pub fn passthrough(&self) -> Schema {
        self.with_catchall("passthrough", Some(unknown()), true)
    }

    /// `.strip()`: unknown keys are dropped (the default).
    pub fn strip(&self) -> Schema {
        self.with_catchall("strip", None, false)
    }

    /// `.catchall(schema)`: unknown keys must satisfy `schema`.
    pub fn catchall(&self, schema: Schema) -> Schema {
        self.with_catchall("catchall", Some(schema), false)
    }

    /// `.extend({...})`: adds or replaces fields.
    pub fn extend<K: Into<String>>(&self, fields: impl IntoIterator<Item = (K, Schema)>) -> Schema {
        let def = self.object_def("extend");
        let incoming: Vec<(String, Schema)> = fields
            .into_iter()
            .map(|(key, schema)| (key.into(), schema))
            .collect();
        if !self.checks().is_empty() && incoming.iter().any(|(key, _)| def.field(key).is_some()) {
            panic!(
                "Cannot overwrite keys on object schemas containing refinements. Use `.safeExtend()` instead."
            );
        }
        let mut shape = def.shape.clone();
        shape.extend(incoming);
        self.derived_object(
            ObjectDef {
                shape: ordered_shape(shape),
                catchall: def.catchall.clone(),
                passthrough: def.passthrough,
            },
            None,
        )
    }

    /// `.merge(other)`: the fields of both, the catchall and checks of `other`.
    pub fn merge(&self, other: &Schema) -> Schema {
        let left = self.object_def("merge");
        let right = other.object_def("merge");
        if !self.checks().is_empty() {
            panic!(
                ".merge() cannot be used on object schemas containing refinements. Use .safeExtend() instead."
            );
        }
        let mut shape = left.shape.clone();
        shape.extend(right.shape.clone());
        self.derived_object(
            ObjectDef {
                shape: ordered_shape(shape),
                catchall: right.catchall.clone(),
                passthrough: right.passthrough,
            },
            Some(other.checks().to_vec()),
        )
    }

    fn masked_keys(&self, method: &str, names: &[&str]) -> Vec<String> {
        let def = self.object_def(method);
        if !self.checks().is_empty() {
            panic!(".{method}() cannot be used on object schemas containing refinements");
        }
        for name in names {
            if def.field(name).is_none() {
                panic!("Unrecognized key: \"{name}\"");
            }
        }
        names.iter().map(|name| name.to_string()).collect()
    }

    /// `.pick({a: true, ...})`: only the named fields, in the given order.
    pub fn pick(&self, names: &[&str]) -> Schema {
        let keys = self.masked_keys("pick", names);
        let def = self.object_def("pick");
        let shape = keys
            .iter()
            .filter_map(|key| def.field(key).map(|field| (key.clone(), field.clone())))
            .collect();
        self.derived_object(
            ObjectDef {
                shape: ordered_shape(shape),
                catchall: def.catchall.clone(),
                passthrough: def.passthrough,
            },
            Some(Vec::new()),
        )
    }

    /// `.omit({a: true, ...})`: every field but the named ones.
    pub fn omit(&self, names: &[&str]) -> Schema {
        let keys = self.masked_keys("omit", names);
        let def = self.object_def("omit");
        let shape = def
            .shape
            .iter()
            .filter(|(key, _)| !keys.contains(key))
            .cloned()
            .collect();
        self.derived_object(
            ObjectDef {
                shape,
                catchall: def.catchall.clone(),
                passthrough: def.passthrough,
            },
            Some(Vec::new()),
        )
    }

    fn map_fields(
        &self,
        method: &str,
        names: Option<&[&str]>,
        wrap: impl Fn(&Schema) -> Schema,
        clear_checks: bool,
    ) -> Schema {
        let def = self.object_def(method);
        if clear_checks && !self.checks().is_empty() {
            panic!(".{method}() cannot be used on object schemas containing refinements");
        }
        if let Some(names) = names {
            self.masked_keys_unchecked(names);
        }
        let shape = def
            .shape
            .iter()
            .map(|(key, field)| {
                let selected = names.is_none_or(|names| names.contains(&key.as_str()));
                (
                    key.clone(),
                    if selected { wrap(field) } else { field.clone() },
                )
            })
            .collect();
        self.derived_object(
            ObjectDef {
                shape,
                catchall: def.catchall.clone(),
                passthrough: def.passthrough,
            },
            if clear_checks { Some(Vec::new()) } else { None },
        )
    }

    fn masked_keys_unchecked(&self, names: &[&str]) {
        let def = self.object_def("mask");
        for name in names {
            if def.field(name).is_none() {
                panic!("Unrecognized key: \"{name}\"");
            }
        }
    }

    /// `.partial()`: every field becomes optional.
    pub fn partial(&self) -> Schema {
        self.map_fields("partial", None, Schema::optional, true)
    }

    /// `.partial({a: true})`: the named fields become optional.
    pub fn partial_of(&self, names: &[&str]) -> Schema {
        self.map_fields("partial", Some(names), Schema::optional, true)
    }

    /// `.required()`: every field becomes non-optional.
    pub fn required(&self) -> Schema {
        self.map_fields("required", None, Schema::nonoptional, false)
    }

    /// `.required({a: true})`: the named fields become non-optional.
    pub fn required_of(&self, names: &[&str]) -> Schema {
        self.map_fields("required", Some(names), Schema::nonoptional, false)
    }

    /// `.keyof()`: an enum of the field names.
    pub fn keyof(&self) -> Schema {
        let def = self.object_def("keyof");
        let names: Vec<&str> = def.shape.iter().map(|(key, _)| key.as_str()).collect();
        enum_(&names)
    }
}

/// Writes one property result into the output object (zod: `handlePropertyResult`).
fn handle_property(
    result: Payload,
    payload: &mut Payload,
    out: &mut Map<String, Value>,
    key: &str,
    input: &Map<String, Value>,
    optin: OptIn,
    optout: bool,
) {
    let is_present = input.contains_key(key);
    if !is_present && optout && optin == OptIn::Optional {
        return;
    }
    let had_issues = !result.issues.is_empty();
    if had_issues {
        if optin != OptIn::Required && optout && !is_present {
            return;
        }
        payload.extend_prefixed(&PathSegment::Key(key.to_string()), result.issues);
    }
    if !is_present && optin == OptIn::Required {
        if !had_issues {
            let mut extra = Map::new();
            extra.insert("expected".to_string(), Value::from("nonoptional"));
            let message = default_message(IssueCode::InvalidType, &extra, "undefined");
            let issue = Issue::new(IssueCode::InvalidType, message)
                .with("expected", "nonoptional")
                .at(vec![PathSegment::Key(key.to_string())]);
            payload.issues.push(Raw { issue, cont: None });
        }
        return;
    }
    if let Some(value) = result.value {
        out.insert(key.to_string(), value);
    }
}

fn unrecognized_keys(schema: &Schema, keys: Vec<String>) -> Raw {
    let list = Value::Array(keys.into_iter().map(Value::from).collect());
    let mut extra = Map::new();
    extra.insert("keys".to_string(), list.clone());
    let message = default_message(IssueCode::UnrecognizedKeys, &extra, "");
    let issue = Issue::new(IssueCode::UnrecognizedKeys, message).with("keys", list);
    let mut raw = schema.own_issue(issue);
    raw.cont = Some(true);
    raw
}

/// `$ZodObject`: runs every field, then the catchall over the unknown keys.
pub(crate) fn parse_object(
    schema: &Schema,
    def: &ObjectDef,
    input: Option<&Value>,
    mut payload: Payload,
) -> Payload {
    let Some(Value::Object(map)) = input else {
        return schema.type_error(payload, "object", input);
    };
    let mut out = Map::new();
    for (key, field) in &def.shape {
        if key == "__proto__" {
            continue;
        }
        let result = field.run(map.get(key));
        handle_property(
            result,
            &mut payload,
            &mut out,
            key,
            map,
            field.optin(),
            field.optout(),
        );
    }
    if let Some(catchall) = &def.catchall {
        let strict = matches!(catchall.kind(), Kind::Never);
        let mut unrecognized = Vec::new();
        for key in js_key_order(map) {
            if def.shape.iter().any(|(name, _)| name == key) {
                continue;
            }
            if key == "__proto__" {
                if strict {
                    unrecognized.push(key.clone());
                }
                continue;
            }
            if strict {
                unrecognized.push(key.clone());
                continue;
            }
            let result = catchall.run(map.get(key));
            handle_property(
                result,
                &mut payload,
                &mut out,
                key,
                map,
                catchall.optin(),
                catchall.optout(),
            );
        }
        if !unrecognized.is_empty() {
            payload.issues.push(unrecognized_keys(schema, unrecognized));
        }
    }
    payload.value = Some(finish_object(out));
    payload
}

/// `$ZodArray`.
pub(crate) fn parse_array(
    schema: &Schema,
    element: &Schema,
    input: Option<&Value>,
    mut payload: Payload,
) -> Payload {
    let Some(Value::Array(items)) = input else {
        return schema.type_error(payload, "array", input);
    };
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let result = element.run(Some(item));
        payload.extend_prefixed(&PathSegment::Index(index), result.issues);
        out.push(result.value.unwrap_or(Value::Null));
    }
    payload.value = Some(Value::Array(out));
    payload
}

fn tuple_opt_start(items: &[Schema], input_side: bool) -> usize {
    for (index, item) in items.iter().enumerate().rev() {
        let omittable = if input_side {
            item.optin() != OptIn::Required
        } else {
            item.optout()
        };
        if !omittable {
            return index + 1;
        }
    }
    0
}

fn size_issue(schema: &Schema, code: IssueCode, key: &str, limit: usize) -> Raw {
    let issue = Issue::new(code, "")
        .with(key, js_number(limit as f64))
        .with("inclusive", true)
        .with("origin", "array");
    let mut issue = issue;
    issue.message = default_message(code, &issue.extra, "");
    schema.own_issue(issue)
}

/// `$ZodTuple`.
pub(crate) fn parse_tuple(
    schema: &Schema,
    def: &crate::object::TupleDef,
    input: Option<&Value>,
    mut payload: Payload,
) -> Payload {
    let Some(Value::Array(given)) = input else {
        return schema.type_error(payload, "tuple", input);
    };
    let items = &def.items;
    let optin_start = tuple_opt_start(items, true);
    let optout_start = tuple_opt_start(items, false);
    if def.rest.is_none() {
        if given.len() < optin_start {
            payload.issues.push(size_issue(
                schema,
                IssueCode::TooSmall,
                "minimum",
                optin_start,
            ));
            payload.value = Some(Value::Array(Vec::new()));
            return payload;
        }
        if given.len() > items.len() {
            payload.issues.push(size_issue(
                schema,
                IssueCode::TooBig,
                "maximum",
                items.len(),
            ));
        }
    }
    let results: Vec<Payload> = items
        .iter()
        .enumerate()
        .map(|(index, item)| item.run(given.get(index)))
        .collect();
    let mut rest_out: Vec<Value> = Vec::new();
    if let Some(rest) = &def.rest {
        for (offset, element) in given.iter().skip(items.len()).enumerate() {
            let result = rest.run(Some(element));
            payload.extend_prefixed(&PathSegment::Index(items.len() + offset), result.issues);
            rest_out.push(result.value.unwrap_or(Value::Null));
        }
    }
    let mut out: Vec<Option<Value>> = Vec::new();
    for (index, result) in results.into_iter().enumerate() {
        let present = index < given.len();
        if !present && index >= optout_start && items[index].optin() == OptIn::Optional {
            break;
        }
        if !result.issues.is_empty() {
            if !present && index >= optout_start {
                break;
            }
            payload.extend_prefixed(&PathSegment::Index(index), result.issues);
        }
        out.push(result.value);
    }
    while out.len() > given.len() && out.last().is_some_and(Option::is_none) {
        if !items[out.len() - 1].optout() {
            break;
        }
        out.pop();
    }
    let mut values: Vec<Value> = out
        .into_iter()
        .map(|value| value.unwrap_or(Value::Null))
        .collect();
    values.extend(rest_out);
    payload.value = Some(Value::Array(values));
    payload
}

fn invalid_key(schema: &Schema, key: &str, issues: &[Raw]) -> Raw {
    let mut extra = Map::new();
    extra.insert("origin".to_string(), Value::from("record"));
    let message = default_message(IssueCode::InvalidKey, &extra, "");
    let issue = Issue::new(IssueCode::InvalidKey, message)
        .with("origin", "record")
        .with("issues", issues_to_json(issues))
        .at(vec![PathSegment::Key(key.to_string())]);
    schema.own_issue(issue)
}

fn property_name(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => number.as_f64().map(number_string),
        _ => None,
    }
}

fn numeric_key(key: &str) -> Option<Value> {
    let digits = key.strip_prefix('-').unwrap_or(key);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(whole) || fraction.is_some_and(|part| !all_digits(part)) {
        return None;
    }
    key.parse::<f64>().ok().map(js_number)
}

/// `$ZodRecord`.
pub(crate) fn parse_record(
    schema: &Schema,
    def: &RecordDef,
    input: Option<&Value>,
    mut payload: Payload,
) -> Payload {
    let Some(Value::Object(map)) = input else {
        return schema.type_error(payload, "record", input);
    };
    let mut out = Map::new();
    let values = def.key.values();
    let mut unrecognized: Vec<String> = Vec::new();
    match (&values, def.partial) {
        (Some(values), false) => {
            let mut declared: Vec<String> = Vec::new();
            for key in values.iter().flatten() {
                let Some(name) = property_name(key) else {
                    continue;
                };
                declared.push(name.clone());
                if name == "__proto__" {
                    continue;
                }
                let key_result = def.key.run(Some(key));
                if !key_result.issues.is_empty() {
                    payload
                        .issues
                        .push(invalid_key(schema, &name, &key_result.issues));
                    continue;
                }
                let Some(out_key) = key_result.value.as_ref().and_then(property_name) else {
                    continue;
                };
                if out_key == "__proto__" {
                    continue;
                }
                let result = def.value.run(map.get(&name));
                payload.extend_prefixed(&PathSegment::Key(name), result.issues);
                if let Some(value) = result.value {
                    out.insert(out_key, value);
                }
            }
            for key in js_key_order(map) {
                if declared.contains(key) {
                    continue;
                }
                if !def.loose {
                    unrecognized.push(key.clone());
                } else if key != "__proto__"
                    && let Some(value) = map.get(key)
                {
                    out.insert(key.clone(), value.clone());
                }
            }
        }
        _ => {
            for key in js_key_order(map) {
                if key == "__proto__" {
                    continue;
                }
                let Some(entry) = map.get(key) else {
                    continue;
                };
                let key_value = Value::String(key.clone());
                let mut key_result = def.key.run(Some(&key_value));
                if !key_result.issues.is_empty()
                    && let Some(number) = numeric_key(key)
                {
                    let retry = def.key.run(Some(&number));
                    if retry.issues.is_empty() {
                        key_result = retry;
                    }
                }
                if !key_result.issues.is_empty() {
                    if def.loose {
                        out.insert(key.clone(), entry.clone());
                    } else if values.is_some() {
                        unrecognized.push(key.clone());
                    } else {
                        payload
                            .issues
                            .push(invalid_key(schema, key, &key_result.issues));
                    }
                    continue;
                }
                let Some(out_key) = key_result.value.as_ref().and_then(property_name) else {
                    continue;
                };
                if out_key == "__proto__" {
                    continue;
                }
                let result = def.value.run(Some(entry));
                payload.extend_prefixed(&PathSegment::Key(key.clone()), result.issues);
                if let Some(value) = result.value {
                    out.insert(out_key, value);
                }
            }
        }
    }
    if !unrecognized.is_empty() {
        payload.issues.push(unrecognized_keys(schema, unrecognized));
    }
    payload.value = Some(finish_object(out));
    payload
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::schema::{boolean, number, string};

    fn outcome(schema: &Schema, input: Value) -> String {
        match schema.parse(&input) {
            Ok(value) => format!("ok:{value}"),
            Err(error) => format!("err:{}", error.issues_json()),
        }
    }

    fn base() -> Schema {
        object([("a", string().min(1)), ("b", number().int().optional())])
    }

    #[test]
    fn objects_strip_unknown_keys_and_report_missing_fields() {
        assert_eq!(
            outcome(&base(), json!({"a": "x", "c": 1})),
            r#"ok:{"a":"x"}"#
        );
        assert_eq!(
            outcome(&base(), json!({})),
            r#"err:[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received undefined"}]"#
        );
        assert_eq!(
            outcome(&base(), json!([1])),
            r#"err:[{"expected":"object","code":"invalid_type","path":[],"message":"Invalid input: expected object, received array"}]"#
        );
        assert_eq!(
            outcome(&base(), json!(null)),
            r#"err:[{"expected":"object","code":"invalid_type","path":[],"message":"Invalid input: expected object, received null"}]"#
        );
        assert_eq!(
            outcome(&object([("x", base())]), json!({"x": {"a": "", "b": 1.5}})),
            r#"err:[{"origin":"string","code":"too_small","minimum":1,"inclusive":true,"path":["x","a"],"message":"Too small: expected string to have >=1 characters"},{"expected":"int","format":"safeint","code":"invalid_type","path":["x","b"],"message":"Invalid input: expected int, received number"}]"#
        );
    }

    #[test]
    fn strict_and_passthrough_decide_the_fate_of_unknown_keys() {
        assert_eq!(
            outcome(&base().strict(), json!({"a": "x", "c": 1, "d": 2})),
            r#"err:[{"code":"unrecognized_keys","keys":["c","d"],"path":[],"message":"Unrecognized keys: \"c\", \"d\""}]"#
        );
        assert_eq!(
            outcome(&strict_object([("a", string())]), json!({"a": "x", "b": 1})),
            r#"err:[{"code":"unrecognized_keys","keys":["b"],"path":[],"message":"Unrecognized key: \"b\""}]"#
        );
        assert_eq!(
            outcome(&base().passthrough(), json!({"a": "x", "c": 1})),
            r#"ok:{"a":"x","c":1}"#
        );
        assert_eq!(
            outcome(&base().passthrough().strip(), json!({"a": "x", "c": 1})),
            r#"ok:{"a":"x"}"#
        );
        assert_eq!(
            outcome(&base().catchall(number()), json!({"a": "x", "c": "q"})),
            r#"err:[{"expected":"number","code":"invalid_type","path":["c"],"message":"Invalid input: expected number, received string"}]"#
        );
    }

    #[test]
    fn optional_default_nullable_and_catch_fields_follow_zod() {
        let defaulted = object([("a", string().default_("d"))]);
        assert_eq!(outcome(&defaulted, json!({})), r#"ok:{"a":"d"}"#);
        assert_eq!(
            outcome(&defaulted, json!({"a": null})),
            r#"err:[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received null"}]"#
        );
        assert_eq!(
            outcome(&object([("a", string().optional())]), json!({})),
            "ok:{}"
        );
        assert_eq!(
            outcome(&object([("a", string().nullable())]), json!({})),
            r#"err:[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received undefined"}]"#
        );
        assert_eq!(
            outcome(&object([("a", number().catch_(7))]), json!({})),
            r#"ok:{"a":7}"#
        );
        assert_eq!(
            outcome(&object([("a", number().catch_(7))]), json!({"a": "q"})),
            r#"ok:{"a":7}"#
        );
        assert_eq!(
            outcome(&object([("a", string().nullish())]), json!({"a": null})),
            r#"ok:{"a":null}"#
        );
    }

    #[test]
    fn key_order_follows_javascript_objects() {
        let shape = object([("b", string()), ("a", string())]);
        let input: Value =
            serde_json::from_str(r#"{"a":"1","b":"2","1":"x","0":"y"}"#).expect("json");
        assert_eq!(outcome(&shape, input), r#"ok:{"b":"2","a":"1"}"#);
        let loose = object([("b", string())]).passthrough();
        let input: Value =
            serde_json::from_str(r#"{"z":1,"2":"x","1":"y","b":"c"}"#).expect("json");
        assert_eq!(
            outcome(&loose, input),
            r#"ok:{"1":"y","2":"x","b":"c","z":1}"#
        );
    }

    #[test]
    fn object_builders_derive_new_shapes() {
        assert_eq!(
            outcome(&base().pick(&["a"]), json!({"a": "x", "b": 1})),
            r#"ok:{"a":"x"}"#
        );
        assert_eq!(
            outcome(&base().omit(&["a"]), json!({"a": "x", "b": 1})),
            r#"ok:{"b":1}"#
        );
        assert_eq!(outcome(&base().partial(), json!({})), "ok:{}");
        assert_eq!(
            outcome(&base().extend([("c", boolean())]), json!({"a": "x"})),
            r#"err:[{"expected":"boolean","code":"invalid_type","path":["c"],"message":"Invalid input: expected boolean, received undefined"}]"#
        );
        assert_eq!(
            outcome(&base().merge(&object([("q", string())])), json!({"a": "x"})),
            r#"err:[{"expected":"string","code":"invalid_type","path":["q"],"message":"Invalid input: expected string, received undefined"}]"#
        );
        assert_eq!(
            outcome(&base().required(), json!({"a": "x", "b": 2})),
            r#"ok:{"a":"x","b":2}"#
        );
        assert_eq!(base().keyof().values().map(|set| set.len()), Some(2));
        let picked = base().pick(&["b", "a"]);
        let names: Vec<&str> = picked
            .shape()
            .expect("object")
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        assert_eq!(names, vec!["b", "a"]);
    }

    #[test]
    #[should_panic(expected = "Unrecognized key: \"zz\"")]
    fn picking_an_unknown_key_panics_like_zod_throws() {
        let _ = base().pick(&["zz"]);
    }

    #[test]
    fn arrays_report_elements_and_length() {
        let numbers = array(number());
        assert_eq!(
            outcome(&numbers, json!("x")),
            r#"err:[{"expected":"array","code":"invalid_type","path":[],"message":"Invalid input: expected array, received string"}]"#
        );
        assert_eq!(
            outcome(&numbers, json!([1, "a", 3, "b"])),
            r#"err:[{"expected":"number","code":"invalid_type","path":[1],"message":"Invalid input: expected number, received string"},{"expected":"number","code":"invalid_type","path":[3],"message":"Invalid input: expected number, received string"}]"#
        );
        assert_eq!(
            outcome(&numbers.min(2), json!([1])),
            r#"err:[{"origin":"array","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected array to have >=2 items"}]"#
        );
        assert_eq!(
            outcome(&numbers.length(1), json!([1, 2])),
            r#"err:[{"origin":"array","code":"too_big","maximum":1,"inclusive":true,"exact":true,"path":[],"message":"Too big: expected array to have exactly 1 items"}]"#
        );
        assert_eq!(
            outcome(&numbers.max(1), json!(["a", "b"])),
            r#"err:[{"expected":"number","code":"invalid_type","path":[0],"message":"Invalid input: expected number, received string"},{"expected":"number","code":"invalid_type","path":[1],"message":"Invalid input: expected number, received string"},{"origin":"array","code":"too_big","maximum":1,"inclusive":true,"path":[],"message":"Too big: expected array to have <=1 items"}]"#
        );
        assert_eq!(
            outcome(&numbers.min(5), json!("abc")),
            r#"err:[{"expected":"array","code":"invalid_type","path":[],"message":"Invalid input: expected array, received string"},{"origin":"string","code":"too_small","minimum":5,"inclusive":true,"path":[],"message":"Too small: expected string to have >=5 characters"}]"#
        );
        assert_eq!(
            outcome(&array(base()), json!([{"a": "x"}, {"a": ""}])),
            r#"err:[{"origin":"string","code":"too_small","minimum":1,"inclusive":true,"path":[1,"a"],"message":"Too small: expected string to have >=1 characters"}]"#
        );
    }

    #[test]
    fn tuples_check_arity_then_positions() {
        let pair = tuple(vec![string(), number()]);
        assert_eq!(
            outcome(&pair, json!(["a"])),
            r#"err:[{"code":"too_small","minimum":2,"inclusive":true,"origin":"array","path":[],"message":"Too small: expected array to have >=2 items"}]"#
        );
        assert_eq!(
            outcome(&pair, json!(["a", 1, 2])),
            r#"err:[{"code":"too_big","maximum":2,"inclusive":true,"origin":"array","path":[],"message":"Too big: expected array to have <=2 items"}]"#
        );
        assert_eq!(
            outcome(&pair, json!([1, "a"])),
            r#"err:[{"expected":"string","code":"invalid_type","path":[0],"message":"Invalid input: expected string, received number"},{"expected":"number","code":"invalid_type","path":[1],"message":"Invalid input: expected number, received string"}]"#
        );
        assert_eq!(
            outcome(
                &tuple_with_rest(vec![string()], number()),
                json!(["a", 1, "x"])
            ),
            r#"err:[{"expected":"number","code":"invalid_type","path":[2],"message":"Invalid input: expected number, received string"}]"#
        );
        assert_eq!(outcome(&pair, json!(["a", 1])), r#"ok:["a",1]"#);
    }

    #[test]
    fn records_validate_keys_and_values() {
        let numbers = record(string(), number());
        assert_eq!(
            outcome(&numbers, json!({"a": 1, "b": "x"})),
            r#"err:[{"expected":"number","code":"invalid_type","path":["b"],"message":"Invalid input: expected number, received string"}]"#
        );
        assert_eq!(
            outcome(&numbers, json!([1])),
            r#"err:[{"expected":"record","code":"invalid_type","path":[],"message":"Invalid input: expected record, received array"}]"#
        );
        assert_eq!(outcome(&numbers, json!({"a": 1})), r#"ok:{"a":1}"#);
        let exhaustive = record(enum_(&["a", "b"]), number());
        assert_eq!(
            outcome(&exhaustive, json!({"a": 1})),
            r#"err:[{"expected":"number","code":"invalid_type","path":["b"],"message":"Invalid input: expected number, received undefined"}]"#
        );
        assert_eq!(
            outcome(&exhaustive, json!({"a": 1, "b": 2, "c": 3})),
            r#"err:[{"code":"unrecognized_keys","keys":["c"],"path":[],"message":"Unrecognized key: \"c\""}]"#
        );
        assert_eq!(
            outcome(
                &partial_record(enum_(&["a", "b"]), number()),
                json!({"a": 1, "c": 3})
            ),
            r#"err:[{"code":"unrecognized_keys","keys":["c"],"path":[],"message":"Unrecognized key: \"c\""}]"#
        );
        assert_eq!(
            outcome(
                &partial_record(enum_(&["a", "b"]), number()),
                json!({"a": 1})
            ),
            r#"ok:{"a":1}"#
        );
    }

    #[test]
    fn invalid_record_keys_carry_the_key_issues() {
        let re = zc_regex::js_regex::JsRegex::new("^[a-z]+$", "").expect("valid pattern");
        assert_eq!(
            outcome(
                &record(string().regex(re), number()),
                json!({"a": 1, "B": 2})
            ),
            r#"err:[{"code":"invalid_key","origin":"record","issues":[{"origin":"string","code":"invalid_format","format":"regex","pattern":"/^[a-z]+$/","path":[],"message":"Invalid string: must match pattern /^[a-z]+$/"}],"path":["B"],"message":"Invalid key in record"}]"#
        );
        assert_eq!(
            outcome(&record(string().min(2), number()), json!({"a": 1})),
            r#"err:[{"code":"invalid_key","origin":"record","issues":[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected string to have >=2 characters"}],"path":["a"],"message":"Invalid key in record"}]"#
        );
        assert_eq!(
            outcome(&record(number(), string()), json!({"1": "a", "x": "b"})),
            r#"err:[{"code":"invalid_key","origin":"record","issues":[{"expected":"number","code":"invalid_type","path":[],"message":"Invalid input: expected number, received string"}],"path":["x"],"message":"Invalid key in record"}]"#
        );
    }
}
