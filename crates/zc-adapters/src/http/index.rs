//! Port of `apps/zcode-cli/packages/adapters/src/http/index.ts`: the HTTP client port of the
//! adapters ([`NodeHttpClientAdapter`]) over `zc_net`: one request, its body read whole within a
//! size limit, the proxy of the request (settings, `ZCODE_HTTP_PROXY`, and for web fetches the
//! proxy a tool environment captured), an extra CA bundle, the `public` egress policy, and the
//! port's error codes.
//!
//! RECORDED DEVIATION: the original adds the header `x-zcode-trace-id` to a request that has a
//! trace. A request of this program carries nothing that lets a session be followed: the header
//! is not sent, the trace stays in the events and the logs. The refusal of an invalid address names
//! it through `address_for_message`; the error's `url` field holds it as it was given.
//!
//! Differences: node's `fetch` / `http.request` are `zc_net::client::Client::send`; the proxy
//! agent is the client's `ProxyConfig` (the same resolution as `resolveProxyForRequest` /
//! `resolveWebFetchProxyForRequest`, which also fill the egress record); the timeout is the
//! request's total timeout. The public egress check runs before the request only (see
//! `public_egress_policy`). A status outside 200..599 is passed through as `zc_net` reads it.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use zc_contracts::interfaces::http_client_port::{
    HttpClientEgressInfo, HttpClientEgressPolicy, HttpClientErrorCode, HttpClientErrorDetails,
    HttpClientMethod, HttpClientPort, HttpClientPortError, HttpClientRedirectPolicy,
    HttpClientRequest, HttpClientResponse, HttpClientRunOptions, create_http_client_error,
};
use zc_net::client::{Client, ClientOptions, Redirect, Request};
use zc_net::error::NetError;
use zc_net::headers::Headers;
use zc_net::proxy::ProxyConfig;
use zc_net::tls::TlsConfig;
use zc_net::url::{Url, address_for_message};
use zc_rt::CancelToken;
use zc_shared::official_platform_policy::assert_official_platform_accessible;
use zc_shared::runtime_env::EnvRecord;

use crate::http::public_egress_policy::{
    DnsLookup, assert_public_egress_destination, default_public_dns_lookup,
};
use crate::http::response_body::{ResponseLike, read_response_body};
use crate::network::http_config::{
    NetworkProxyOptions, NetworkProxyResolution, NetworkTlsOptions, load_tls_ca_certificates,
    resolve_proxy_for_request, resolve_web_fetch_proxy_for_request,
};

const DEFAULT_TIMEOUT_MS: i64 = 180_000;
const DEFAULT_MAX_RESPONSE_BYTES: i64 = 10 * 1024 * 1024;

/// The settings of the adapter.
#[derive(Clone, Default)]
pub struct NodeHttpClientAdapterOptions {
    /// The environment (`ZCODE_HTTP_PROXY`, `ZCODE_NO_PROXY`, the CA variable, the captured tool
    /// environment).
    pub env: Option<EnvRecord>,
    /// The default timeout.
    pub timeout_ms: Option<i64>,
    /// The default body limit.
    pub max_response_bytes: Option<i64>,
    /// The `network.httpProxy` setting.
    pub proxy_url: Option<String>,
    /// The `network.noProxy` setting.
    pub no_proxy: Option<String>,
    /// An extra CA bundle file.
    pub ca_cert_file: Option<String>,
    /// The resolver of the public egress check.
    pub dns_lookup: Option<DnsLookup>,
    /// Web fetches fall back to the proxy the user's shell had.
    pub captured_user_proxy_env_fallback: bool,
}

/// The HTTP client port over `zc_net`.
pub struct NodeHttpClientAdapter {
    options: NodeHttpClientAdapterOptions,
    tls_ca_certificates: OnceLock<Option<Vec<u8>>>,
    client: OnceLock<Result<Client, String>>,
}

