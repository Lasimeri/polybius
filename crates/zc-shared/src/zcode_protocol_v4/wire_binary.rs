//! Port of `packages/shared/src/zcode-protocol-v4/wire-binary.ts`: the binary pure functions of
//! the V4 wire, shared by Node and the browser. A small module of its own, so the codec file does
//! not carry schema, fragment state machine and encoding details at once.

use std::sync::OnceLock;

use zc_regex::JsRegex;
use zc_schema::{Schema, string};

fn base64_regex() -> JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            JsRegex::new(
                r"^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$",
                "u",
            )
            .expect("the base64 pattern is a valid regular expression")
        })
        .clone()
}

/// Canonical padded base64, at least one quantum long.
pub fn topic_wire_base64_schema() -> Schema {
    string().min(4).regex(base64_regex())
}

/// The CRC-32 (IEEE) of `bytes` as eight lower-case hex digits.
pub fn crc32_wire_bytes(bytes: &[u8]) -> String {
    format!("{:08x}", zc_libs::codec::crc32(bytes))
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard padded base64 of `bytes`.
pub fn encode_wire_bytes_base64(bytes: &[u8]) -> String {
    let mut result = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        result.push(char::from(BASE64_ALPHABET[usize::from(a >> 2)]));
        result.push(char::from(
            BASE64_ALPHABET[usize::from(((a & 0x03) << 4) | (b >> 4))],
        ));
        result.push(if chunk.len() > 1 {
            char::from(BASE64_ALPHABET[usize::from(((b & 0x0f) << 2) | (c >> 6))])
        } else {
            '='
        });
        result.push(if chunk.len() > 2 {
            char::from(BASE64_ALPHABET[usize::from(c & 0x3f)])
        } else {
            '='
        });
    }
    result
}

/// Decodes canonical padded base64; `None` when the text fails [`topic_wire_base64_schema`].
pub fn decode_wire_base64(value: &str) -> Option<Vec<u8>> {
    if !topic_wire_base64_schema()
        .safe_parse(&serde_json::Value::String(value.to_owned()))
        .success
    {
        return None;
    }
    let padding = if value.ends_with("==") {
        2
    } else if value.ends_with('=') {
        1
    } else {
        0
    };
    let bytes = value.as_bytes();
    let output_len = bytes.len() / 4 * 3 - padding;
    let mut output = Vec::with_capacity(output_len);
    let index_of = |byte: u8| BASE64_ALPHABET.iter().position(|&symbol| symbol == byte);
    for quad in bytes.chunks(4) {
        let a = index_of(quad[0])?;
        let b = index_of(quad[1])?;
        let c = if quad[2] == b'=' {
            0
        } else {
            index_of(quad[2])?
        };
        let d = if quad[3] == b'=' {
            0
        } else {
            index_of(quad[3])?
        };
        let combined = (a << 18) | (b << 12) | (c << 6) | d;
        for byte in [combined >> 16, (combined >> 8) & 0xff, combined & 0xff] {
            if output.len() < output_len {
                output.push(u8::try_from(byte).expect("a masked base64 byte fits in u8"));
            }
        }
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_reference_vectors() {
        assert_eq!(crc32_wire_bytes(b""), "00000000");
        assert_eq!(crc32_wire_bytes(b"123456789"), "cbf43926");
        assert_eq!(crc32_wire_bytes(&[1, 2, 3]), "55bc801d");
    }

    #[test]
    fn base64_round_trips() {
        let cases: [(&[u8], &str); 5] = [
            (&[1, 2, 3], "AQID"),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foobar", "Zm9vYmFy"),
            (&[0xff, 0xfe, 0xfd, 0xfc], "//79/A=="),
        ];
        for (bytes, text) in cases {
            assert_eq!(encode_wire_bytes_base64(bytes), text);
            assert_eq!(decode_wire_base64(text).as_deref(), Some(bytes));
        }
        assert_eq!(encode_wire_bytes_base64(&[]), "");
    }

    #[test]
    fn rejects_non_canonical_text() {
        let cases = ["", "Zg=", "Zg", "Zm9v YmFy", "Zm9v-_==", "Zg==Zg=="];
        for text in cases {
            assert_eq!(decode_wire_base64(text), None, "{text}");
        }
    }
}
