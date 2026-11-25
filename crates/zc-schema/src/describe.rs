//! Read access to a schema's structure, in the vocabulary of zod 3 and zod-to-json-schema.
//!
//! There is no TypeScript file behind this module. The schema tree of `schema.rs` mirrors zod 4;
//! the JSON Schema emitter of `json_schema.rs` must reproduce zod-to-json-schema 3.25.2, which
//! reads zod 3 definitions (ZCodium's contracts package is on zod 3.25.76). [`shape`] is the
//! bridge: it turns one [`Schema`] node into a [`Shape`] that names what zod 3 would have
//! stored (a `transform` or `preprocess` is an `Effects` wrapper, `.int()` is a number check,
//! a literal with several values is a union of literals) and hides what zod 3 does not have.
//! Later tooling that needs to walk a schema (documentation, form generation) can use it too.
//!
//! Three helpers carry zod 3 semantics that the zod 4 tree does not store:
//! [`is_optional`] (zod 3 `isOptional()` is `safeParse(undefined).success`),
//! [`description_zod3`] (zod 3 wrappers copy the description of the schema they wrap) and
//! [`identity`] (zod-to-json-schema keys its `seen` map by definition object identity).

use serde_json::Value;

use crate::schema::{CheckKind, Kind, NumberFormat, Schema};
use crate::string::StringFormat;

/// One string check of zod 3, in chaining order. Checks that carry no JSON Schema keyword still
/// appear (as [`StringCheck::Rewrite`] or [`StringCheck::Other`]) because zod-to-json-schema
/// treats any check at all as a reason not to simplify a union or a nullable.
#[derive(Debug, Clone, PartialEq)]
pub enum StringCheck {
    /// `.min(n)`.
    Min(usize),
    /// `.max(n)`.
    Max(usize),
    /// `.length(n)`.
    Length(usize),
    /// `.email()`, `.url()`, `.uuid()`, `.datetime()` and the other formats.
    Format(StringFormat),
    /// `.regex(re)`: the source of the expression (flags are not emitted).
    Regex(String),
    /// `.startsWith(text)`.
    StartsWith(String),
    /// `.endsWith(text)`.
    EndsWith(String),
    /// `.includes(text)`.
    Includes(String),
    /// `.trim()`, `.toLowerCase()`, `.toUpperCase()`: rewrites the value, emits nothing.
    Rewrite,
    /// Any other check (`refine`, `superRefine`, `lowercase()`): emits nothing.
    Other,
}

/// One number check of zod 3, in chaining order.
#[derive(Debug, Clone, PartialEq)]
pub enum NumberCheck {
    /// `.int()`.
    Int,
    /// `.min(n)` / `.gte(n)` (inclusive) and `.gt(n)` / `.positive()` (exclusive).
    Min {
        /// The bound.
        value: f64,
        /// True for `>=`.
        inclusive: bool,
    },
    /// `.max(n)` / `.lte(n)` (inclusive) and `.lt(n)` / `.negative()` (exclusive).
    Max {
        /// The bound.
        value: f64,
        /// True for `<=`.
        inclusive: bool,
    },
    /// `.multipleOf(n)`.
    MultipleOf(f64),
    /// Any other check (`refine`, `finite`, sized float formats): emits nothing.
    Other,
}

/// The length limits of an array as zod 3 keeps them: the last `min`, the last `max` and the
/// last `length` are three separate slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bounds {
    /// `.min(n)` / `.nonempty()`.
    pub min: Option<usize>,
    /// `.max(n)`.
    pub max: Option<usize>,
    /// `.length(n)`.
    pub exact: Option<usize>,
}

/// What an object does with keys that are not in its shape.
#[derive(Debug, Clone)]
pub enum UnknownKeys {
    /// Dropped (the default `z.object`).
    Strip,
    /// Rejected (`.strict()`).
    Strict,
    /// Kept (`.passthrough()`, `z.looseObject`).
    Passthrough,
    /// Validated by a schema (`.catchall(schema)`, `.catchall(z.unknown())` included).
    Catchall(Schema),
}