impl NodeHttpClientAdapter {
    /// An adapter with `options`.
    pub fn new(options: NodeHttpClientAdapterOptions) -> NodeHttpClientAdapter {
        NodeHttpClientAdapter {
            options,
            tls_ca_certificates: OnceLock::new(),
            client: OnceLock::new(),
        }
    }

    /// The extra CA bundle, loaded once (a file that cannot be read counts as none).
    fn resolve_tls_ca_certificates(&self) -> Option<&[u8]> {
        self.tls_ca_certificates
            .get_or_init(|| {
                load_tls_ca_certificates(&NetworkTlsOptions {
                    ca_cert_file: self.options.ca_cert_file.clone(),
                    env: self.options.env.clone(),
                })
                .ok()
                .flatten()
            })
            .as_deref()
    }

    /// The client: its proxy policy from the settings and the environment, its trust roots
    /// with the extra bundle.
    fn client(&self) -> Result<&Client, HttpClientPortError> {
        let built = self.client.get_or_init(|| {
            let env: Vec<(String, String)> = self
                .options
                .env
                .as_ref()
                .map(|env| env.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default();
            let proxy = ProxyConfig::resolve(
                self.options.proxy_url.as_deref(),
                self.options.no_proxy.as_deref(),
                env,
                self.options.captured_user_proxy_env_fallback,
            );
            let tls = match self.resolve_tls_ca_certificates() {
                Some(pem) => Some(TlsConfig::new(Some(pem)).map_err(|error| error.to_string())?),
                None => None,
            };
            Ok(Client::new(ClientOptions {
                proxy: Some(proxy),
                tls,
                ..ClientOptions::default()
            }))
        });
        built.as_ref().map_err(|message| {
            create_http_client_error(HttpClientErrorDetails {
                code: HttpClientErrorCode::NetworkError,
                url: None,
                status: None,
                message: message.clone(),
                cause: None,
            })
        })
    }

    fn proxy_for(&self, url: &Url) -> NetworkProxyResolution {
        let options = NetworkProxyOptions {
            env: self.options.env.clone(),
            http_proxy: self.options.proxy_url.clone(),
            no_proxy: self.options.no_proxy.clone(),
        };
        if self.options.captured_user_proxy_env_fallback {
            resolve_web_fetch_proxy_for_request(&url.href(), &options)
        } else {
            resolve_proxy_for_request(&url.href(), &options)
        }
    }
}

/// `createNodeHttpClientAdapter`.
pub fn create_node_http_client_adapter(
    options: NodeHttpClientAdapterOptions,
) -> Arc<dyn HttpClientPort> {
    Arc::new(NodeHttpClientAdapter::new(options))
}

/// `createNodeWebFetchHttpClientAdapter`: the adapter with the captured user proxy fallback.
pub fn create_node_web_fetch_http_client_adapter(
    options: NodeHttpClientAdapterOptions,
) -> Arc<dyn HttpClientPort> {
    Arc::new(NodeHttpClientAdapter::new(NodeHttpClientAdapterOptions {
        captured_user_proxy_env_fallback: true,
        ..options
    }))
}

impl HttpClientPort for NodeHttpClientAdapter {
    fn request(
        &self,
        request: &HttpClientRequest,
        _options: &HttpClientRunOptions,
        cancel: &CancelToken,
    ) -> Result<HttpClientResponse, HttpClientPortError> {
        // The audited build does not contact the official services: refused before any
        // credential or network use.
        assert_official_platform_accessible(&request.url).map_err(|error| {
            create_http_client_error(HttpClientErrorDetails {
                code: HttpClientErrorCode::NetworkError,
                url: Some(request.url.clone()),
                status: None,
                message: error.to_string(),
                cause: None,
            })
        })?;
        let started_at = Instant::now();
        let url = normalize_url(&request.url)?;
        let timeout_ms = request
            .timeout_ms
            .or(self.options.timeout_ms)
            .unwrap_or(DEFAULT_TIMEOUT_MS);
        let max_response_bytes = request
            .max_response_bytes
            .or(self.options.max_response_bytes)
            .unwrap_or(DEFAULT_MAX_RESPONSE_BYTES);
        let proxy = self.proxy_for(&url);
        let tls_ca_certificates = self.resolve_tls_ca_certificates().is_some();
        let egress = build_egress_info(&proxy, tls_ca_certificates);
        let failure =
            |error: NetError| to_http_client_error(error, proxy.proxy_url.is_some(), &url.href());
        if request.egress_policy == Some(HttpClientEgressPolicy::Public) {
            assert_public_egress_proxy_boundary(&url, proxy.proxy_url.as_deref())?;
            let lookup = self
                .options
                .dns_lookup
                .clone()
                .unwrap_or_else(default_public_dns_lookup);
            assert_public_egress_destination(&url, &lookup, cancel)?;
        }
        let client = self.client()?;
        let mut outgoing = Request::new(
            match request.method.unwrap_or(HttpClientMethod::Get) {
                HttpClientMethod::Get => "GET",
                HttpClientMethod::Head => "HEAD",
                HttpClientMethod::Post => "POST",
            },
            url.clone(),
        );
        outgoing.headers = build_headers(request);
        outgoing.body = request.body.clone().unwrap_or_default();
        outgoing.redirect = match request.redirect.unwrap_or(HttpClientRedirectPolicy::Manual) {
            HttpClientRedirectPolicy::Manual => Redirect::Manual,
            HttpClientRedirectPolicy::Follow => Redirect::Follow { max: 20 },
        };
        if timeout_ms > 0 {
            outgoing.total_timeout = Some(Duration::from_millis(timeout_ms as u64));
        }
        let mut response = client.send(outgoing, cancel).map_err(failure)?;
        let response_url = response.url.href();
        let body = read_response_body(
            ResponseLike {
                status: response.status,
                headers: &response.headers,
                body: Some(&mut response.body),
            },
            max_response_bytes,
            cancel,
            &response_url,
        )?;
        Ok(HttpClientResponse {
            url: response_url,
            status: i64::from(response.status),
            status_text: response.status_text.clone(),
            headers: headers_to_record(&response.headers),
            bytes: body.len() as i64,
            body,
            duration_ms: i64::try_from(started_at.elapsed().as_millis()).unwrap_or(i64::MAX),
            egress: Some(egress),
        })
    }
}

fn normalize_url(value: &str) -> Result<Url, HttpClientPortError> {
    let url = Url::parse(value).map_err(|_| {
        create_http_client_error(HttpClientErrorDetails {
            code: HttpClientErrorCode::InvalidUrl,
            url: Some(value.to_string()),
            status: None,
            message: format!("Invalid URL: {}", address_for_message(value)),
            cause: None,
        })
    })?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(create_http_client_error(HttpClientErrorDetails {
            code: HttpClientErrorCode::UnsupportedProtocol,
            url: Some(value.to_string()),
            status: None,
            message: format!(
                "Unsupported URL protocol for HTTP request: {}:",
                url.scheme()
            ),
            cause: None,
        }));
    }
    Ok(url)
}

