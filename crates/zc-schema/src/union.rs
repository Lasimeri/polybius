//! Unions, discriminated unions and intersections: the port of zod 4.6.5's `$ZodUnion`,
//! `$ZodDiscriminatedUnion` and `$ZodIntersection` (`core/schemas.js`).
//!
//! Deviations: `unionFallback` and `xor` are not ported; a discriminated union whose options
//! cannot be indexed (missing or duplicate discriminator values), which zod reports by throwing
//! while the schema is built or first used, makes every parse fail with one `custom` issue that
//! carries zod's error text; an unmergeable intersection does the same instead of throwing.

use std::sync::{Arc, OnceLock};

use serde_json::{Map, Value};

use crate::issue::{Issue, IssueCode, PathSegment, default_message, number_string};
use crate::parse::{Payload, Raw, issues_to_json, js_equal};
use crate::schema::{Kind, Schema};

/// `z.union([...])`.
#[derive(Debug, Clone)]
pub struct UnionDef {
    /// The options, tried in order.
    pub options: Vec<Schema>,
}

type Table = Vec<(Option<Value>, Option<usize>)>;

/// `z.discriminatedUnion(key, [...])`.
#[derive(Debug, Clone)]
pub struct DiscriminatedUnionDef {
    /// The property that tells the options apart.
    pub discriminator: String,
    /// The object options.
    pub options: Vec<Schema>,
    table: Arc<OnceLock<Result<Table, String>>>,
}

impl DiscriminatedUnionDef {
    /// The lookup from discriminator value to option index (`None` marks an ambiguous
    /// `undefined`), or zod's error text when the options cannot be indexed.
    fn table(&self) -> &Result<Table, String> {
        self.table.get_or_init(|| {
            let mut table: Table = Vec::new();
            for (index, option) in self.options.iter().enumerate() {
                let values = option
                    .prop_values()
                    .and_then(|props| {
                        props
                            .into_iter()
                            .find(|(key, _)| *key == self.discriminator)
                            .map(|(_, v)| v)
                    })
                    .filter(|values| !values.is_empty());
                let Some(values) = values else {
                    return Err(format!(
                        "Invalid discriminated union option at index \"{index}\""
                    ));
                };
                for value in values {
                    match table
                        .iter_mut()
                        .find(|(seen, _)| js_equal(seen.as_ref(), value.as_ref()))
                    {
                        Some(slot) => {
                            if let Some(duplicate) = &value {
                                let shown = match duplicate {
                                    Value::String(text) => text.clone(),
                                    Value::Number(number) => {
                                        number_string(number.as_f64().unwrap_or(f64::NAN))
                                    }
                                    other => other.to_string(),
                                };
                                return Err(format!("Duplicate discriminator value \"{shown}\""));
                            }
                            slot.1 = None;
                        }
                        None => table.push((value, Some(index))),
                    }
                }
            }
            Ok(table)
        })
    }
}

/// `z.union([...])`.
pub fn union(options: Vec<Schema>) -> Schema {
    Schema::new(Kind::Union(UnionDef { options }))
}

/// `z.discriminatedUnion(discriminator, [...])`.
pub fn discriminated_union(discriminator: &str, options: Vec<Schema>) -> Schema {
    Schema::new(Kind::DiscriminatedUnion(DiscriminatedUnionDef {
        discriminator: discriminator.to_string(),
        options,
        table: Arc::new(OnceLock::new()),
    }))
}

/// `z.intersection(left, right)`.
pub fn intersection(left: Schema, right: Schema) -> Schema {
    Schema::new(Kind::Intersection(left, right))
}

impl Schema {
    /// The options of a union or discriminated union (zod: `.options`).
    pub fn options(&self) -> Option<&[Schema]> {
        match self.kind() {
            Kind::Union(def) => Some(&def.options),
            Kind::DiscriminatedUnion(def) => Some(&def.options),
            _ => None,
        }
    }

    /// The values of an enum (zod: `.options` / `.enum`).
    pub fn enum_values(&self) -> Option<&[String]> {
        match self.kind() {
            Kind::Enum(values) => Some(values),
            _ => None,
        }
    }
}

fn invalid_union_issue(schema: &Schema, extra: Map<String, Value>, path: Vec<PathSegment>) -> Raw {
    let message = default_message(IssueCode::InvalidUnion, &extra, "");
    let mut issue = Issue::new(IssueCode::InvalidUnion, message).at(path);
    issue.extra = extra;
    schema.own_issue(issue)
}