/// One schema node as zod 3 would have defined it.
#[derive(Debug, Clone)]
pub enum Shape {
    /// `z.string()` with its checks.
    String(Vec<StringCheck>),
    /// `z.number()` with its checks.
    Number(Vec<NumberCheck>),
    /// `z.boolean()`.
    Boolean,
    /// `z.null()`.
    Null,
    /// `z.undefined()`.
    Undefined,
    /// `z.any()`.
    Any,
    /// `z.unknown()`.
    Unknown,
    /// `z.never()` and `z.nan()`.
    Never,
    /// `z.date()`.
    Date,
    /// `z.literal(value)`.
    Literal(Value),
    /// `z.literal([a, b, ...])` (zod 4): what zod 3 spells as a union of single literals.
    Literals(Vec<Value>),
    /// `z.enum([...])`.
    Enum(Vec<String>),
    /// `z.array(element)` with its limits.
    Array {
        /// The element schema.
        element: Schema,
        /// `min`, `max`, `length`.
        bounds: Bounds,
    },
    /// `z.tuple([...])`, optionally with a rest element.
    Tuple {
        /// The positional items.
        items: Vec<Schema>,
        /// The rest element.
        rest: Option<Schema>,
    },
    /// `z.object({...})`.
    Object {
        /// The shape, in declaration order.
        fields: Vec<(String, Schema)>,
        /// What happens to other keys.
        unknown: UnknownKeys,
    },
    /// `z.record(key, value)`.
    Record {
        /// The key schema.
        key: Schema,
        /// The value schema.
        value: Schema,
    },
    /// `z.union([...])`.
    Union(Vec<Schema>),
    /// `z.discriminatedUnion(key, [...])`.
    DiscriminatedUnion {
        /// The discriminator key.
        discriminator: String,
        /// The options.
        options: Vec<Schema>,
    },
    /// `z.intersection(left, right)`.
    Intersection(Schema, Schema),
    /// `.optional()`.
    Optional(Schema),
    /// `.nullable()`.
    Nullable(Schema),
    /// `.default(value)`: the value is the one a missing input is replaced by.
    Default {
        /// The wrapped schema.
        inner: Schema,
        /// The default.
        value: Value,
    },
    /// `.catch(value)`.
    Catch(Schema),
    /// `.readonly()`.
    Readonly(Schema),
    /// zod 3 `ZodEffects`: `transform`, `preprocess` and `nonoptional`/`prefault` stand-ins. The
    /// schema is the one that describes the *input*.
    Effects(Schema),
    /// `a.pipe(b)`.
    Pipeline {
        /// The first stage.
        input: Schema,
        /// The second stage.
        output: Schema,
    },
    /// `z.lazy(getter)`, already resolved.
    Lazy(Schema),
}

