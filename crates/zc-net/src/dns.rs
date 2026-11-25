//! Name resolution: `getaddrinfo` on a helper thread that the caller can abandon.
//!
//! The port has no TypeScript file for this: it replaces Node's `dns.lookup` (which is
//! `getaddrinfo` on the libuv thread pool) as `fetch` and `net.connect` use it. `getaddrinfo`
//! cannot be interrupted, so the lookup runs on a thread registered with `zc_rt::registry` and the
//! caller waits on a mailbox with its cancel token and a timeout. A caller that gives up leaves
//! the helper to finish on its own; its answer is discarded.
//!
//! Addresses come back in the order that makes a connection race fast: the family `getaddrinfo`
//! ranked first leads and the two families then alternate (RFC 8305 section 4).

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use zc_rt::{CancelToken, RtError};

use crate::error::{NetError, NetResult, Phase};

/// Resolves `host` to socket addresses with port `port`.
///
/// IP literals (`127.0.0.1`, `::1`, `[::1]`) are returned without a lookup. Errors:
/// `Cancelled` when `cancel` fires, `Timeout(Phase::Dns)` after `timeout`, `Dns` when the
/// resolver has no answer.
pub fn resolve(
    host: &str,
    port: u16,
    cancel: &CancelToken,
    timeout: Duration,
) -> NetResult<Vec<SocketAddr>> {
    resolve_with(host, port, cancel, timeout, lookup)
}

/// The lookup that runs on the helper thread: the system resolver.
fn lookup(host: String, port: u16) -> NetResult<Vec<SocketAddr>> {
    match (host.as_str(), port).to_socket_addrs() {
        Ok(found) => Ok(found.collect()),
        Err(err) => Err(NetError::Dns {
            host,
            message: err.to_string(),
        }),
    }
}

/// [`resolve`] with the lookup supplied by the caller (tests use a lookup that stalls).
pub(crate) fn resolve_with(
    host: &str,
    port: u16,
    cancel: &CancelToken,
    timeout: Duration,
    lookup: impl FnOnce(String, u16) -> NetResult<Vec<SocketAddr>> + Send + 'static,
) -> NetResult<Vec<SocketAddr>> {
    cancel.check()?;
    let bare = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    if bare.is_empty() || bare.contains('\0') {
        return Err(NetError::Dns {
            host: host.to_string(),
            message: "invalid host name".into(),
        });
    }
    let (sender, mailbox) = zc_rt::mailbox();
    let name = bare.to_string();
    let helper = zc_rt::registry::spawn("zc-net-dns", move || {
        // A receiver that is gone means the caller gave up; the answer is not needed.
        let _ = sender.send(lookup(name, port));
    });
    // The registry joins the helper at shutdown; the answer travels through the mailbox.
    drop(helper);
    match mailbox.recv_timeout(timeout, cancel) {
        Ok(Some(Ok(found))) => {
            let ordered = interleave(found);
            if ordered.is_empty() {
                Err(NetError::Dns {
                    host: host.to_string(),
                    message: "no addresses".into(),
                })
            } else {
                Ok(ordered)
            }
        }
        Ok(Some(Err(err))) => Err(err),
        Ok(None) => Err(NetError::Timeout(Phase::Dns)),
        Err(RtError::Cancelled(reason)) => Err(NetError::Cancelled(reason)),
        Err(_) => Err(NetError::Dns {
            host: host.to_string(),
            message: "the resolver thread ended without an answer".into(),
        }),
    }
}

