//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/session-mailbox.port.ts`: the mailbox
//! through which sessions leave messages for each other.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zc_rt::CancelToken;

use super::session_port::PortError;
use super::shared::SessionId;

/// The `version: 1` literal of [`SessionMailboxEnvelope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SessionMailboxEnvelopeVersion {
    /// `1`
    #[default]
    V1,
}

impl Serialize for SessionMailboxEnvelopeVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(1)
    }
}

impl<'de> Deserialize<'de> for SessionMailboxEnvelopeVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u8::deserialize(deserializer)? {
            1 => Ok(SessionMailboxEnvelopeVersion::V1),
            other => Err(serde::de::Error::custom(format!(
                "invalid session mailbox envelope version {other}"
            ))),
        }
    }
}

/// One message in a session's mailbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMailboxEnvelope {
    pub version: SessionMailboxEnvelopeVersion,
    pub message_id: String,
    pub from_session_id: SessionId,
    pub to_session_id: SessionId,
    pub content: String,
    /// ISO 8601 time of creation.
    pub created_at: String,
}

/// The `input` of [`SessionMailboxPort::drain_unread`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrainUnreadInput {
    pub session_id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

/// The session mailbox boundary.
pub trait SessionMailboxPort: Send + Sync {
    /// Takes the unread messages of a session (at most `limit`), marking them read.
    fn drain_unread(
        &self,
        input: DrainUnreadInput,
        cancel: &CancelToken,
    ) -> Result<Vec<SessionMailboxEnvelope>, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn envelopes_cross_json_with_version_one() {
        let value = json!({
            "version": 1,
            "messageId": "m1",
            "fromSessionId": "sess_a",
            "toSessionId": "sess_b",
            "content": "hi",
            "createdAt": "2026-01-01T00:00:00.000Z"
        });
        let envelope: SessionMailboxEnvelope =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(envelope.version, SessionMailboxEnvelopeVersion::V1);
        assert_eq!(serde_json::to_value(&envelope).expect("serializes"), value);
        let mut wrong = value;
        wrong["version"] = json!(2);
        assert!(serde_json::from_value::<SessionMailboxEnvelope>(wrong).is_err());
    }
}
