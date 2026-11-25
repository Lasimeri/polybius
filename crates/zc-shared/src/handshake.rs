//! Port of `packages/shared/src/handshake.ts`: the hello exchange between a client and the host.

use serde::{Deserialize, Serialize};

use crate::zcode_task_types_core::literal_tag;

literal_tag!(
    /// The tag of [`HelloMessage`].
    HelloMessageType => "zcode-hello"
);

literal_tag!(
    /// The tag of [`HelloAckMessage`].
    HelloAckMessageType => "zcode-hello-ack"
);

/// The first message a client sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloMessage {
    /// Always `"zcode-hello"`.
    #[serde(rename = "type")]
    pub type_: HelloMessageType,
    /// The client version.
    pub version: String,
    /// The client platform (`process.platform`).
    pub platform: String,
    /// The client architecture (`process.arch`).
    pub arch: String,
    /// The client process id.
    pub pid: u64,
}

/// The host's answer to [`HelloMessage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloAckMessage {
    /// Always `"zcode-hello-ack"`.
    #[serde(rename = "type")]
    pub type_: HelloAckMessageType,
    /// The host version.
    pub version: String,
    /// The id the host assigned to the client.
    pub client_id: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_round_trip_with_their_tags() {
        let hello = json!({
            "type": "zcode-hello", "version": "1.0.0", "platform": "linux", "arch": "x64",
            "pid": 4242
        });
        let typed: HelloMessage = serde_json::from_value(hello.clone()).expect("deserializes");
        assert_eq!(typed.pid, 4242);
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), hello);

        let ack = json!({"type": "zcode-hello-ack", "version": "1.0.0", "clientId": "c1"});
        let typed: HelloAckMessage = serde_json::from_value(ack.clone()).expect("deserializes");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&ack)
        );
        assert!(serde_json::from_value::<HelloAckMessage>(hello).is_err());
    }
}