/// An ordinary proxy resolves the target itself: the local DNS check proves nothing then.
fn assert_public_egress_proxy_boundary(
    url: &Url,
    proxy_url: Option<&str>,
) -> Result<(), HttpClientPortError> {
    if proxy_url.is_none() {
        return Ok(());
    }
    Err(create_http_client_error(HttpClientErrorDetails {
        code: HttpClientErrorCode::EgressBlocked,
        url: Some(url.href()),
        status: None,
        message:
            "HTTP public egress cannot use a proxy because proxy-side DNS resolution cannot be verified"
                .to_string(),
        cause: None,
    }))
}

fn build_egress_info(proxy: &NetworkProxyResolution, custom_ca: bool) -> HttpClientEgressInfo {
    HttpClientEgressInfo {
        custom_ca: Some(custom_ca),
        no_proxy_matched: proxy.no_proxy_matched.then_some(true),
        proxied: proxy.proxy_url.is_some(),
        proxy_host: proxy.proxy_url.as_deref().and_then(safe_proxy_host),
        proxy_source: proxy.proxy_source.clone(),
    }
}

fn safe_proxy_host(proxy_url: &str) -> Option<String> {
    let url = Url::parse(proxy_url).ok()?;
    let host = url.hostname().to_string();
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

/// The request's own headers (the original's trace header is not sent, see the file header).
fn build_headers(request: &HttpClientRequest) -> Headers {
    let mut headers = Headers::new();
    for (name, value) in request.headers.iter().flatten() {
        headers.append(name.as_str(), value.as_str());
    }
    headers
}

/// The response headers as a record of lower-case names (`Headers.forEach` joins repeated names
/// with `, `).
fn headers_to_record(headers: &Headers) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, _) in headers.iter() {
        let lower = name.to_lowercase();
        if out.iter().any(|(existing, _)| *existing == lower) {
            continue;
        }
        if let Some(value) = headers.get_combined(&lower) {
            out.push((lower, value));
        }
    }
    out
}

