//! Port of `packages/services/src/providers/api/networkErrorClassifier.ts` (88 lines).
//!
//! Feedback and the model connection test once kept their own lists of error codes, so a connect
//! timeout of undici was recognised on some paths only. One walk along the causes and the errors
//! of an aggregate serves every caller, however deep the runtime wrapped the error.
//!
//! Differences:
//! - The original walks any value. [`NetworkErrorFacts`] is what it reads of one: a code, a message
//!   and the errors below it (`cause` first, then `errors`). It is a tree and holds no cycle, so
//!   the original's set of visited errors has no counterpart.
//! - RECORDED DIFFERENCE of `From<&NetError>`: `NetError::code` says ETIMEDOUT for every timeout.
//!   Here a timeout has the code undici gives it (undici 6.24.1, lib/core/errors.js): the phases
//!   dns, connect and tls are `UND_ERR_CONNECT_TIMEOUT` (line 24), headers is
//!   `UND_ERR_HEADERS_TIMEOUT` (line 40), body is `UND_ERR_BODY_TIMEOUT` (line 72); request and
//!   total keep ETIMEDOUT. The rows show that the last two codes of undici are no network failure
//!   to the original.
//! - A connection that is reset during the TLS handshake is retryable to the original by its
//!   message. The network crate reports it as `NetError::Io`, as it does a later reset, so here it
//!   is a network failure and not retryable (read in crates/zc-net/src/tls.rs, not probed).
//!
//! [`NetworkErrorFacts`] has no Debug: a message can hold an address that a user wrote. The facts
//! of a [`NetError`] hold none: its message is made of the code alone.
//!
//! Proven by the 65 `net-error` rows of lanes/t26/group_j_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::collections::BTreeSet;

use zc_net::error::{NetError, Phase};

const NETWORK_FAILURE_CODES: [&str; 8] = [
    "UND_ERR_CONNECT_TIMEOUT",
    "UND_ERR_CONNECT_ERROR",
    "ENOTFOUND",
    "ETIMEDOUT",
    "ENETUNREACH",
    "EHOSTUNREACH",
    "ECONNREFUSED",
    "ECONNRESET",
];

const RETRYABLE_CONNECTION_ESTABLISHMENT_CODES: [&str; 6] = [
    "UND_ERR_CONNECT_TIMEOUT",
    "UND_ERR_CONNECT_ERROR",
    "ENOTFOUND",
    "ENETUNREACH",
    "EHOSTUNREACH",
    "ECONNREFUSED",
];

/// What the classifier reads of an error.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NetworkErrorFacts {
    /// `code`, when it is a string.
    pub code: Option<String>,
    /// `message`, when it is a string.
    pub message: Option<String>,
    /// `cause`, then the members of `errors`.
    pub causes: Vec<NetworkErrorFacts>,
}

impl From<&NetError> for NetworkErrorFacts {
    fn from(error: &NetError) -> NetworkErrorFacts {
        let code = match error {
            NetError::Timeout(Phase::Dns | Phase::Connect | Phase::Tls) => {
                "UND_ERR_CONNECT_TIMEOUT"
            }
            NetError::Timeout(Phase::Headers) => "UND_ERR_HEADERS_TIMEOUT",
            NetError::Timeout(Phase::Body) => "UND_ERR_BODY_TIMEOUT",
            other => other.code(),
        };
        NetworkErrorFacts {
            code: Some(code.to_string()),
            // node: `connect ETIMEDOUT 192.0.2.1:443`. The address stays out.
            message: matches!(error, NetError::Connect { .. }).then(|| format!("connect {code}")),
            causes: Vec::new(),
        }
    }
}

struct NetworkErrorDetails<'a> {
    codes: BTreeSet<&'a str>,
    messages: Vec<String>,
}

impl NetworkErrorDetails<'_> {
    fn has_one_of(&self, codes: &[&str]) -> bool {
        codes.iter().any(|code| self.codes.contains(code))
    }

    /// Whether a message holds one of `texts` (lower case), in any case of its letters.
    fn says(&self, texts: &[&str]) -> bool {
        self.messages
            .iter()
            .any(|message| texts.iter().any(|text| message.contains(text)))
    }
}

/// Every code of the error and of what is below it, once each, sorted.
pub fn get_network_error_codes(error: &NetworkErrorFacts) -> Vec<String> {
    let mut codes: Vec<String> = collect_network_error_details(error)
        .codes
        .into_iter()
        .map(str::to_string)
        .collect();
    codes.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    codes
}

/// Whether the network failed.
pub fn is_network_failure(error: &NetworkErrorFacts) -> bool {
    collect_network_error_details(error).has_one_of(&NETWORK_FAILURE_CODES)
}

