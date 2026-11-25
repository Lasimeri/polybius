//! JSON Schema emission: what ZCodium sends to the model as a tool's `input_schema`.
//!
//! There is no TypeScript file behind this module; it reproduces three emitters, key for key and
//! in the same key order (the order is visible in prompts and prompt-cache keys):
//!
//! 1. [`to_json_schema`] is `zodToJsonSchema` of zod-to-json-schema 3.25.2 (`REF/zod-to-json-schema`),
//!    which reads zod 3 definitions. ZCodium's contracts package is on zod 3.25.76, not on the
//!    zod 4.6.5 that is hoisted in the reference tree (with zod 4 the library returns only
//!    `{"$schema": ...}`), see `lanes/f05/FINDINGS.md`. The schema tree of `schema.rs` mirrors
//!    zod 4, so [`crate::describe`] presents it in zod 3 vocabulary first.
//! 2. [`to_tool_json_schema`] is `toToolJsonSchema` of
//!    `apps/zcode-cli/packages/contracts/src/tools/json-schema.ts`: `zodToJsonSchema` with
//!    `$refStrategy: "none"`, `effectStrategy: "input"`, `target: "jsonSchema7"`, followed by
//!    [`normalize_tool_json_schema`] and `$schema` set to draft 2020-12. Every built-in tool
//!    schema goes through it.
//! 3. [`to_json_schema_native`] is zod 4.6.5 `z.toJSONSchema` for the one ZCodium caller
//!    (`core/src/tool/handlers/reply-to-channel.ts`), covering the combinators that exist in
//!    `schema.rs`; see its documentation for what it does not do.
//!
//! Deviations from the library, all in options ZCodium never uses: no `errorMessages`, no
//! `applyRegexFlags`, no `openAi` target, no `map`/`set`/`bigint`/`promise`/`branded`/`nativeEnum`
//! (the schema tree has none of them), and `warn` messages are not printed. A non-BMP character
//! in a `startsWith`/`endsWith`/`includes` text gets one backslash where the library gives each
//! UTF-16 half one.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::describe::{self, Bounds, NumberCheck, Shape, StringCheck, UnknownKeys};
use crate::issue::js_number;
use crate::schema::{CheckKind, Kind, NumberFormat, Schema};
use crate::string::StringFormat;

/// The `$schema` that `toToolJsonSchema` stamps on every tool schema (`TOOL_JSON_SCHEMA_VERSION`).
pub const TOOL_JSON_SCHEMA_VERSION: &str = "https://json-schema.org/draft/2020-12/schema";

/// Keys that `normalizeToolJsonSchema` deletes from every schema node (`STRIPPED_SCHEMA_KEYS`).
const STRIPPED_SCHEMA_KEYS: [&str; 5] = ["$schema", "$id", "$ref", "$defs", "definitions"];

/// Deepest chain of `lazy` schemas that is followed before a branch is cut off with `{}`.
const MAX_LAZY_DEPTH: usize = 64;

type JsonMap = Map<String, Value>;

// ---------------------------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------------------------

/// How repeated schemas are referenced (`$refStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefStrategy {
    /// `$ref` to the absolute JSON pointer of the first occurrence (the library default).
    Root,
    /// `$ref` relative to the position of the reference.
    Relative,
    /// Inline every occurrence; a recursive occurrence becomes `{}`.
    None,
    /// Inline the first occurrence, replace every later one by `{}`.
    Seen,
}

/// What a `transform`, `preprocess` or `refine` wrapper is described as (`effectStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectStrategy {
    /// The schema of the input (the library default).
    Input,
    /// Any value (`{}`).
    Any,
}

/// How `a.pipe(b)` is described (`pipeStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeStrategy {
    /// Both stages in an `allOf` (the library default).
    All,
    /// Only the first stage.
    Input,
    /// Only the second stage.
    Output,
}

/// How a `date` is described (`dateStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateStrategy {
    /// `{"type": "string", "format": "date-time"}` (the library default).
    FormatDateTime,
    /// `{"type": "string", "format": "date"}`.
    FormatDate,
    /// Same as [`DateStrategy::FormatDateTime`].
    String,
    /// `{"type": "integer", "format": "unix-time"}`.
    Integer,
}

/// One date strategy or a list of them (a list is an `anyOf`, even a list of one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateStrategies {
    /// A single strategy.
    One(DateStrategy),
    /// An `anyOf` of strategies.
    Many(Vec<DateStrategy>),
}

/// What `strip` objects emit for `additionalProperties` (`removeAdditionalStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveAdditionalStrategy {
    /// `additionalProperties: false` (the library default, what ZCodium gets).
    Passthrough,
    /// `additionalProperties: true`.
    Strict,
}

/// The JSON Schema dialect (`target`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Draft 7 (the library default).
    JsonSchema7,
    /// Draft 2019-09.
    JsonSchema2019_09,
    /// OpenAPI 3.0.
    OpenApi3,
}

/// How `startsWith`, `endsWith` and `includes` texts enter a `pattern` (`patternStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternStrategy {
    /// Backslash before every character that is not an ASCII letter or digit (the default).
    Escape,
    /// The text as it is.
    Preserve,
}

/// How `.email()` is described (`emailStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailStrategy {
    /// `format: "email"` (the library default).
    FormatEmail,
    /// `format: "idn-email"`.
    FormatIdnEmail,
    /// zod's email regular expression as `pattern`.
    PatternZod,
}

/// Where `name` goes (`nameStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameStrategy {
    /// The schema is placed under `definitions[name]` and the root is a `$ref` to it.
    Ref,
    /// The schema stays at the root and gets `title: name`.
    Title,
}

/// The options of `zodToJsonSchema`. `Default` is the library's `defaultOptions`.
#[derive(Debug, Clone)]
pub struct JsonSchemaOptions {
    /// `name`.
    pub name: Option<String>,
    /// `nameStrategy`.
    pub name_strategy: NameStrategy,
    /// `basePath`.
    pub base_path: Vec<String>,
    /// `$refStrategy`.
    pub ref_strategy: RefStrategy,
    /// `effectStrategy`.
    pub effect_strategy: EffectStrategy,
    /// `pipeStrategy`.
    pub pipe_strategy: PipeStrategy,
    /// `dateStrategy`.
    pub date_strategy: DateStrategies,
    /// `removeAdditionalStrategy`.
    pub remove_additional_strategy: RemoveAdditionalStrategy,
    /// `allowedAdditionalProperties` (`true`).
    pub allowed_additional_properties: bool,
    /// `rejectedAdditionalProperties` (`false`).
    pub rejected_additional_properties: bool,
    /// `definitionPath`.
    pub definition_path: String,
    /// `target`.
    pub target: Target,
    /// `strictUnions`: drop empty (`{}`) union members.
    pub strict_unions: bool,
    /// `definitions`: named schemas that are always referenced by `$ref`. An empty list is
    /// the same as the option being absent (the library would emit an empty `definitions`).
    pub definitions: Vec<(String, Schema)>,
    /// `markdownDescription`: also emit `markdownDescription` next to `description`.
    pub markdown_description: bool,
    /// `patternStrategy`.
    pub pattern_strategy: PatternStrategy,
    /// `emailStrategy`.
    pub email_strategy: EmailStrategy,
}

impl Default for JsonSchemaOptions {
    fn default() -> Self {
        JsonSchemaOptions {
            name: None,
            name_strategy: NameStrategy::Ref,
            base_path: vec!["#".to_string()],
            ref_strategy: RefStrategy::Root,
            effect_strategy: EffectStrategy::Input,
            pipe_strategy: PipeStrategy::All,
            date_strategy: DateStrategies::One(DateStrategy::FormatDateTime),
            remove_additional_strategy: RemoveAdditionalStrategy::Passthrough,
            allowed_additional_properties: true,
            rejected_additional_properties: false,
            definition_path: "definitions".to_string(),
            target: Target::JsonSchema7,
            strict_unions: false,
            definitions: Vec::new(),
            markdown_description: false,
            pattern_strategy: PatternStrategy::Escape,
            email_strategy: EmailStrategy::FormatEmail,
        }
    }
}

impl JsonSchemaOptions {
    /// The options `toToolJsonSchema` passes: `$refStrategy: "none"`, `effectStrategy: "input"`,
    /// `target: "jsonSchema7"`, everything else at the library default.
    pub fn tool() -> Self {
        JsonSchemaOptions {
            ref_strategy: RefStrategy::None,
            effect_strategy: EffectStrategy::Input,
            target: Target::JsonSchema7,
            ..JsonSchemaOptions::default()
        }
    }
}

// ---------------------------------------------------------------------------------------------
// zodToJsonSchema
// ---------------------------------------------------------------------------------------------

