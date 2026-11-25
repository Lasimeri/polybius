//! Typed access to validated values: the bridge from a zod-style schema to a Rust type.
//!
//! There is no TypeScript file behind this module. In TypeScript the type of a parsed value is
//! inferred from the schema (`z.infer<typeof Schema>`); in Rust the target is a struct or enum
//! with `#[derive(Deserialize)]`, so a parse is two steps: validate and normalise with the schema
//! ([`Schema::parse`] applies defaults, strips unknown keys, runs transforms), then deserialise
//! the output into the type with [`from_value`]. [`parse_as`] does both and reports either
//! failure as a [`SchemaError`].

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::issue::SchemaError;
use crate::schema::Schema;

/// Deserialises `value` into `T`. A serde failure becomes one `custom` issue whose message is
/// serde's own text and whose path is empty (serde does not report where inside the value the
/// mismatch is, and the value has already passed the schema when this runs in [`parse_as`]).
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, SchemaError> {
    serde_json::from_value(value).map_err(|error| SchemaError::custom(error.to_string()))
}

/// Validates `input` against `schema` and deserialises the parsed output into `T`.
///
/// The schema runs first, so the issues it reports (with zod's codes, paths and messages) win;
/// only a schema that accepts a value `T` cannot represent reaches the `custom` issue of
/// [`from_value`].
pub fn parse_as<T: DeserializeOwned>(schema: &Schema, input: &Value) -> Result<T, SchemaError> {
    let parsed = schema.parse(input)?;
    from_value(parsed)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::*;
    use crate::issue::IssueCode;
    use crate::schema::{boolean, object, string};

    #[derive(Debug, PartialEq, Deserialize)]
    struct Edit {
        file_path: String,
        replace_all: bool,
    }

    #[test]
    fn from_value_builds_the_target_type() {
        let edit: Edit =
            from_value(json!({"file_path": "/a", "replace_all": true})).expect("matching shape");
        assert_eq!(
            edit,
            Edit {
                file_path: "/a".to_string(),
                replace_all: true
            }
        );
    }

    #[test]
    fn from_value_reports_one_custom_issue() {
        let error = from_value::<Edit>(json!({"file_path": 3})).expect_err("wrong type");
        assert_eq!(error.issues.len(), 1);
        assert_eq!(error.issues[0].code, IssueCode::Custom);
        assert!(error.issues[0].path.is_empty());
        assert!(
            error.issues[0].message.contains("invalid type"),
            "{}",
            error.issues[0].message
        );
    }

    #[test]
    fn parse_as_applies_schema_defaults_before_deserialising() {
        let schema = object([
            ("file_path", string()),
            ("replace_all", boolean().default_(false)),
        ]);
        let edit: Edit = parse_as(&schema, &json!({"file_path": "/a"})).expect("default fills in");
        assert_eq!(
            edit,
            Edit {
                file_path: "/a".to_string(),
                replace_all: false
            }
        );
    }

    #[test]
    fn parse_as_prefers_the_schema_issue() {
        let schema = object([("file_path", string()), ("replace_all", boolean())]);
        let error =
            parse_as::<Edit>(&schema, &json!({"replace_all": true})).expect_err("missing key");
        assert_eq!(error.issues[0].code, IssueCode::InvalidType);
        assert_eq!(error.issues[0].path.len(), 1);
    }
}
