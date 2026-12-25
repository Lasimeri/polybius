//! Port of `apps/zcode-cli/packages/adapters/src/network/proxy-fetch.ts`: a `fetch` that honours
//! the network settings (proxy, `NO_PROXY`, extra CA bundle) for `http` / `https` requests and
//! falls back to the direct fetch otherwise.
//!
//! Differences from the TypeScript:
//! - `typeof fetch` is [`NetworkFetch`], a blocking closure over `zc_net::fetch` requests;
//!   `signal` is the cancel token. The direct fetch default is `zc_net::fetch::fetch` on a
//!   default client.
//! - `http.request` with a `ProxyAgent` / `https.Agent({ ca })` is a `zc_net` client with
//!   `ProxyConfig::from_settings(proxyUrl)` and `TlsConfig::new(ca)`, one client per proxy URL.
//!   `zc_net` reads every status as is (no Node callback can throw), so the
//!   `readIncomingResponse` step is the transport's; the status check of `toWebResponse` still
//!   applies ([`UnsupportedHttpStatusError`]).
//! - With a proxy or a CA file a redirect is handed back and not followed, as `http.request`
//!   does; straight, `fetch` follows it (record lanes/t23/proxy_fetch_redirect_probe.out, 11
//!   rows, node; 24.14.0 is not measured). This function is the model's fetch behind a proxy as
//!   well (`model/model_execution.rs`), so the same holds there.
//! - RECORDED DEVIATION (row "https, proxy answers 407"): a refused CONNECT is an answer with the
//!   proxy's status and an empty body in the original. A `zc_net` `FetchResponse` cannot be
//!   built outside its crate, so it is [`NetworkFetchError::TunnelRefused`] here; the MCP
//!   transports turn it back into that answer, the model's fetch reports a failed request.
//! - The texts of a refused connection, of a reset one, of a proxy that closes and of a server
//!   that hangs up are node's ([`NetworkFetchError::Node`]); node names the address it dialled,
//!   the port the host as configured, which differs for a host name (read, not probed). Other
//!   failures keep the network crate's text.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, OnceLock};

use zc_net::client::{Client, ClientOptions};
use zc_net::error::{NetError, Phase};
use zc_net::fetch::{FetchRequest, FetchResponse};
use zc_net::proxy::ProxyConfig;
use zc_net::tls::TlsConfig;
use zc_net::url::Url;
use zc_rt::CancelToken;
use zc_shared::runtime_env::EnvRecord;

use super::http_config::{
    NetworkProxyOptions, NetworkTlsOptions, load_tls_ca_certificates,
    resolve_proxy_url_for_request, resolve_tls_ca_cert_file,
};
use super::incoming_response::{UnsupportedHttpStatusError, is_web_response_status};

/// A failure of a [`NetworkFetch`].
#[derive(Debug)]
pub enum NetworkFetchError {
    /// The transport failed (cancellation included).
    Net(NetError),
    /// The response status cannot be returned as a `Response`.
    UnsupportedStatus(UnsupportedHttpStatusError),
    /// The CA bundle could not be read (`readFileSync` threw).
    CaCertificates(String),
    /// The proxy refused the tunnel with this status. The original hands it back as the answer
    /// to the request, with an empty body (see the header).
    TunnelRefused { status: u16, status_text: String },
    /// A failure of `http.request`, in node's words.
    Node(String),
}

impl std::fmt::Display for NetworkFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetworkFetchError::Net(error) => error.fmt(f),
            NetworkFetchError::UnsupportedStatus(error) => error.fmt(f),
            NetworkFetchError::CaCertificates(message) | NetworkFetchError::Node(message) => {
                f.write_str(message)
            }
            NetworkFetchError::TunnelRefused {
                status,
                status_text,
            } => write!(f, "HTTP status {status} {status_text}"),
        }
    }
}

impl std::error::Error for NetworkFetchError {}

impl From<NetError> for NetworkFetchError {
    fn from(error: NetError) -> Self {
        NetworkFetchError::Net(error)
    }
}

