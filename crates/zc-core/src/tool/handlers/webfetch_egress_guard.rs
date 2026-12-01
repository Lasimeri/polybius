//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-egress-guard.ts`: before each
//! request, WebFetch refuses a local host name or a private or local IP literal (no DNS
//! resolution of ordinary names).
//!
//! The address classes are those of ipaddr.js 1.9.1 (the version the original resolves; its
//! `SpecialRanges` printed by lanes/t3/webfetch_probe.ts): an address is public when `range()` is
//! `unicast`, with the original's extra exclusions (198.18.0.0/15 and five special-use IPv6
//! networks). An IPv4-mapped or DNS64 (64:ff9b::/96) IPv6 address is judged by its IPv4 part.
//! Host names reach the guard as the WHATWG URL serializes them (IPv4 dotted, IPv6 in brackets).

use std::net::{Ipv4Addr, Ipv6Addr};

use serde_json::Value;
use zc_net::url::Url;

use crate::tool::handlers::webfetch_errors::{WebFetchErrorCode, fields, web_fetch_error};
use crate::tool::types::ToolError;

/// IPv4 networks that are not `unicast` in ipaddr.js 1.9.1, plus the benchmark network.
const NON_PUBLIC_IPV4: [(u32, u32); 15] = [
    (0x0000_0000, 8),  // unspecified 0.0.0.0/8
    (0xffff_ffff, 32), // broadcast
    (0xe000_0000, 4),  // multicast 224.0.0.0/4
    (0xa9fe_0000, 16), // linkLocal 169.254.0.0/16
    (0x7f00_0000, 8),  // loopback 127.0.0.0/8
    (0x6440_0000, 10), // carrierGradeNat 100.64.0.0/10
    (0x0a00_0000, 8),  // private 10.0.0.0/8
    (0xac10_0000, 12), // private 172.16.0.0/12
    (0xc0a8_0000, 16), // private 192.168.0.0/16
    (0xc000_0000, 24), // reserved 192.0.0.0/24
    (0xc000_0200, 24), // reserved 192.0.2.0/24
    (0xc058_6300, 24), // reserved 192.88.99.0/24
    (0xc633_6400, 24), // reserved 198.51.100.0/24
    (0xcb00_7100, 24), // reserved 203.0.113.0/24
    (0xf000_0000, 4),  // reserved 240.0.0.0/4
];
/// `IPV4_BENCHMARK_NETWORK`.
const IPV4_BENCHMARK_NETWORK: (u32, u32) = (0xc612_0000, 15);

/// IPv6 networks that are not `unicast` in ipaddr.js 1.9.1 (IPv4-mapped addresses are unwrapped
/// before), then `SPECIAL_USE_IPV6_NETWORKS`.
const NON_PUBLIC_IPV6: [(u128, u32); 15] = [
    (0, 128),                                         // unspecified ::/128
    (0xfe80 << 112, 10),                              // linkLocal fe80::/10
    (0xff00 << 112, 8),                               // multicast ff00::/8
    (1, 128),                                         // loopback ::1/128
    (0xfc00 << 112, 7),                               // uniqueLocal fc00::/7
    (0xffff << 32, 96),                               // ipv4Mapped ::ffff:0:0/96
    (0xffff << 48, 96),                               // rfc6145 ::ffff:0:0:0/96
    ((0x64 << 112) | (0xff9b << 96), 96),             // rfc6052 64:ff9b::/96
    (0x2002 << 112, 16),                              // 6to4 2002::/16
    (0x2001 << 112, 32),                              // teredo 2001::/32
    ((0x2001 << 112) | (0x0db8 << 96), 32),           // reserved 2001:db8::/32
    ((0x64 << 112) | (0xff9b << 96) | (1 << 80), 48), // 64:ff9b:1::/48
    (0x0100 << 112, 64),                              // 100::/64
    ((0x2001 << 112) | (0x2 << 96), 48),              // 2001:2::/48
    ((0x2001 << 112) | (0x10 << 96), 28),             // 2001:10::/28
];
/// 2001:20::/28, the last of `SPECIAL_USE_IPV6_NETWORKS`.
const ORCHID2: (u128, u32) = ((0x2001 << 112) | (0x20 << 96), 28);

/// Refuses a URL whose host is local or a non-public IP literal.
pub fn assert_web_fetch_literal_egress(url: &Url) -> Result<(), ToolError> {
    let hostname = normalize_hostname(url.hostname());
    if is_local_hostname(&hostname) {
        return Err(web_fetch_error(
            WebFetchErrorCode::EgressBlocked,
            "WebFetch cannot access private or local hostnames",
            fields(&[
                ("hostname", Value::from(hostname.as_str())),
                ("url", Value::from(url.href())),
            ]),
            None,
        ));
    }
    if !is_ip_literal(&hostname) || is_public_ip_address(&hostname) {
        return Ok(());
    }
    Err(web_fetch_error(
        WebFetchErrorCode::EgressBlocked,
        "WebFetch cannot access private or local IP addresses",
        fields(&[
            ("address", Value::from(hostname.as_str())),
            ("hostname", Value::from(hostname.as_str())),
            ("url", Value::from(url.href())),
        ]),
        None,
    ))
}

/// Whether `hostname` is an IP literal (with or without brackets).
pub fn is_web_fetch_ip_literal(hostname: &str) -> bool {
    is_ip_literal(&normalize_hostname(hostname))
}