/// The zod 3 view of one schema node (its children stay [`Schema`] handles; call [`shape`] on
/// them to go deeper).
pub fn shape(schema: &Schema) -> Shape {
    match schema.kind() {
        Kind::String => Shape::String(string_checks(schema)),
        Kind::Number => Shape::Number(number_checks(schema)),
        Kind::Boolean => Shape::Boolean,
        Kind::Null => Shape::Null,
        Kind::Undefined => Shape::Undefined,
        Kind::Any | Kind::Custom | Kind::Transform(_) => Shape::Any,
        Kind::Unknown => Shape::Unknown,
        Kind::Never | Kind::NaN => Shape::Never,
        Kind::Date { .. } => Shape::Date,
        Kind::Literal(values) => match values.as_slice() {
            [] => Shape::Never,
            [one] => Shape::Literal(one.clone()),
            many => Shape::Literals(many.to_vec()),
        },
        Kind::Enum(values) => Shape::Enum(values.clone()),
        Kind::Array(element) => Shape::Array {
            element: element.clone(),
            bounds: array_bounds(schema),
        },
        Kind::Tuple(def) => Shape::Tuple {
            items: def.items.clone(),
            rest: def.rest.clone(),
        },
        Kind::Object(def) => Shape::Object {
            fields: def.shape.clone(),
            unknown: match &def.catchall {
                None => UnknownKeys::Strip,
                Some(catchall) if matches!(catchall.kind(), Kind::Never) => UnknownKeys::Strict,
                Some(_) if def.passthrough => UnknownKeys::Passthrough,
                Some(catchall) => UnknownKeys::Catchall(catchall.clone()),
            },
        },
        Kind::Record(def) => Shape::Record {
            key: def.key.clone(),
            value: def.value.clone(),
        },
        Kind::Union(def) => Shape::Union(def.options.clone()),
        Kind::DiscriminatedUnion(def) => Shape::DiscriminatedUnion {
            discriminator: def.discriminator.clone(),
            options: def.options.clone(),
        },
        Kind::Intersection(left, right) => Shape::Intersection(left.clone(), right.clone()),
        Kind::Optional(inner) => Shape::Optional(inner.clone()),
        Kind::Nullable(inner) => Shape::Nullable(inner.clone()),
        Kind::Default(inner, supplier) => Shape::Default {
            inner: inner.clone(),
            value: supplier.get(),
        },
        Kind::Prefault(inner, _) | Kind::NonOptional(inner) => Shape::Effects(inner.clone()),
        Kind::Catch(def) => Shape::Catch(def.inner.clone()),
        Kind::Readonly(inner) => Shape::Readonly(inner.clone()),
        Kind::Pipe(def) => {
            if matches!(def.output.kind(), Kind::Transform(_)) {
                Shape::Effects(def.input.clone())
            } else if matches!(def.input.kind(), Kind::Transform(_)) {
                Shape::Effects(def.output.clone())
            } else {
                Shape::Pipeline {
                    input: def.input.clone(),
                    output: def.output.clone(),
                }
            }
        }
        Kind::Lazy(def) => Shape::Lazy(def.get().clone()),
    }
}

/// The string checks of a [`Kind::String`] node in zod 3 terms.
pub fn string_checks(schema: &Schema) -> Vec<StringCheck> {
    schema
        .checks()
        .iter()
        .map(|check| match &check.kind {
            CheckKind::MinLength(n) => StringCheck::Min(*n),
            CheckKind::MaxLength(n) => StringCheck::Max(*n),
            CheckKind::Length(n) => StringCheck::Length(*n),
            CheckKind::Regex(regex) => StringCheck::Regex(regex.0.source().to_string()),
            CheckKind::Includes { text, .. } => StringCheck::Includes(text.clone()),
            CheckKind::StartsWith(text) => StringCheck::StartsWith(text.clone()),
            CheckKind::EndsWith(text) => StringCheck::EndsWith(text.clone()),
            CheckKind::Format(format) => StringCheck::Format(format.clone()),
            CheckKind::Overwrite(_) => StringCheck::Rewrite,
            CheckKind::Lowercase
            | CheckKind::Uppercase
            | CheckKind::Greater { .. }
            | CheckKind::Less { .. }
            | CheckKind::MultipleOf(_)
            | CheckKind::NumberFormat(_)
            | CheckKind::Refine(_)
            | CheckKind::SuperRefine(_) => StringCheck::Other,
        })
        .collect()
}

/// The number checks of a [`Kind::Number`] node in zod 3 terms.
pub fn number_checks(schema: &Schema) -> Vec<NumberCheck> {
    schema
        .checks()
        .iter()
        .map(|check| match &check.kind {
            CheckKind::NumberFormat(
                NumberFormat::SafeInt | NumberFormat::Int32 | NumberFormat::Uint32,
            ) => NumberCheck::Int,
            CheckKind::Greater { value, inclusive } => NumberCheck::Min {
                value: *value,
                inclusive: *inclusive,
            },
            CheckKind::Less { value, inclusive } => NumberCheck::Max {
                value: *value,
                inclusive: *inclusive,
            },
            CheckKind::MultipleOf(value) => NumberCheck::MultipleOf(*value),
            _ => NumberCheck::Other,
        })
        .collect()
}

