//! `Maybe<T>`: a field that tells a missing key from `null` from a value.
//!
//! TypeScript distinguishes `{}` (the key is absent), `{"a": null}` and `{"a": 1}`; `Option<T>`
//! can only tell two of the three apart. Use `Maybe<T>` on a struct field that must round-trip
//! all three, with these two serde attributes:
//!
//! ```text
//! #[serde(default, skip_serializing_if = "Maybe::is_absent")]
//! pub field: Maybe<T>,
//! ```
//!
//! `default` makes a missing key `Absent` when reading; `skip_serializing_if` leaves `Absent`
//! out when writing. Without `skip_serializing_if`, `Absent` is written as `null`.
//!
//! No TypeScript file is ported here (the type has no TypeScript counterpart; it is the Rust
//! spelling of a property that may be `undefined`, `null` or a value).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A value that is missing, `null`, or present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Maybe<T> {
    /// The key is not there (`undefined`).
    Absent,
    /// The key is there and holds `null`.
    Null,
    /// The key is there and holds a value.
    Value(T),
}

// Written by hand: `#[derive(Default)]` would demand `T: Default`, which a field type that has
// no default (a struct without `Default`) must not need just to be absent.
impl<T> Default for Maybe<T> {
    fn default() -> Self {
        Maybe::from_nested_option(None)
    }
}

impl<T> Maybe<T> {
    /// True for [`Maybe::Absent`]; the predicate for `skip_serializing_if`.
    pub fn is_absent(&self) -> bool {
        matches!(self, Maybe::Absent)
    }

    /// True for [`Maybe::Null`].
    pub fn is_null(&self) -> bool {
        matches!(self, Maybe::Null)
    }

    /// True for [`Maybe::Value`].
    pub fn is_value(&self) -> bool {
        matches!(self, Maybe::Value(_))
    }

    /// True unless the key is absent: `null` and values both count as "specified".
    pub fn is_specified(&self) -> bool {
        !self.is_absent()
    }

    /// Borrows the value, if there is one.
    pub fn as_ref(&self) -> Maybe<&T> {
        match self {
            Maybe::Absent => Maybe::Absent,
            Maybe::Null => Maybe::Null,
            Maybe::Value(value) => Maybe::Value(value),
        }
    }

    /// The value, or `None` for both `Absent` and `Null` (what `x ?? undefined` reads).
    pub fn value(self) -> Option<T> {
        match self {
            Maybe::Value(value) => Some(value),
            _ => None,
        }
    }

    /// The borrowed value, or `None` for both `Absent` and `Null`.
    pub fn value_ref(&self) -> Option<&T> {
        match self {
            Maybe::Value(value) => Some(value),
            _ => None,
        }
    }

    /// `Option<Option<T>>`: `None` for absent, `Some(None)` for `null`, `Some(Some(v))` for a
    /// value.
    pub fn into_nested_option(self) -> Option<Option<T>> {
        match self {
            Maybe::Absent => None,
            Maybe::Null => Some(None),
            Maybe::Value(value) => Some(Some(value)),
        }
    }

    /// The inverse of [`Maybe::into_nested_option`].
    pub fn from_nested_option(nested: Option<Option<T>>) -> Self {
        match nested {
            None => Maybe::Absent,
            Some(None) => Maybe::Null,
            Some(Some(value)) => Maybe::Value(value),
        }
    }

    /// A present key from a nullable value: `None` becomes `null`, never absent.
    pub fn from_nullable(value: Option<T>) -> Self {
        match value {
            None => Maybe::Null,
            Some(value) => Maybe::Value(value),
        }
    }

    /// Maps the value, leaving `Absent` and `Null` as they are.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Maybe<U> {
        match self {
            Maybe::Absent => Maybe::Absent,
            Maybe::Null => Maybe::Null,
            Maybe::Value(value) => Maybe::Value(f(value)),
        }
    }

    /// The value, or `fallback` for both `Absent` and `Null`.
    pub fn unwrap_or(self, fallback: T) -> T {
        self.value().unwrap_or(fallback)
    }

    /// `self` unless it is absent, then `other` (the `??` of keys: the first specified wins).
    pub fn or(self, other: Maybe<T>) -> Maybe<T> {
        if self.is_absent() { other } else { self }
    }
}

impl<T> From<T> for Maybe<T> {
    fn from(value: T) -> Self {
        Maybe::Value(value)
    }
}

