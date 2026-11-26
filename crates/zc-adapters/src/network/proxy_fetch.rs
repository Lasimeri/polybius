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

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use zc_net::client::{Client, ClientOptions};
use zc_net::error::NetError;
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
}

impl std::fmt::Display for NetworkFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetworkFetchError::Net(error) => error.fmt(f),
            NetworkFetchError::UnsupportedStatus(error) => error.fmt(f),
            NetworkFetchError::CaCertificates(message) => f.write_str(message),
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

impl std::fmt::Debug for NetworkProxyFetchOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkProxyFetchOptions")
            .field("ca_cert_file", &self.ca_cert_file)
            .field("http_proxy", &self.http_proxy)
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
                    load_tls_ca_certificates(&tls_options).map_err(|error| error.to_string())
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
    let response = zc_net::fetch::fetch(client, request, cancel)?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