/// `zodToJsonSchema(schema, options)`: the schema as JSON Schema, key for key.
pub fn to_json_schema(schema: &Schema, options: &JsonSchemaOptions) -> Value {
    let emitter = Emitter {
        options,
        seen: RefCell::new(HashMap::new()),
        lazy_depth: Cell::new(0),
    };
    let definition_path = |name: &str| -> Vec<String> {
        let mut path = options.base_path.clone();
        path.push(options.definition_path.clone());
        path.push(name.to_string());
        path
    };
    let root_path = match &options.name {
        Some(name) => definition_path(name),
        None => options.base_path.clone(),
    };
    let refs = Refs {
        current: root_path,
        property: None,
    };

    for (name, definition) in &options.definitions {
        emitter
            .seen
            .borrow_mut()
            .insert(describe::identity(definition), definition_path(name));
    }
    let mut definitions: Option<JsonMap> = None;
    if !options.definitions.is_empty() {
        let mut parsed = JsonMap::new();
        for (name, definition) in &options.definitions {
            let at = Refs {
                current: definition_path(name),
                property: refs.property.clone(),
            };
            let json = emitter.parse_def(definition, &at, true).unwrap_or_default();
            parsed.insert(name.clone(), Value::Object(json));
        }
        definitions = Some(parsed);
    }

    let name = match (&options.name, options.name_strategy) {
        (Some(_), NameStrategy::Title) | (None, _) => None,
        (Some(name), NameStrategy::Ref) => Some(name.clone()),
    };
    let main_refs = match &name {
        Some(name) => Refs {
            current: definition_path(name),
            property: None,
        },
        None => refs.clone(),
    };
    let mut main = emitter
        .parse_def(schema, &main_refs, false)
        .unwrap_or_default();
    if let (Some(title), NameStrategy::Title) = (&options.name, options.name_strategy) {
        main.insert("title".to_string(), Value::String(title.clone()));
    }

    let mut combined = match &name {
        None => {
            if let Some(definitions) = definitions {
                main.insert(options.definition_path.clone(), Value::Object(definitions));
            }
            main
        }
        Some(name) => {
            let mut pointer: Vec<String> = Vec::new();
            if options.ref_strategy != RefStrategy::Relative {
                pointer.extend(options.base_path.iter().cloned());
            }
            pointer.push(options.definition_path.clone());
            pointer.push(name.clone());
            let mut all = definitions.unwrap_or_default();
            all.insert(name.clone(), Value::Object(main));
            let mut combined = JsonMap::new();
            combined.insert("$ref".to_string(), Value::String(pointer.join("/")));
            combined.insert(options.definition_path.clone(), Value::Object(all));
            combined
        }
    };
    match options.target {
        Target::JsonSchema7 => {
            combined.insert(
                "$schema".to_string(),
                Value::String("http://json-schema.org/draft-07/schema#".to_string()),
            );
        }
        Target::JsonSchema2019_09 => {
            combined.insert(
                "$schema".to_string(),
                Value::String("https://json-schema.org/draft/2019-09/schema#".to_string()),
            );
        }
        Target::OpenApi3 => {}
    }
    Value::Object(combined)
}

/// `toToolJsonSchema(schema)`: the provider-neutral JSON Schema of a tool contract.
pub fn to_tool_json_schema(schema: &Schema) -> Value {
    let mut json = to_json_schema(schema, &JsonSchemaOptions::tool());
    normalize_tool_json_schema(&mut json);
    if let Value::Object(map) = &mut json {
        map.insert(
            "$schema".to_string(),
            Value::String(TOOL_JSON_SCHEMA_VERSION.to_string()),
        );
    }
    json
}

/// The position of a schema in the output (`currentPath`) and of the property being emitted
/// (`propertyPath`), the two fields of the library's `refs` that change while it descends.
#[derive(Debug, Clone)]
struct Refs {
    current: Vec<String>,
    property: Option<Vec<String>>,
}

impl Refs {
    fn child(&self, segments: &[&str]) -> Refs {
        let mut current = self.current.clone();
        current.extend(segments.iter().map(|segment| segment.to_string()));
        Refs {
            current,
            property: self.property.clone(),
        }
    }

    fn property(&self, name: &str) -> Refs {
        let mut current = self.current.clone();
        current.push("properties".to_string());
        current.push(name.to_string());
        Refs {
            current: current.clone(),
            property: Some(current),
        }
    }

    /// `refs.currentPath.toString() === refs.propertyPath?.toString()`: the comma joined
    /// comparison of the library, kept as it is.
    fn at_property(&self) -> bool {
        self.property
            .as_ref()
            .is_some_and(|property| property.join(",") == self.current.join(","))
    }
}

struct Emitter<'a> {
    options: &'a JsonSchemaOptions,
    /// Identity of every schema parsed so far to the path it was first parsed at (`refs.seen`).
    seen: RefCell<HashMap<usize, Vec<String>>>,
    lazy_depth: Cell<usize>,
}

