//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-data-url.ts`: the media
//! type of a data URL header, the byte length of a base64 payload and a strict base64 check.
//!
//! Lengths and character codes are UTF-16 units, as in JavaScript.

use zc_json::number::is_js_whitespace;
use zc_json::utf16;

/// The parsed header of [`parse_data_url_header`] (`{ mediaType }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataUrlHeader {
    /// The media type, lower case.
    pub media_type: String,
}

/// `parseDataUrlHeader`: the media type before the first `;` of a `data:` URL that has a comma;
/// `None` when the scheme or the comma is missing or the media type is empty.
pub fn parse_data_url_header(data_url: &str) -> Option<DataUrlHeader> {
    let comma_index = data_url.find(',');
    let has_scheme = data_url
        .get(.."data:".len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
    let comma_index = match comma_index {
        Some(index) if has_scheme => index,
        _ => return None,
    };
    let header = &data_url["data:".len()..comma_index];
    let media_type = header
        .split(';')
        .next()
        .unwrap_or_default()
        .trim_matches(is_js_whitespace);
    if media_type.is_empty() {
        None
    } else {
        Some(DataUrlHeader {
            media_type: media_type.to_lowercase(),
        })
    }
}

/// `base64PayloadByteLength`: the decoded byte count of a base64 payload without decoding it.
/// The trailing padding is not content, so media exactly at a limit is not over-counted by one
/// or two bytes.
pub fn base64_payload_byte_length(payload: &str) -> i64 {
    let padding_bytes = if payload.ends_with("==") {
        2
    } else if payload.ends_with('=') {
        1
    } else {
        0
    };
    let length = i64::try_from(utf16::len(payload)).unwrap_or(i64::MAX);
    (length * 3) / 4 - padding_bytes
}

/// `isStrictBase64Payload`: a length that is a multiple of four, only standard base64
/// characters, and at most two `=` at the end.
pub fn is_strict_base64_payload(payload: &str) -> bool {
    let units: Vec<u16> = utf16::code_units(payload).collect();
    if units.is_empty() {
        return true;
    }
    if !units.len().is_multiple_of(4) {
        return false;
    }
    let padding_bytes = if payload.ends_with("==") {
        2
    } else if payload.ends_with('=') {
        1
    } else {
        0
    };
    let content_length = units.len() - padding_bytes;
    for &code in &units[..content_length] {
        let valid = (65..=90).contains(&code)
            || (97..=122).contains(&code)
            || (48..=57).contains(&code)
            || code == 43
            || code == 47;
        if !valid {
            return false;
        }
    }
    units[content_length..].iter().all(|&code| code == 61)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch1_probe.ts.

    #[test]
    fn headers() {
        let media = |value: &str| parse_data_url_header(value).map(|header| header.media_type);
        assert_eq!(
            media("data:Image/PNG;base64,xx").as_deref(),
            Some("image/png")
        );
        assert_eq!(media("DATA:text/plain,hi").as_deref(), Some("text/plain"));
        assert_eq!(media("data:,x"), None);
        assert_eq!(media("nodata"), None);
        assert_eq!(media("data:;base64,x"), None);
        assert_eq!(
            media("data: Text/HTML ;charset=utf-8,x").as_deref(),
            Some("text/html")
        );
        assert_eq!(media("data:image/png"), None);
    }

    #[test]
    fn payload_lengths() {
        let cases = [
            ("aGk=", 2),
            ("aGVsbG8=", 5),
            ("", 0),
            ("abc", 2),
            ("aGVsbG8hIQ==", 7),
        ];
        for (payload, expected) in cases {
            assert_eq!(base64_payload_byte_length(payload), expected, "{payload}");
        }
    }

    #[test]
    fn strict_payloads() {
        let cases = [
            ("", true),
            ("aGk=", true),
            ("aGk", false),
            ("a=Gk", false),
            ("aG=k", false),
            ("====", false),
            ("ab+/", true),
            ("ab-_", false),
            ("aGVsbG8hIQ==", true),
            ("aGVs bG8=", false),
        ];
        for (payload, expected) in cases {
            assert_eq!(is_strict_base64_payload(payload), expected, "{payload}");
        }
    }
}