/// `typeof globalThis.fetch`.
pub type NetworkFetch = Arc<
    dyn Fn(FetchRequest, &CancelToken) -> Result<FetchResponse, NetworkFetchError> + Send + Sync,
>;

/// The options of [`create_network_proxy_fetch`].
#[derive(Clone, Default)]
pub struct NetworkProxyFetchOptions {
    pub ca_cert_file: Option<String>,
    pub env: Option<EnvRecord>,
    pub fetch: Option<NetworkFetch>,
    pub http_proxy: Option<String>,
    pub no_proxy: Option<String>,
}

/// The proxy goes through [`zc_net::url::address_for_message`]: a user name and a password can
/// stand in it.
impl std::fmt::Debug for NetworkProxyFetchOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let http_proxy = self
            .http_proxy
            .as_deref()
            .map(zc_net::url::address_for_message);
        f.debug_struct("NetworkProxyFetchOptions")
            .field("ca_cert_file", &self.ca_cert_file)
            .field("http_proxy", &http_proxy)
            .field("no_proxy", &self.no_proxy)
            .finish_non_exhaustive()
    }
}

fn direct_fetch() -> NetworkFetch {
    let client = Arc::new(Client::new(ClientOptions::default()));
    Arc::new(move |request, cancel| Ok(zc_net::fetch::fetch(&client, request, cancel)?))
}

/// A fetch that applies the network policy; the direct fetch when there is no policy.
pub fn create_network_proxy_fetch(options: NetworkProxyFetchOptions) -> NetworkFetch {
    let direct = options.fetch.clone().unwrap_or_else(direct_fetch);
    if !has_network_fetch_policy(&options) {
        return direct;
    }

    let proxy_options = NetworkProxyOptions {
        env: options.env.clone(),
        http_proxy: options.http_proxy.clone(),
        no_proxy: options.no_proxy.clone(),
    };
    let tls_options = NetworkTlsOptions {
        ca_cert_file: options.ca_cert_file.clone(),
        env: options.env.clone(),
    };
    let tls_ca_certificates: Arc<OnceLock<Result<Option<Vec<u8>>, String>>> =
        Arc::new(OnceLock::new());
    let clients: Arc<Mutex<HashMap<Option<String>, Arc<Client>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    Arc::new(move |request: FetchRequest, cancel: &CancelToken| {
        let Some(request_url) = Url::parse(&request.url).ok().filter(Url::is_http) else {
            return direct(request, cancel);
        };

        let proxy_url = resolve_proxy_url_for_request(&request_url.href(), &proxy_options);
        let ca_cert_file = resolve_tls_ca_cert_file(&tls_options);
        if proxy_url.is_none() && ca_cert_file.is_none() {
            return direct(request, cancel);
        }

        let ca = if ca_cert_file.is_some() {
            tls_ca_certificates
                .get_or_init(|| {
                    // node's text for a file that is not there; any other failure keeps Rust's.
                    load_tls_ca_certificates(&tls_options).map_err(|error| match &ca_cert_file {
                        Some(file) if error.kind() == std::io::ErrorKind::NotFound => {
                            format!("ENOENT: no such file or directory, open '{file}'")
                        }
                        _ => error.to_string(),
                    })
                })
                .clone()
                .map_err(NetworkFetchError::CaCertificates)?
        } else {
            None
        };
        let client = {
            let mut clients = clients
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match clients.get(&proxy_url) {
                Some(client) => client.clone(),
                None => {
                    let client = Arc::new(Client::new(ClientOptions {
                        proxy: Some(ProxyConfig::from_settings(proxy_url.as_deref(), None)),
                        tls: Some(TlsConfig::new(ca.as_deref())?),
                        ..ClientOptions::default()
                    }));
                    clients.insert(proxy_url.clone(), client.clone());
                    client
                }
            }
        };
        fetch_with_agent(&client, request, cancel)
    })
}