impl Emitter<'_> {
    /// `parseDef`: `None` is the library's `undefined`.
    fn parse_def(&self, schema: &Schema, refs: &Refs, force_resolution: bool) -> Option<JsonMap> {
        let id = describe::identity(schema);
        let seen_path = self.seen.borrow().get(&id).cloned();
        if let (Some(path), false) = (&seen_path, force_resolution)
            && let Some(reference) = self.get_ref(path, refs)
        {
            return Some(reference);
        }
        self.seen.borrow_mut().insert(id, refs.current.clone());
        let mut json = self.select_parser(schema, refs);
        if let Some(json) = &mut json {
            self.add_meta(schema, json);
        }
        json
    }

    /// `get$ref`.
    fn get_ref(&self, item_path: &[String], refs: &Refs) -> Option<JsonMap> {
        match self.options.ref_strategy {
            RefStrategy::Root => Some(ref_object(item_path.join("/"))),
            RefStrategy::Relative => Some(ref_object(relative_path(&refs.current, item_path))),
            RefStrategy::None | RefStrategy::Seen => {
                let is_ancestor = item_path.len() < refs.current.len()
                    && item_path.iter().zip(&refs.current).all(|(a, b)| a == b);
                if is_ancestor || self.options.ref_strategy == RefStrategy::Seen {
                    Some(JsonMap::new())
                } else {
                    None
                }
            }
        }
    }

    /// `addMeta`: the description of the definition.
    fn add_meta(&self, schema: &Schema, json: &mut JsonMap) {
        if let Some(description) = describe::description_zod3(schema) {
            json.insert(
                "description".to_string(),
                Value::String(description.clone()),
            );
            if self.options.markdown_description {
                json.insert(
                    "markdownDescription".to_string(),
                    Value::String(description),
                );
            }
        }
    }

    /// `selectParser` and the parsers it selects.
    fn select_parser(&self, schema: &Schema, refs: &Refs) -> Option<JsonMap> {
        match describe::shape(schema) {
            Shape::String(checks) => Some(self.parse_string(&checks)),
            Shape::Number(checks) => Some(self.parse_number(&checks)),
            Shape::Boolean => Some(type_object("boolean")),
            Shape::Null => Some(self.parse_null()),
            Shape::Undefined | Shape::Never => Some(not_any()),
            Shape::Any | Shape::Unknown => Some(JsonMap::new()),
            Shape::Date => Some(self.parse_date(&self.options.date_strategy)),
            Shape::Literal(value) => Some(self.parse_literal(&value)),
            Shape::Literals(values) => Some(self.parse_literals(&values)),
            Shape::Enum(values) => Some(parse_enum(&values)),
            Shape::Array { element, bounds } => Some(self.parse_array(&element, bounds, refs)),
            Shape::Tuple { items, rest } => Some(self.parse_tuple(&items, rest.as_ref(), refs)),
            Shape::Object { fields, unknown } => Some(self.parse_object(&fields, &unknown, refs)),
            Shape::Record { key, value } => Some(self.parse_record(&key, &value, refs)),
            Shape::Union(options) => self.parse_union(&options, refs),
            Shape::DiscriminatedUnion { options, .. } => self.parse_union(&options, refs),
            Shape::Intersection(left, right) => self.parse_intersection(&left, &right, refs),
            Shape::Optional(inner) => self.parse_optional(&inner, refs),
            Shape::Nullable(inner) => self.parse_nullable(&inner, refs),
            Shape::Default { inner, value } => {
                let mut json = self.parse_def(&inner, refs, false).unwrap_or_default();
                json.insert("default".to_string(), value);
                Some(json)
            }
            Shape::Catch(inner) | Shape::Readonly(inner) => self.parse_def(&inner, refs, false),
            Shape::Effects(inner) => match self.options.effect_strategy {
                EffectStrategy::Input => self.parse_def(&inner, refs, false),
                EffectStrategy::Any => Some(JsonMap::new()),
            },
            Shape::Pipeline { input, output } => self.parse_pipeline(&input, &output, refs),
            Shape::Lazy(inner) => self.parse_lazy(&inner, refs),
        }
    }

    fn parse_lazy(&self, inner: &Schema, refs: &Refs) -> Option<JsonMap> {
        if self.lazy_depth.get() >= MAX_LAZY_DEPTH {
            return Some(JsonMap::new());
        }
        self.lazy_depth.set(self.lazy_depth.get() + 1);
        let json = self.parse_def(inner, refs, false);
        self.lazy_depth.set(self.lazy_depth.get() - 1);
        json
    }

    fn parse_null(&self) -> JsonMap {
        let mut json = JsonMap::new();
        if self.options.target == Target::OpenApi3 {
            json.insert(
                "enum".to_string(),
                Value::Array(vec![Value::String("null".to_string())]),
            );
            json.insert("nullable".to_string(), Value::Bool(true));
        } else {
            json.insert("type".to_string(), Value::String("null".to_string()));
        }
        json
    }

    // ---- strings -------------------------------------------------------------------------

    fn parse_string(&self, checks: &[StringCheck]) -> JsonMap {
        let mut res = type_object("string");
        for check in checks {
            match check {
                StringCheck::Min(n) => merge_limit(&mut res, "minLength", *n, usize::max),
                StringCheck::Max(n) => merge_limit(&mut res, "maxLength", *n, usize::min),
                StringCheck::Length(n) => {
                    merge_limit(&mut res, "minLength", *n, usize::max);
                    merge_limit(&mut res, "maxLength", *n, usize::min);
                }
                StringCheck::Format(format) => self.apply_format(&mut res, format),
                StringCheck::Regex(source) => add_pattern(&mut res, source),
                StringCheck::StartsWith(text) => {
                    let pattern = format!("^{}", self.escape_literal(text));
                    add_pattern(&mut res, &regexp_source(&pattern));
                }
                StringCheck::EndsWith(text) => {
                    let pattern = format!("{}$", self.escape_literal(text));
                    add_pattern(&mut res, &regexp_source(&pattern));
                }
                StringCheck::Includes(text) => {
                    add_pattern(&mut res, &regexp_source(&self.escape_literal(text)));
                }
                StringCheck::Rewrite | StringCheck::Other => {}
            }
        }
        res
    }

    /// The zod 3 string checks that zod-to-json-schema maps to a `format`, a `pattern` or
    /// `contentEncoding`. Formats zod 3 does not have (`xid`, `ksuid`, `e164`) emit nothing.
    fn apply_format(&self, res: &mut JsonMap, format: &StringFormat) {
        match format {
            StringFormat::Email => match self.options.email_strategy {
                EmailStrategy::FormatEmail => add_format(res, "email"),
                EmailStrategy::FormatIdnEmail => add_format(res, "idn-email"),
                EmailStrategy::PatternZod => add_pattern(res, ZOD_EMAIL_PATTERN),
            },
            StringFormat::Url => add_format(res, "uri"),
            StringFormat::Uuid(_) | StringFormat::Guid => add_format(res, "uuid"),
            StringFormat::Datetime { .. } => add_format(res, "date-time"),
            StringFormat::Date => add_format(res, "date"),
            StringFormat::Time { .. } => add_format(res, "time"),
            StringFormat::Ipv4 => add_format(res, "ipv4"),
            StringFormat::Ipv6 => add_format(res, "ipv6"),
            StringFormat::Cuid => add_pattern(res, ZOD_CUID_PATTERN),
            StringFormat::Cuid2 => add_pattern(res, ZOD_CUID2_PATTERN),
            StringFormat::Ulid => add_pattern(res, ZOD_ULID_PATTERN),
            StringFormat::Nanoid => add_pattern(res, ZOD_NANOID_PATTERN),
            StringFormat::Base64Url => add_pattern(res, ZOD_BASE64URL_PATTERN),
            StringFormat::Base64 => {
                res.insert(
                    "contentEncoding".to_string(),
                    Value::String("base64".to_string()),
                );
            }
            StringFormat::Xid | StringFormat::Ksuid | StringFormat::E164 => {}
        }
    }

    fn escape_literal(&self, text: &str) -> String {
        match self.options.pattern_strategy {
            PatternStrategy::Escape => escape_non_alphanumeric(text),
            PatternStrategy::Preserve => text.to_string(),
        }
    }

    // ---- numbers -------------------------------------------------------------------------

    fn parse_number(&self, checks: &[NumberCheck]) -> JsonMap {
        let mut res = type_object("number");
        let draft7 = self.options.target == Target::JsonSchema7;
        for check in checks {
            match check {
                NumberCheck::Int => {
                    res.insert("type".to_string(), Value::String("integer".to_string()));
                }
                NumberCheck::Min { value, inclusive } => {
                    if draft7 {
                        let key = if *inclusive {
                            "minimum"
                        } else {
                            "exclusiveMinimum"
                        };
                        res.insert(key.to_string(), js_number(*value));
                    } else {
                        if !inclusive {
                            res.insert("exclusiveMinimum".to_string(), Value::Bool(true));
                        }
                        res.insert("minimum".to_string(), js_number(*value));
                    }
                }
                NumberCheck::Max { value, inclusive } => {
                    if draft7 {
                        let key = if *inclusive {
                            "maximum"
                        } else {
                            "exclusiveMaximum"
                        };
                        res.insert(key.to_string(), js_number(*value));
                    } else {
                        if !inclusive {
                            res.insert("exclusiveMaximum".to_string(), Value::Bool(true));
                        }
                        res.insert("maximum".to_string(), js_number(*value));
                    }
                }
                NumberCheck::MultipleOf(value) => {
                    res.insert("multipleOf".to_string(), js_number(*value));
                }
                NumberCheck::Other => {}
            }
        }
        res
    }

    // ---- dates, literals, enums ----------------------------------------------------------

    fn parse_date(&self, strategies: &DateStrategies) -> JsonMap {
        match strategies {
            DateStrategies::One(strategy) => date_for_strategy(*strategy),
            DateStrategies::Many(list) => {
                let mut res = JsonMap::new();
                let any_of = list
                    .iter()
                    .map(|s| Value::Object(date_for_strategy(*s)))
                    .collect();
                res.insert("anyOf".to_string(), Value::Array(any_of));
                res
            }
        }
    }

    fn parse_literal(&self, value: &Value) -> JsonMap {
        let kind = match value {
            Value::String(_) => "string",
            Value::Number(_) => "number",
            Value::Bool(_) => "boolean",
            Value::Array(_) => return type_object("array"),
            Value::Null | Value::Object(_) => return type_object("object"),
        };
        let mut json = type_object(kind);
        let key = if self.options.target == Target::OpenApi3 {
            "enum"
        } else {
            "const"
        };
        let payload = if key == "enum" {
            Value::Array(vec![value.clone()])
        } else {
            value.clone()
        };
        json.insert(key.to_string(), payload);
        json
    }

    /// `z.literal([a, b, ...])` of zod 4, emitted as the union of single literals that zod 3
    /// has: one `type` (a list when the values differ) and a deduplicated `enum`, or an `anyOf`
    /// of the single literals when a value is not a primitive or the target is OpenAPI 3.
    fn parse_literals(&self, values: &[Value]) -> JsonMap {
        let types: Vec<&str> = values.iter().filter_map(literal_type_name).collect();
        if self.options.target != Target::OpenApi3 && types.len() == values.len() {
            let mut unique: Vec<&str> = Vec::new();
            for name in &types {
                if !unique.contains(name) {
                    unique.push(name);
                }
            }
            let mut distinct: Vec<Value> = Vec::new();
            for value in values {
                if !distinct.iter().any(|seen| same_value_zero(seen, value)) {
                    distinct.push(value.clone());
                }
            }
            let mut json = JsonMap::new();
            if let [one] = unique.as_slice() {
                json.insert("type".to_string(), Value::String((*one).to_string()));
            } else {
                let names = unique.iter().map(|name| Value::String((*name).to_string()));
                json.insert("type".to_string(), Value::Array(names.collect()));
            }
            json.insert("enum".to_string(), Value::Array(distinct));
            return json;
        }
        let any_of = values
            .iter()
            .map(|value| Value::Object(self.parse_literal(value)))
            .collect();
        let mut json = JsonMap::new();
        json.insert("anyOf".to_string(), Value::Array(any_of));
        json
    }

    // ---- arrays and tuples ---------------------------------------------------------------

    fn parse_array(&self, element: &Schema, bounds: Bounds, refs: &Refs) -> JsonMap {
        let mut res = type_object("array");
        if !matches!(element.kind(), Kind::Any)
            && let Some(items) = self.parse_def(element, &refs.child(&["items"]), false)
        {
            res.insert("items".to_string(), Value::Object(items));
        }
        if let Some(min) = bounds.min {
            res.insert("minItems".to_string(), Value::from(min));
        }
        if let Some(max) = bounds.max {
            res.insert("maxItems".to_string(), Value::from(max));
        }
        if let Some(exact) = bounds.exact {
            res.insert("minItems".to_string(), Value::from(exact));
            res.insert("maxItems".to_string(), Value::from(exact));
        }
        res
    }

    fn parse_tuple(&self, items: &[Schema], rest: Option<&Schema>, refs: &Refs) -> JsonMap {
        let mut res = type_object("array");
        res.insert("minItems".to_string(), Value::from(items.len()));
        if rest.is_none() {
            res.insert("maxItems".to_string(), Value::from(items.len()));
        }
        let mut parsed = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let at = refs.child(&["items", &index.to_string()]);
            if let Some(json) = self.parse_def(item, &at, false) {
                parsed.push(Value::Object(json));
            }
        }
        res.insert("items".to_string(), Value::Array(parsed));
        if let Some(rest) = rest
            && let Some(json) = self.parse_def(rest, &refs.child(&["additionalItems"]), false)
        {
            res.insert("additionalItems".to_string(), Value::Object(json));
        }
        res
    }

    // ---- objects and records -------------------------------------------------------------

    fn parse_object(
        &self,
        fields: &[(String, Schema)],
        unknown: &UnknownKeys,
        refs: &Refs,
    ) -> JsonMap {
        let mut result = type_object("object");
        let mut properties = JsonMap::new();
        let mut required: Vec<Value> = Vec::new();
        for (name, field) in js_key_order(fields) {
            let optional = describe::is_optional(field);
            let at = refs.property(name);
            let Some(parsed) = self.parse_def(field, &at, false) else {
                continue;
            };
            properties.insert(name.clone(), Value::Object(parsed));
            if !optional {
                required.push(Value::String(name.clone()));
            }
        }
        result.insert("properties".to_string(), Value::Object(properties));
        if !required.is_empty() {
            result.insert("required".to_string(), Value::Array(required));
        }
        if let Some(additional) = self.decide_additional_properties(unknown, refs) {
            result.insert("additionalProperties".to_string(), additional);
        }
        result
    }

    fn decide_additional_properties(&self, unknown: &UnknownKeys, refs: &Refs) -> Option<Value> {
        match unknown {
            UnknownKeys::Catchall(catchall) => self
                .parse_def(catchall, &refs.child(&["additionalProperties"]), false)
                .map(Value::Object),
            UnknownKeys::Strict => Some(Value::Bool(self.options.rejected_additional_properties)),
            UnknownKeys::Passthrough => {
                Some(Value::Bool(self.options.allowed_additional_properties))
            }
            UnknownKeys::Strip => {
                Some(Value::Bool(match self.options.remove_additional_strategy {
                    RemoveAdditionalStrategy::Strict => self.options.allowed_additional_properties,
                    RemoveAdditionalStrategy::Passthrough => {
                        self.options.rejected_additional_properties
                    }
                }))
            }
        }
    }

    fn parse_record(&self, key: &Schema, value: &Schema, refs: &Refs) -> JsonMap {
        let key_shape = describe::shape(key);
        if self.options.target == Target::OpenApi3
            && let Shape::Enum(values) = &key_shape
        {
            return self.record_over_enum(values, value, refs);
        }
        let mut schema = type_object("object");
        let additional = self
            .parse_def(value, &refs.child(&["additionalProperties"]), false)
            .map(Value::Object)
            .unwrap_or(Value::Bool(self.options.allowed_additional_properties));
        schema.insert("additionalProperties".to_string(), additional);
        if self.options.target == Target::OpenApi3 {
            return schema;
        }
        match key_shape {
            Shape::String(checks) if !checks.is_empty() => {
                let mut key_type = self.parse_string(&checks);
                key_type.shift_remove("type");
                schema.insert("propertyNames".to_string(), Value::Object(key_type));
            }
            Shape::Enum(values) => {
                let mut names = JsonMap::new();
                names.insert(
                    "enum".to_string(),
                    Value::Array(values.into_iter().map(Value::String).collect()),
                );
                schema.insert("propertyNames".to_string(), Value::Object(names));
            }
            _ => {}
        }
        schema
    }

    fn record_over_enum(&self, keys: &[String], value: &Schema, refs: &Refs) -> JsonMap {
        let mut json = type_object("object");
        json.insert(
            "required".to_string(),
            Value::Array(keys.iter().cloned().map(Value::String).collect()),
        );
        let mut properties = JsonMap::new();
        for key in keys {
            let at = refs.child(&["properties", key]);
            let parsed = self.parse_def(value, &at, false).unwrap_or_default();
            properties.insert(key.clone(), Value::Object(parsed));
        }
        json.insert("properties".to_string(), Value::Object(properties));
        json.insert(
            "additionalProperties".to_string(),
            Value::Bool(self.options.rejected_additional_properties),
        );
        json
    }

    // ---- unions and intersections --------------------------------------------------------

    fn parse_union(&self, options: &[Schema], refs: &Refs) -> Option<JsonMap> {
        if self.options.target == Target::OpenApi3 {
            return self.as_any_of(options, refs);
        }
        let shapes: Vec<Shape> = options.iter().map(describe::shape).collect();

        if shapes.iter().all(|shape| primitive_name(shape).is_some()) {
            let mut types: Vec<&str> = Vec::new();
            for shape in &shapes {
                if let Some(name) = primitive_name(shape)
                    && !types.contains(&name)
                {
                    types.push(name);
                }
            }
            let mut json = JsonMap::new();
            match types.as_slice() {
                [] => {}
                [one] => {
                    json.insert("type".to_string(), Value::String((*one).to_string()));
                }
                many => {
                    let names = many.iter().map(|name| Value::String((*name).to_string()));
                    json.insert("type".to_string(), Value::Array(names.collect()));
                }
            }
            return Some(json);
        }

        let all_plain_literals = options.iter().zip(&shapes).all(|(schema, shape)| {
            matches!(shape, Shape::Literal(_)) && schema.description().is_none_or(str::is_empty)
        });
        if all_plain_literals {
            let mut types: Vec<&str> = Vec::new();
            let mut values: Vec<Value> = Vec::new();
            for shape in &shapes {
                if let Shape::Literal(value) = shape {
                    if let Some(name) = literal_type_name(value) {
                        types.push(name);
                    }
                    if !values.iter().any(|seen| same_value_zero(seen, value)) {
                        values.push(value.clone());
                    }
                }
            }
            if types.len() == options.len() {
                let mut unique: Vec<&str> = Vec::new();
                for name in &types {
                    if !unique.contains(name) {
                        unique.push(name);
                    }
                }
                let mut json = JsonMap::new();
                if unique.len() > 1 {
                    let names = unique.iter().map(|name| Value::String((*name).to_string()));
                    json.insert("type".to_string(), Value::Array(names.collect()));
                } else if let Some(one) = unique.first() {
                    json.insert("type".to_string(), Value::String((*one).to_string()));
                }
                json.insert("enum".to_string(), Value::Array(values));
                return Some(json);
            }
        } else if shapes.iter().all(|shape| matches!(shape, Shape::Enum(_))) {
            let mut merged: Vec<String> = Vec::new();
            for shape in &shapes {
                if let Shape::Enum(values) = shape {
                    let fresh: Vec<String> = values
                        .iter()
                        .filter(|value| !merged.contains(value))
                        .cloned()
                        .collect();
                    merged.extend(fresh);
                }
            }
            let mut json = type_object("string");
            json.insert(
                "enum".to_string(),
                Value::Array(merged.into_iter().map(Value::String).collect()),
            );
            return Some(json);
        }
        self.as_any_of(options, refs)
    }

    fn as_any_of(&self, options: &[Schema], refs: &Refs) -> Option<JsonMap> {
        let mut any_of: Vec<Value> = Vec::new();
        for (index, option) in options.iter().enumerate() {
            let at = refs.child(&["anyOf", &index.to_string()]);
            let Some(json) = self.parse_def(option, &at, false) else {
                continue;
            };
            if self.options.strict_unions && json.is_empty() {
                continue;
            }
            any_of.push(Value::Object(json));
        }
        if any_of.is_empty() {
            return None;
        }
        let mut res = JsonMap::new();
        res.insert("anyOf".to_string(), Value::Array(any_of));
        Some(res)
    }

    fn parse_intersection(&self, left: &Schema, right: &Schema, refs: &Refs) -> Option<JsonMap> {
        let sides = [
            self.parse_def(left, &refs.child(&["allOf", "0"]), false),
            self.parse_def(right, &refs.child(&["allOf", "1"]), false),
        ];
        let mut unevaluated = if self.options.target == Target::JsonSchema2019_09 {
            Some(false)
        } else {
            None
        };
        let mut merged: Vec<Value> = Vec::new();
        for schema in sides.into_iter().flatten() {
            let is_all_of = !matches!(schema.get("type"), Some(Value::String(t)) if t == "string")
                && schema.contains_key("allOf");
            if is_all_of {
                if let Some(Value::Array(items)) = schema.get("allOf") {
                    merged.extend(items.iter().cloned());
                }
                if !schema.contains_key("unevaluatedProperties") {
                    unevaluated = None;
                }
            } else {
                let mut nested = schema.clone();
                if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                    nested.shift_remove("additionalProperties");
                } else {
                    unevaluated = None;
                }
                merged.push(Value::Object(nested));
            }
        }
        if merged.is_empty() {
            return None;
        }
        let mut res = JsonMap::new();
        res.insert("allOf".to_string(), Value::Array(merged));
        if let Some(flag) = unevaluated {
            res.insert("unevaluatedProperties".to_string(), Value::Bool(flag));
        }
        Some(res)
    }

    fn parse_pipeline(&self, input: &Schema, output: &Schema, refs: &Refs) -> Option<JsonMap> {
        match self.options.pipe_strategy {
            PipeStrategy::Input => self.parse_def(input, refs, false),
            PipeStrategy::Output => self.parse_def(output, refs, false),
            PipeStrategy::All => {
                let a = self.parse_def(input, &refs.child(&["allOf", "0"]), false);
                let second = if a.is_some() { "1" } else { "0" };
                let b = self.parse_def(output, &refs.child(&["allOf", second]), false);
                let all_of: Vec<Value> = [a, b].into_iter().flatten().map(Value::Object).collect();
                let mut res = JsonMap::new();
                res.insert("allOf".to_string(), Value::Array(all_of));
                Some(res)
            }
        }
    }

    // ---- optional and nullable -----------------------------------------------------------

    fn parse_optional(&self, inner: &Schema, refs: &Refs) -> Option<JsonMap> {
        if refs.at_property() {
            return self.parse_def(inner, refs, false);
        }
        let inner_schema = self.parse_def(inner, &refs.child(&["anyOf", "1"]), false);
        match inner_schema {
            Some(json) => {
                let mut not = JsonMap::new();
                not.insert("not".to_string(), Value::Object(JsonMap::new()));
                let mut res = JsonMap::new();
                res.insert(
                    "anyOf".to_string(),
                    Value::Array(vec![Value::Object(not), Value::Object(json)]),
                );
                Some(res)
            }
            None => Some(JsonMap::new()),
        }
    }

    fn parse_nullable(&self, inner: &Schema, refs: &Refs) -> Option<JsonMap> {
        let primitive = match describe::shape(inner) {
            Shape::String(checks) if checks.is_empty() => Some("string"),
            Shape::Number(checks) if checks.is_empty() => Some("number"),
            Shape::Boolean => Some("boolean"),
            Shape::Null => Some("null"),
            _ => None,
        };
        let open_api = self.options.target == Target::OpenApi3;
        if let Some(name) = primitive {
            let mut res = JsonMap::new();
            if open_api {
                res.insert("type".to_string(), Value::String(name.to_string()));
                res.insert("nullable".to_string(), Value::Bool(true));
            } else {
                let names = [name, "null"].map(|n| Value::String(n.to_string()));
                res.insert("type".to_string(), Value::Array(names.to_vec()));
            }
            return Some(res);
        }
        if open_api {
            let base = self.parse_def(inner, &refs.child(&[]), false)?;
            let mut res = JsonMap::new();
            if base.contains_key("$ref") {
                res.insert("allOf".to_string(), Value::Array(vec![Value::Object(base)]));
            } else {
                res = base;
            }
            res.insert("nullable".to_string(), Value::Bool(true));
            return Some(res);
        }
        let base = self.parse_def(inner, &refs.child(&["anyOf", "0"]), false)?;
        let mut res = JsonMap::new();
        res.insert(
            "anyOf".to_string(),
            Value::Array(vec![
                Value::Object(base),
                Value::Object(type_object("null")),
            ]),
        );
        Some(res)
    }
}

