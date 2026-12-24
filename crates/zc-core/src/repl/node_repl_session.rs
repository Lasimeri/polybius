//! Port of `apps/zcode-cli/packages/core/src/repl/node-repl-session.ts`, types only: lines 11 to 68 of the
//! original; the session itself is step 4 of the coordinator's ruling on the `js` tool.
//!
//! NOT HERE YET: `NodeReplWriteSink` (it holds a function), `NodeReplSessionOptions`, `NodeReplSession`.
//!
//! The type that the original writes in place for `error` is [`NodeReplRunError`] here; the original has no
//! name for it. The session checks of a structured result only its content and the `type` of each block (lines 305 to 320
//! of the original); `isError`, `structuredContent` and `_meta` are what the model's code wrote, so they
//! hold any JSON value and not only the types that the original declares.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;

/// An image that a run collected (`nodeRepl.emitImage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplImage {
    pub base64: String,
    pub mime_type: String,
}

/// A result of the SDK or of a bridge in blocks: the structured fields of MCP, without the core having to
/// know the types of an MCP library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplStructuredResult {
    /// The blocks, each with a text as its `type`.
    pub content: Vec<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<Value>,
    /// `null` is a value here, not the same as none.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub structured_content: Maybe<Value>,
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
}

/// The app that this cell worked on (Computer Use).
///
/// Only the host's bridge for computer use records it, from the broker's answer. It does not lie on the
/// globals of the sandbox, the model cannot change it. `nodeRepl.setResponseMeta` and
/// `nodeRepl.emitStructuredResult` are channels that the model can write: an app that arrives through them
/// is not to be trusted and has to be dropped in `to_mcp_run_result`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplCuaAppIdentity {
    pub app_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

/// What the code threw; the process lives on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeReplRunError {
    pub name: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplRunResult {
    /// The last value or the returned one as text, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// What `nodeRepl.write` and the console wrote during this run.
    pub logs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<NodeReplRunError>,
    /// The images that `nodeRepl.emitImage` collected during this run, screenshots for example.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<NodeReplImage>>,
    /// The indices in `images` that are known to come from an explicit `tab.screenshot()` of this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_screenshot_image_indices: Option<Vec<usize>>,
    /// The structured results that the SDK wrote through its own channel; they come before the console
    /// and the echo of the REPL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_results: Option<Vec<NodeReplStructuredResult>>,
    /// What `nodeRepl.setResponseMeta` set during this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_meta: Option<Map<String, Value>>,
    /// The app of the last call for computer use in this cell that named one; recorded by the host's
    /// bridge, not writable for the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cua_app: Option<NodeReplCuaAppIdentity>,
}

pub type NodeReplRequestMeta = Map<String, Value>;