/// The length limits of a [`Kind::Array`] node in zod 3 terms (last call of each wins).
pub fn array_bounds(schema: &Schema) -> Bounds {
    let mut bounds = Bounds::default();
    for check in schema.checks() {
        match &check.kind {
            CheckKind::MinLength(n) => bounds.min = Some(*n),
            CheckKind::MaxLength(n) => bounds.max = Some(*n),
            CheckKind::Length(n) => bounds.exact = Some(*n),
            _ => {}
        }
    }
    bounds
}

/// zod 3 `schema.isOptional()`: whether parsing `undefined` succeeds. zod-to-json-schema omits
/// an object property from `required` exactly when this is true.
///
/// The parser of the tree answers this for every schema except a `preprocess`: its closure sees
/// a missing value as `null` and its result is a value, so a `default` behind it would never
/// fire, whereas the TypeScript closures of ZCodium (`semanticBoolean`, `clampedLimit`, ...)
/// hand `undefined` through untouched. A preprocess is therefore as optional as the schema it
/// feeds, looking through the wrappers that pass a missing value on.
pub fn is_optional(schema: &Schema) -> bool {
    match schema.kind() {
        Kind::Pipe(def) if def.preprocess => is_optional(&def.output),
        Kind::Nullable(inner) | Kind::Readonly(inner) => is_optional(inner),
        Kind::Lazy(def) => is_optional(def.get()),
        _ => schema.accepts_undefined(),
    }
}

/// The description zod 3 would hold in the definition of `schema`: its own `describe` text, or
/// for `optional`, `nullable`, `default` and `catch` wrappers (which copy `_def.description` of
/// the schema they wrap when they are created) the description of the wrapped schema. An empty
/// description counts as none, like JavaScript's falsy check.
pub fn description_zod3(schema: &Schema) -> Option<String> {
    if let Some(text) = schema.description() {
        return if text.is_empty() {
            None
        } else {
            Some(text.to_string())
        };
    }
    match schema.kind() {
        Kind::Optional(inner) | Kind::Nullable(inner) | Kind::Default(inner, _) => {
            description_zod3(inner)
        }
        Kind::Catch(def) => description_zod3(&def.inner),
        _ => None,
    }
}

/// An identity for the schema node: two handles that share one node (clones of a schema value)
/// have the same identity, a rebuilt or re-described copy does not. zod-to-json-schema keys its
/// table of already seen definitions by object identity; this is the same notion.
pub fn identity(schema: &Schema) -> usize {
    std::ptr::from_ref(schema.node()) as usize
}

#[cfg(test)]
mod tests {
    use zc_regex::js_regex::JsRegex;

    use super::*;
    use crate::schema::{array, enum_, lazy, literal, number, preprocess, string};

    #[test]
    fn string_checks_keep_order_and_mark_rewrites() {
        let regex = JsRegex::new("^a$", "i").expect("a valid pattern");
        let checks = string_checks(&string().trim().min(1).max(5).regex(regex).email());
        assert_eq!(
            checks,
            vec![
                StringCheck::Rewrite,
                StringCheck::Min(1),
                StringCheck::Max(5),
                StringCheck::Regex("^a$".to_string()),
                StringCheck::Format(StringFormat::Email),
            ]
        );
    }

    #[test]
    fn number_checks_name_zod3_kinds() {
        let checks = number_checks(&number().int().positive().max(10.0));
        assert_eq!(
            checks,
            vec![
                NumberCheck::Int,
                NumberCheck::Min {
                    value: 0.0,
                    inclusive: false
                },
                NumberCheck::Max {
                    value: 10.0,
                    inclusive: true
                },
            ]
        );
    }

    #[test]
    fn array_bounds_use_the_last_call_of_each_kind() {
        let bounds = array_bounds(&array(string()).min(1).min(2).max(9));
        assert_eq!(
            bounds,
            Bounds {
                min: Some(2),
                max: Some(9),
                exact: None
            }
        );
    }