// ---------------------------------------------------------------------------------------------
// Helpers of the zod-to-json-schema port
// ---------------------------------------------------------------------------------------------

/// zod's email regular expression (`zodPatterns.email.source`).
const ZOD_EMAIL_PATTERN: &str = "^(?!\\.)(?!.*\\.\\.)([a-zA-Z0-9_'+\\-\\.]*)[a-zA-Z0-9_+-]@([a-zA-Z0-9][a-zA-Z0-9\\-]*\\.)+[a-zA-Z]{2,}$";

/// `zodPatterns.cuid.source`.
const ZOD_CUID_PATTERN: &str = "^[cC][^\\s-]{8,}$";

/// `zodPatterns.cuid2.source`.
const ZOD_CUID2_PATTERN: &str = "^[0-9a-z]+$";

/// `zodPatterns.ulid.source`.
const ZOD_ULID_PATTERN: &str = "^[0-9A-HJKMNP-TV-Z]{26}$";

/// `zodPatterns.nanoid.source`.
const ZOD_NANOID_PATTERN: &str = "^[a-zA-Z0-9_-]{21}$";

/// `zodPatterns.base64url.source`.
const ZOD_BASE64URL_PATTERN: &str =
    "^([0-9a-zA-Z-_]{4})*(([0-9a-zA-Z-_]{2}(==)?)|([0-9a-zA-Z-_]{3}(=)?))?$";