/// A transport failure as the port's error: timeout, cancellation, else a proxy or network
/// error.
fn to_http_client_error(error: NetError, proxied: bool, url: &str) -> HttpClientPortError {
    let code = match &error {
        NetError::Timeout(_) => HttpClientErrorCode::Timeout,
        NetError::Cancelled(_) => HttpClientErrorCode::Cancelled,
        _ if proxied => HttpClientErrorCode::ProxyError,
        _ => HttpClientErrorCode::NetworkError,
    };
    let message = match code {
        HttpClientErrorCode::Cancelled => "HTTP request was cancelled".to_string(),
        _ => error.to_string(),
    };
    create_http_client_error(HttpClientErrorDetails {
        code,
        url: Some(url.to_string()),
        status: None,
        message,
        cause: Some(Arc::new(error)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn the_refusal_of_an_invalid_address_names_no_password_and_no_query() {
        let error = normalize_url(
            "http://invented-user:invented-password@h.test:port/p?key=invented-query",
        )
        .expect_err("refused");
        let leaks: Vec<&str> = [
            ("invented-user", "the user name"),
            ("invented-password", "the password"),
            ("invented-query", "the content of the query"),
        ]
        .into_iter()
        .filter(|(word, _)| error.message.contains(word))
        .map(|(_, what)| what)
        .collect();
        assert!(leaks.is_empty(), "the text holds {leaks:?}");
        assert!(
            error.message == "Invalid URL: http://h.test:port/p?...",
            "the text does not name the cut address"
        );
    }

    /// A one-shot HTTP/1.1 server on 127.0.0.1 that answers every connection with `reply` and
    /// hands back the request head it read.
    fn serve(
        reply: &'static [u8],
        connections: usize,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let mut heads = Vec::new();
            for _ in 0..connections {
                let (mut stream, _) = listener.accept().unwrap();
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if std::io::Read::read(&mut stream, &mut byte).unwrap_or(0) == 0 {
                        break;
                    }
                    head.push(byte[0]);
                }
                heads.push(String::from_utf8_lossy(&head).into_owned());
                stream.write_all(reply).unwrap();
            }
            heads
        });
        (format!("http://{address}"), handle)
    }

    fn adapter() -> NodeHttpClientAdapter {
        NodeHttpClientAdapter::new(NodeHttpClientAdapterOptions {
            env: Some(EnvRecord::new()),
            ..NodeHttpClientAdapterOptions::default()
        })
    }

    #[test]
    fn a_local_server_answers_through_zc_net() {
        let (base, server) = serve(
            b"HTTP/1.1 302 Found\r\nLocation: /next\r\nX-Two: a\r\nX-Two: b\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi",
            1,
        );
        let response = adapter()
            .request(
                &HttpClientRequest {
                    url: format!("{base}/start"),
                    method: Some(HttpClientMethod::Get),
                    headers: Some(vec![("Accept".to_string(), "text/html".to_string())]),
                    redirect: Some(HttpClientRedirectPolicy::Manual),
                    trace: Some(zc_contracts::tracing::tracer::TraceContext {
                        trace_id: "trace-1".to_string(),
                        query_id: None,
                        span_id: None,
                        parent_span_id: None,
                        parent_id: None,
                        session_id: None,
                        turn_id: None,
                        attributes: None,
                    }),
                    ..HttpClientRequest::default()
                },
                &HttpClientRunOptions::default(),
                &CancelToken::new(),
            )
            .unwrap();
        assert_eq!(response.status, 302);
        assert_eq!(response.status_text, "Found");
        assert_eq!(response.body, b"hi");
        assert_eq!(response.bytes, 2);
        assert!(
            response
                .headers
                .contains(&("location".to_string(), "/next".to_string()))
        );
        assert!(
            response
                .headers
                .contains(&("x-two".to_string(), "a, b".to_string()))
        );
        assert_eq!(
            response.egress.as_ref().map(|egress| egress.proxied),
            Some(false)
        );
        let head = server.join().unwrap().remove(0).to_lowercase();
        assert!(head.starts_with("get /start http/1.1\r\n"), "{head}");
        assert!(head.contains("accept: text/html\r\n"), "{head}");
        assert!(!head.contains("trace"), "{head}");
    }

    #[test]
    fn limits_and_refusals_carry_the_port_codes() {
        let (base, server) = serve(
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789",
            2,
        );
        let request = |max: i64| HttpClientRequest {
            url: format!("{base}/big"),
            max_response_bytes: Some(max),
            ..HttpClientRequest::default()
        };
        let adapter = adapter();
        let declared = adapter
            .request(
                &request(4),
                &HttpClientRunOptions::default(),
                &CancelToken::new(),
            )
            .unwrap_err();
        assert_eq!(declared.code, HttpClientErrorCode::TooLarge);
        assert_eq!(
            declared.message,
            "HTTP response is too large: content-length=10, max=4"
        );
        let fine = adapter
            .request(
                &request(10),
                &HttpClientRunOptions::default(),
                &CancelToken::new(),
            )
            .unwrap();
        assert_eq!(fine.body, b"0123456789");
        server.join().unwrap();
        let invalid = adapter
            .request(
                &HttpClientRequest {
                    url: "not a url".to_string(),
                    ..HttpClientRequest::default()
                },
                &HttpClientRunOptions::default(),
                &CancelToken::new(),
            )
            .unwrap_err();
        assert_eq!(
            (invalid.code, invalid.message.as_str()),
            (HttpClientErrorCode::InvalidUrl, "Invalid URL: not a url")
        );
        let ftp = adapter
            .request(
                &HttpClientRequest {
                    url: "ftp://example.com/".to_string(),
                    ..HttpClientRequest::default()
                },
                &HttpClientRunOptions::default(),
                &CancelToken::new(),
            )
            .unwrap_err();
        assert_eq!(
            ftp.message,
            "Unsupported URL protocol for HTTP request: ftp:"
        );
        // Nothing listens on this port: a network error.
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let refused = adapter
            .request(
                &HttpClientRequest {
                    url: format!("http://{closed}/"),
                    ..HttpClientRequest::default()
                },
                &HttpClientRunOptions::default(),
                &CancelToken::new(),
            )
            .unwrap_err();
        assert_eq!(refused.code, HttpClientErrorCode::NetworkError);
        let public = adapter
            .request(
                &HttpClientRequest {
                    url: format!("{base}/x"),
                    egress_policy: Some(HttpClientEgressPolicy::Public),
                    ..HttpClientRequest::default()
                },
                &HttpClientRunOptions::default(),
                &CancelToken::new(),
            )
            .unwrap_err();
        assert_eq!(public.code, HttpClientErrorCode::EgressBlocked);
    }
}
