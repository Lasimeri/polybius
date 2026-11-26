//! Port of `packages/provider-node/src/zcode-builtin-download.ts`: the download boundary of the
//! ZCode Built-in release shared by app and CLI (client configuration, then the CDN file).
//!
//! Differences from the TypeScript:
//! - The injected `request` is a blocking closure that receives the request (URL and the fixed
//!   `GET` / no credentials / no redirects policy) and the cancel token, and returns the status
//!   and a body reader; the 20 s total budget is a deadline on the `Clock` the caller passes,
//!   combined with the caller's token (`AbortSignal.any`).
//! - `new URL` and `searchParams.set` are `zc_net::url::Url`; `TextDecoder` is a lossy UTF-8
//!   decode that drops a leading byte order mark, as `TextDecoder("utf-8")` does.

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use zc_net::url::Url;
use zc_provider::config::schema_validation::ProviderConfigError;
use zc_rt::{CancelToken, Clock};
use zc_schema::{Schema, literal, loose_object, string};
use zc_shared::official_platform_policy::{OfficialServiceKey, is_official_service_enabled};

use crate::provider_config_file_codec::ProviderNodeError;
use crate::zcode_builtin_release::{ZCodeBuiltinRelease, decode_zcode_builtin_release};

const TOTAL_BUDGET_MS: u64 = 20_000;
const BODY_LIMIT_BYTES: usize = 10_000_000;

fn client_config_schema() -> Schema {
    loose_object([
        ("code", literal(0)),
        (
            "data",
            loose_object([(
                "configs",
                loose_object([(
                    "builtin_provider_config_json",
                    string()
                        .url()
                        .refine(
                            |value| {
                                value
                                    .as_str()
                                    .and_then(|text| Url::parse(text).ok())
                                    .is_some_and(|url| {
                                        url.scheme() == "https"
                                            && url.username().is_empty()
                                            && url.password().is_empty()
                                    })
                            },
                            None,
                        )
                        .optional(),
                )]),
            )]),
        ),
    ])
}

/// One request of the download (`method: "GET"`, `credentials: "omit"`, `redirect: "error"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeBuiltinDownloadRequest {
    /// The URL (with its query).
    pub url: String,
}

/// The response of one request.
pub struct ZCodeBuiltinDownloadResponse {
    /// The HTTP status.
    pub status: u16,
    /// The body.
    pub body: Option<Box<dyn Read + Send>>,
}

/// Sends one request.
pub type ZCodeBuiltinRequest = Arc<
    dyn Fn(
            &ZCodeBuiltinDownloadRequest,
            &CancelToken,
        ) -> Result<ZCodeBuiltinDownloadResponse, ProviderNodeError>
        + Send
        + Sync,
>;

/// The options of [`download_zcode_builtin_release`].
#[derive(Clone)]
pub struct ZCodeBuiltinDownloadOptions {
    /// The origin of the ZCode control plane.
    pub endpoint_origin: String,
    /// The app version.
    pub app_version: String,
    /// The client platform.
    pub platform: String,
    /// Sends one request.
    pub request: ZCodeBuiltinRequest,
    /// The clock of the total budget.
    pub clock: Arc<dyn Clock>,
}

/// A failure inside the download boundary whose message is safe to report.
struct DownloadBoundaryError(String);

enum Failure {
    Boundary(DownloadBoundaryError),
    Other(ProviderNodeError),
}

impl From<DownloadBoundaryError> for Failure {
    fn from(error: DownloadBoundaryError) -> Self {
        Failure::Boundary(error)
    }
}

impl From<ProviderNodeError> for Failure {
    fn from(error: ProviderNodeError) -> Self {
        Failure::Other(error)
    }
}

