//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-debug-redaction.ts` (78 lines): the
//! redaction of a model IO debug record before it is written (sanitized request and response
//! headers, image and video data replaced by a short marker).

use serde_json::{Map, Value, json};

use super::runner_network_headers::sanitize_model_network_headers;

/// `sanitizeModelIODebugRecord`.
pub fn sanitize_model_io_debug_record(record: &Map<String, Value>) -> Map<String, Value> {
    let request = sanitize_model_io_section_headers(as_record(record.get("request")));
    let response = sanitize_model_io_section_headers(as_record(record.get("response")));
    let mut merged = record.clone();
    if let Some(request) = request {
        merged.insert("request".into(), Value::Object(request));
    }
    if let Some(response) = response {
        merged.insert("response".into(), Value::Object(response));
    }
    match redact_model_io_image_and_video_data(&Value::Object(merged)) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn sanitize_model_io_section_headers(
    section: Option<&Map<String, Value>>,
) -> Option<Map<String, Value>> {
    let section = section?;
    let Some(headers) = section.get("headers") else {
        return Some(section.clone());
    };
    let mut next = section.clone();
    next.insert(
        "headers".into(),
        Value::Object(sanitize_model_network_headers(Some(headers))),
    );
    Some(next)
}

fn as_record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// The internal dataUrl, the AI SDK image/file parts and the provider wire use different media
/// keys; redacting at each caller would miss image/video shapes, so the model IO write boundary
/// handles them recursively in one place.
fn redact_model_io_image_and_video_data(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(redact_model_io_image_and_video_data)
                .collect(),
        ),
        Value::Object(record) => {
            let type_ = record.get("type").and_then(Value::as_str);
            let raw_data_media_type = if type_ == Some("base64") {
                record.get("media_type").and_then(Value::as_str)
            } else if type_ == Some("file") || type_ == Some("image") {
                record.get("mediaType").and_then(Value::as_str)
            } else {
                None
            };
            let raw_data_key = if type_ == Some("image") {
                "image"
            } else {
                "data"
            };
            let is_raw_image_or_video = is_image_or_video_mime_type(raw_data_media_type);
            let mut result = Map::new();
            for (key, child) in record {
                if let Value::String(text) = child {
                    let data_url_mime_type = read_data_url_mime_type(text);
                    let length = zc_json::utf16::len(text);
                    if is_image_or_video_mime_type(Some(data_url_mime_type)) {
                        result.insert(
                            key.clone(),
                            json!(format!(
                                "[{key} omitted from model-io: {data_url_mime_type}, {length} chars]"
                            )),
                        );
                        continue;
                    }
                    if key == raw_data_key && is_raw_image_or_video {
                        let media_type = raw_data_media_type.unwrap_or_default();
                        result.insert(
                            key.clone(),
                            json!(format!(
                                "[{key} omitted from model-io: {media_type}, {length} chars]"
                            )),
                        );
                        continue;
                    }
                }
                result.insert(key.clone(), redact_model_io_image_and_video_data(child));
            }
            Value::Object(result)
        }
        other => other.clone(),
    }
}

/// `/^data:([^;,]+)[;,]/`, else `"unknown"`.
fn read_data_url_mime_type(data_url: &str) -> &str {
    let Some(rest) = data_url.strip_prefix("data:") else {
        return "unknown";
    };
    match rest.find([';', ',']) {
        Some(end) if end > 0 => &rest[..end],
        _ => "unknown",
    }
}

fn is_image_or_video_mime_type(mime_type: Option<&str>) -> bool {
    // MIME types are case-insensitive; a direct comparison would let a non-canonical case slip
    // past the log redaction.
    let Some(mime_type) = mime_type else {
        return false;
    };
    let normalized = mime_type.trim().to_lowercase();
    normalized.starts_with("image/") || normalized.starts_with("video/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_headers_and_media() {
        let record = json!({
            "request": {
                "headers": { "authorization": "Bearer probe-dummy-key", "x-a": "1" },
                "messages": [
                    { "type": "image", "image": "data:IMAGE/png;base64,AAAA", "mediaType": "image/png" },
                    { "type": "file", "data": "AAAA", "mediaType": " Video/mp4" },
                    { "type": "base64", "data": "AAAA", "media_type": "text/plain" },
                ],
            },
            "type": "model_io",
        });
        let out = sanitize_model_io_debug_record(record.as_object().expect("an object"));
        let text = zc_json::stringify::to_string(&Value::Object(out));
        assert!(!text.contains("probe-dummy-key"), "{text}");
        assert!(
            text.contains("[image omitted from model-io: IMAGE/png, 26 chars]"),
            "{text}"
        );
        assert!(
            text.contains("[data omitted from model-io:  Video/mp4, 4 chars]"),
            "{text}"
        );
        assert!(text.contains(r#""media_type":"text/plain""#), "{text}");
    }
}
