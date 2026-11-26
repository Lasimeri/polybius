//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/json.ts`: the JSON text
//! codec of nullable columns.
//!
//! `unknown` values are `serde_json::Value`s or serializable Rust values; `undefined` and `null`
//! are `None` / `Value::Null`. Text is written by `zc_json::stringify` (byte-identical to
//! `JSON.stringify`).

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::errors::StorageError;

/// `encodeJson(value)`: `null` for `undefined` and `null`, otherwise `JSON.stringify(value)`.
pub fn encode_json(value: &Value) -> Option<String> {
    if value.is_null() {
        None
    } else {
        Some(zc_json::stringify::to_string(value))
    }
}

/// `encodeJson(value)` of a typed value; `None` is `undefined`.
pub fn encode_json_of<T: Serialize + ?Sized>(
    value: Option<&T>,
) -> Result<Option<String>, StorageError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = serde_json::to_value(value).map_err(|error| StorageError::json(&error))?;
    Ok(encode_json(&value))
}

/// `decodeJson<T>(value)`: `undefined` for `NULL` and the empty string, otherwise
/// `JSON.parse(value)` (a stored `null` also reads as `None`).
pub fn decode_json<T: DeserializeOwned>(value: Option<&str>) -> Result<Option<T>, StorageError> {
    match value {
        None | Some("") => Ok(None),
        Some(text) => {
            serde_json::from_str::<Option<T>>(text).map_err(|error| StorageError::json(&error))
        }
    }
}

/// `JSON.parse(text)` of a column that is never `NULL`.
pub fn parse_json(text: &str) -> Result<Value, StorageError> {
    serde_json::from_str(text).map_err(|error| StorageError::json(&error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_and_undefined_encode_as_sql_null() {
        assert_eq!(encode_json(&Value::Null), None);
        assert_eq!(
            encode_json(&serde_json::json!({"b": 1, "a": [1e21]})).as_deref(),
            Some(r#"{"b":1,"a":[1e+21]}"#)
        );
        assert_eq!(encode_json_of::<Value>(None).expect("ok"), None);
    }

    #[test]
    fn empty_and_null_text_decode_as_undefined() {
        assert_eq!(decode_json::<Vec<i64>>(None).expect("ok"), None);
        assert_eq!(decode_json::<Vec<i64>>(Some("")).expect("ok"), None);
        assert_eq!(decode_json::<Vec<i64>>(Some("null")).expect("ok"), None);
        assert_eq!(
            decode_json::<Vec<i64>>(Some("[1]")).expect("ok"),
            Some(vec![1])
        );
        let error = decode_json::<Vec<i64>>(Some("{")).expect_err("syntax");
        assert_eq!(error.name(), "SyntaxError");
    }
}
