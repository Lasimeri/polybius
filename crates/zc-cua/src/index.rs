//! Port of `packages/zcode-cua/index.js` with the types of its `index.d.ts`: the computer-use library of
//! this build, whose every call answers that computer use is not available.
//!
//! The library of the original is the same stub: this file leaves nothing out.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zc_rt::CancelToken;

const UNAVAILABLE_TEXT: &str = "Computer Use is not available in this build.";

/// The runtime that a call comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ComputerUseRuntimeScope {
    Main,
    Subagent,
}

/// How a client is connected, and how what it is sent gets to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComputerUseClientMode {
    WebRemoteReplayable,
    DesktopContinuous,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseRuntimeContext {
    pub session_id: String,
    pub runtime_scope: ComputerUseRuntimeScope,
    pub workspace_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_mode: Option<ComputerUseClientMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_kind: Option<ComputerUseClientMode>,
    /// An object; the broker of the host lets a list through as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct ComputerUseRuntimeExecuteInput {
    pub tool_name: String,
    /// `None` when the caller gave none, which is not the same as null.
    pub arguments: Option<Value>,
    pub context: ComputerUseRuntimeContext,
    pub signal: Option<CancelToken>,
}

/// An error is the text of what the original throws.
pub trait ComputerUseRuntime: Send + Sync {
    fn execute(&self, input: ComputerUseRuntimeExecuteInput) -> Result<Value, String>;

    fn close_session(&self, context: &ComputerUseRuntimeContext) -> Result<(), String>;

    fn dispose(&self) -> Result<(), String>;
}

/// Sees to it that the broker of the library runs.
pub type EnsureBrokerAvailable = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

#[derive(Clone, Default)]
pub struct ComputerUseRuntimeOptions {
    pub broker_socket_path: Option<String>,
    pub refresh_marker_path: Option<String>,
    pub ensure_broker_available: Option<EnsureBrokerAvailable>,
    pub env: Option<BTreeMap<String, Option<String>>>,
}

struct UnavailableRuntime;

impl ComputerUseRuntime for UnavailableRuntime {
    fn execute(&self, _input: ComputerUseRuntimeExecuteInput) -> Result<Value, String> {
        Ok(json!({
            "content": [{ "type": "text", "text": UNAVAILABLE_TEXT }],
            "isError": true,
        }))
    }

    fn close_session(&self, _context: &ComputerUseRuntimeContext) -> Result<(), String> {
        Ok(())
    }

    fn dispose(&self) -> Result<(), String> {
        Ok(())
    }
}

pub fn create_computer_use_runtime(
    _options: Option<ComputerUseRuntimeOptions>,
) -> Arc<dyn ComputerUseRuntime> {
    Arc::new(UnavailableRuntime)
}
