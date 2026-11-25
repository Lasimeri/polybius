//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/input-history.port.ts`: the store of
//! the user's past inputs (prompt history recall).

use serde::{Deserialize, Serialize};

use super::session_port::PortError;
use super::shared::{InputHistoryId, ProjectId, SessionId};

/// `"prompt" | "steered_input" | "slash_command"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputHistoryKind {
    /// `"prompt"`
    #[serde(rename = "prompt")]
    Prompt,
    /// `"steered_input"`
    #[serde(rename = "steered_input")]
    SteeredInput,
    /// `"slash_command"`
    #[serde(rename = "slash_command")]
    SlashCommand,
}

/// `"file" | "image" | "pdf" | "url"`: the `type` of [`InputHistoryAttachment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputHistoryAttachmentType {
    /// `"file"`
    #[serde(rename = "file")]
    File,
    /// `"image"`
    #[serde(rename = "image")]
    Image,
    /// `"pdf"`
    #[serde(rename = "pdf")]
    Pdf,
    /// `"url"`
    #[serde(rename = "url")]
    Url,
}

/// An attachment of a recorded input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputHistoryAttachment {
    #[serde(rename = "type")]
    pub type_: InputHistoryAttachmentType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// The `time` of [`InputHistoryEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputHistoryEntryTime {
    /// Epoch milliseconds.
    pub created: i64,
}

/// One recorded input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputHistoryEntry {
    pub id: InputHistoryId,
    #[serde(rename = "projectID")]
    pub project_id: ProjectId,
    #[serde(rename = "sessionID", default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<InputHistoryAttachment>>,
    pub kind: InputHistoryKind,
    pub time: InputHistoryEntryTime,
}

/// The `time` of [`RecordInputHistoryInput`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecordInputHistoryTime {
    /// Epoch milliseconds; the store's clock when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
}

/// What [`InputHistoryStorePort::record_input_history`] records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordInputHistoryInput {
    #[serde(rename = "projectID")]
    pub project_id: ProjectId,
    #[serde(rename = "sessionID", default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<InputHistoryAttachment>>,
    pub kind: InputHistoryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<RecordInputHistoryTime>,
}

/// What [`InputHistoryStorePort::recall_previous_input_history`] looks up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecallPreviousInputHistoryInput {
    #[serde(rename = "projectID")]
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip: Option<i64>,
}

/// The input history store boundary.
pub trait InputHistoryStorePort: Send + Sync {
    /// Records one input; `None` when the store declined to record it.
    fn record_input_history(
        &self,
        input: RecordInputHistoryInput,
    ) -> Result<Option<InputHistoryEntry>, PortError>;

    /// The input recorded before the newest `skip` ones of the project, or `None`.
    fn recall_previous_input_history(
        &self,
        input: RecallPreviousInputHistoryInput,
    ) -> Result<Option<InputHistoryEntry>, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn entries_use_the_uppercase_id_keys() {
        let value = json!({
            "id": "input_1",
            "projectID": "proj_1",
            "sessionID": "sess_1",
            "text": "hello",
            "attachments": [{ "type": "image", "path": "/a.png" }],
            "kind": "steered_input",
            "time": { "created": 1767225600000_i64 }
        });
        let entry: InputHistoryEntry = serde_json::from_value(value.clone()).expect("reads");
        assert_eq!(entry.kind, InputHistoryKind::SteeredInput);
        assert_eq!(serde_json::to_value(&entry).expect("writes"), value);
    }
}