/// Orders addresses for a connection race: duplicates are dropped, the family of the first
/// address leads, and the two families alternate from there, each keeping its own order.
pub fn interleave(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let first_is_v6 = match addrs.first() {
        Some(first) => first.is_ipv6(),
        None => return addrs,
    };
    let mut seen: Vec<SocketAddr> = Vec::with_capacity(addrs.len());
    let mut v6: VecDeque<SocketAddr> = VecDeque::new();
    let mut v4: VecDeque<SocketAddr> = VecDeque::new();
    for addr in addrs {
        if seen.contains(&addr) {
            continue;
        }
        seen.push(addr);
        if addr.is_ipv6() {
            v6.push_back(addr);
        } else {
            v4.push_back(addr);
        }
    }
    let (mut lead, mut other) = if first_is_v6 { (v6, v4) } else { (v4, v6) };
    let mut ordered = Vec::with_capacity(seen.len());
    while !lead.is_empty() || !other.is_empty() {
        if let Some(addr) = lead.pop_front() {
            ordered.push(addr);
        }
        if let Some(addr) = other.pop_front() {
            ordered.push(addr);
        }
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;
    use zc_rt::CancelReason;

    fn addr(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    #[test]
    fn families_alternate_starting_with_the_first_one() {
        let ordered = interleave(vec![
            addr("[2001:db8::1]:80"),
            addr("[2001:db8::2]:80"),
            addr("[2001:db8::3]:80"),
            addr("192.0.2.1:80"),
            addr("192.0.2.2:80"),
        ]);
        let text: Vec<String> = ordered.iter().map(ToString::to_string).collect();
        assert_eq!(
            text,
            [
                "[2001:db8::1]:80",
                "192.0.2.1:80",
                "[2001:db8::2]:80",
                "192.0.2.2:80",
                "[2001:db8::3]:80"
            ]
        );
        let v4_first = interleave(vec![
            addr("192.0.2.1:80"),
            addr("[2001:db8::1]:80"),
            addr("192.0.2.2:80"),
        ]);
        let text: Vec<String> = v4_first.iter().map(ToString::to_string).collect();
        assert_eq!(text, ["192.0.2.1:80", "[2001:db8::1]:80", "192.0.2.2:80"]);
    }

    #[test]
    fn interleave_drops_duplicates_and_handles_one_family_and_none() {
        let only_v4 = interleave(vec![
            addr("10.0.0.1:1"),
            addr("10.0.0.2:1"),
            addr("10.0.0.1:1"),
        ]);
        assert_eq!(only_v4, [addr("10.0.0.1:1"), addr("10.0.0.2:1")]);
        assert!(interleave(Vec::new()).is_empty());
    }

    #[test]
    fn ip_literals_skip_the_lookup() {
        let cancel = CancelToken::new();
        let limit = Duration::from_millis(50);
        assert_eq!(
            resolve("127.0.0.1", 8080, &cancel, limit).unwrap(),
            [addr("127.0.0.1:8080")]
        );
        assert_eq!(
            resolve("::1", 9, &cancel, limit).unwrap(),
            [addr("[::1]:9")]
        );
        assert_eq!(
            resolve("[::1]", 9, &cancel, limit).unwrap(),
            [addr("[::1]:9")]
        );
    }

    #[test]
    fn localhost_resolves_to_a_loopback_address() {
        let found = resolve(
            "localhost",
            4242,
            &CancelToken::new(),
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(!found.is_empty());
        assert!(
            found
                .iter()
                .all(|addr| addr.ip().is_loopback() && addr.port() == 4242)
        );
    }

    #[test]
    fn bad_host_names_fail_before_any_lookup() {
        let cancel = CancelToken::new();
        let limit = Duration::from_millis(50);
        assert!(matches!(
            resolve("", 1, &cancel, limit),
            Err(NetError::Dns { .. })
        ));
        assert!(matches!(
            resolve("a\0b", 1, &cancel, limit),
            Err(NetError::Dns { .. })
        ));
    }

    #[test]
    fn a_cancelled_token_is_refused_up_front() {
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::User);
        let err = resolve("127.0.0.1", 1, &cancel, Duration::from_millis(50)).unwrap_err();
        assert!(matches!(err, NetError::Cancelled(CancelReason::User)));
    }

    #[test]
    fn a_resolver_failure_is_a_dns_error_with_the_host() {
        let err = resolve_with(
            "nowhere.test",
            1,
            &CancelToken::new(),
            Duration::from_secs(5),
            |host, _| {
                Err(NetError::Dns {
                    host,
                    message: "no such name".into(),
                })
            },
        )
        .unwrap_err();
        match err {
            NetError::Dns { host, message } => {
                assert_eq!(host, "nowhere.test");
                assert_eq!(message, "no such name");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn a_stalled_resolver_times_out_and_is_abandoned() {
        let (release, gate) = mpsc::channel::<()>();
        let started = Instant::now();
        let err = resolve_with(
            "slow.test",
            1,
            &CancelToken::new(),
            Duration::from_millis(40),
            move |_, _| {
                let _ = gate.recv_timeout(Duration::from_secs(5));
                Ok(vec![addr("192.0.2.1:1")])
            },
        )
        .unwrap_err();
        assert!(matches!(err, NetError::Timeout(Phase::Dns)), "{err}");
        assert!(started.elapsed() < Duration::from_millis(200));
        drop(release);
    }

    #[test]
    fn cancellation_interrupts_a_stalled_resolver_within_200_ms() {
        let (release, gate) = mpsc::channel::<()>();
        let cancel = CancelToken::new();
        let remote = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let err = resolve_with(
            "slow.test",
            1,
            &cancel,
            Duration::from_secs(30),
            move |_, _| {
                let _ = gate.recv_timeout(Duration::from_secs(5));
                Ok(Vec::new())
            },
        )
        .unwrap_err();
        let waited = started.elapsed();
        canceller.join().unwrap();
        assert!(
            matches!(err, NetError::Cancelled(CancelReason::User)),
            "{err}"
        );
        assert!(
            waited < Duration::from_millis(200),
            "returned after {waited:?}"
        );
        drop(release);
    }

    #[test]
    fn an_empty_answer_is_an_error() {
        let err = resolve_with(
            "empty.test",
            1,
            &CancelToken::new(),
            Duration::from_secs(5),
            |_, _| Ok(Vec::new()),
        )
        .unwrap_err();
        assert!(matches!(err, NetError::Dns { .. }));
    }
}