fn has_network_fetch_policy(options: &NetworkProxyFetchOptions) -> bool {
    options
        .ca_cert_file
        .as_ref()
        .is_some_and(|file| !file.is_empty())
        || options.env.is_some()
        || options
            .http_proxy
            .as_ref()
            .is_some_and(|proxy| !proxy.is_empty())
        || options
            .no_proxy
            .as_ref()
            .is_some_and(|no_proxy| !no_proxy.is_empty())
}

fn fetch_with_agent(
    client: &Client,
    request: FetchRequest,
    cancel: &CancelToken,
) -> Result<FetchResponse, NetworkFetchError> {
    // `http.request` follows no redirect, whatever the request asks for.
    let request = request.redirect(zc_net::fetch::RedirectMode::Manual);
    let response = zc_net::fetch::fetch(client, request, cancel).map_err(agent_error)?;
    // An unrepresentable status fails only this request.
    if !is_web_response_status(response.status) {
        return Err(NetworkFetchError::UnsupportedStatus(
            UnsupportedHttpStatusError {
                status: response.status,
            },
        ));
    }
    Ok(response)
}

/// The failures that the rows hold, as `http.request` and `https-proxy-agent` name them; every
/// other one stays the network crate's.
fn agent_error(error: NetError) -> NetworkFetchError {
    let code = error.code();
    let ended = match &error {
        NetError::Io(io) => agent_end(io.kind(), error.met()),
        _ => None,
    };
    if let Some(text) = ended {
        return NetworkFetchError::Node(text);
    }
    match error {
        NetError::Status {
            status,
            status_text,
        } => NetworkFetchError::TunnelRefused {
            status,
            status_text,
        },
        NetError::Connect { target, .. } => {
            NetworkFetchError::Node(format!("connect {code} {target}"))
        }
        other => NetworkFetchError::Net(other),
    }
}

/// How the agent names a connection that ended, by the kind of the error and by where it was met
/// (`NetError::met`); rows: lanes/t23/mcp_reset_node_probe.out, node; 24.14.0 is not measured.
/// A reset is "read ECONNRESET" wherever a read met it. One that a later write met has no mark and
/// no row, and keeps the network crate's text. The port can hear a reset at once at its read and
/// not at its write, by timing.
fn agent_end(kind: ErrorKind, met: Option<(Phase, &str)>) -> Option<String> {
    let text = match (kind, met) {
        (ErrorKind::ConnectionReset, Some((Phase::Request, peer))) => {
            return Some(format!("connect ECONNRESET {peer}"));
        }
        (ErrorKind::ConnectionReset, Some(_)) => "read ECONNRESET",
        (ErrorKind::UnexpectedEof, Some((Phase::Connect, _))) => {
            "Proxy connection ended before receiving CONNECT response"
        }
        (ErrorKind::UnexpectedEof, _) => "socket hang up",
        _ => return None,
    };
    Some(text.to_string())
}

