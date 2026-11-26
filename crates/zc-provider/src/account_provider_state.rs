//! Port of `packages/provider/src/account-provider-state.ts`: the live account facts of an
//! account provider.
//!
//! Differences from the TypeScript: `Readonly<Record<string, AccountProviderState>>` is
//! [`AccountProviderStates`], a list of `(provider id, state)` pairs that reads and writes as a
//! JSON object, so the insertion order of the record survives (it is visible in the revision
//! string of an account snapshot, `sources.rs`).

use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Why an account is unavailable; it only answers "why unavailable".
///
/// After the provider refactor the UI could only see `availability = unavailable` and
/// `entitled = false`: "not signed in", "not connected", "fetching or checking the credential
/// failed" and "the server says the plan is not included" were flattened into one thing, so a
/// signed-in user without a plan was shown as "not connected". The reason must travel with the
/// state, so the UI need not guess with a second request (an unavailable provider no longer
/// asks for its entitlement).
pub use zc_shared::account_provider_state::AccountProviderUnavailableReason;

/// The availability of an account provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccountProviderAvailability {
    /// `"available"`
    #[serde(rename = "available")]
    Available,
    /// `"pending"`
    #[serde(rename = "pending")]
    Pending,
    /// `"unavailable"`
    #[serde(rename = "unavailable")]
    Unavailable,
    /// `"unknown"`
    #[serde(rename = "unknown")]
    Unknown,
}

/// Live account facts; not a configuration overlay and never written to the user's settings.
/// `current` says whether the state matches the current account access context: Start can be
/// true together with the current paid plan; Off-Peak does not define it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountProviderState {
    /// Whether the account can be used.
    pub availability: AccountProviderAvailability,
    /// Whether the account holds the entitlement.
    pub entitled: bool,
    /// Meaningful only when `availability` is `unavailable`; `unknown` means the reason could
    /// not be determined this round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<AccountProviderUnavailableReason>,
    /// Whether the state belongs to the current account access context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<bool>,
    /// The account/connection identity of the same snapshot, only used to isolate state
    /// changes; never persisted and holds no credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_key: Option<String>,
    /// Unix seconds, the unit of billing `effective_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_at: Option<i64>,
}

/// The account states by provider id, in insertion order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountProviderStates(pub Vec<(String, AccountProviderState)>);

impl AccountProviderStates {
    /// No states.
    pub fn new() -> Self {
        AccountProviderStates(Vec::new())
    }

    /// The state of `provider_id` (`states[providerId]`).
    pub fn get(&self, provider_id: &str) -> Option<&AccountProviderState> {
        self.0
            .iter()
            .find(|(id, _)| id == provider_id)
            .map(|(_, state)| state)
    }

    /// Sets the state of `provider_id`; an existing key keeps its position, as in a JS object.
    pub fn insert(&mut self, provider_id: impl Into<String>, state: AccountProviderState) {
        let provider_id = provider_id.into();
        match self.0.iter_mut().find(|(id, _)| *id == provider_id) {
            Some(slot) => slot.1 = state,
            None => self.0.push((provider_id, state)),
        }
    }

    /// The pairs in insertion order (`Object.entries`).
    pub fn iter(&self) -> impl Iterator<Item = (&String, &AccountProviderState)> {
        self.0.iter().map(|(id, state)| (id, state))
    }

    /// The number of states.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// True when there is no state.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(String, AccountProviderState)> for AccountProviderStates {
    fn from_iter<I: IntoIterator<Item = (String, AccountProviderState)>>(iter: I) -> Self {
        let mut states = AccountProviderStates::new();
        for (provider_id, state) in iter {
            states.insert(provider_id, state);
        }
        states
    }
}

impl Serialize for AccountProviderStates {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (provider_id, state) in &self.0 {
            map.serialize_entry(provider_id, state)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for AccountProviderStates {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StatesVisitor;

        impl<'de> Visitor<'de> for StatesVisitor {
            type Value = AccountProviderStates;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object of account provider states")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut states = AccountProviderStates::new();
                while let Some((provider_id, state)) =
                    access.next_entry::<String, AccountProviderState>()?
                {
                    states.insert(provider_id, state);
                }
                Ok(states)
            }
        }

        deserializer.deserialize_map(StatesVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn states_keep_insertion_order_through_json() {
        let input = json!({
            "zeta": {"availability": "available", "entitled": true, "current": true},
            "alpha": {
                "availability": "unavailable",
                "entitled": false,
                "unavailableReason": "not-entitled"
            }
        });
        let states: AccountProviderStates =
            serde_json::from_value(input.clone()).expect("states decode");
        assert_eq!(
            states.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            ["zeta", "alpha"]
        );
        assert_eq!(
            states.get("zeta").and_then(|state| state.current),
            Some(true)
        );
        assert_eq!(
            serde_json::to_string(&states).expect("states encode"),
            serde_json::to_string(&input).expect("input encodes")
        );
    }
}