/// The characters `escapeNonAlphaNumeric` leaves alone. The library's set omits `W` and `w`
/// (the literal reads `...TUVXYZ` and `...tuvxyz`), so those two are escaped like punctuation.
const ALPHA_NUMERIC: &str = "ABCDEFGHIJKLMNOPQRSTUVXYZabcdefghijklmnopqrstuvxyz0123456789";

fn type_object(name: &str) -> JsonMap {
    let mut json = JsonMap::new();
    json.insert("type".to_string(), Value::String(name.to_string()));
    json
}

fn not_any() -> JsonMap {
    let mut json = JsonMap::new();
    json.insert("not".to_string(), Value::Object(JsonMap::new()));
    json
}

fn ref_object(pointer: String) -> JsonMap {
    let mut json = JsonMap::new();
    json.insert("$ref".to_string(), Value::String(pointer));
    json
}

fn parse_enum(values: &[String]) -> JsonMap {
    let mut json = type_object("string");
    json.insert(
        "enum".to_string(),
        Value::Array(values.iter().cloned().map(Value::String).collect()),
    );
    json
}

fn date_for_strategy(strategy: DateStrategy) -> JsonMap {
    match strategy {
        DateStrategy::FormatDateTime | DateStrategy::String => {
            let mut json = type_object("string");
            json.insert("format".to_string(), Value::String("date-time".to_string()));
            json
        }
        DateStrategy::FormatDate => {
            let mut json = type_object("string");
            json.insert("format".to_string(), Value::String("date".to_string()));
            json
        }
        DateStrategy::Integer => {
            let mut json = type_object("integer");
            json.insert("format".to_string(), Value::String("unix-time".to_string()));
            json
        }
    }
}

/// `getRelativePath(pathA, pathB)`.
fn relative_path(path_a: &[String], path_b: &[String]) -> String {
    let common = path_a
        .iter()
        .zip(path_b)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts = vec![(path_a.len() - common).to_string()];
    parts.extend(path_b[common..].iter().cloned());
    parts.join("/")
}

/// The `primitiveMappings` name of a shape that has no checks, for the union simplification.
fn primitive_name(shape: &Shape) -> Option<&'static str> {
    match shape {
        Shape::String(checks) if checks.is_empty() => Some("string"),
        Shape::Number(checks) if checks.is_empty() => Some("number"),
        Shape::Boolean => Some("boolean"),
        Shape::Null => Some("null"),
        _ => None,
    }
}

fn literal_type_name(value: &Value) -> Option<&'static str> {
    match value {
        Value::String(_) => Some("string"),
        Value::Number(_) => Some("number"),
        Value::Bool(_) => Some("boolean"),
        Value::Null => Some("null"),
        Value::Array(_) | Value::Object(_) => None,
    }
}

/// `Array.prototype.includes` equality for JSON values (numbers compare by value).
fn same_value_zero(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// `setResponseValueAndErrors` for `minLength` / `maxLength`: combine with an existing limit
/// by `pick` (max for lower bounds, min for upper bounds), keeping the key's position.
fn merge_limit(res: &mut JsonMap, key: &str, value: usize, pick: fn(usize, usize) -> usize) {
    let merged = match res.get(key).and_then(Value::as_u64) {
        Some(existing) => pick(existing as usize, value),
        None => value,
    };
    res.insert(key.to_string(), Value::from(merged));
}

/// `addFormat`: a second format turns the first into an `anyOf` of formats.
fn add_format(schema: &mut JsonMap, value: &str) {
    let has_format = schema.contains_key("format");
    let any_of_has_format = schema
        .get("anyOf")
        .and_then(Value::as_array)
        .is_some_and(|options| options.iter().any(|option| option.get("format").is_some()));
    if has_format || any_of_has_format {
        if !schema.contains_key("anyOf") {
            schema.insert("anyOf".to_string(), Value::Array(Vec::new()));
        }
        if let Some(existing) = schema.get("format").cloned() {
            push_keyed(schema, "anyOf", "format", existing);
            schema.shift_remove("format");
        }
        push_keyed(schema, "anyOf", "format", Value::String(value.to_string()));
    } else {
        schema.insert("format".to_string(), Value::String(value.to_string()));
    }
}

/// `addPattern`: a second pattern turns the first into an `allOf` of patterns.
fn add_pattern(schema: &mut JsonMap, source: &str) {
    let has_pattern = schema.contains_key("pattern");
    let all_of_has_pattern = schema
        .get("allOf")
        .and_then(Value::as_array)
        .is_some_and(|options| options.iter().any(|option| option.get("pattern").is_some()));
    if has_pattern || all_of_has_pattern {
        if !schema.contains_key("allOf") {
            schema.insert("allOf".to_string(), Value::Array(Vec::new()));
        }
        if let Some(existing) = schema.get("pattern").cloned() {
            push_keyed(schema, "allOf", "pattern", existing);
            schema.shift_remove("pattern");
        }
        push_keyed(
            schema,
            "allOf",
            "pattern",
            Value::String(source.to_string()),
        );
    } else {
        schema.insert("pattern".to_string(), Value::String(source.to_string()));
    }
}

/// Appends `{ key: value }` to the array stored under `array_key`.
fn push_keyed(schema: &mut JsonMap, array_key: &str, key: &str, value: Value) {
    if let Some(Value::Array(items)) = schema.get_mut(array_key) {
        let mut entry = JsonMap::new();
        entry.insert(key.to_string(), value);
        items.push(Value::Object(entry));
    }
}

/// `escapeNonAlphaNumeric`: a backslash before every character outside [`ALPHA_NUMERIC`].
fn escape_non_alphanumeric(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if !ALPHA_NUMERIC.contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `new RegExp(pattern).source`: the empty pattern is `(?:)`, a `/` outside a character class
/// and the line terminators are escaped.
fn regexp_source(pattern: &str) -> String {
    if pattern.is_empty() {
        return "(?:)".to_string();
    }
    let mut out = String::with_capacity(pattern.len());
    let mut escaped = false;
    let mut in_class = false;
    for c in pattern.chars() {
        if escaped {
            match c {
                '\n' => out.push('n'),
                '\r' => out.push('r'),
                '\u{2028}' => out.push_str("u2028"),
                '\u{2029}' => out.push_str("u2029"),
                other => out.push(other),
            }
            escaped = false;
            continue;
        }
        match c {
            '\\' => {
                out.push('\\');
                escaped = true;
            }
            '[' => {
                in_class = true;
                out.push(c);
            }
            ']' => {
                in_class = false;
                out.push(c);
            }
            '/' if !in_class => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            other => out.push(other),
        }
    }
    out
}

/// The key of an array index (`"0"`..`"4294967294"`, no leading zero), the keys that a
/// JavaScript object lists first and in numeric order.
fn array_index(key: &str) -> Option<u32> {
    let digits_only = !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit());
    if !digits_only || key.len() > 10 || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    key.parse::<u64>()
        .ok()
        .filter(|n| *n <= 4_294_967_294)
        .map(|n| n as u32)
}

/// The order in which `for (const key in shape)` visits the entries of a JavaScript object:
/// array-index keys ascending, then every other key in insertion order.
fn js_key_order(fields: &[(String, Schema)]) -> Vec<(&String, &Schema)> {
    let mut indexed: Vec<(u32, &String, &Schema)> = Vec::new();
    let mut named: Vec<(&String, &Schema)> = Vec::new();
    for (key, schema) in fields {
        match array_index(key) {
            Some(index) => indexed.push((index, key, schema)),
            None => named.push((key, schema)),
        }
    }
    indexed.sort_by_key(|(index, _, _)| *index);
    indexed
        .into_iter()
        .map(|(_, key, schema)| (key, schema))
        .chain(named)
        .collect()
}

// ---------------------------------------------------------------------------------------------
// normalizeToolJsonSchema
// ---------------------------------------------------------------------------------------------

/// `normalizeToolJsonSchema`: in place, the provider-facing cleanup of an emitted schema.
///
/// Every node loses `$schema`, `$id`, `$ref`, `$defs` and `definitions`; `anyOf` becomes `oneOf`
/// (at the end of the node's keys) unless a `oneOf` exists; a missing `type` is inferred from the
/// other keywords; an object without `properties` gets `propertyNames` (when its
/// `additionalProperties` is a schema) or an empty `properties`; an array without `items`
/// gets `items: {}`.
pub fn normalize_tool_json_schema(schema: &mut Value) {
    normalize_node(schema);
}

fn normalize_node(value: &mut Value) {
    match value {
        Value::Array(items) => {
            for item in items {
                normalize_node(item);
            }
        }
        Value::Object(map) => normalize_record(map),
        _ => {}
    }
}

fn normalize_record(map: &mut JsonMap) {
    for key in STRIPPED_SCHEMA_KEYS {
        map.shift_remove(key);
    }
    if let Some(Value::Object(properties)) = map.get_mut("properties") {
        for (_, child) in properties.iter_mut() {
            normalize_node(child);
        }
    }
    for key in ["items", "additionalProperties", "oneOf", "anyOf", "allOf"] {
        if let Some(child) = map.get_mut(key) {
            normalize_node(child);
        }
    }

    if map.get("anyOf").is_some_and(Value::is_array)
        && !map.contains_key("oneOf")
        && let Some(any_of) = map.shift_remove("anyOf")
    {
        map.insert("oneOf".to_string(), any_of);
    }

    if !map.contains_key("type")
        && let Some(inferred) = infer_schema_type(map)
    {
        map.insert("type".to_string(), Value::String(inferred.to_string()));
    }

    let has_type = |map: &JsonMap, name: &str| match map.get("type") {
        Some(Value::String(t)) => t == name,
        Some(Value::Array(types)) => types.iter().any(|t| t.as_str() == Some(name)),
        _ => false,
    };
    let properties_is_record =
        |map: &JsonMap| matches!(map.get("properties"), Some(Value::Object(_)));
    if has_type(map, "object")
        && !properties_is_record(map)
        && matches!(map.get("additionalProperties"), Some(Value::Object(_)))
        && !map.contains_key("propertyNames")
    {
        map.insert(
            "propertyNames".to_string(),
            Value::Object(type_object("string")),
        );
    }
    if has_type(map, "object")
        && !properties_is_record(map)
        && !map.contains_key("additionalProperties")
    {
        map.insert("properties".to_string(), Value::Object(JsonMap::new()));
    }
    if has_type(map, "array") && !map.contains_key("items") {
        map.insert("items".to_string(), Value::Object(JsonMap::new()));
    }
}

fn is_number(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Number(_)))
}

