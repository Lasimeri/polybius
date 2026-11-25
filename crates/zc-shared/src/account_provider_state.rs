//! Port of `packages/shared/src/account-provider-state.ts`: why an account provider is
//! unavailable.

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::enum_;

/// The reason travels with the Account State, so it must share its enum with the strict
/// protocol, or the whole snapshot is rejected. `credential-failed` means fetching or checking
/// the credentials failed; it does not prove that the OAuth grant is invalid.
pub fn account_provider_unavailable_reason_schema() -> Schema {
    enum_(&[
        "not-authenticated",
        "not-connected",
        "credential-failed",
        "not-entitled",
    ])
}

/// One value of [`account_provider_unavailable_reason_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccountProviderUnavailableReason {
    /// `"not-authenticated"`
    NotAuthenticated,
    /// `"not-connected"`
    NotConnected,
    /// `"credential-failed"`
    CredentialFailed,
    /// `"not-entitled"`
    NotEntitled,
}

impl AccountProviderUnavailableReason {
    /// The reason as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            AccountProviderUnavailableReason::NotAuthenticated => "not-authenticated",
            AccountProviderUnavailableReason::NotConnected => "not-connected",
            AccountProviderUnavailableReason::CredentialFailed => "credential-failed",
            AccountProviderUnavailableReason::NotEntitled => "not-entitled",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn schema_and_enum_agree() {
        let schema = account_provider_unavailable_reason_schema();
        for reason in [
            AccountProviderUnavailableReason::NotAuthenticated,
            AccountProviderUnavailableReason::NotConnected,
            AccountProviderUnavailableReason::CredentialFailed,
            AccountProviderUnavailableReason::NotEntitled,
        ] {
            let wire = serde_json::to_value(reason).expect("serializes");
            assert_eq!(wire, Value::String(reason.as_str().to_owned()));
            assert_eq!(schema.parse(&wire).expect("accepted"), wire);
            let back: AccountProviderUnavailableReason =
                serde_json::from_value(wire).expect("deserializes");
            assert_eq!(back, reason);
        }
        assert!(!schema.safe_parse(&json!("expired")).success);
    }
}
