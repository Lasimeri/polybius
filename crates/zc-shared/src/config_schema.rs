//! Port of `packages/shared/src/config-schema.ts`: the sparse shape of a configuration object.
//!
//! Differences from the TypeScript: a zod shape (`Record<string, ZodType>`) is the ordered list
//! of `(name, Schema)` pairs that `zc_schema::object` takes, in and out; the order of the
//! fields is kept.

use zc_schema::Schema;

/// Every field keeps its original schema and only gains the absence and `null` an override
/// needs; the caller derives nested structures explicitly.
pub fn sparse_shape<K: Into<String>>(
    shape: impl IntoIterator<Item = (K, Schema)>,
) -> Vec<(String, Schema)> {
    shape
        .into_iter()
        .map(|(key, schema)| (key.into(), schema.nullable().optional()))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_schema::{Kind, number, object, string};

    use super::*;

    fn sparse_object() -> Schema {
        object(sparse_shape([
            ("name", string().min(1)),
            ("count", number().int()),
        ]))
    }

    #[test]
    fn wraps_every_field_in_optional_of_nullable() {
        let shape = sparse_shape([("name", string()), ("count", number())]);
        let names: Vec<&str> = shape.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["name", "count"]);
        for (_, schema) in &shape {
            let Kind::Optional(inner) = schema.kind() else {
                panic!("a sparse field is optional");
            };
            assert!(matches!(inner.kind(), Kind::Nullable(_)));
        }
    }

    #[test]
    fn accepts_absent_null_and_valid_values() {
        let schema = sparse_object();
        for input in [
            json!({}),
            json!({"name": null}),
            json!({"name": "a", "count": null}),
            json!({"name": "a", "count": 3}),
        ] {
            assert_eq!(schema.parse(&input).expect("a sparse object parses"), input);
        }
    }

    #[test]
    fn keeps_the_original_checks() {
        let schema = sparse_object();
        assert!(schema.parse(&json!({"name": ""})).is_err());
        assert!(schema.parse(&json!({"count": 1.5})).is_err());
        assert!(schema.parse(&json!({"count": "3"})).is_err());
    }
}
