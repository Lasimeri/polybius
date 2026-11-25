//! Port of `packages/shared/src/custom-model-value.ts`: the `custom:` picker value of a model
//! of a custom provider.
//!
//! `encodeURIComponent` and `decodeURIComponent` are the private functions at the end of this
//! file (the URL helpers of `zc-net` are not a dependency of this crate). A Rust string has no
//! lone surrogate, so encoding never fails; decoding fails exactly where JavaScript throws a
//! `URIError` (a malformed escape or an escape sequence that is not UTF-8).

use serde::{Deserialize, Serialize};

/// The prefix of every custom model value.
pub const CUSTOM_MODEL_VALUE_PREFIX: &str = "custom:";

/// A decoded custom model value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodedCustomModelValue {
    /// The provider id.
    pub provider_id: String,
    /// The model name, absent for a value that names only the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
}

fn safe_decode_uri_component(value: &str) -> String {
    decode_uri_component(value).unwrap_or_else(|| value.to_owned())
}

/// `custom:<provider>` or `custom:<provider>:<model>`, both parts URI-component encoded.
pub fn encode_custom_model_value(provider_id: &str, model_name: Option<&str>) -> String {
    let encoded_provider_id = encode_uri_component(provider_id);
    match model_name.filter(|name| !name.is_empty()) {
        None => format!("{CUSTOM_MODEL_VALUE_PREFIX}{encoded_provider_id}"),
        Some(model_name) => format!(
            "{CUSTOM_MODEL_VALUE_PREFIX}{encoded_provider_id}:{}",
            encode_uri_component(model_name)
        ),
    }
}

/// Decodes a custom model value; `None` when `value` lacks the prefix. The legacy form
/// `custom:builtin:<id>:<model>` keeps `builtin:<id>` as the provider id.
pub fn decode_custom_model_value(value: &str) -> Option<DecodedCustomModelValue> {
    let body = value.strip_prefix(CUSTOM_MODEL_VALUE_PREFIX)?;
    let Some(separator_index) = body.find(':') else {
        return Some(DecodedCustomModelValue {
            provider_id: safe_decode_uri_component(body),
            model_name: None,
        });
    };

    let legacy_parts: Vec<&str> = body.split(':').collect();
    if legacy_parts.len() >= 3 && legacy_parts[0] == "builtin" {
        return Some(DecodedCustomModelValue {
            provider_id: format!("{}:{}", legacy_parts[0], legacy_parts[1]),
            model_name: Some(safe_decode_uri_component(&legacy_parts[2..].join(":"))),
        });
    }

    let encoded_provider_id = &body[..separator_index];
    let encoded_model_name = &body[separator_index + 1..];
    Some(DecodedCustomModelValue {
        provider_id: safe_decode_uri_component(encoded_provider_id),
        model_name: Some(safe_decode_uri_component(encoded_model_name)),
    })
}

/// `encodeURIComponent`: every byte of the UTF-8 form except `A-Z a-z 0-9 - _ . ! ~ * ' ( )`
/// becomes `%XX` (upper-case hex).
pub(crate) fn encode_uri_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    out
}

/// `decodeURIComponent`: `None` where JavaScript throws a `URIError`.
fn decode_uri_component(input: &str) -> Option<String> {
    fn hex_byte(bytes: &[u8], at: usize) -> Option<u8> {
        if bytes.get(at) != Some(&b'%') {
            return None;
        }
        let high = char::from(*bytes.get(at + 1)?).to_digit(16)?;
        let low = char::from(*bytes.get(at + 2)?).to_digit(16)?;
        u8::try_from(high * 16 + low).ok()
    }

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut index = 0;
    let mut literal_start = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            index += 1;
            continue;
        }
        out.push_str(&input[literal_start..index]);
        let lead = hex_byte(bytes, index)?;
        let width = match lead {
            0x00..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return None,
        };
        let mut sequence = vec![lead];
        for step in 1..width {
            let continuation = hex_byte(bytes, index + step * 3)?;
            if continuation & 0xc0 != 0x80 {
                return None;
            }
            sequence.push(continuation);
        }
        out.push_str(std::str::from_utf8(&sequence).ok()?);
        index += width * 3;
        literal_start = index;
    }
    out.push_str(&input[literal_start..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(provider_id: &str, model_name: Option<&str>) -> Option<DecodedCustomModelValue> {
        Some(DecodedCustomModelValue {
            provider_id: provider_id.to_owned(),
            model_name: model_name.map(str::to_owned),
        })
    }

    #[test]
    fn encodes_and_decodes() {
        assert_eq!(
            encode_custom_model_value("my prov", None),
            "custom:my%20prov"
        );
        assert_eq!(encode_custom_model_value("p", Some("")), "custom:p");
        assert_eq!(
            encode_custom_model_value("a:b", Some("vendor/model:free")),
            "custom:a%3Ab:vendor%2Fmodel%3Afree"
        );
        assert_eq!(
            encode_custom_model_value("中", Some("(x)!*'~")),
            "custom:%E4%B8%AD:(x)!*'~"
        );
        let cases = [
            (
                "custom:a%3Ab:vendor%2Fmodel%3Afree",
                decoded("a:b", Some("vendor/model:free")),
            ),
            ("custom:my%20prov", decoded("my prov", None)),
            (
                "custom:builtin:zai:glm:4",
                decoded("builtin:zai", Some("glm:4")),
            ),
            ("custom:builtin:zai", decoded("builtin", Some("zai"))),
            ("custom:%E0%A4%A:m", decoded("%E0%A4%A", Some("m"))),
            ("custom:%C0%80:m", decoded("%C0%80", Some("m"))),
            ("custom:%ED%A0%80", decoded("%ED%A0%80", None)),
            ("custom:%F0%9F%98%80", decoded("\u{1f600}", None)),
            ("model", None),
        ];
        for (value, expected) in cases {
            assert_eq!(decode_custom_model_value(value), expected, "{value}");
        }
    }
}