fn infer_schema_type(map: &JsonMap) -> Option<&'static str> {
    if matches!(map.get("properties"), Some(Value::Object(_)))
        || matches!(map.get("required"), Some(Value::Array(_)))
    {
        return Some("object");
    }
    if map.contains_key("items") || is_number(map.get("minItems")) || is_number(map.get("maxItems"))
    {
        return Some("array");
    }
    if let Some(Value::Array(values)) = map.get("enum") {
        return infer_type_from_values(values);
    }
    if let Some(constant) = map.get("const") {
        return infer_type_from_values(std::slice::from_ref(constant));
    }
    if is_number(map.get("minLength")) || is_number(map.get("maxLength")) {
        return Some("string");
    }
    if is_number(map.get("minimum")) || is_number(map.get("maximum")) {
        return Some("number");
    }
    None
}

fn infer_type_from_values(values: &[Value]) -> Option<&'static str> {
    if values.is_empty() {
        return None;
    }
    if values.iter().all(Value::is_string) {
        return Some("string");
    }
    if values.iter().all(Value::is_boolean) {
        return Some("boolean");
    }
    let is_integer = |value: &Value| {
        value
            .as_f64()
            .is_some_and(|n| n.is_finite() && n.fract() == 0.0)
    };
    if values.iter().all(is_integer) {
        return Some("integer");
    }
    if values.iter().all(Value::is_number) {
        return Some("number");
    }
    if values.iter().all(Value::is_null) {
        return Some("null");
    }
    None
}

// ---------------------------------------------------------------------------------------------
// z.toJSONSchema (zod 4.6.5)
// ---------------------------------------------------------------------------------------------

/// zod 4.6.5 `z.toJSONSchema(schema)` with its default parameters (`target: "draft-2020-12"`,
/// `io: "output"`, `reused: "inline"`), for the combinators of `schema.rs`.
///
/// What it does not do, because ZCodium's one caller (a union of two strict objects) needs none
/// of it: a schema that refers to itself through `lazy` is cut off with `{}` instead of being
/// moved to `$defs`, an intersection is listed as `allOf` without zod's object folding, numeric
/// record keys are not rewritten, the sized float formats add no range, and a type without a
/// JSON Schema form (`date`, `undefined`, `nan`, a bare `transform`) is emitted as `{}` where
/// zod throws. The key order of the observed zod output is reproduced (`lanes/f05/obs-native.mjs`).
pub fn to_json_schema_native(schema: &Schema) -> Value {
    let native = Native {
        ancestors: RefCell::new(Vec::new()),
    };
    let mut node = native.emit(schema);
    compact_type_union(&mut node);
    let mut result = JsonMap::new();
    result.insert(
        "$schema".to_string(),
        Value::String(TOOL_JSON_SCHEMA_VERSION.to_string()),
    );
    for (key, value) in node {
        result.insert(key, value);
    }
    Value::Object(result)
}

/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

struct Native {
    /// Identities of the schemas being emitted, outermost first (cycle detection).
    ancestors: RefCell<Vec<usize>>,
}

impl Native {
    /// `processSchema` plus `flattenRef` for one schema: the processor's keys, then the
    /// description, then (for wrappers) the keys of the wrapped schema that are not set yet.
    fn emit(&self, schema: &Schema) -> JsonMap {
        let id = describe::identity(schema);
        if self.ancestors.borrow().contains(&id) {
            return JsonMap::new();
        }
        self.ancestors.borrow_mut().push(id);
        let (mut own, inner) = self.process(schema);
        if let Some(description) = schema.description() {
            own.insert(
                "description".to_string(),
                Value::String(description.to_string()),
            );
        }
        if let Some(inner) = inner {
            for (key, value) in inner {
                if !own.contains_key(&key) {
                    own.insert(key, value);
                }
            }
        }
        self.ancestors.borrow_mut().pop();
        own
    }

    /// The processor of `schema`: its own keys, and the JSON of the schema it inherits from.
    fn process(&self, schema: &Schema) -> (JsonMap, Option<JsonMap>) {
        match schema.kind() {
            Kind::String => (native_string(schema), None),
            Kind::Number => (native_number(schema), None),
            Kind::Boolean => (type_object("boolean"), None),
            Kind::Null => (type_object("null"), None),
            Kind::Any | Kind::Unknown | Kind::Custom => (JsonMap::new(), None),
            Kind::Never => (not_any(), None),
            Kind::Undefined | Kind::NaN | Kind::Date { .. } | Kind::Transform(_) => {
                (JsonMap::new(), None)
            }
            Kind::Literal(values) => (native_literal(values), None),
            Kind::Enum(values) => (native_enum(values), None),
            Kind::Array(element) => (self.native_array(schema, element), None),
            Kind::Tuple(def) => (
                self.native_tuple(def.items.as_slice(), def.rest.as_ref()),
                None,
            ),
            Kind::Object(def) => (self.native_object(&def.shape, def.catchall.as_ref()), None),
            Kind::Record(def) => (self.native_record(&def.key, &def.value), None),
            Kind::Union(def) => (self.native_union("anyOf", &def.options), None),
            Kind::DiscriminatedUnion(def) => (self.native_union("oneOf", &def.options), None),
            Kind::Intersection(left, right) => (self.native_intersection(left, right), None),
            Kind::Nullable(inner) => {
                let mut res = JsonMap::new();
                let any_of = vec![
                    Value::Object(self.emit(inner)),
                    Value::Object(type_object("null")),
                ];
                res.insert("anyOf".to_string(), Value::Array(any_of));
                (res, None)
            }
            Kind::Optional(inner) | Kind::NonOptional(inner) | Kind::Prefault(inner, _) => {
                (JsonMap::new(), Some(self.emit(inner)))
            }
            Kind::Default(inner, supplier) => {
                let mut own = JsonMap::new();
                own.insert("default".to_string(), supplier.get());
                (own, Some(self.emit(inner)))
            }
            Kind::Catch(def) => {
                let mut own = JsonMap::new();
                if let crate::schema::CatchValue::Constant(value) = &def.value {
                    own.insert("default".to_string(), value.clone());
                }
                (own, Some(self.emit(&def.inner)))
            }
            Kind::Readonly(inner) => {
                let mut own = JsonMap::new();
                own.insert("readOnly".to_string(), Value::Bool(true));
                (own, Some(self.emit(inner)))
            }
            Kind::Pipe(def) => {
                if matches!(def.output.kind(), Kind::Transform(_)) {
                    (JsonMap::new(), None)
                } else {
                    (JsonMap::new(), Some(self.emit(&def.output)))
                }
            }
            Kind::Lazy(def) => (JsonMap::new(), Some(self.emit(def.get()))),
        }
    }

