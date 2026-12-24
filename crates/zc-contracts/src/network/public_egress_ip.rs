//! Port of `apps/zcode-cli/packages/contracts/src/network/public-egress-ip.ts`: the classifier
//! that refuses non-public IP addresses as egress targets.
//!
//! Differences from the TypeScript:
//! - `isIP` of `node:net` is reproduced with the regular expressions Node builds in
//!   `lib/internal/net.js` (strict dotted decimal without leading zeros; IPv6 with an optional
//!   embedded IPv4 tail and an optional `%zone`).
//! - `BlockList` is reproduced with Node's subnet rules (`src/node_sockaddr.cc`): an address of
//!   the other family matches only through the IPv4-mapped form `::ffff:a.b.c.d`, and the zone
//!   of an IPv6 address is ignored, as libuv drops it when it parses the address. The shipped CLI
//!   runs under Node (`#!/usr/bin/env node`); Bun's `BlockList` differs on zoned addresses
//!   (`fe80::1%eth0` is not matched there), Node's behaviour is the one kept here.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::OnceLock;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zc_regex::js_regex::JsRegex;

/// `0 | 4 | 6`: what `isIP` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IpAddressVersion {
    /// `0`: not an IP address.
    None,
    /// `4`
    V4,
    /// `6`
    V6,
}

impl IpAddressVersion {
    /// The number of the version on the wire.
    pub fn as_u8(self) -> u8 {
        match self {
            IpAddressVersion::None => 0,
            IpAddressVersion::V4 => 4,
            IpAddressVersion::V6 => 6,
        }
    }

    /// The version for a wire number, `None` for any other number.
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(IpAddressVersion::None),
            4 => Some(IpAddressVersion::V4),
            6 => Some(IpAddressVersion::V6),
            _ => None,
        }
    }
}

impl Serialize for IpAddressVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(self.as_u8())
    }
}

impl<'de> Deserialize<'de> for IpAddressVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u8::deserialize(deserializer)?;
        IpAddressVersion::from_u8(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid IP address version {value}")))
    }
}

/// Why an address is refused, with the version `isIP` gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicEgressIpBlockReason {
    pub reason: String,
    pub version: IpAddressVersion,
}

/// `"ipv4" | "ipv6"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IpFamily {
    Ipv4,
    Ipv6,
}

struct BlockedIpRange {
    address: &'static str,
    family: IpFamily,
    prefix: u32,
    reason: &'static str,
}

const BLOCKED_IP_RANGES: [BlockedIpRange; 16] = [
    range("0.0.0.0", IpFamily::Ipv4, 8, "unspecified IPv4 address"),
    range("10.0.0.0", IpFamily::Ipv4, 8, "private IPv4 address"),
    range("127.0.0.0", IpFamily::Ipv4, 8, "loopback IPv4 address"),
    range(
        "100.64.0.0",
        IpFamily::Ipv4,
        10,
        "carrier-grade NAT IPv4 address",
    ),
    range("169.254.0.0", IpFamily::Ipv4, 16, "link-local IPv4 address"),
    range("172.16.0.0", IpFamily::Ipv4, 12, "private IPv4 address"),
    range("192.168.0.0", IpFamily::Ipv4, 16, "private IPv4 address"),
    range(
        "192.0.0.0",
        IpFamily::Ipv4,
        24,
        "IETF protocol assignment IPv4 address",
    ),
    range("198.18.0.0", IpFamily::Ipv4, 15, "benchmark IPv4 address"),
    range("224.0.0.0", IpFamily::Ipv4, 4, "multicast IPv4 address"),
    range("240.0.0.0", IpFamily::Ipv4, 4, "reserved IPv4 address"),
    range("::", IpFamily::Ipv6, 128, "unspecified IPv6 address"),
    range("::1", IpFamily::Ipv6, 128, "loopback IPv6 address"),
    range("fc00::", IpFamily::Ipv6, 7, "unique-local IPv6 address"),
    range("fe80::", IpFamily::Ipv6, 10, "link-local IPv6 address"),
    range("ff00::", IpFamily::Ipv6, 8, "multicast IPv6 address"),
];

const fn range(
    address: &'static str,
    family: IpFamily,
    prefix: u32,
    reason: &'static str,
) -> BlockedIpRange {
    BlockedIpRange {
        address,
        family,
        prefix,
        reason,
    }
}

/// A parsed address: IPv4 as a big-endian `u32`, IPv6 as a big-endian `u128`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Address {
    V4(u32),
    V6(u128),
}

