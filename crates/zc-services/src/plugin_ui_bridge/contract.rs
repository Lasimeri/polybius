//! Port of `packages/services/src/plugin-ui-bridge/contract.ts` (135 lines): the bridge between a
//! plugin's own interface and the agent. A screen depends on this service alone and does not call
//! the agent service.
//!
//! What the original writes as `extends PluginUiPluginScope` is a member `scope`. Names added for
//! types the original writes in place: [`PluginUiResourceTemplate`],
//! [`PluginUiCancelToolCallResult`].
//!
//! Differences:
//! - [`IPluginUiBridgeService::prepare_sandbox`], `call_tool`, `read_resource`, `list_resources`,
//!   `list_resource_templates` and `subscribe_resource` take a cancel token, for they wait on a
//!   plugin's server, which can be another machine. For `call_tool` it is the original's signal.
//!   The other six methods take none.
//! - `structuredContent` keeps null and absent apart, as the original does.
//!
//! No Debug: every type but [`PluginUiWorkspaceTarget`] and [`PluginUiCancelToolCallResult`]. The
//! scope holds the secret of an app's instance, a call holds free arguments, and the results hold
//! addresses and free content of a plugin's server.
//!
//! Proven by the `result` and `descriptor` rows of lanes/t26/plugin_ui_bridge_probe.out: the
//! answers of the original's own service over a double of the agent (node 26.15.0; 24.14.0, which
//! the original pins, is not measured). The parameters and the trait are proven by the files that
//! use them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::mcp_apps::contract::{McpToolUiCsp, PluginSandboxHandle};
use zc_shared::mcp_apps::instance::McpAppInstance;
use zc_shared::zcode_protocol::index::ZCodePluginUiSurface;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// Which workspace is meant, as in the other methods of the agent service: the identity says which
/// one it is, the path where it lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginUiWorkspaceTarget {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
}

/// What every request of a plugin's interface belongs to: one session, one plugin, one server.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiPluginScope {
    pub workspace: PluginUiWorkspaceTarget,
    pub instance: McpAppInstance,
    pub session_id: String,
    pub plugin_id: String,
    /// The namespaced server (`plugin:<name>:<server>`) of the tool's interface or of the surface;
    /// the agent checks by its catalog that it belongs to the plugin.
    pub server_name: String,
}

/// What [`IPluginUiBridgeService::prepare_sandbox`] is given: a scope without an instance, for the
/// call opens one.
#[derive(Clone, PartialEq)]
pub struct PluginUiPrepareSandboxParams {
    pub workspace: PluginUiWorkspaceTarget,
    pub session_id: String,
    pub plugin_id: String,
    pub server_name: String,
    /// The scope of the sandbox: `tool:<toolCallId>` for the card of a tool, `surface:<surfaceId>`
    /// for a panel.
    pub scope_id: String,
    pub resource_uri: String,
    /// The window that asks; the attachment of the view is checked against it.
    pub owner_web_contents_id: i64,
    /// What the tool itself declares. It is only a fallback: what the `ui://` resource says of
    /// itself holds, and the bridge reads and prefers it. A plugin's declaration is trusted.
    pub csp: Option<McpToolUiCsp>,
    pub prefers_border: Option<bool>,
}

/// What [`IPluginUiBridgeService::call_tool`] is given.
#[derive(Clone, PartialEq)]
pub struct PluginUiCallToolParams {
    pub scope: PluginUiPluginScope,
    pub tool_name: String,
    pub arguments: Option<Map<String, Value>>,
    /// Made by the host; `cancel_tool_call` names the call by it when a card is taken down.
    pub call_id: String,
}

/// What [`IPluginUiBridgeService::cancel_tool_call`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiCancelToolCallParams {
    pub scope: PluginUiPluginScope,
    pub call_id: String,
}

/// Whether a call was cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginUiCancelToolCallResult {
    /// False when the call has ended already or is not known.
    pub cancelled: bool,
}

/// The answer of a tool.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiCallToolResult {
    pub content: Vec<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub structured_content: Maybe<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// What [`IPluginUiBridgeService::read_resource`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiReadResourceParams {
    pub scope: PluginUiPluginScope,
    pub uri: String,
}

/// One content of a resource.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceContent {
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

/// What a plugin's page gets for its `resources/read`, in the shape that MCP gives it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginUiReadResourceResult {
    pub contents: Vec<PluginUiResourceContent>,
}

/// What the two lists are asked for.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiListResourcesParams {
    pub scope: PluginUiPluginScope,
    /// Handed on as the server gave it.
    pub cursor: Option<String>,
}

/// A resource of a plugin's server.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceDescriptor {
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// The resources of a server, in the shape that MCP gives them.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiListResourcesResult {
    pub resources: Vec<PluginUiResourceDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// A template of resources: a [`PluginUiResourceDescriptor`] with a template in the place of the
/// address.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceTemplate {
    pub uri_template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// The templates of a server, in the shape that MCP gives them.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiListResourceTemplatesResult {
    pub resource_templates: Vec<PluginUiResourceTemplate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// A subscription and its end. The subscriber is the session, the scope of the sandbox and the
