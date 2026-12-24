//! Small helpers of `@ai-sdk/provider-utils` 4.0.x that several modules share: base64 as
//! `convertToBase64` / `convertBase64ToUint8Array` do it, `createIdGenerator` / `generateId`,
//! `withoutTrailingSlash`, the `toCamelCase` of the OpenAI-compatible provider, and
//! `secureJsonParse`.
//!
//! The id generator draws from a per-process xorshift state seeded with the clock and a counter
//! instead of `Math.random()`; the alphabet, size and prefix format are the SDK's.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use zc_json::js_parse::js_json_parse;

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `btoa` over bytes: standard alphabet with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let take = chunk.len() + 1;
        for i in 0..4 {
            if i < take {
                out.push(BASE64_ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `convertBase64ToUint8Array`: URL-safe characters are mapped to the standard alphabet, then
/// decoded like `atob` (ASCII whitespace ignored, padding optional). `None` where `atob` throws.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut values = Vec::with_capacity(text.len());
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b' ' | b'\t' | b'\n' | b'\x0c' | b'\r' => continue,
            b'=' => 64,
            _ => return None,
        };
        values.push(value);
    }
    if let Some(first_pad) = values.iter().position(|v| *v == 64) {
        let pads = values.len() - first_pad;
        if values[first_pad..].iter().any(|v| *v != 64) || pads > 2 || values.len() % 4 != 0 {
            return None;
        }
        values.truncate(first_pad);
    }
    if values.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for chunk in values.chunks(4) {
        let mut n = 0u32;
        for (i, v) in chunk.iter().enumerate() {
            n |= u32::from(*v) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// `withoutTrailingSlash`: removes one trailing `/`.
pub fn without_trailing_slash(url: &str) -> &str {
    url.strip_suffix('/').unwrap_or(url)
}

/// `toCamelCase` of `@ai-sdk/openai-compatible`: `_x` and `-x` (lowercase x) become `X`.
pub fn to_camel_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if (c == '_' || c == '-') && chars.peek().is_some_and(char::is_ascii_lowercase) {
            if let Some(next) = chars.next() {
                out.push(next.to_ascii_uppercase());
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// An id generator: `generateId` of the SDK, or a deterministic one in tests.
pub type IdGenerator = Arc<dyn Fn() -> String + Send + Sync>;

const ID_ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

static ID_STATE: AtomicU64 = AtomicU64::new(0);

fn next_random() -> u64 {
    let mut current = ID_STATE.load(Ordering::Relaxed);
    loop {
        let mut x = if current == 0 {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9E37_79B9_7F4A_7C15);
            (nanos ^ 0x2545_F491_4F6C_DD1D) | 1
        } else {
            current
        };
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        match ID_STATE.compare_exchange_weak(current, x, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return x,
            Err(seen) => current = seen,
        }
    }
}

/// `createIdGenerator({ prefix, size })`: `prefix-XXXX` (or just the random part without a
/// prefix) over the 62-character alphabet.
pub fn create_id_generator(prefix: Option<&str>, size: usize) -> IdGenerator {
    let prefix = prefix.map(|p| format!("{p}-"));
    Arc::new(move || {
        let mut out = prefix.clone().unwrap_or_default();
        for _ in 0..size {
            let index = (next_random() % ID_ALPHABET.len() as u64) as usize;
            out.push(ID_ALPHABET[index] as char);
        }
        out
    })
}

/// `generateId()` of provider-utils: 16 characters, no prefix.
pub fn generate_id() -> String {
    let id = create_id_generator(None, 16);
    id()
}

/// An id generator that returns `prefix0`, `prefix1`, ... (for tests and replays).
pub fn counting_id_generator(prefix: &str) -> IdGenerator {
    let prefix = prefix.to_string();
    let counter = Arc::new(AtomicU64::new(0));
    Arc::new(move || format!("{prefix}{}", counter.fetch_add(1, Ordering::SeqCst)))
}

/// A JavaScript object under construction: keys keep the position of their first assignment,
/// and a key may hold `undefined` (`None`), which `JSON.stringify` drops but which still fixes
/// the position a later spread assigns into.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JsObject {
    entries: Vec<(String, Option<Value>)>,
}

impl JsObject {
    /// An empty object.
    pub fn new() -> JsObject {
        JsObject::default()
    }

    /// `object[key] = value` (`None` is `undefined`).
    pub fn set(&mut self, key: &str, value: Option<Value>) {
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some((_, slot)) => *slot = value,
            None => self.entries.push((key.to_string(), value)),
        }
    }

    /// `{ ...object, ...map }` for a JSON object.
    pub fn spread(&mut self, map: &serde_json::Map<String, Value>) {
        for (key, value) in map {
            self.set(key, Some(value.clone()));
        }
    }

    /// `delete object[key]`: the key and its position are gone (a later `set` appends it).
    pub fn remove(&mut self, key: &str) {
        self.entries.retain(|(k, _)| k != key);
    }

    /// The value of a key, when defined.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_ref())
    }

    /// The object as JSON, without its `undefined` entries.
    pub fn to_value(&self) -> Value {
        let mut map = serde_json::Map::new();
        for (key, value) in &self.entries {
            if let Some(value) = value {
                map.insert(key.clone(), value.clone());
            }
        }
        Value::Object(map)
    }
}

/// A finite `f64` as a JSON number printed like JavaScript (`1.0` is `1`); `NaN` and infinities
/// become `null`, as `JSON.stringify` prints them.
pub fn js_number(n: f64) -> Value {
    zc_json::number::canonical(n)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// Why [`secure_json_parse`] failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonSyntaxError(pub String);

/// `secureJsonParse`: `JSON.parse`, then the prototype-poisoning checks of `secure-json-parse`
/// (an own `__proto__` key, or a `constructor` object with a `prototype` key, is rejected). A text
/// that does not parse has node's message, as recorded under v26.15.0 (24.14.0 is not measured).
pub fn secure_json_parse(text: &str) -> Result<Value, JsonSyntaxError> {
    let value = js_json_parse(text).map_err(JsonSyntaxError)?;
    if !text.contains("__proto__")
        && !text.contains("constructor")
        && !text.contains("\\u005")
        && !text.contains("\\u006")
        && !text.contains("\\u007")
    {
        return Ok(value);
    }
    let mut stack = vec![&value];
    while let Some(node) = stack.pop() {
        match node {
            Value::Object(map) => {
                if map.contains_key("__proto__") {
                    return Err(JsonSyntaxError(
                        "Object contains forbidden prototype property".into(),
                    ));
                }
                if let Some(Value::Object(ctor)) = map.get("constructor")
                    && ctor.contains_key("prototype")
                {
                    return Err(JsonSyntaxError(
                        "Object contains forbidden prototype property".into(),
                    ));
                }
                stack.extend(map.values());
            }
            Value::Array(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_btoa_and_atob() {
        let cases: [(&[u8], &str); 5] = [
            (b"", ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"hello world", "aGVsbG8gd29ybGQ="),
        ];
        for (bytes, text) in cases {
            assert_eq!(base64_encode(bytes), text);
            assert_eq!(base64_decode(text).as_deref(), Some(bytes));
        }
        assert_eq!(base64_decode("Zm8").as_deref(), Some(&b"fo"[..]));
        assert_eq!(base64_decode("_-8"), Some(vec![0xff, 0xef]));
        assert_eq!(base64_decode("Z"), None);
        assert_eq!(base64_decode("Zm=8"), None);
        assert_eq!(base64_decode("Zm9v!"), None);
    }

    #[test]
    fn camel_case_and_trailing_slash() {
        assert_eq!(to_camel_case("my-provider_name"), "myProviderName");
        assert_eq!(to_camel_case("a_B"), "a_B");
        assert_eq!(to_camel_case("mock"), "mock");
        assert_eq!(without_trailing_slash("http://x/v1/"), "http://x/v1");
        assert_eq!(without_trailing_slash("http://x/v1//"), "http://x/v1/");
    }

    #[test]
    fn ids_have_the_sdk_shape() {
        let id = create_id_generator(Some("aitxt"), 24)();
        assert_eq!(id.len(), 30);
        assert!(id.starts_with("aitxt-"));
        assert!(id[6..].bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(generate_id(), generate_id());
        let counting = counting_id_generator("id-");
        assert_eq!(
            (counting(), counting()),
            ("id-0".to_string(), "id-1".to_string())
        );
    }

    /// The rows `sdk` of the two records of the callers of `JSON.parse`: `safeParseJSON` of
    /// provider-utils 4.0.27, taken under node v26.15.0 (24.14.0, which the original's package
    /// names, is not measured). One message holds half a pair: the record gives it as its UTF-16
    /// units, and a Rust text holds the half as U+FFFD.
    #[test]
    fn the_values_and_the_messages_are_the_original_ones() {
        let records = [
            (
                include_str!("../../../lanes/t23/engine_errors_callers_probe.out"),
                35,
            ),
            (
                include_str!("../../../lanes/t23/engine_errors_callers2_probe.out"),
                39,
            ),
        ];
        let mut wrong = Vec::new();
        for (record, count) in records {
            let rows: Vec<Value> = record
                .lines()
                .map(|line| zc_json::js_parse::js_json_parse(line).expect("a JSON row"))
                .filter(|row| row["kind"] == "sdk")
                .collect();
            assert_eq!(rows.len(), count);
            for row in rows {
                let input = row["input"].as_str().expect("an input");
                let text = |of: &Value, name: &str| match of[format!("{name}Units")].as_array() {
                    Some(units) => {
                        let units: Vec<u16> = units
                            .iter()
                            .map(|unit| unit.as_u64().and_then(|unit| unit.try_into().ok()))
                            .collect::<Option<_>>()
                            .expect("the units of the record are UTF-16 units");
                        Some(String::from_utf16_lossy(&units))
                    }
                    None => of[name].as_str().map(str::to_string),
                };
                let expected = [
                    text(&row, "value"),
                    text(&row["cause"], "message"),
                    text(&row, "message"),
                ];
                let got = match crate::http::safe_parse_json(input, None) {
                    crate::http::ParseResult::Success { value, .. } => {
                        [Some(zc_json::stringify::to_string(&value)), None, None]
                    }
                    crate::http::ParseResult::Failure { error, .. } => [
                        None,
                        secure_json_parse(input).err().map(|error| error.0),
                        Some(error.to_string()),
                    ],
                };
                let names = ["value", "cause", "message"];
                for ((name, got), expected) in names.iter().zip(got).zip(expected) {
                    if got != expected {
                        let short = |text: Option<String>| {
                            text.map(|text| text.chars().take(120).collect::<String>())
                        };
                        let input: String = input.chars().take(40).collect();
                        wrong.push(format!(
                            "{input:?} {name}: {:?}, original {:?}",
                            short(got),
                            short(expected)
                        ));
                    }
                }
            }
        }
        let shown = wrong.iter().take(5).cloned().collect::<Vec<_>>();
        assert!(
            wrong.is_empty(),
            "{} wrong:\n{}",
            wrong.len(),
            shown.join("\n")
        );
    }

    #[test]
    fn secure_parse_rejects_prototype_poisoning() {
        assert!(secure_json_parse(r#"{"a":{"__proto__":{"x":1}}}"#).is_err());
        assert!(secure_json_parse(r#"{"constructor":{"prototype":{}}}"#).is_err());
        assert!(secure_json_parse(r#"{"constructor":"ok"}"#).is_ok());
        assert!(secure_json_parse("{bad").is_err());
    }
}