impl<T: Serialize> Serialize for Maybe<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Maybe::Absent | Maybe::Null => serializer.serialize_none(),
            Maybe::Value(value) => serializer.serialize_some(value),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Maybe<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Option::<T>::deserialize(deserializer)? {
            None => Maybe::Null,
            Some(value) => Maybe::Value(value),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Probe {
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        field: Maybe<u32>,
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        text: Maybe<String>,
        always: bool,
    }

    fn read(value: Value) -> Probe {
        serde_json::from_value(value).unwrap_or(Probe {
            field: Maybe::Absent,
            text: Maybe::Absent,
            always: false,
        })
    }

    #[test]
    fn reads_the_three_states() {
        assert_eq!(read(json!({"always": true})).field, Maybe::Absent);
        assert_eq!(
            read(json!({"always": true, "field": null})).field,
            Maybe::Null
        );
        assert_eq!(
            read(json!({"always": true, "field": 7})).field,
            Maybe::Value(7)
        );
        assert_eq!(
            read(json!({"always": true, "text": "hi"})).text,
            Maybe::Value("hi".to_owned())
        );
    }

    #[test]
    fn writes_the_three_states() {
        let absent = Probe {
            field: Maybe::Absent,
            text: Maybe::Absent,
            always: true,
        };
        assert_eq!(
            serde_json::to_value(&absent).unwrap_or(Value::Null),
            json!({"always": true})
        );
        let null = Probe {
            field: Maybe::Null,
            text: Maybe::Null,
            always: true,
        };
        assert_eq!(
            serde_json::to_value(&null).unwrap_or(Value::Null),
            json!({"field": null, "text": null, "always": true})
        );
        let value = Probe {
            field: Maybe::Value(3),
            text: Maybe::Value("x".into()),
            always: false,
        };
        assert_eq!(
            serde_json::to_value(&value).unwrap_or(Value::Null),
            json!({"field": 3, "text": "x", "always": false})
        );
    }

    #[test]
    fn all_three_states_round_trip_through_text() {
        for text in [
            r#"{"always":true}"#,
            r#"{"field":null,"text":null,"always":true}"#,
            r#"{"field":1,"text":"a","always":false}"#,
            r#"{"field":null,"always":true}"#,
        ] {
            let probe: Probe = serde_json::from_str(text).unwrap_or(Probe {
                field: Maybe::Absent,
                text: Maybe::Absent,
                always: false,
            });
            assert_eq!(serde_json::to_string(&probe).unwrap_or_default(), text);
        }
    }

    #[test]
    fn absent_without_the_skip_attribute_writes_null() {
        let text = serde_json::to_string(&Maybe::<u8>::Absent).unwrap_or_default();
        assert_eq!(text, "null");
    }

    #[test]
    fn a_wrong_type_is_an_error_not_a_state() {
        let parsed: Result<Probe, _> =
            serde_json::from_value(json!({"always": true, "field": "x"}));
        assert!(parsed.is_err());
    }

    #[test]
    fn accessors() {
        let absent: Maybe<i32> = Maybe::Absent;
        let null: Maybe<i32> = Maybe::Null;
        let value = Maybe::Value(5);
        assert!(absent.is_absent() && !absent.is_specified() && !absent.is_value());
        assert!(null.is_null() && null.is_specified() && !null.is_value());
        assert!(value.is_value() && value.is_specified() && !value.is_null());
        assert_eq!(value.value(), Some(5));
        assert_eq!(null.value(), None);
        assert_eq!(absent.value_ref(), None);
        assert_eq!(value.value_ref(), Some(&5));
        assert_eq!(value.as_ref(), Maybe::Value(&5));
        assert_eq!(value.map(|n| n * 2), Maybe::Value(10));
        assert_eq!(null.map(|n| n * 2), Maybe::Null);
        assert_eq!(absent.unwrap_or(9), 9);
        assert_eq!(null.unwrap_or(9), 9);
        assert_eq!(value.unwrap_or(9), 5);
        assert_eq!(Maybe::<i32>::default(), Maybe::Absent);
        assert_eq!(Maybe::from(4), Maybe::Value(4));
    }

    #[test]
    fn nested_option_conversions() {
        assert_eq!(Maybe::<i32>::Absent.into_nested_option(), None);
        assert_eq!(Maybe::<i32>::Null.into_nested_option(), Some(None));
        assert_eq!(Maybe::Value(1).into_nested_option(), Some(Some(1)));
        assert_eq!(
            Maybe::from_nested_option(None::<Option<i32>>),
            Maybe::Absent
        );
        assert_eq!(Maybe::from_nested_option(Some(None::<i32>)), Maybe::Null);
        assert_eq!(Maybe::from_nested_option(Some(Some(1))), Maybe::Value(1));
        assert_eq!(Maybe::from_nullable(None::<i32>), Maybe::Null);
        assert_eq!(Maybe::from_nullable(Some(2)), Maybe::Value(2));
        assert_eq!(Maybe::<i32>::Absent.or(Maybe::Null), Maybe::Null);
        assert_eq!(Maybe::Value(1).or(Maybe::Value(2)), Maybe::Value(1));
        assert_eq!(Maybe::<i32>::Null.or(Maybe::Value(2)), Maybe::Null);
    }
}