/// `BLOCKED_PUBLIC_EGRESS_RANGES`: every range with its network parsed once (the TypeScript
/// builds one `BlockList` per range).
fn blocked_public_egress_ranges() -> &'static [(Address, u32, &'static str)] {
    static RANGES: OnceLock<Vec<(Address, u32, &'static str)>> = OnceLock::new();
    RANGES.get_or_init(|| {
        BLOCKED_IP_RANGES
            .iter()
            .map(|range| {
                let network = match range.family {
                    IpFamily::Ipv4 => Address::V4(u32::from(
                        range
                            .address
                            .parse::<Ipv4Addr>()
                            .expect("the blocked IPv4 networks are valid addresses"),
                    )),
                    IpFamily::Ipv6 => Address::V6(u128::from(
                        range
                            .address
                            .parse::<Ipv6Addr>()
                            .expect("the blocked IPv6 networks are valid addresses"),
                    )),
                };
                (network, range.prefix, range.reason)
            })
            .collect()
    })
}

/// `normalizeIpAddressLiteral(value)`: lower case, one trailing dot removed, then a leading `[`
/// and a trailing `]` removed.
pub fn normalize_ip_address_literal(value: &str) -> String {
    let lower = value.to_lowercase();
    let without_dot = lower.strip_suffix('.').unwrap_or(&lower);
    let without_open = without_dot.strip_prefix('[').unwrap_or(without_dot);
    without_open
        .strip_suffix(']')
        .unwrap_or(without_open)
        .to_string()
}

/// `getIpAddressVersion(value)`: `isIP` of the normalized literal.
pub fn get_ip_address_version(value: &str) -> IpAddressVersion {
    is_ip(&normalize_ip_address_literal(value))
}

/// `getPublicEgressIpBlockReason(value)`: why the address must not be used as a public egress
/// target, or `None` for a public address.
pub fn get_public_egress_ip_block_reason(value: &str) -> Option<PublicEgressIpBlockReason> {
    let normalized = normalize_ip_address_literal(value);
    let version = is_ip(&normalized);
    let address = match version {
        IpAddressVersion::None => {
            return Some(PublicEgressIpBlockReason {
                reason: "not an IP address".to_string(),
                version,
            });
        }
        IpAddressVersion::V4 => Address::V4(u32::from(normalized.parse::<Ipv4Addr>().ok()?)),
        IpAddressVersion::V6 => {
            let without_zone = normalized.split('%').next().unwrap_or("");
            Address::V6(u128::from(without_zone.parse::<Ipv6Addr>().ok()?))
        }
    };

    // Matching by CIDR the way BlockList does also covers IPv4-mapped IPv6, so standardized
    // loopback spellings such as ::ffff:7f00:1 are not missed the way a hand-written regex would
    // miss them.
    for &(network, prefix, reason) in blocked_public_egress_ranges() {
        if in_network(address, network, prefix) {
            return Some(PublicEgressIpBlockReason {
                reason: reason.to_string(),
                version,
            });
        }
    }

    None
}

/// The `::ffff:0:0/96` prefix of IPv4-mapped IPv6 addresses.
const IPV4_MAPPED_PREFIX: u128 = 0xffff_u128 << 32;

/// Node's `SocketAddress::is_in_network` for the four family combinations.
fn in_network(address: Address, network: Address, prefix: u32) -> bool {
    match (address, network) {
        (Address::V4(ip), Address::V4(net)) => prefix_matches_32(ip, net, prefix),
        (Address::V6(ip), Address::V6(net)) => prefix_matches_128(ip, net, prefix),
        // An IPv4 address against an IPv6 network: compared in its mapped form.
        (Address::V4(ip), Address::V6(net)) => {
            prefix_matches_128(IPV4_MAPPED_PREFIX | u128::from(ip), net, prefix)
        }
        // An IPv6 address against an IPv4 network: only a mapped address can match.
        (Address::V6(ip), Address::V4(net)) => {
            ip >> 32 == IPV4_MAPPED_PREFIX >> 32
                && prefix_matches_32((ip & 0xffff_ffff) as u32, net, prefix)
        }
    }
}

fn prefix_matches_32(ip: u32, net: u32, prefix: u32) -> bool {
    let mask = u32::MAX.checked_shl(32 - prefix.min(32)).unwrap_or(0);
    ip & mask == net & mask
}

fn prefix_matches_128(ip: u128, net: u128, prefix: u32) -> bool {
    let mask = u128::MAX.checked_shl(128 - prefix.min(128)).unwrap_or(0);
    ip & mask == net & mask
}

/// `isIP(s)` of `node:net`.
pub fn is_ip(text: &str) -> IpAddressVersion {
    let (v4, v6) = ip_regexes();
    if v4.is_match(text) {
        IpAddressVersion::V4
    } else if text.len() >= 2 && text.contains(':') && v6.is_match(text) {
        IpAddressVersion::V6
    } else {
        IpAddressVersion::None
    }
}

/// Node's `IPv4Reg` and `IPv6Reg`, built from the same parts.
fn ip_regexes() -> &'static (JsRegex, JsRegex) {
    static REGEXES: OnceLock<(JsRegex, JsRegex)> = OnceLock::new();
    REGEXES.get_or_init(|| {
        let v4_seg = "(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9][0-9]|[0-9])";
        let v4_str = format!("(?:{v4_seg}\\.){{3}}{v4_seg}");
        let s = "(?:[0-9a-fA-F]{1,4})";
        let v6 = [
            format!("(?:{s}:){{7}}(?:{s}|:)|"),
            format!("(?:{s}:){{6}}(?:{v4_str}|:{s}|:)|"),
            format!("(?:{s}:){{5}}(?::{v4_str}|(?::{s}){{1,2}}|:)|"),
            format!("(?:{s}:){{4}}(?:(?::{s}){{0,1}}:{v4_str}|(?::{s}){{1,3}}|:)|"),
            format!("(?:{s}:){{3}}(?:(?::{s}){{0,2}}:{v4_str}|(?::{s}){{1,4}}|:)|"),
            format!("(?:{s}:){{2}}(?:(?::{s}){{0,3}}:{v4_str}|(?::{s}){{1,5}}|:)|"),
            format!("(?:{s}:){{1}}(?:(?::{s}){{0,4}}:{v4_str}|(?::{s}){{1,6}}|:)|"),
            format!("(?::(?:(?::{s}){{0,5}}:{v4_str}|(?::{s}){{1,7}}|:))"),
        ]
        .concat();
        (
            JsRegex::new(&format!("^{v4_str}$"), "").expect("Node's IPv4 regex is valid"),
            JsRegex::new(&format!("^(?:{v6})(?:%[0-9a-zA-Z-.:]{{1,}})?$"), "")
                .expect("Node's IPv6 regex is valid"),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_non_public_addresses() {
        let cases = [
            ("127.0.0.1", "loopback IPv4 address"),
            ("169.254.169.254", "link-local IPv4 address"),
            ("::1", "loopback IPv6 address"),
            ("fe80::1", "link-local IPv6 address"),
            ("::ffff:7f00:1", "loopback IPv4 address"),
            ("::ffff:a9fe:a9fe", "link-local IPv4 address"),
            ("240.0.0.1", "reserved IPv4 address"),
            ("255.255.255.255", "reserved IPv4 address"),
        ];
        for (address, reason) in cases {
            let blocked = get_public_egress_ip_block_reason(address).expect("blocked");
            assert_eq!(blocked.reason, reason, "{address}");
        }
    }

    #[test]
    fn allows_public_addresses() {
        for address in ["8.8.8.8", "2606:4700:4700::1111", "::ffff:0808:0808"] {
            assert_eq!(
                get_public_egress_ip_block_reason(address),
                None,
                "{address}"
            );
        }
    }

    /// Rows printed by Node 26 for `lanes/o5/probe-ip.ts`: input, normalized literal, version,
    /// block reason (`None` for allowed).
    #[test]
    fn matches_node_on_edge_inputs() {
        let cases = [
            ("0.0.0.0", "0.0.0.0", 4, Some("unspecified IPv4 address")),
            ("::", "::", 6, Some("unspecified IPv6 address")),
            (
                "::ffff:0.0.0.0",
                "::ffff:0.0.0.0",
                6,
                Some("unspecified IPv4 address"),
            ),
            (
                "::ffff:127.0.0.1",
                "::ffff:127.0.0.1",
                6,
                Some("loopback IPv4 address"),
            ),
            ("[::1]", "::1", 6, Some("loopback IPv6 address")),
            ("[::1].", "::1", 6, Some("loopback IPv6 address")),
            ("127.0.0.1.", "127.0.0.1", 4, Some("loopback IPv4 address")),
            ("LOCALHOST", "localhost", 0, Some("not an IP address")),
            ("FE80::1", "fe80::1", 6, Some("link-local IPv6 address")),
            (
                "fe80::1%eth0",
                "fe80::1%eth0",
                6,
                Some("link-local IPv6 address"),
            ),
            (
                "fe80::1%25",
                "fe80::1%25",
                6,
                Some("link-local IPv6 address"),
            ),
            ("01.2.3.4", "01.2.3.4", 0, Some("not an IP address")),
            ("1.2.3", "1.2.3", 0, Some("not an IP address")),
            ("1.2.3.256", "1.2.3.256", 0, Some("not an IP address")),
            (
                "::ffff:10.1.2.3",
                "::ffff:10.1.2.3",
                6,
                Some("private IPv4 address"),
            ),
            (
                "::ffff:100.64.0.1",
                "::ffff:100.64.0.1",
                6,
                Some("carrier-grade NAT IPv4 address"),
            ),
            (
                "100.127.255.255",
                "100.127.255.255",
                4,
                Some("carrier-grade NAT IPv4 address"),
            ),
            ("100.128.0.0", "100.128.0.0", 4, None),
            ("172.31.0.1", "172.31.0.1", 4, Some("private IPv4 address")),
            ("172.32.0.1", "172.32.0.1", 4, None),
            (
                "192.0.0.8",
                "192.0.0.8",
                4,
                Some("IETF protocol assignment IPv4 address"),
            ),
            ("192.0.2.1", "192.0.2.1", 4, None),
            (
                "198.19.255.255",
                "198.19.255.255",
                4,
                Some("benchmark IPv4 address"),
            ),
            ("198.20.0.0", "198.20.0.0", 4, None),
            ("224.0.0.1", "224.0.0.1", 4, Some("multicast IPv4 address")),
            ("fc00::1", "fc00::1", 6, Some("unique-local IPv6 address")),
            ("fdff::1", "fdff::1", 6, Some("unique-local IPv6 address")),
            ("fe00::1", "fe00::1", 6, None),
            ("febf::1", "febf::1", 6, Some("link-local IPv6 address")),
            ("fec0::1", "fec0::1", 6, None),
            ("ff02::1", "ff02::1", 6, Some("multicast IPv6 address")),
            ("64:ff9b::7f00:1", "64:ff9b::7f00:1", 6, None),
            ("::7f00:1", "::7f00:1", 6, None),
            ("::127.0.0.1", "::127.0.0.1", 6, None),
            ("1::", "1::", 6, None),
            ("1:2:3:4:5:6:7:8", "1:2:3:4:5:6:7:8", 6, None),
            (
                "1:2:3:4:5:6:7:8:9",
                "1:2:3:4:5:6:7:8:9",
                0,
                Some("not an IP address"),
            ),
            ("1:2:3:4:5:6:1.2.3.4", "1:2:3:4:5:6:1.2.3.4", 6, None),
            ("::ffff:7f00:1:1", "::ffff:7f00:1:1", 6, None),
            (":::", ":::", 0, Some("not an IP address")),
            ("", "", 0, Some("not an IP address")),
            ("[", "", 0, Some("not an IP address")),
            ("]", "", 0, Some("not an IP address")),
            ("[]", "", 0, Some("not an IP address")),
            ("1.2.3.4]", "1.2.3.4", 4, None),
            ("[1.2.3.4", "1.2.3.4", 4, None),
            (
                "::FFFF:7F00:1",
                "::ffff:7f00:1",
                6,
                Some("loopback IPv4 address"),
            ),
            (
                "0:0:0:0:0:ffff:7f00:1",
                "0:0:0:0:0:ffff:7f00:1",
                6,
                Some("loopback IPv4 address"),
            ),
            ("2001:db8::", "2001:db8::", 6, None),
            (" 127.0.0.1", " 127.0.0.1", 0, Some("not an IP address")),
            ("127.0.0.1 ", "127.0.0.1 ", 0, Some("not an IP address")),
            (
                "\u{661}.2.3.4",
                "\u{661}.2.3.4",
                0,
                Some("not an IP address"),
            ),
        ];
        for (input, normalized, version, reason) in cases {
            assert_eq!(normalize_ip_address_literal(input), normalized, "{input}");
            assert_eq!(get_ip_address_version(input).as_u8(), version, "{input}");
            let blocked = get_public_egress_ip_block_reason(input);
            assert_eq!(
                blocked.as_ref().map(|b| b.reason.as_str()),
                reason,
                "{input}"
            );
            if let Some(blocked) = blocked {
                assert_eq!(blocked.version.as_u8(), version, "{input}");
            }
        }
    }

    #[test]
    fn the_reason_crosses_json_with_a_numeric_version() {
        let blocked = get_public_egress_ip_block_reason("::1").expect("blocked");
        assert_eq!(
            serde_json::to_string(&blocked).expect("serializes"),
            r#"{"reason":"loopback IPv6 address","version":6}"#
        );
    }
}