/// Lower case, trimmed, without brackets and without one trailing dot.
fn normalize_hostname(hostname: &str) -> String {
    let trimmed = hostname
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase();
    let without_brackets =
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 1 {
            trimmed[1..trimmed.len() - 1].to_string()
        } else {
            trimmed
        };
    without_brackets
        .strip_suffix('.')
        .map_or(without_brackets.clone(), str::to_string)
}

fn is_ip_literal(hostname: &str) -> bool {
    hostname.parse::<Ipv4Addr>().is_ok() || hostname.parse::<Ipv6Addr>().is_ok()
}

fn is_local_hostname(hostname: &str) -> bool {
    hostname == "localhost" || hostname.ends_with(".localhost")
}

fn is_public_ip_address(address: &str) -> bool {
    if let Ok(v4) = address.parse::<Ipv4Addr>() {
        return is_public_ipv4(u32::from(v4));
    }
    let Ok(v6) = address.parse::<Ipv6Addr>() else {
        return false;
    };
    match unwrap_ipv6_carrier_address(v6) {
        Some(v4) => is_public_ipv4(v4),
        None => is_public_ipv6(u128::from(v6)),
    }
}

/// The IPv4 address an IPv4-mapped or DNS64 well-known-prefix address carries.
fn unwrap_ipv6_carrier_address(address: Ipv6Addr) -> Option<u32> {
    let value = u128::from(address);
    let carried = (value & 0xffff_ffff) as u32;
    if value >> 32 == 0xffff {
        return Some(carried);
    }
    if value >> 32 == (0x0064_ff9b_u128 << 64) {
        return Some(carried);
    }
    None
}

fn in_v4(address: u32, (network, bits): (u32, u32)) -> bool {
    let mask = if bits == 0 {
        0
    } else {
        u32::MAX << (32 - bits)
    };
    address & mask == network & mask
}

fn in_v6(address: u128, (network, bits): (u128, u32)) -> bool {
    let mask = if bits == 0 {
        0
    } else {
        u128::MAX << (128 - bits)
    };
    address & mask == network & mask
}

fn is_public_ipv4(address: u32) -> bool {
    !in_v4(address, IPV4_BENCHMARK_NETWORK)
        && !NON_PUBLIC_IPV4.iter().any(|range| in_v4(address, *range))
}

fn is_public_ipv6(address: u128) -> bool {
    !in_v6(address, ORCHID2) && !NON_PUBLIC_IPV6.iter().any(|range| in_v6(address, *range))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::webfetch_errors::web_fetch_error_code;

    /// The guard's answers the original printed (lanes/t3/webfetch_probe.ts, `egress` lines):
    /// `None` for an allowed host, else the message.
    #[test]
    fn the_guard_answers_as_the_original() {
        let ip = Some("WebFetch cannot access private or local IP addresses");
        let host = Some("WebFetch cannot access private or local hostnames");
        let cases = [
            ("127.0.0.1", ip),
            ("10.1.2.3", ip),
            ("172.16.0.1", ip),
            ("192.168.1.1", ip),
            ("169.254.169.254", ip),
            ("100.64.0.1", ip),
            ("198.18.0.1", ip),
            ("198.20.0.1", None),
            ("0.0.0.0", ip),
            ("255.255.255.255", ip),
            ("224.0.0.1", ip),
            ("192.0.2.1", ip),
            ("8.8.8.8", None),
            ("1.1.1.1", None),
            ("[::1]", ip),
            ("[::ffff:127.0.0.1]", ip),
            ("[::ffff:8.8.8.8]", None),
            ("[64:ff9b::a00:1]", ip),
            ("[64:ff9b::808:808]", None),
            ("[fe80::1]", ip),
            ("[fc00::1]", ip),
            ("[2001:db8::1]", ip),
            ("[2606:4700::1111]", None),
            ("[64:ff9b:1::1]", ip),
            ("[2001:10::1]", ip),
            ("localhost", host),
            ("x.localhost", host),
            ("example.com", None),
            ("[2002::1]", ip),
            ("[2001::1]", ip),
            ("[2001:3::1]", None),
            ("[2001:30::1]", None),
            ("[2001:4:112::1]", None),
            ("[2620:4f:8000::1]", None),
            ("[::]", ip),
            ("[ff02::1]", ip),
            ("[::ffff:0:102:304]", ip),
            ("[64:ff9b::7f00:1]", ip),
            ("[100::1]", ip),
            ("[2001:2::1]", ip),
            ("[2001:1::1]", None),
            ("192.88.99.1", ip),
            ("192.175.48.1", None),
            ("192.52.193.1", None),
            ("240.0.0.1", ip),
            ("192.0.0.1", ip),
            ("203.0.113.5", ip),
            ("198.51.100.7", ip),
            ("100.127.255.255", ip),
            ("100.128.0.0", None),
        ];
        for (host, expected) in cases {
            let url = Url::parse(&format!("https://{host}/")).unwrap();
            let answer = assert_web_fetch_literal_egress(&url);
            assert_eq!(
                answer.as_ref().err().map(|error| error.message.as_str()),
                expected,
                "{host}"
            );
            if let Err(error) = answer {
                assert_eq!(
                    web_fetch_error_code(&error),
                    Some("webfetch_egress_blocked")
                );
            }
        }
    }
}
