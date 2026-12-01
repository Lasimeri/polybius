//! Port of `apps/zcode-cli/packages/adapters/src/http/public-egress-policy.ts`: a request with
//! the `public` egress policy may only reach public addresses: local names are refused, the name
//! is resolved and every address must be public.
//!
//! Differences: the DNS lookup is a function returning the addresses (`dns.promises.lookup` with
//! `all: true, verbatim: true`); the default resolves through the system resolver
//! (`std::net::ToSocketAddrs`). `createPublicEgressLookup` (the same check installed as the
//! socket's `lookup` hook, so that the connection uses the checked addresses) is not ported:
//! `zc_net` resolves names itself and has no lookup hook, so the check runs before the request
//! only, and a resolver that answers differently between the check and the connection is not
//! caught.

use std::net::ToSocketAddrs;
use std::sync::Arc;

use zc_contracts::interfaces::http_client_port::{
    HttpClientErrorCode, HttpClientErrorDetails, HttpClientPortError, create_http_client_error,
};
use zc_contracts::network::public_egress_ip::{
    IpAddressVersion, get_ip_address_version, get_public_egress_ip_block_reason,
    normalize_ip_address_literal,
};
use zc_net::url::Url;
use zc_rt::CancelToken;

/// One resolved address (`{ address, family }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsLookupAddress {
    /// The address text.
    pub address: String,
    /// 4 or 6.
    pub family: u8,
}

/// Resolves a host name to all its addresses.
pub type DnsLookup = Arc<dyn Fn(&str) -> Result<Vec<DnsLookupAddress>, String> + Send + Sync>;

/// The system resolver.
pub fn default_public_dns_lookup() -> DnsLookup {
    Arc::new(|hostname: &str| {
        let addresses = (hostname, 0)
            .to_socket_addrs()
            .map_err(|error| error.to_string())?;
        Ok(addresses
            .map(|address| DnsLookupAddress {
                address: address.ip().to_string(),
                family: if address.is_ipv4() { 4 } else { 6 },
            })
            .collect())
    })
}

/// Refuses `url` unless its host is a public name or address.
pub fn assert_public_egress_destination(
    url: &Url,
    dns_lookup: &DnsLookup,
    cancel: &CancelToken,
) -> Result<(), HttpClientPortError> {
    resolve_public_egress_addresses(url, url.hostname(), dns_lookup, cancel).map(|_| ())
}

/// The public addresses of `hostname_value`, or the refusal.
pub fn resolve_public_egress_addresses(
    url: &Url,
    hostname_value: &str,
    dns_lookup: &DnsLookup,
    cancel: &CancelToken,
) -> Result<Vec<DnsLookupAddress>, HttpClientPortError> {
    let hostname = normalize_ip_address_literal(hostname_value);
    if hostname.is_empty() {
        return Err(egress_blocked(
            url,
            "HTTP public egress requires a hostname",
        ));
    }
    if let Some(reason) = get_blocked_hostname_reason(&hostname) {
        return Err(egress_blocked(url, &reason));
    }
    let addresses = match get_ip_address_version(&hostname) {
        IpAddressVersion::None => lookup_dns_addresses(&hostname, dns_lookup, cancel)?,
        IpAddressVersion::V4 => vec![DnsLookupAddress {
            address: hostname.clone(),
            family: 4,
        }],
        IpAddressVersion::V6 => vec![DnsLookupAddress {
            address: hostname.clone(),
            family: 6,
        }],
    };
    if addresses.is_empty() {
        return Err(egress_blocked(
            url,
            &format!("HTTP public egress DNS lookup returned no addresses for {hostname}"),
        ));
    }
    if addresses
        .iter()
        .any(|address| get_public_egress_ip_block_reason(&address.address).is_some())
    {
        return Err(egress_blocked(
            url,
            &format!(
                "HTTP public egress blocked {hostname} because it resolved to a non-public address"
            ),
        ));
    }
    Ok(addresses)
}

fn get_blocked_hostname_reason(hostname: &str) -> Option<String> {
    if hostname == "localhost" || hostname.ends_with(".localhost") || hostname.ends_with(".local") {
        return Some(format!(
            "HTTP public egress blocked local hostname {hostname}"
        ));
    }
    if get_ip_address_version(hostname) == IpAddressVersion::None && hostname.split('.').count() < 2
    {
        return Some("HTTP public egress requires a public hostname".to_string());
    }
    None
}

fn lookup_dns_addresses(
    hostname: &str,
    dns_lookup: &DnsLookup,
    cancel: &CancelToken,
) -> Result<Vec<DnsLookupAddress>, HttpClientPortError> {
    if cancel.is_cancelled() {
        return Err(cancelled());
    }
    let addresses = dns_lookup(hostname).map_err(|message| {
        create_http_client_error(HttpClientErrorDetails {
            code: HttpClientErrorCode::NetworkError,
            url: None,
            status: None,
            message,
            cause: None,
        })
    })?;
    if cancel.is_cancelled() {
        return Err(cancelled());
    }
    Ok(addresses)
}

fn cancelled() -> HttpClientPortError {
    create_http_client_error(HttpClientErrorDetails {
        code: HttpClientErrorCode::Cancelled,
        url: None,
        status: None,
        message: "HTTP request was cancelled".to_string(),
        cause: None,
    })
}

fn egress_blocked(url: &Url, message: &str) -> HttpClientPortError {
    create_http_client_error(HttpClientErrorDetails {
        code: HttpClientErrorCode::EgressBlocked,
        url: Some(url.href()),
        status: None,
        message: message.to_string(),
        cause: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(addresses: &'static [&'static str]) -> DnsLookup {
        Arc::new(move |_hostname: &str| {
            Ok(addresses
                .iter()
                .map(|address| DnsLookupAddress {
                    address: address.to_string(),
                    family: if address.contains(':') { 6 } else { 4 },
                })
                .collect())
        })
    }

    /// The answers the original printed for the same scripted lookups
    /// (lanes/t3/webfetch_probe.ts, `public egress` lines).
    #[test]
    fn only_public_destinations_pass() {
        let url = |text: &str| Url::parse(text).unwrap();
        let cancel = CancelToken::new();
        let check = |text: &str, addresses: &'static [&'static str]| {
            assert_public_egress_destination(&url(text), &lookup(addresses), &cancel)
                .err()
                .map(|error| error.message)
        };
        assert_eq!(check("https://example.com/", &["93.184.215.14"]), None);
        assert_eq!(
            check("https://example.com/", &["10.0.0.1"]),
            Some(
                "HTTP public egress blocked example.com because it resolved to a non-public address"
                    .to_string()
            )
        );
        assert_eq!(
            check("https://example.com/", &[]),
            Some("HTTP public egress DNS lookup returned no addresses for example.com".to_string())
        );
        assert_eq!(
            check("http://localhost/", &["127.0.0.1"]),
            Some("HTTP public egress blocked local hostname localhost".to_string())
        );
        assert_eq!(
            check("http://intranet/", &["8.8.8.8"]),
            Some("HTTP public egress requires a public hostname".to_string())
        );
        assert_eq!(
            check("http://127.0.0.1/", &[]),
            Some(
                "HTTP public egress blocked 127.0.0.1 because it resolved to a non-public address"
                    .to_string()
            )
        );
        assert_eq!(check("http://8.8.8.8/", &[]), None);
    }
}
