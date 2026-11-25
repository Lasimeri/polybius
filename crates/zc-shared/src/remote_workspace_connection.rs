//! Port of `packages/shared/src/remoteWorkspaceConnection.ts`: the business trigger of a remote
//! workspace connection.

use serde::{Deserialize, Serialize};

/// The business trigger of a remote workspace connection; the request fields and values stay
/// compatible across versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RemoteWorkspaceConnectTrigger {
    /// `"new"`
    #[serde(rename = "new")]
    New,
    /// `"reconnect"`
    #[serde(rename = "reconnect")]
    Reconnect,
    /// `"restore"`
    #[serde(rename = "restore")]
    Restore,
}

impl RemoteWorkspaceConnectTrigger {
    /// The trigger as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            RemoteWorkspaceConnectTrigger::New => "new",
            RemoteWorkspaceConnectTrigger::Reconnect => "reconnect",
            RemoteWorkspaceConnectTrigger::Restore => "restore",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn wire_names_match_serde() {
        let triggers = [
            RemoteWorkspaceConnectTrigger::New,
            RemoteWorkspaceConnectTrigger::Reconnect,
            RemoteWorkspaceConnectTrigger::Restore,
        ];
        for trigger in triggers {
            let value = serde_json::to_value(trigger).expect("a unit variant serializes");
            assert_eq!(value, Value::String(trigger.as_str().to_owned()));
            let back: RemoteWorkspaceConnectTrigger =
                serde_json::from_value(value).expect("the wire name reads back");
            assert_eq!(back, trigger);
        }
    }

    #[test]
    fn unknown_trigger_is_rejected() {
        assert!(serde_json::from_value::<RemoteWorkspaceConnectTrigger>(json!("resume")).is_err());
    }
}