    fn native_array(&self, schema: &Schema, element: &Schema) -> JsonMap {
        let mut min: Option<usize> = None;
        let mut max: Option<usize> = None;
        for check in schema.checks() {
            match &check.kind {
                CheckKind::MinLength(n) => min = Some(min.map_or(*n, |m| m.max(*n))),
                CheckKind::MaxLength(n) => max = Some(max.map_or(*n, |m| m.min(*n))),
                CheckKind::Length(n) => {
                    min = Some(min.map_or(*n, |m| m.max(*n)));
                    max = Some(max.map_or(*n, |m| m.min(*n)));
                }
                _ => {}
            }
        }
        let mut json = JsonMap::new();
        if let Some(min) = min {
            json.insert("minItems".to_string(), Value::from(min));
        }
        if let Some(max) = max {
            json.insert("maxItems".to_string(), Value::from(max));
        }
        json.insert("type".to_string(), Value::String("array".to_string()));
        json.insert("items".to_string(), Value::Object(self.emit(element)));
        json
    }

    fn native_tuple(&self, items: &[Schema], rest: Option<&Schema>) -> JsonMap {
        let mut json = type_object("array");
        let prefix: Vec<Value> = items
            .iter()
            .map(|item| Value::Object(self.emit(item)))
            .collect();
        json.insert("prefixItems".to_string(), Value::Array(prefix));
        match rest {
            None => {
                json.insert("items".to_string(), Value::Bool(false));
            }
            Some(rest) => {
                json.insert("items".to_string(), Value::Object(self.emit(rest)));
            }
        }
        let mut min_items = items.len();
        while min_items > 0 && items[min_items - 1].optout() {
            min_items -= 1;
        }
        if min_items > 0 {
            json.insert("minItems".to_string(), Value::from(min_items));
        }
        if rest.is_none() {
            json.insert("maxItems".to_string(), Value::from(items.len()));
        }
        json
    }

    fn native_object(&self, shape: &[(String, Schema)], catchall: Option<&Schema>) -> JsonMap {
        let mut json = type_object("object");
        let mut properties = JsonMap::new();
        let mut required: Vec<Value> = Vec::new();
        let ordered = js_key_order(shape);
        for (name, field) in &ordered {
            properties.insert((*name).clone(), Value::Object(self.emit(field)));
        }
        json.insert("properties".to_string(), Value::Object(properties));
        for (name, field) in &ordered {
            if !field.optout() {
                required.push(Value::String((*name).clone()));
            }
        }
        if !required.is_empty() {
            json.insert("required".to_string(), Value::Array(required));
        }
        match catchall {
            Some(catchall) if matches!(catchall.kind(), Kind::Never) => {
                json.insert("additionalProperties".to_string(), Value::Bool(false));
            }
            None => {
                json.insert("additionalProperties".to_string(), Value::Bool(false));
            }
            Some(catchall) => {
                json.insert(
                    "additionalProperties".to_string(),
                    Value::Object(self.emit(catchall)),
                );
            }
        }
        json
    }

    fn native_record(&self, key: &Schema, value: &Schema) -> JsonMap {
        let mut json = type_object("object");
        json.insert("propertyNames".to_string(), Value::Object(self.emit(key)));
        json.insert(
            "additionalProperties".to_string(),
            Value::Object(self.emit(value)),
        );
        if let Some(values) = key.values() {
            let names: Vec<Value> = values
                .into_iter()
                .flatten()
                .filter_map(|value| match value {
                    Value::String(text) => Some(Value::String(text)),
                    Value::Number(number) => Some(Value::String(number.to_string())),
                    _ => None,
                })
                .collect();
            if !names.is_empty() {
                json.insert("required".to_string(), Value::Array(names));
            }
        }
        json
    }

    fn native_union(&self, keyword: &str, options: &[Schema]) -> JsonMap {
        let mut json = JsonMap::new();
        let parsed: Vec<Value> = options
            .iter()
            .map(|o| Value::Object(self.emit(o)))
            .collect();
        json.insert(keyword.to_string(), Value::Array(parsed));
        json
    }

    fn native_intersection(&self, left: &Schema, right: &Schema) -> JsonMap {
        let is_simple = |json: &JsonMap| json.len() == 1 && json.contains_key("allOf");
        let mut all_of: Vec<Value> = Vec::new();
        for side in [self.emit(left), self.emit(right)] {
            match side.get("allOf") {
                Some(Value::Array(inner)) if is_simple(&side) => {
                    all_of.extend(inner.iter().cloned())
                }
                _ => all_of.push(Value::Object(side)),
            }
        }
        let mut json = JsonMap::new();
        json.insert("allOf".to_string(), Value::Array(all_of));
        json
    }
}

fn native_literal(values: &[Value]) -> JsonMap {
    let mut json = JsonMap::new();
    match values {
        [] => {
            json.insert("not".to_string(), Value::Object(JsonMap::new()));
        }
        [one] => {
            let name = literal_type_name(one).unwrap_or("object");
            json.insert("type".to_string(), Value::String(name.to_string()));
            json.insert("const".to_string(), one.clone());
        }
        many => {
            let names: Vec<&str> = many.iter().filter_map(literal_type_name).collect();
            let all = |name: &str| names.len() == many.len() && names.iter().all(|n| *n == name);
            for name in ["number", "string", "boolean", "null"] {
                if all(name) {
                    json.insert("type".to_string(), Value::String(name.to_string()));
                }
            }
            json.insert("enum".to_string(), Value::Array(many.to_vec()));
        }
    }
    json
}

fn native_enum(values: &[String]) -> JsonMap {
    let mut json = JsonMap::new();
    if values.is_empty() {
        json.insert("not".to_string(), Value::Object(JsonMap::new()));
        return json;
    }
    json.insert("type".to_string(), Value::String("string".to_string()));
    json.insert(
        "enum".to_string(),
        Value::Array(values.iter().cloned().map(Value::String).collect()),
    );
    json
}

/// `stringProcessor`: `aggregateChecks` narrows the limits, the last format wins, patterns are
/// a list without duplicates.
fn native_string(schema: &Schema) -> JsonMap {
    let mut min: Option<usize> = None;
    let mut max: Option<usize> = None;
    let mut format: Option<StringFormat> = None;
    let mut patterns: Vec<String> = Vec::new();
    let mut add_source = |source: String| {
        if !patterns.contains(&source) {
            patterns.push(source);
        }
    };
    for check in describe::string_checks(schema) {
        match check {
            StringCheck::Min(n) => min = Some(min.map_or(n, |m| m.max(n))),
            StringCheck::Max(n) => max = Some(max.map_or(n, |m| m.min(n))),
            StringCheck::Length(n) => {
                min = Some(min.map_or(n, |m| m.max(n)));
                max = Some(max.map_or(n, |m| m.min(n)));
            }
            StringCheck::Format(found) => {
                if let Some(source) = found.pattern_source() {
                    add_source(source);
                }
                format = Some(found);
            }
            StringCheck::Regex(source) => add_source(source),
            StringCheck::StartsWith(text) => {
                add_source(regexp_source(&format!("^{}", escape_regex(&text))));
            }
            StringCheck::EndsWith(text) => {
                add_source(regexp_source(&format!("{}$", escape_regex(&text))));
            }
            StringCheck::Includes(text) => add_source(regexp_source(&escape_regex(&text))),
            StringCheck::Rewrite | StringCheck::Other => {}
        }
    }
    let mut json = type_object("string");
    if let Some(min) = min {
        json.insert("minLength".to_string(), Value::from(min));
    }
    if let Some(max) = max {
        json.insert("maxLength".to_string(), Value::from(max));
    }
    if let Some(name) = format.as_ref().and_then(native_format_name) {
        json.insert("format".to_string(), Value::String(name.to_string()));
    }
    match patterns.as_slice() {
        [] => {}
        [one] => {
            json.insert("pattern".to_string(), Value::String(one.clone()));
        }
        many => {
            let all_of = many.iter().map(|source| {
                let mut entry = JsonMap::new();
                entry.insert("pattern".to_string(), Value::String(source.clone()));
                Value::Object(entry)
            });
            json.insert("allOf".to_string(), Value::Array(all_of.collect()));
        }
    }
    json
}

/// The `format` key zod 4 writes for a string format (`formatMap`, and no key for `time` and
/// for the lax datetime shapes).
fn native_format_name(format: &StringFormat) -> Option<&'static str> {
    match format {
        StringFormat::Url => Some("uri"),
        StringFormat::Guid => Some("uuid"),
        StringFormat::Time { .. } => None,
        StringFormat::Datetime {
            local, precision, ..
        } => {
            if *local || *precision == Some(-1) {
                None
            } else {
                Some("date-time")
            }
        }
        other => Some(other.name()),
    }
}