    #[test]
    fn transform_and_preprocess_are_effects_of_the_input_schema() {
        let transformed = string().transform(|value| value.clone());
        assert!(
            matches!(shape(&transformed), Shape::Effects(inner) if matches!(inner.kind(), Kind::String))
        );
        let pre = preprocess(|value| value.clone(), number());
        assert!(
            matches!(shape(&pre), Shape::Effects(inner) if matches!(inner.kind(), Kind::Number))
        );
    }

    #[test]
    fn a_multi_value_literal_is_a_set_of_literals() {
        let many = crate::schema::literal_of(vec![Value::from("a"), Value::from("b")]);
        assert!(matches!(shape(&many), Shape::Literals(values) if values.len() == 2));
        assert!(matches!(shape(&literal("a")), Shape::Literal(_)));
        assert!(matches!(
            shape(&crate::schema::literal_of(Vec::new())),
            Shape::Never
        ));
    }

    #[test]
    fn wrappers_copy_the_description_like_zod3() {
        assert_eq!(
            description_zod3(&string().describe("a").optional()).as_deref(),
            Some("a")
        );
        assert_eq!(
            description_zod3(&string().describe("a").nullable()).as_deref(),
            Some("a")
        );
        assert_eq!(description_zod3(&string().describe("a").readonly()), None);
        assert_eq!(description_zod3(&string().describe("")), None);
        assert_eq!(
            description_zod3(&string().describe("a").optional().describe("b")).as_deref(),
            Some("b")
        );
    }

    #[test]
    fn optionality_is_what_parsing_undefined_does() {
        assert!(!is_optional(&string()));
        assert!(is_optional(&string().optional()));
        assert!(is_optional(&string().default_("x")));
        assert!(is_optional(&crate::schema::unknown()));
        assert!(!is_optional(&preprocess(
            |value| value.clone(),
            number().int()
        )));
        assert!(is_optional(&preprocess(
            |value| value.clone(),
            number().default_(1)
        )));
        assert!(is_optional(
            &preprocess(|value| value.clone(), string()).optional()
        ));
        assert!(!is_optional(&enum_(&["a"])));
        assert!(!is_optional(&string().nullable()));
        assert!(is_optional(&string().optional().nullable()));
    }

    #[test]
    fn identity_follows_clones_not_rebuilds() {
        let one = string().min(1);
        let two = one.clone();
        assert_eq!(identity(&one), identity(&two));
        assert_ne!(identity(&one), identity(&one.describe("x")));
        let resolved = lazy(string);
        assert!(
            matches!(shape(&resolved), Shape::Lazy(inner) if matches!(inner.kind(), Kind::String))
        );
    }

    #[test]
    fn passthrough_and_a_catchall_of_unknown_stay_apart() {
        let unknown_keys = |schema: &Schema| match shape(schema) {
            Shape::Object { unknown, .. } => unknown,
            other => panic!("not an object: {other:?}"),
        };
        let base = || crate::schema::object([("x", string())]);
        assert!(matches!(
            unknown_keys(&base().passthrough()),
            UnknownKeys::Passthrough
        ));
        assert!(matches!(
            unknown_keys(&crate::schema::loose_object([("x", string())])),
            UnknownKeys::Passthrough
        ));
        assert!(matches!(
            unknown_keys(&base().catchall(crate::schema::unknown())),
            UnknownKeys::Catchall(_)
        ));
        assert!(matches!(
            unknown_keys(&base().passthrough().strict()),
            UnknownKeys::Strict
        ));
        assert!(matches!(
            unknown_keys(&base().passthrough().extend([("y", number())]).partial()),
            UnknownKeys::Passthrough
        ));
        assert!(matches!(
            unknown_keys(&base().merge(&base().passthrough())),
            UnknownKeys::Passthrough
        ));
        assert!(matches!(
            unknown_keys(&base().passthrough().merge(&base())),
            UnknownKeys::Strip
        ));
    }
}