fn custom_failure(schema: &Schema, message: &str) -> Raw {
    schema.own_issue(Issue::custom(message).path_at(1))
}

/// `$ZodUnion`: the first option without issues wins.
pub(crate) fn parse_union(
    schema: &Schema,
    options: &[Schema],
    input: Option<&Value>,
    mut payload: Payload,
) -> Payload {
    if let [only] = options {
        return only.run_into(input, payload);
    }
    let mut results: Vec<Payload> = Vec::with_capacity(options.len());
    for option in options {
        let result = option.run(input);
        if result.issues.is_empty() {
            return result;
        }
        results.push(result);
    }
    let live: Vec<usize> = (0..results.len())
        .filter(|index| !results[*index].is_aborted(0))
        .collect();
    if let [only] = live.as_slice() {
        return results.swap_remove(*only);
    }
    let mut extra = Map::new();
    extra.insert(
        "errors".to_string(),
        Value::Array(
            results
                .iter()
                .map(|result| issues_to_json(&result.issues))
                .collect(),
        ),
    );
    payload
        .issues
        .push(invalid_union_issue(schema, extra, Vec::new()));
    payload.value = input.cloned();
    payload
}

/// `$ZodDiscriminatedUnion`: the discriminator picks one option.
pub(crate) fn parse_discriminated_union(
    schema: &Schema,
    def: &DiscriminatedUnionDef,
    input: Option<&Value>,
    mut payload: Payload,
) -> Payload {
    let Some(Value::Object(map)) = input else {
        let mut extra = Map::new();
        extra.insert("expected".to_string(), Value::from("object"));
        let message = default_message(
            IssueCode::InvalidType,
            &extra,
            crate::issue::parsed_type(input),
        );
        let issue = Issue::new(IssueCode::InvalidType, message).with("expected", "object");
        payload.issues.push(schema.own_issue(issue));
        payload.value = input.cloned();
        return payload;
    };
    let table = match def.table() {
        Ok(table) => table,
        Err(message) => {
            payload.issues.push(custom_failure(schema, message));
            payload.value = input.cloned();
            return payload;
        }
    };
    let found = map.get(&def.discriminator);
    if let Some((_, Some(index))) = table
        .iter()
        .find(|(seen, _)| js_equal(seen.as_ref(), found))
    {
        return def.options[*index].run_into(input, payload);
    }
    let options: Vec<Value> = table
        .iter()
        .filter(|(_, target)| target.is_some())
        .map(|(value, _)| value.clone().unwrap_or(Value::Null))
        .collect();
    let mut extra = Map::new();
    extra.insert("errors".to_string(), Value::Array(Vec::new()));
    extra.insert("note".to_string(), Value::from("No matching discriminator"));
    extra.insert(
        "discriminator".to_string(),
        Value::from(def.discriminator.as_str()),
    );
    extra.insert("options".to_string(), Value::Array(options));
    let path = vec![PathSegment::Key(def.discriminator.clone())];
    payload
        .issues
        .push(invalid_union_issue(schema, extra, path));
    payload.value = input.cloned();
    payload
}

fn merge_values(a: Option<&Value>, b: Option<&Value>) -> Result<Option<Value>, Vec<PathSegment>> {
    match (a, b) {
        (Some(Value::Object(left)), Some(Value::Object(right))) => {
            let mut merged = left.clone();
            for (key, value) in right {
                if key == "__proto__" {
                    continue;
                }
                let next = match left.get(key) {
                    Some(existing) => match merge_values(Some(existing), Some(value)) {
                        Ok(next) => next.unwrap_or(Value::Null),
                        Err(mut path) => {
                            path.insert(0, PathSegment::Key(key.clone()));
                            return Err(path);
                        }
                    },
                    None => value.clone(),
                };
                merged.insert(key.clone(), next);
            }
            Ok(Some(Value::Object(merged)))
        }
        (Some(Value::Array(left)), Some(Value::Array(right))) => {
            if left.len() != right.len() {
                return Err(Vec::new());
            }
            let mut merged = Vec::with_capacity(left.len());
            for (index, (x, y)) in left.iter().zip(right).enumerate() {
                match merge_values(Some(x), Some(y)) {
                    Ok(next) => merged.push(next.unwrap_or(Value::Null)),
                    Err(mut path) => {
                        path.insert(0, PathSegment::Index(index));
                        return Err(path);
                    }
                }
            }
            Ok(Some(Value::Array(merged)))
        }
        _ if js_equal(a, b) => Ok(a.cloned()),
        _ => Err(Vec::new()),
    }
}

