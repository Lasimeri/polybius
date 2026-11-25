//! Port of `packages/shared/src/networkCapture.ts`: the diagnostic capture of outgoing network
//! requests (control, records, batches) and the redaction of captured URLs.
//!
//! Differences from the TypeScript:
//! - `NetworkCaptureBridge` (promise methods) is a trait with blocking methods returning
//!   `Result<_, SharedError>`.
//! - URLs are parsed by `zc_net::url::Url`, which lowercases and punycodes host names but does not
//!   apply the UTS 46 mapping table (no NFC, no full-width folding); a host that needs that mapping
//!   prints differently from Node.

use serde::{Deserialize, Serialize};
use zc_net::url::Url;
use zc_schema::{Schema, array, enum_, number, object, string};

use super::errors::SharedError;

/// The most records a capture keeps.
pub const NETWORK_CAPTURE_LIMIT: usize = 1_000;

/// Starts (with an id) or stops (`null`) a capture.
pub fn network_capture_control_schema() -> Schema {
    object([("captureId", string().min(1).max(100).nullable())]).strict()
}

/// One captured request.
pub fn network_request_record_schema() -> Schema {
    object([
        ("timestamp", number().int().nonnegative()),
        (
            "processType",
            enum_(&["main", "host", "renderer", "cli"]),
        ),
        ("pid", number().int().nonnegative()),
        ("method", string().min(1).max(32)),
        ("url", string().max(2_048)),
    ])
    .strict()
}

/// A batch of captured requests.
pub fn network_capture_batch_schema() -> Schema {
    object([
        ("captureId", string().min(1).max(100)),
        ("records", array(network_request_record_schema()).max(100)),
        ("dropped", number().int().nonnegative()),
    ])
    .strict()
}

/// The type of [`network_capture_control_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkCaptureControl {
    /// The capture to start, `null` to stop.
    pub capture_id: Option<String>,
}

/// The process that sent a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetworkProcessType {
    /// `"main"`
    Main,
    /// `"host"`
    Host,
    /// `"renderer"`
    Renderer,
    /// `"cli"`
    Cli,
}

/// The type inferred from [`network_request_record_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkRequestRecord {
    /// When the request was sent (ms since the epoch).
    pub timestamp: u64,
    /// The sending process.
    pub process_type: NetworkProcessType,
    /// Its process id.
    pub pid: u64,
    /// The HTTP method.
    pub method: String,
    /// The redacted URL.
    pub url: String,
}

/// The type inferred from [`network_capture_batch_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkCaptureBatch {
    /// The capture.
    pub capture_id: String,
    /// The records (at most 100).
    pub records: Vec<NetworkRequestRecord>,
    /// Records dropped before this batch.
    pub dropped: u64,
}

/// A captured record with its sequence id (`NetworkRequestRecord & { id: number }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkCaptureSnapshotRecord {
    /// When the request was sent.
    pub timestamp: u64,
    /// The sending process.
    pub process_type: NetworkProcessType,
    /// Its process id.
    pub pid: u64,
    /// The HTTP method.
    pub method: String,
    /// The redacted URL.
    pub url: String,
    /// The sequence id.
    pub id: u64,
}

/// The current state of a capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkCaptureSnapshot {
    /// The capture.
    pub capture_id: String,
    /// The records.
    pub records: Vec<NetworkCaptureSnapshotRecord>,
    /// Records dropped.
    pub dropped: u64,
}

/// The renderer bridge of the capture.
pub trait NetworkCaptureBridge: Send + Sync {
    /// The current snapshot.
    fn get_snapshot(&self) -> Result<NetworkCaptureSnapshot, SharedError>;
    /// Clears the records.
    fn clear(&self) -> Result<(), SharedError>;
}

/// Keeps no credentials, fragment or query values; the path and the query keys stay so the
/// request can be recognised. `None` for anything that is not an http, https, ws or wss URL.
pub fn sanitize_network_capture_url(value: &str) -> Option<String> {
    let mut url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https" | "ws" | "wss") {
        return None;
    }
    url.set_credentials("", "");
    url.set_fragment(None);
    let pairs = url.query_pairs();
    if !pairs.is_empty() {
        // `searchParams.set(key, "[redacted]")` for each distinct key: the first occurrence keeps
        // its place with the new value, later occurrences go away.
        let mut redacted: Vec<(String, String)> = Vec::new();
        for (key, _) in pairs {
            if !redacted.iter().any(|(existing, _)| *existing == key) {
                redacted.push((key, "[redacted]".to_owned()));
            }
        }
        url.set_query_pairs(&redacted);
    }
    Some(zc_json::utf16::slice(&url.href(), 0, 2_048))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Values printed by the original under `./x js lanes/o1/pin3.ts`.
    #[test]
    fn redacts_like_the_original() {
        let cases = [
            (
                "https://user:pw@example.com/a/b?token=abc&x=1&token=def#frag",
                Some("https://example.com/a/b?token=%5Bredacted%5D&x=%5Bredacted%5D"),
            ),
            (
                "wss://h.example/ws?a=1",
                Some("wss://h.example/ws?a=%5Bredacted%5D"),
            ),
            ("ftp://example.com/x", None),
            ("not a url", None),
            ("http://example.com/?", Some("http://example.com/?")),
            (
                "http://example.com/p?q=%20a+b&q",
                Some("http://example.com/p?q=%5Bredacted%5D"),
            ),
            (
                "https://例子.com/路径?键=值",
                Some("https://xn--fsqu00a.com/%E8%B7%AF%E5%BE%84?%E9%94%AE=%5Bredacted%5D"),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(
                sanitize_network_capture_url(input).as_deref(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn batches_round_trip() {
        let value = json!({
            "captureId": "c",
            "records": [{"timestamp": 1, "processType": "renderer", "pid": 2, "method": "GET",
                         "url": "https://example.com/"}],
            "dropped": 0
        });
        let parsed = network_capture_batch_schema().parse(&value).expect("valid");
        let typed: NetworkCaptureBatch = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            network_capture_control_schema()
                .safe_parse(&json!({"captureId": null}))
                .success
        );
        assert!(
            !network_capture_control_schema()
                .safe_parse(&json!({"captureId": ""}))
                .success
        );
    }
}