/// zod's `util.escapeRegex`.
fn escape_regex(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `numberProcessor`: bounds are narrowed over every check, an exclusive bound wins when it is
/// at least as tight as the inclusive one.
fn native_number(schema: &Schema) -> JsonMap {
    let mut minimum: Option<f64> = None;
    let mut maximum: Option<f64> = None;
    let mut exclusive_minimum: Option<f64> = None;
    let mut exclusive_maximum: Option<f64> = None;
    let mut multiple_of: Vec<f64> = Vec::new();
    let mut is_int = false;
    let narrow_min = |slot: &mut Option<f64>, value: f64| {
        if slot.is_none_or(|current| value > current) {
            *slot = Some(value);
        }
    };
    let narrow_max = |slot: &mut Option<f64>, value: f64| {
        if slot.is_none_or(|current| value < current) {
            *slot = Some(value);
        }
    };
    for check in schema.checks() {
        match &check.kind {
            CheckKind::Greater { value, inclusive } => {
                let slot = if *inclusive {
                    &mut minimum
                } else {
                    &mut exclusive_minimum
                };
                narrow_min(slot, *value);
            }
            CheckKind::Less { value, inclusive } => {
                let slot = if *inclusive {
                    &mut maximum
                } else {
                    &mut exclusive_maximum
                };
                narrow_max(slot, *value);
            }
            CheckKind::MultipleOf(value) => {
                if !multiple_of.contains(value) {
                    multiple_of.push(*value);
                }
            }
            CheckKind::NumberFormat(format) => {
                let range = match format {
                    NumberFormat::SafeInt => Some((-MAX_SAFE_INTEGER, MAX_SAFE_INTEGER)),
                    NumberFormat::Int32 => Some((-2_147_483_648.0, 2_147_483_647.0)),
                    NumberFormat::Uint32 => Some((0.0, 4_294_967_295.0)),
                    NumberFormat::Float32 | NumberFormat::Float64 => None,
                };
                if let Some((low, high)) = range {
                    is_int = true;
                    narrow_min(&mut minimum, low);
                    narrow_max(&mut maximum, high);
                }
            }
            _ => {}
        }
    }
    let mut json = type_object(if is_int { "integer" } else { "number" });
    let ex_min = exclusive_minimum.is_some_and(|v| v >= minimum.unwrap_or(f64::NEG_INFINITY));
    let ex_max = exclusive_maximum.is_some_and(|v| v <= maximum.unwrap_or(f64::INFINITY));
    if let (true, Some(value)) = (ex_min, exclusive_minimum) {
        json.insert("exclusiveMinimum".to_string(), js_number(value));
    } else if let Some(value) = minimum {
        json.insert("minimum".to_string(), js_number(value));
    }
    if let (true, Some(value)) = (ex_max, exclusive_maximum) {
        json.insert("exclusiveMaximum".to_string(), js_number(value));
    } else if let Some(value) = maximum {
        json.insert("maximum".to_string(), js_number(value));
    }
    let mut divisors = multiple_of
        .into_iter()
        .filter(|d| d.is_finite() && *d != 0.0)
        .map(f64::abs);
    if let Some(first) = divisors.next() {
        json.insert("multipleOf".to_string(), js_number(first));
        let rest: Vec<Value> = divisors
            .map(|divisor| {
                let mut entry = JsonMap::new();
                entry.insert("multipleOf".to_string(), js_number(divisor));
                Value::Object(entry)
            })
            .collect();
        if !rest.is_empty() {
            json.insert("allOf".to_string(), Value::Array(rest));
        }
    }
    json
}

/// `compactTypeUnion`, applied to every schema node: an `anyOf` whose members are all bare
/// `{ "type": ... }` becomes one `type` list.
fn compact_type_union(node: &mut JsonMap) {
    for key in ["properties"] {
        if let Some(Value::Object(children)) = node.get_mut(key) {
            for (_, child) in children.iter_mut() {
                if let Value::Object(child) = child {
                    compact_type_union(child);
                }
            }
        }
    }
    for key in ["items", "additionalProperties", "propertyNames", "not"] {
        if let Some(Value::Object(child)) = node.get_mut(key) {
            compact_type_union(child);
        }
    }
    for key in ["anyOf", "oneOf", "allOf", "prefixItems"] {
        if let Some(Value::Array(children)) = node.get_mut(key) {
            for child in children.iter_mut() {
                if let Value::Object(child) = child {
                    compact_type_union(child);
                }
            }
        }
    }
    if node.contains_key("type") {
        return;
    }
    let Some(Value::Array(options)) = node.get("anyOf") else {
        return;
    };
    if options.is_empty() {
        return;
    }
    let mut types: Vec<String> = Vec::new();
    for option in options {
        let Value::Object(option) = option else {
            return;
        };
        if option.len() != 1 {
            return;
        }
        let members: Vec<&Value> = match option.get("type") {
            Some(Value::Array(list)) => list.iter().collect(),
            Some(single @ Value::String(_)) => vec![single],
            _ => return,
        };
        for member in members {
            let Some(name) = member.as_str() else { return };
            if !types.iter().any(|t| t == name) {
                types.push(name.to_string());
            }
        }
    }
    node.shift_remove("anyOf");
    let merged = if types.len() == 1 {
        Value::String(types.remove(0))
    } else {
        Value::Array(types.into_iter().map(Value::String).collect())
    };
    node.insert("type".to_string(), merged);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn compact(value: &Value) -> String {
        serde_json::to_string(value).expect("a Value always serialises")
    }

    #[test]
    fn escape_leaves_letters_and_digits_but_not_w() {
        assert_eq!(escape_non_alphanumeric("a-b.c9"), "a\\-b\\.c9");
        assert_eq!(escape_non_alphanumeric("wW"), "\\w\\W");
    }

    #[test]
    fn regexp_source_escapes_slash_and_empty_pattern() {
        assert_eq!(regexp_source(""), "(?:)");
        assert_eq!(regexp_source("a/b"), "a\\/b");
        assert_eq!(regexp_source("[/]"), "[/]");
        assert_eq!(regexp_source("a\\/b"), "a\\/b");
    }

    #[test]
    fn javascript_orders_array_index_keys_first() {
        let fields: Vec<(String, Schema)> = ["z", "10", "a", "2", "-1", "01"]
            .iter()
            .map(|key| (key.to_string(), crate::schema::string()))
            .collect();
        let order: Vec<&str> = js_key_order(&fields)
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        assert_eq!(order, vec!["2", "10", "z", "a", "-1", "01"]);
    }

    #[test]
    fn relative_path_counts_the_steps_up() {
        let a: Vec<String> = ["#", "properties", "a"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let b: Vec<String> = ["#", "properties", "b", "items"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(relative_path(&a, &b), "1/b/items");
        assert_eq!(relative_path(&a, &a), "0");
    }

    #[test]
    fn normalize_moves_any_of_to_the_end_as_one_of() {
        let mut value =
            json!({"anyOf": [{"type": "string"}, {"type": "null"}], "description": "d"});
        normalize_tool_json_schema(&mut value);
        assert_eq!(
            compact(&value),
            r#"{"description":"d","oneOf":[{"type":"string"},{"type":"null"}]}"#
        );
    }

    #[test]
    fn normalize_strips_reference_keys_and_infers_missing_parts() {
        let mut value = json!({
            "$schema": "x", "$ref": "y", "definitions": {}, "properties": {"a": {"enum": ["x", "y"]}},
            "required": ["a"], "additionalProperties": {"minLength": 1}
        });
        normalize_tool_json_schema(&mut value);
        assert_eq!(
            compact(&value),
            r#"{"properties":{"a":{"enum":["x","y"],"type":"string"}},"required":["a"],"additionalProperties":{"minLength":1,"type":"string"},"type":"object"}"#
        );
    }

    #[test]
    fn normalize_adds_property_names_properties_and_items() {
        let mut record = json!({"type": "object", "additionalProperties": {}});
        normalize_tool_json_schema(&mut record);
        assert_eq!(
            compact(&record),
            r#"{"type":"object","additionalProperties":{},"propertyNames":{"type":"string"}}"#
        );
        let mut bare = json!({"type": "object"});
        normalize_tool_json_schema(&mut bare);
        assert_eq!(compact(&bare), r#"{"type":"object","properties":{}}"#);
        let mut array = json!({"type": ["array", "null"]});
        normalize_tool_json_schema(&mut array);
        assert_eq!(compact(&array), r#"{"type":["array","null"],"items":{}}"#);
    }

    #[test]
    fn infer_type_follows_the_value_kinds() {
        assert_eq!(
            infer_type_from_values(&[json!(1), json!(2.0)]),
            Some("integer")
        );
        assert_eq!(
            infer_type_from_values(&[json!(1), json!(2.5)]),
            Some("number")
        );
        assert_eq!(
            infer_type_from_values(&[json!(true), json!(false)]),
            Some("boolean")
        );
        assert_eq!(infer_type_from_values(&[json!("a"), json!(1)]), None);
        assert_eq!(infer_type_from_values(&[]), None);
    }

    #[test]
    fn format_and_pattern_accumulate_like_the_library() {
        let mut schema = type_object("string");
        add_format(&mut schema, "email");
        add_format(&mut schema, "uri");
        add_pattern(&mut schema, "a");
        add_pattern(&mut schema, "b");
        add_pattern(&mut schema, "c");
        assert_eq!(
            compact(&Value::Object(schema)),
            r#"{"type":"string","anyOf":[{"format":"email"},{"format":"uri"}],"allOf":[{"pattern":"a"},{"pattern":"b"},{"pattern":"c"}]}"#
        );
    }

    #[test]
    fn compact_type_union_merges_bare_type_options() {
        let mut node = json!({"anyOf": [{"type": "string"}, {"type": ["number", "null"]}]})
            .as_object()
            .cloned()
            .unwrap_or_default();
        compact_type_union(&mut node);
        assert_eq!(
            compact(&Value::Object(node)),
            r#"{"type":["string","number","null"]}"#
        );
    }
}