/// The app/CLI download boundary. The total budget covers both request bodies and does not rely
/// on the response header timeout of an API client.
pub fn download_zcode_builtin_release(
    options: &ZCodeBuiltinDownloadOptions,
    cancel: &CancelToken,
) -> Result<Option<ZCodeBuiltinRelease>, ProviderNodeError> {
    // The audit edition does not connect to official services: short-circuit before reading
    // credentials or sending a request.
    if !is_official_service_enabled(OfficialServiceKey::ClientConfig) {
        return Ok(None);
    }
    let (deadline, _timer) = CancelToken::new().with_deadline(
        options.clock.as_ref(),
        Duration::from_millis(TOTAL_BUDGET_MS),
    );
    let signal = CancelToken::any(&[deadline.clone(), cancel.clone()]);
    let mut stage = "client-config";
    let outcome = (|| -> Result<Option<ZCodeBuiltinRelease>, Failure> {
        let mut url = Url::parse(&options.endpoint_origin)
            .and_then(|origin| origin.join("/api/v1/client/configs"))
            .map_err(|_| ProviderNodeError::failed("Invalid URL"))?;
        let mut pairs = url.query_pairs();
        set_search_param(&mut pairs, "app_version", &options.app_version);
        set_search_param(&mut pairs, "platform", &options.platform);
        url.set_query_pairs(&pairs);
        let payload = client_config_schema()
            .parse(&read_json(options, &url.href(), &signal)?)
            .map_err(ProviderNodeError::from)?;
        let download_url = payload
            .get("data")
            .and_then(|data| data.get("configs"))
            .and_then(|configs| configs.get("builtin_provider_config_json"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let Some(download_url) = download_url else {
            return Ok(None);
        };
        stage = "cdn";
        let cdn_url =
            Url::parse(&download_url).map_err(|_| ProviderNodeError::failed("Invalid URL"))?;
        Ok(Some(decode_zcode_builtin_release(&read_json(
            options,
            &cdn_url.href(),
            &signal,
        )?)?))
    })();
    match outcome {
        Ok(release) => Ok(release),
        Err(failure) => {
            // A URL with its query, a response body or schema input (possibly holding
            // credentials) must never reach the logs of the caller.
            let reason = if signal.is_cancelled() {
                if deadline.is_cancelled() {
                    "timeout".to_string()
                } else {
                    "cancelled".to_string()
                }
            } else {
                match failure {
                    Failure::Boundary(DownloadBoundaryError(message)) => message,
                    Failure::Other(ProviderNodeError::Config(ProviderConfigError::Schema(
                        error,
                    ))) => {
                        let first = error.issues.first();
                        let path = first
                            .map(|issue| issue.path_string())
                            .filter(|path| !path.is_empty());
                        format!(
                            "invalid schema at {} ({})",
                            path.as_deref().unwrap_or("root"),
                            first.map_or("undefined", |issue| issue.code.as_str())
                        )
                    }
                    Failure::Other(_) => "invalid response".to_string(),
                }
            };
            Err(ProviderNodeError::failed(format!(
                "ZCode Built-in {stage}: {reason}"
            )))
        }
    }
}

/// `url.searchParams.set(name, value)`.
fn set_search_param(pairs: &mut Vec<(String, String)>, name: &str, value: &str) {
    let mut found = false;
    pairs.retain_mut(|(key, current)| {
        if key != name {
            return true;
        }
        if found {
            return false;
        }
        found = true;
        *current = value.to_string();
        true
    });
    if !found {
        pairs.push((name.to_string(), value.to_string()));
    }
}

fn read_json(
    options: &ZCodeBuiltinDownloadOptions,
    url: &str,
    signal: &CancelToken,
) -> Result<Value, Failure> {
    signal.check().map_err(ProviderNodeError::from)?;
    // Every request gets fresh options and never inherits the control plane authorization; a
    // redirect is never followed, so the download cannot become an arbitrary new origin.
    let response = (options.request)(
        &ZCodeBuiltinDownloadRequest {
            url: url.to_string(),
        },
        signal,
    )?;
    signal.check().map_err(ProviderNodeError::from)?;
    if !(200..=299).contains(&response.status) {
        return Err(DownloadBoundaryError(format!("HTTP {}", response.status)).into());
    }
    let Some(mut reader) = response.body else {
        return Err(DownloadBoundaryError("empty body".to_string()).into());
    };
    let mut bytes: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        signal.check().map_err(ProviderNodeError::from)?;
        let read = reader.read(&mut chunk).map_err(ProviderNodeError::from)?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
        if bytes.len() > BODY_LIMIT_BYTES {
            return Err(DownloadBoundaryError("body limit exceeded".to_string()).into());
        }
    }
    signal.check().map_err(ProviderNodeError::from)?;
    let text =
        String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned();
    Ok(serde_json::from_str(&text).map_err(ProviderNodeError::from)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_cdn_url_must_be_https_without_credentials() {
        let schema = client_config_schema();
        let payload = |url: &str| json!({"code": 0, "data": {"configs": {"builtin_provider_config_json": url}}});
        assert!(
            schema
                .safe_parse(&payload("https://cdn.example/zcode-builtin.json"))
                .success
        );
        assert!(
            !schema
                .safe_parse(&payload("http://cdn.example/zcode-builtin.json"))
                .success
        );
        assert!(
            !schema
                .safe_parse(&payload("https://user:pw@cdn.example/x.json"))
                .success
        );
        assert!(
            schema
                .safe_parse(&json!({"code": 0, "data": {"configs": {}}}))
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!({"code": 1, "data": {"configs": {}}}))
                .success
        );
    }

    #[test]
    fn search_params_replace_the_first_and_drop_the_rest() {
        let mut pairs = vec![
            ("a".to_string(), "1".to_string()),
            ("platform".to_string(), "x".to_string()),
            ("platform".to_string(), "y".to_string()),
        ];
        set_search_param(&mut pairs, "platform", "linux-x86_64");
        set_search_param(&mut pairs, "app_version", "1.0");
        assert_eq!(
            pairs,
            [
                ("a".to_string(), "1".to_string()),
                ("platform".to_string(), "linux-x86_64".to_string()),
                ("app_version".to_string(), "1.0".to_string()),
            ]
        );
    }

    #[test]
    fn the_default_switches_send_no_request() {
        // The client configuration service is off by default (createDefaultOfficialServiceSwitches).
        let options = ZCodeBuiltinDownloadOptions {
            endpoint_origin: "https://api.example".to_string(),
            app_version: "1.0.0".to_string(),
            platform: "linux-x86_64".to_string(),
            request: Arc::new(|_: &ZCodeBuiltinDownloadRequest, _: &CancelToken| {
                Err(ProviderNodeError::failed("no request may be sent"))
            }),
            clock: Arc::new(zc_rt::FakeClock::new(0)),
        };
        assert_eq!(
            download_zcode_builtin_release(&options, &CancelToken::new())
                .expect("nothing is downloaded"),
            None
        );
    }
}