/// Which sides reject a key, for the intersection's `unrecognized_keys` reconciliation.
#[derive(Default)]
struct Sides {
    left: bool,
    right: bool,
}

/// `$ZodIntersection`: both sides must accept, the outputs are merged.
pub(crate) fn parse_intersection(
    left: &Schema,
    right: &Schema,
    input: Option<&Value>,
    mut payload: Payload,
) -> Payload {
    let left_result = left.run(input);
    let right_result = right.run(input);
    let mut rejected: Vec<(String, Sides)> = Vec::new();
    let mut unrecognized_issue: Option<Raw> = None;
    let mut key_issues: Vec<(String, Raw)> = Vec::new();
    for (is_left, issues) in [(true, left_result.issues), (false, right_result.issues)] {
        for raw in issues {
            let keys: Vec<String> =
                if raw.issue.code == IssueCode::UnrecognizedKeys && raw.issue.path.is_empty() {
                    let keys = raw
                        .issue
                        .extra
                        .get("keys")
                        .and_then(Value::as_array)
                        .map(|keys| {
                            keys.iter()
                                .filter_map(|k| k.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    if unrecognized_issue.is_none() {
                        unrecognized_issue = Some(raw.clone());
                    }
                    keys
                } else if raw.issue.code == IssueCode::InvalidKey
                    && raw.issue.extra.get("origin") == Some(&Value::from("record"))
                    && raw.issue.path.len() == 1
                {
                    let key = raw.issue.path[0].to_string();
                    if !key_issues.iter().any(|(seen, _)| *seen == key) {
                        key_issues.push((key.clone(), raw.clone()));
                    }
                    vec![key]
                } else {
                    payload.issues.push(raw);
                    continue;
                };
            for key in keys {
                let at = match rejected.iter().position(|(seen, _)| *seen == key) {
                    Some(at) => at,
                    None => {
                        rejected.push((key, Sides::default()));
                        rejected.len() - 1
                    }
                };
                if is_left {
                    rejected[at].1.left = true;
                } else {
                    rejected[at].1.right = true;
                }
            }
        }
    }
    let both: Vec<String> = rejected
        .into_iter()
        .filter(|(_, sides)| sides.left && sides.right)
        .map(|(key, _)| key)
        .collect();
    if !both.is_empty() {
        let mut aggregated: Vec<String> = Vec::new();
        if let Some(raw) = &unrecognized_issue {
            let known: Vec<&str> = raw
                .issue
                .extra
                .get("keys")
                .and_then(Value::as_array)
                .map(|keys| keys.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            aggregated = both
                .iter()
                .filter(|key| known.contains(&key.as_str()))
                .cloned()
                .collect();
            if !aggregated.is_empty() {
                let mut merged = raw.clone();
                merged.issue.extra.insert(
                    "keys".to_string(),
                    Value::Array(aggregated.iter().cloned().map(Value::from).collect()),
                );
                merged.issue.message =
                    default_message(IssueCode::UnrecognizedKeys, &merged.issue.extra, "");
                payload.issues.push(merged);
            }
        }
        for key in &both {
            if !aggregated.contains(key)
                && let Some((_, raw)) = key_issues.iter().find(|(seen, _)| seen == key)
            {
                payload.issues.push(raw.clone());
            }
        }
    }
    match merge_values(left_result.value.as_ref(), right_result.value.as_ref()) {
        Ok(value) => payload.value = value,
        Err(path) => {
            if !payload.is_aborted(0) {
                let shown: Vec<Value> = path
                    .iter()
                    .map(|segment| match segment {
                        PathSegment::Key(key) => Value::from(key.as_str()),
                        PathSegment::Index(index) => Value::from(*index),
                    })
                    .collect();
                let message = format!(
                    "Unmergable intersection. Error path: {}",
                    Value::Array(shown)
                );
                payload.issues.push(Raw {
                    issue: Issue::custom(message).path_at(1),
                    cont: None,
                });
            }
        }
    }
    payload
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::schema::{literal, number, object, strict_object, string};

    fn outcome(schema: &Schema, input: Value) -> String {
        match schema.parse(&input) {
            Ok(value) => format!("ok:{value}"),
            Err(error) => format!("err:{}", error.issues_json()),
        }
    }

    fn shapes() -> Schema {
        discriminated_union(
            "t",
            vec![
                object([("t", literal("a")), ("x", string())]),
                object([("t", literal("b")), ("y", number())]),
            ],
        )
    }

    #[test]
    fn unions_report_every_option_or_the_only_live_one() {
        let either = union(vec![string(), number()]);
        assert_eq!(outcome(&either, json!("a")), r#"ok:"a""#);
        assert_eq!(
            outcome(&either, json!(true)),
            r#"err:[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received boolean"}],[{"expected":"number","code":"invalid_type","path":[],"message":"Invalid input: expected number, received boolean"}]],"path":[],"message":"Invalid input"}]"#
        );
        assert_eq!(
            outcome(&union(vec![string().min(3), number()]), json!("ab")),
            r#"err:[{"origin":"string","code":"too_small","minimum":3,"inclusive":true,"path":[],"message":"Too small: expected string to have >=3 characters"}]"#
        );
        assert_eq!(
            outcome(
                &union(vec![object([("a", string())]), object([("b", number())])]),
                json!({"a": 1})
            ),
            r#"err:[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received number"}],[{"expected":"number","code":"invalid_type","path":["b"],"message":"Invalid input: expected number, received undefined"}]],"path":[],"message":"Invalid input"}]"#
        );
    }

    #[test]
    fn discriminated_unions_dispatch_on_the_tag() {
        assert_eq!(
            outcome(&shapes(), json!({"t": "a", "x": "s"})),
            r#"ok:{"t":"a","x":"s"}"#
        );
        let bad_tag = r#"err:[{"code":"invalid_union","errors":[],"note":"No matching discriminator","discriminator":"t","options":["a","b"],"path":["t"],"message":"Invalid discriminator value. Expected 'a' | 'b'"}]"#;
        assert_eq!(outcome(&shapes(), json!({"t": "c"})), bad_tag);
        assert_eq!(outcome(&shapes(), json!({})), bad_tag);
        assert_eq!(
            outcome(&shapes(), json!(5)),
            r#"err:[{"code":"invalid_type","expected":"object","path":[],"message":"Invalid input: expected object, received number"}]"#
        );
        assert_eq!(
            outcome(&shapes(), json!({"t": "b", "y": "s"})),
            r#"err:[{"expected":"number","code":"invalid_type","path":["y"],"message":"Invalid input: expected number, received string"}]"#
        );
    }

    #[test]
    fn unindexable_discriminated_unions_fail_with_zods_text() {
        let duplicate = discriminated_union(
            "t",
            vec![object([("t", literal("a"))]), object([("t", literal("a"))])],
        );
        assert_eq!(
            outcome(&duplicate, json!({"t": "a"})),
            r#"err:[{"code":"custom","path":[],"message":"Duplicate discriminator value \"a\""}]"#
        );
        let missing = discriminated_union("t", vec![object([("x", string())])]);
        assert_eq!(
            outcome(&missing, json!({"t": "a"})),
            r#"err:[{"code":"custom","path":[],"message":"Invalid discriminated union option at index \"0\""}]"#
        );
    }

    #[test]
    fn intersections_merge_and_report_both_sides() {
        let both = intersection(object([("a", string())]), object([("b", number())]));
        assert_eq!(
            outcome(&both, json!({"a": "x", "b": 1})),
            r#"ok:{"a":"x","b":1}"#
        );
        assert_eq!(
            outcome(&both, json!({"a": 1, "b": "x"})),
            r#"err:[{"expected":"string","code":"invalid_type","path":["a"],"message":"Invalid input: expected string, received number"},{"expected":"number","code":"invalid_type","path":["b"],"message":"Invalid input: expected number, received string"}]"#
        );
        let strict_left = intersection(
            strict_object([("a", string())]),
            strict_object([("b", number())]),
        );
        assert_eq!(
            outcome(&strict_left, json!({"a": "x", "b": 1})),
            r#"ok:{"a":"x","b":1}"#
        );
        assert_eq!(
            outcome(&strict_left, json!({"a": "x", "b": 1, "c": 2})),
            r#"err:[{"code":"unrecognized_keys","keys":["c"],"path":[],"message":"Unrecognized key: \"c\""}]"#
        );
        let clash = intersection(string(), literal("a").or(literal("b")));
        assert_eq!(outcome(&clash, json!("a")), r#"ok:"a""#);
    }

    #[test]
    fn option_accessors_expose_the_structure() {
        assert_eq!(shapes().options().map(<[Schema]>::len), Some(2));
        assert_eq!(
            crate::schema::enum_(&["a"]).enum_values(),
            Some(&["a".to_string()][..])
        );
        assert!(string().options().is_none());
    }
}