/// Whether the connection was never established, so that sending the request again is safe.
pub fn is_retryable_connection_establishment_error(error: &NetworkErrorFacts) -> bool {
    let details = collect_network_error_details(error);
    if details.has_one_of(&RETRYABLE_CONNECTION_ESTABLISHMENT_CODES) {
        return true;
    }
    // ETIMEDOUT can also come after the body of a POST was sent, so the code alone does not allow
    // a second try. A connect timeout says so in its message; only with that evidence is it safe.
    if details.has_one_of(&["ETIMEDOUT"])
        && details.says(&["connection attempts timed out", "connect etimedout"])
    {
        return true;
    }
    details.has_one_of(&["ECONNRESET"])
        && details.says(&["before secure tls connection was established"])
}

fn collect_network_error_details(error: &NetworkErrorFacts) -> NetworkErrorDetails<'_> {
    let mut details = NetworkErrorDetails {
        codes: BTreeSet::new(),
        messages: Vec::new(),
    };
    let mut pending = vec![error];
    while let Some(current) = pending.pop() {
        details.codes.extend(current.code.as_deref());
        let message = current.message.as_deref();
        details
            .messages
            .extend(message.map(str::to_ascii_lowercase));
        pending.extend(&current.causes);
    }
    details
}

#[cfg(test)]
mod tests {
    use std::io;

    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_j_probe.out");

    /// The facts of a row's error. A value that is no object is an error without facts.
    fn facts(error: &Value) -> NetworkErrorFacts {
        let text = |key: &str| error.get(key).and_then(Value::as_str).map(str::to_string);
        let errors = error.get("errors").and_then(Value::as_array);
        NetworkErrorFacts {
            code: text("code"),
            message: text("message"),
            causes: error
                .get("cause")
                .into_iter()
                .chain(errors.into_iter().flatten())
                .map(facts)
                .collect(),
        }
    }

    #[test]
    fn errors_are_judged_as_the_original_judges_them() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "net-error" {
                continue;
            }
            count += 1;
            let error = facts(&row["error"]);
            let codes = Value::from(get_network_error_codes(&error));
            assert!(row["codes"] == codes, "the codes of row {count}");
            assert_eq!(row["failure"], is_network_failure(&error), "row {count}");
            assert_eq!(
                row["retryable"],
                is_retryable_connection_establishment_error(&error),
                "row {count}"
            );
        }
        assert_eq!(count, 65);
    }

    #[test]
    fn an_error_of_the_network_crate_has_the_code_undici_gives_it() {
        let connect = |kind: io::ErrorKind| NetError::Connect {
            target: "192.0.2.1:443".to_string(),
            source: io::Error::from(kind),
        };
        let cases = [
            (
                NetError::Timeout(Phase::Dns),
                "UND_ERR_CONNECT_TIMEOUT",
                true,
                true,
            ),
            (
                NetError::Timeout(Phase::Connect),
                "UND_ERR_CONNECT_TIMEOUT",
                true,
                true,
            ),
            (
                NetError::Timeout(Phase::Tls),
                "UND_ERR_CONNECT_TIMEOUT",
                true,
                true,
            ),
            (
                NetError::Timeout(Phase::Headers),
                "UND_ERR_HEADERS_TIMEOUT",
                false,
                false,
            ),
            (
                NetError::Timeout(Phase::Body),
                "UND_ERR_BODY_TIMEOUT",
                false,
                false,
            ),
            (NetError::Timeout(Phase::Request), "ETIMEDOUT", true, false),
            (NetError::Timeout(Phase::Total), "ETIMEDOUT", true, false),
            (connect(io::ErrorKind::TimedOut), "ETIMEDOUT", true, true),
            (
                connect(io::ErrorKind::ConnectionRefused),
                "ECONNREFUSED",
                true,
                true,
            ),
            (
                NetError::Io(io::ErrorKind::ConnectionReset.into()),
                "ECONNRESET",
                true,
                false,
            ),
            (
                NetError::Io(io::ErrorKind::TimedOut.into()),
                "ETIMEDOUT",
                true,
                false,
            ),
            (
                NetError::Protocol("text".to_string()),
                "ERR_HTTP_PROTOCOL",
                false,
                false,
            ),
        ];
        for (error, code, failure, retryable) in &cases {
            let facts = NetworkErrorFacts::from(error);
            assert_eq!(get_network_error_codes(&facts), [*code]);
            assert_eq!(is_network_failure(&facts), *failure, "{code}");
            let answer = is_retryable_connection_establishment_error(&facts);
            assert_eq!(answer, *retryable, "{code}");
            let message = facts.message.unwrap_or_default();
            assert!(!message.contains("192.0.2.1"), "{code}: the address is out");
        }
    }
}