/// What no listener without `unsafe` can play: the texts by hand.
#[cfg(test)]
mod end_tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn a_reset_at_once_behind_a_proxy_is_told_as_in_the_rows() {
        let ours = agent_end(
            ErrorKind::ConnectionReset,
            Some((Phase::Request, "127.0.0.1:PROXY")),
        );
        let ours = ours.expect("a text");
        let mut seen = 0;
        for line in include_str!("../../../../lanes/t23/mcp_reset_node_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case");
            if row["mode"] != "reset at once" || !case.ends_with("proxy") {
                continue;
            }
            seen += 1;
            let theirs = row["ends"][0]["message"].as_str().expect("a text");
            let theirs = theirs.strip_prefix("SSE error: ").unwrap_or(theirs);
            assert_eq!(ours, theirs, "{case} {}", row["type"]);
        }
        assert_eq!(seen, 4);
    }

    #[test]
    fn a_reset_without_a_mark_keeps_the_network_crates_text() {
        assert_eq!(agent_end(ErrorKind::ConnectionReset, None), None);
        let bare = NetError::Io(ErrorKind::ConnectionReset.into());
        let text = bare.to_string();
        assert_eq!(agent_error(bare).to_string(), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use zc_net::fetch::{FetchBody, RedirectMode};

    /// The original's own function called directly (lanes/t23/proxy_fetch_redirect_probe.mjs,
    /// node; 24.14.0 is not measured).
    const DIRECT_ROWS: &str = include_str!("../../../../lanes/t23/proxy_fetch_redirect_probe.out");

    /// Reads one request and answers it as the servers of the probe do: the status is the path,
    /// a CONNECT is refused, or closed when it carries a user. Gives the request line.
    fn answer(stream: &mut TcpStream) -> Option<String> {
        stream.set_nonblocking(false).ok()?;
        let limit = Some(Duration::from_millis(500));
        stream.set_read_timeout(limit).ok()?;
        let mut text = String::new();
        let mut buffer = [0u8; 4096];
        loop {
            let length = stream.read(&mut buffer).ok().filter(|length| *length > 0)?;
            text.push_str(&String::from_utf8_lossy(&buffer[..length]));
            // The one body of the rows is the letter x.
            let whole = if text.starts_with("POST") {
                "\r\n\r\nx"
            } else {
                "\r\n\r\n"
            };
            if text.ends_with(whole) {
                break;
            }
        }
        let line = text.lines().next()?.to_string();
        if line.starts_with("CONNECT") {
            if !text.to_ascii_lowercase().contains("proxy-authorization:") {
                let refusal = "HTTP/1.1 407 Refused\r\nContent-Length: 0\r\n\
                               Connection: close\r\n\r\n";
                let _ = stream.write_all(refusal.as_bytes());
            }
            return Some(line);
        }
        let status = line.split(' ').nth(1)?.rsplit('/').next()?.to_string();
        let (reason, location) = match status.as_str() {
            "302" => ("Found", "Location: /200\r\n"),
            "303" => ("See Other", "Location: /200\r\n"),
            "307" => ("Temporary Redirect", "Location: /200\r\n"),
            _ => ("OK", ""),
        };
        let body = format!("body of {status}");
        let whole = format!(
            "HTTP/1.1 {status} {reason}\r\n{location}Content-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(whole.as_bytes());
        Some(line)
    }

    #[test]
    fn a_redirect_and_a_refusal_come_back_as_from_the_original() {
        let mut differing = Vec::new();
        for line in DIRECT_ROWS.lines() {
            let [target, proxy, gone] = ["TARGET", "PROXY", "GONE"].map(|at| {
                let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
                listener.set_nonblocking(true).expect("nonblocking");
                let port = listener.local_addr().expect("an address").port();
                (at, listener, port)
            });
            let mut line = line.to_string();
            for (at, _, port) in [&target, &proxy, &gone] {
                line = line.replace(&format!("127.0.0.1:{at}"), &format!("127.0.0.1:{port}"));
            }
            drop(gone);
            let row: Value = serde_json::from_str(&line).expect("a row");
            let done = Arc::new(AtomicBool::new(false));
            let server = {
                let done = done.clone();
                zc_rt::registry::spawn("proxy-fetch-rows", move || {
                    let mut seen = Vec::new();
                    let limit = Instant::now() + Duration::from_secs(10);
                    while !done.load(Ordering::SeqCst) && Instant::now() < limit {
                        for (at, listener, _) in [&target, &proxy] {
                            if let Ok((mut stream, _)) = listener.accept()
                                && let Some(line) = answer(&mut stream)
                            {
                                seen.push(json!({"at": at, "line": line}));
                            }
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    seen
                })
            };
            let text = |value: &Value| value.as_str().map(str::to_string);
            let mut request = FetchRequest::new(
                row["init"]["method"].as_str().expect("a method"),
                row["url"].as_str().expect("an address"),
            );
            request.body = text(&row["init"]["body"]).map(FetchBody::Text);
            request.redirect = RedirectMode::Follow;
            request.timeout = Some(Duration::from_secs(5));
            let fetch = create_network_proxy_fetch(NetworkProxyFetchOptions {
                env: Some(serde_json::from_value(row["env"].clone()).expect("an environment")),
                ..Default::default()
            });
            let result = match fetch(request, &CancelToken::new()) {
                Ok(response) => json!({
                    "status": response.status,
                    "statusText": response.status_text.clone(),
                    "location": response.headers.get("location"),
                    "redirected": response.redirected,
                    "body": response.text().expect("a body"),
                }),
                Err(NetworkFetchError::TunnelRefused {
                    status,
                    status_text,
                }) => json!({
                    "status": status, "statusText": status_text, "location": null,
                    "redirected": false, "body": ""
                }),
                Err(error) => json!({"message": error.to_string()}),
            };
            done.store(true, Ordering::SeqCst);
            let seen = server.join().expect("the listeners end");
            let case = &row["case"];
            if Value::from(seen.clone()) != row["requests"] {
                differing.push(format!("{case}: {} requests", seen.len()));
            }
            let expected = &row["result"];
            let equal = if expected["message"].is_string() {
                result["message"] == expected["message"]
            } else {
                &result == expected
            };
            if !equal {
                differing.push(format!("{case}: {result}"));
            }
        }
        assert!(differing.is_empty(), "differing:\n{}", differing.join("\n"));
    }

    #[test]
    fn without_a_policy_the_direct_fetch_is_returned() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let seen = calls.clone();
        let direct: NetworkFetch = Arc::new(move |request, _cancel| {
            seen.lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request.url.clone());
            Err(NetworkFetchError::Net(NetError::Protocol(
                "stub transport".into(),
            )))
        });
        let fetch = create_network_proxy_fetch(NetworkProxyFetchOptions {
            fetch: Some(direct.clone()),
            ..Default::default()
        });
        assert!(Arc::ptr_eq(&fetch, &direct));
        // With a policy, non-http URLs and requests without proxy or CA still go direct.
        let fetch = create_network_proxy_fetch(NetworkProxyFetchOptions {
            fetch: Some(direct),
            env: Some(EnvRecord::new()),
            no_proxy: Some("example.com".into()),
            ..Default::default()
        });
        let cancel = CancelToken::new();
        assert!(fetch(FetchRequest::get("https://example.com/"), &cancel).is_err());
        assert_eq!(
            calls.lock().unwrap_or_else(|p| p.into_inner()).as_slice(),
            ["https://example.com/"]
        );
    }

    /// No original has these texts: a failure names the case, never the invented secret.
    #[test]
    fn the_debug_text_of_the_options_holds_no_proxy_credential() {
        let text = |proxy: Option<&str>| {
            let options = NetworkProxyFetchOptions {
                ca_cert_file: Some("/ca.pem".into()),
                env: Some(EnvRecord::new()),
                fetch: None,
                http_proxy: proxy.map(str::to_string),
                no_proxy: Some("example.com".into()),
            };
            format!("{options:?}")
        };
        let whole = |proxy: &str| {
            format!(
                "NetworkProxyFetchOptions {{ ca_cert_file: Some(\"/ca.pem\"), \
                 http_proxy: {proxy}, no_proxy: Some(\"example.com\"), .. }}"
            )
        };
        let cases = [
            (
                "a user name and a password",
                Some("http://invented-user:invented-password@127.0.0.1:8080"),
                "Some(\"http://127.0.0.1:8080\")",
            ),
            (
                "the same without a scheme",
                Some("invented-user:invented-password@127.0.0.1:8080"),
                "Some(\"...\")",
            ),
            (
                "a query",
                Some("http://127.0.0.1:8080/?key=invented-key"),
                "Some(\"http://127.0.0.1:8080/?...\")",
            ),
            (
                "an address without a credential",
                Some("http://127.0.0.1:8080"),
                "Some(\"http://127.0.0.1:8080\")",
            ),
            (
                "a text that is no address",
                Some("no address"),
                "Some(\"no address\")",
            ),
            ("no proxy", None, "None"),
        ];
        let failed: Vec<&str> = cases
            .iter()
            .filter(|(_, proxy, printed)| text(*proxy) != whole(printed))
            .map(|(case, _, _)| *case)
            .collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}