/// generation of the instance together. The agent counts the subscribers of a server's address, and
/// a dispose ends only those of its own generation. A server that offers no subscriptions makes the
/// agent answer the error -32001.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiResourceSubscriptionParams {
    pub scope: PluginUiPluginScope,
    pub scope_id: String,
    pub generation: u64,
    pub uri: String,
}

/// A panel of a plugin in a workspace (`ui.surfaces[]` of its manifest).
pub type PluginUiSurfaceEntry = ZCodePluginUiSurface;

pub trait IPluginUiBridgeService: Send + Sync {
    fn validate_instance(&self, params: &PluginUiPluginScope) -> Result<(), SharedError>;

    fn recycle_instance(&self, params: &PluginUiPluginScope) -> Result<bool, SharedError>;

    fn close_instance(&self, params: &PluginUiPluginScope) -> Result<(), SharedError>;

    /// The window, the workspace, the session, the plugin and the scope name a sandbox: the same
    /// five give the same `sandbox_id` again with a higher `init_id`. Calls at the same time for one
    /// instance and one resource share the reading, the registration and its `init_id`, also where
    /// their scopes differ (the original's comment says otherwise, its rows show this); calls one
    /// after the other read it again, so that the newest page is shown. The
    /// `resource_meta` of the handle holds what the resource says of its border and its height.
    fn prepare_sandbox(
        &self,
        params: &PluginUiPrepareSandboxParams,
        cancel: &CancelToken,
    ) -> Result<PluginSandboxHandle, SharedError>;

    fn call_tool(
        &self,
        params: &PluginUiCallToolParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiCallToolResult, SharedError>;

    /// Cancels a call that is running, by its id: a request of its own, for a caller that holds no
    /// token of the call. The agent hands it on to its MCP client.
    fn cancel_tool_call(
        &self,
        params: &PluginUiCancelToolCallParams,
    ) -> Result<PluginUiCancelToolCallResult, SharedError>;

    fn read_resource(
        &self,
        params: &PluginUiReadResourceParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiReadResourceResult, SharedError>;

    /// The lists and the subscriptions, like `read_resource`, reach only servers of the same
    /// plugin; the agent checks it.
    fn list_resources(
        &self,
        params: &PluginUiListResourcesParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiListResourcesResult, SharedError>;

    fn list_resource_templates(
        &self,
        params: &PluginUiListResourcesParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiListResourceTemplatesResult, SharedError>;

    fn subscribe_resource(
        &self,
        params: &PluginUiResourceSubscriptionParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn unsubscribe_resource(
        &self,
        params: &PluginUiResourceSubscriptionParams,
    ) -> Result<(), SharedError>;

    /// The panels of the enabled plugins. Nothing is kept: a screen asks again after a plugin was
    /// switched on or off.
    fn list_surfaces(
        &self,
        params: &PluginUiWorkspaceTarget,
    ) -> Result<Vec<PluginUiSurfaceEntry>, SharedError>;
}

pub const I_PLUGIN_UI_BRIDGE_SERVICE: ServiceDescriptor<dyn IPluginUiBridgeService> =
    create_service_descriptor(ServiceChannels::PluginUiBridge.as_str());

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use serde_json::Value;

    use super::{
        I_PLUGIN_UI_BRIDGE_SERVICE, PluginUiCallToolResult, PluginUiCancelToolCallResult,
        PluginUiListResourceTemplatesResult, PluginUiListResourcesResult,
        PluginUiReadResourceResult,
    };

    const RECORD: &str = include_str!("../../../../lanes/t26/plugin_ui_bridge_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// Whether the port's type reads the answer and writes it again, equal.
    fn is_written_again<T: DeserializeOwned + Serialize>(result: &Value) -> bool {
        serde_json::from_value::<T>(result.clone())
            .and_then(serde_json::to_value)
            .is_ok_and(|written| &written == result)
    }

    #[test]
    fn the_answers_of_the_original_are_read_and_written_again() {
        let rows = rows("result");
        assert!(!rows.is_empty());
        let failed: Vec<String> = rows
            .iter()
            .filter(|row| {
                let result = &row["result"];
                !match row["method"].as_str() {
                    Some("callTool") => is_written_again::<PluginUiCallToolResult>(result),
                    Some("cancelToolCall") => {
                        is_written_again::<PluginUiCancelToolCallResult>(result)
                    }
                    Some("readResource") => is_written_again::<PluginUiReadResourceResult>(result),
                    Some("listResources") => {
                        is_written_again::<PluginUiListResourcesResult>(result)
                    }
                    Some("listResourceTemplates") => {
                        is_written_again::<PluginUiListResourceTemplatesResult>(result)
                    }
                    _ => false,
                }
            })
            .map(|row| format!("{} {}", row["method"], row["form"]))
            .collect();
        assert!(failed.is_empty(), "rows: {}", failed.join(", "));
    }

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = rows("descriptor").pop().expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_PLUGIN_UI_BRIDGE_SERVICE.channel_name
        );
    }
}
