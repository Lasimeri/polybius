//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/topic-resource.port.ts`: access to
//! the attachments of the topic the current task received.
//!
//! The `context: { signal, trace? }` argument is the `cancel` parameter plus an optional trace;
//! the inline request and result objects of `read` are named structs. The optional `reply`
//! follows lane o4's rule (default `PortError::Unsupported`, [`TopicResourcePort::implements`]).
//! The channel reply types are `zc_shared::channel_mention`'s (lanes o1-o3; unverified until
//! that file is ported).

use serde::{Deserialize, Serialize};
use zc_rt::CancelToken;
use zc_shared::channel_mention::{ChannelReplyRequest, ChannelReplyResult};

use super::session_port::PortError;
use crate::tracing::tracer::TraceContext;

/// Which attachment [`TopicResourcePort::read`] reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicResourceReadRequest {
    pub task_id: String,
    pub input_id: String,
    pub authorization_id: String,
    pub message_id: String,
    pub resource_index: i64,
}

/// The attachment [`TopicResourcePort::read`] stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicResourceReadResult {
    #[serde(rename = "ref")]
    pub ref_: String,
    pub file_name: String,
    pub mime: String,
    pub bytes: i64,
}

/// The optional methods of [`TopicResourcePort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TopicResourceOptionalMethod {
    Reply,
}

/// Only for the topic attachments the current task already received; the identity is resolved
/// from trusted input and cannot be chosen by the model.
pub trait TopicResourcePort: Send + Sync {
    /// Whether the implementation provides `method` (default: none).
    fn implements(&self, method: TopicResourceOptionalMethod) -> bool {
        let _ = method;
        false
    }

    /// Optional. The explicit send capability of the same trusted host channel; by default the
    /// CLI may not go looking for other bot credentials by itself.
    fn reply(
        &self,
        request: &ChannelReplyRequest,
        trace: Option<&TraceContext>,
        cancel: &CancelToken,
    ) -> Result<ChannelReplyResult, PortError> {
        let _ = (request, trace, cancel);
        Err(PortError::Unsupported { method: "reply" })
    }

    fn read(
        &self,
        request: &TopicResourceReadRequest,
        trace: Option<&TraceContext>,
        cancel: &CancelToken,
    ) -> Result<TopicResourceReadResult, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn read_shapes_cross_json() {
        let request = json!({
            "taskId": "t", "inputId": "i", "authorizationId": "a", "messageId": "m", "resourceIndex": 0
        });
        let parsed: TopicResourceReadRequest =
            serde_json::from_value(request.clone()).expect("reads");
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), request);
        let result = json!({ "ref": "r", "fileName": "a.png", "mime": "image/png", "bytes": 3 });
        let parsed: TopicResourceReadResult =
            serde_json::from_value(result.clone()).expect("reads");
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), result);
    }
}
