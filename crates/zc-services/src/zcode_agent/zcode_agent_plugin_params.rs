//! Port of `packages/services/src/zcode-agent/zcodeAgentPluginParams.ts` (241 lines).
//!
//! The parameters of the agent service's plugin, MCP, plugin UI and automation calls.
//!
//! Types only, proven by the files that use them. In the original they cross the RPC channel
//! between the interface and the host; here a caller hands them over in the same process, so they
//! have no JSON form.
//!
//! An interface that extends another holds it as a field: `workspace` for
//! [`ZCodeAgentWorkspaceTarget`], `target` for [`ZCodeAgentPluginMutationTarget`], `app` for
//! [`ZCodeAgentAppToolInstanceForUiParams`], `call` for [`ZCodeAgentAppToolCallForUiParams`].
//!
//! The unions the original writes in place are the types zc_shared has for them:
//! `"user" | "workspace"` is [`ZCodePluginScope`], the client mode [`V4ClientMode`], the delivery
//! kind [`ZCodeDeliveryKind`]. Names added here: [`ZCodeAgentPluginMutationTelemetry`] with its
//! three enums, and [`ZCodeAgentAppToolCallError`]. This port sends no telemetry; the field is the
//! caller's description of where a change came from.
//!
//! Five types have no Debug, because they can hold a key or a token, and no log line or error text
//! may show one: [`ZCodeAgentConfigurePluginParams`] (the options of a plugin),
//! [`ZCodeAgentListMcpServerStatusesParams`] (the environment and the headers of an MCP server),
//! [`ZCodeAgentAddPluginMarketplaceParams`] and [`ZCodeAgentValidatePluginParams`] (an address),
//! [`ZCodeAgentCallMcpToolForUiParams`] (the arguments of a call).

use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_shared::automation_types::ZCodeAutomationScheduleRule;
use zc_shared::mcp::ZCodeAgentMcpServer;
use zc_shared::mcp_apps::app_tools::{McpAppsAppToolCallResult, McpAppsAppToolDescriptor};
use zc_shared::mcp_apps::instance::McpAppInstance;
use zc_shared::model_selection::ModelSelection;
use zc_shared::zcode_protocol::index::{ZCodeMcpListMode, ZCodePluginScope};
use zc_shared::zcode_protocol_legacy_types::ZCodeDeliveryKind;
use zc_shared::zcode_protocol_v4::transport::V4ClientMode;

/// The workspace a call is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentWorkspaceTarget {
    /// The workspace path.
    pub workspace_path: String,
    /// The identity of a remote workspace.
    pub workspace_identity: Option<String>,
    /// The runtime session of a remote workspace; it isolates and routes, and never stands in for
    /// `workspace_path`.
    pub remote_session_id: Option<String>,
}

/// Where in the interface a plugin change began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZCodeAgentPluginMutationEntry {
    /// `"store_list"`
    StoreList,
    /// `"store_detail"`
    StoreDetail,
    /// `"side_pane_market"`
    SidePaneMarket,
    /// `"recommended_prompt"`
    RecommendedPrompt,
    /// `"recommended_ui"`
    RecommendedUi,
    /// `"component_settings"`
    ComponentSettings,
}

/// The kind of client a plugin change came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZCodeAgentPluginMutationClientKind {
    /// `"desktop"`
    Desktop,
    /// `"mobile"`
    Mobile,
}

/// What set a plugin change off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZCodeAgentPluginMutationTrigger {
    /// `"user"`
    User,
    /// `"automatic"`
    Automatic,
    /// `"dependency"`
    Dependency,
    /// `"restore"`
    Restore,
    /// `"sync"`
    Sync,
}

/// Where a plugin change came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ZCodeAgentPluginMutationTelemetry {
    /// The place in the interface.
    pub entry: Option<ZCodeAgentPluginMutationEntry>,
    /// The kind of client.
    pub client_kind: Option<ZCodeAgentPluginMutationClientKind>,
    /// The cause.
    pub trigger: Option<ZCodeAgentPluginMutationTrigger>,
}

/// The workspace a plugin change is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentPluginMutationTarget {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// For the host alone; never handed to the CLI.
    pub telemetry: Option<ZCodeAgentPluginMutationTelemetry>,
}

/// Asks for the plugins as a workspace sees them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentPluginViewParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The configuration to read.
    pub config_scope: Option<ZCodePluginScope>,
}

/// Asks for the state of the MCP servers. No Debug: a server's environment and headers can hold a
/// key or a token.
#[derive(Clone, Default, PartialEq)]
pub struct ZCodeAgentListMcpServerStatusesParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The servers to ask about.
    pub mcp_servers: Option<Vec<ZCodeAgentMcpServer>>,
    /// How the list is made.
    pub mode: Option<ZCodeMcpListMode>,
}

/// Adds a plugin marketplace. No Debug: its address can carry a token.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentAddPluginMarketplaceParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// Whether nothing is written.
    pub dry_run: Option<bool>,
    /// The operation, for its progress and its cancellation.
    pub operation_id: Option<String>,
    /// Where the marketplace comes from.
    pub source: String,
}

/// Removes a plugin marketplace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentRemovePluginMarketplaceParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// The marketplace.
    pub marketplace: String,
}

/// Updates one plugin marketplace, or all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentUpdatePluginMarketplaceParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// The marketplace.
    pub marketplace: Option<String>,
    /// The operation.
    pub operation_id: Option<String>,
}

/// Installs a plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentInstallPluginParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// Whether nothing is written.
    pub dry_run: Option<bool>,
    /// The marketplace.
    pub marketplace: String,
    /// The operation.
    pub operation_id: Option<String>,
    /// The plugin.
    pub plugin_name: String,
    /// The configuration that enables it.
    pub scope: Option<ZCodePluginScope>,
}

/// Cancels a running plugin operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentCancelPluginOperationParams {
    /// The operation.
    pub operation_id: String,
}

/// Uninstalls a plugin, named by its id or by marketplace and name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentUninstallPluginParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// The marketplace.
    pub marketplace: Option<String>,
    /// The plugin's id.
    pub plugin_id: Option<String>,
    /// The plugin's name.
    pub plugin_name: Option<String>,
    /// Whether its cached files go too.
    pub remove_cache: Option<bool>,
}

/// Updates one plugin, or those of a marketplace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentUpdatePluginParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// The plugin's id.
    pub plugin_id: Option<String>,
    /// The marketplace.
    pub marketplace: Option<String>,
}

/// Brings a built-in plugin back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentRestoreBuiltinPluginParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// The plugin's id.
    pub plugin_id: String,
}

/// Sets the options of a plugin. No Debug: the options can hold its key or token.
#[derive(Clone, Default, PartialEq)]
pub struct ZCodeAgentConfigurePluginParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// The options to remove.
    pub clear_option_keys: Option<Vec<String>>,
    /// Whether nothing is written.
    pub dry_run: Option<bool>,
    /// The options to set.
    pub options: Map<String, Value>,
    /// The plugin's id.
    pub plugin_id: String,
    /// The configuration to write.
    pub scope: Option<ZCodePluginScope>,
}

/// Removes the configuration of a plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentResetPluginConfigParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// The plugin's id.
    pub plugin_id: String,
    /// The configuration to write.
    pub scope: Option<ZCodePluginScope>,
}

/// Checks a plugin, named by its source or by marketplace and name. No Debug: the source can be an
/// address that carries a token.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentValidatePluginParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The marketplace.
    pub marketplace: Option<String>,
    /// The plugin's name.
    pub plugin_name: Option<String>,
    /// Where the plugin lies.
    pub source: Option<String>,
}

/// Asks for the description of a plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentDescribePluginParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The marketplace.
    pub marketplace: String,
    /// The plugin's name.
    pub plugin_name: String,
}

/// Switches a plugin on or off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentSetPluginEnabledParams {
    /// The target.
    pub target: ZCodeAgentPluginMutationTarget,
    /// Whether the plugin is on.
    pub enabled: bool,
    /// The operation.
    pub operation_id: Option<String>,
    /// The plugin's id.
    pub plugin_id: String,
    /// The configuration to write.
    pub scope: Option<ZCodePluginScope>,
}

/// Asks for the catalog of plugins a conversation can name. With a session it is the session's own
/// frozen catalog, asked of the workspace client that holds the session; without one it is the
/// workspace's current catalog, for the picker of a new draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentPluginReferenceCatalogParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The session.
    pub session_id: Option<String>,
}

/// Asks for the catalog of skills the composer offers. As with plugins, the session tells the
/// snapshot of a resident session's runtime from the workspace's current directory; the settings'
/// management directory takes no part.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentSkillReferenceCatalogParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The session.
    pub session_id: Option<String>,
}

/// Plugin UI: reads a `ui://` resource for the interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentReadMcpResourceParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The app instance that asks.
    pub instance: McpAppInstance,
    /// The session.
    pub session_id: String,
    /// The plugin's id.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The resource.
    pub uri: String,
}

/// `resources/read` from a plugin's page: the parameters of [`ZCodeAgentReadMcpResourceParams`],
/// with a result limited to 8 MiB and to the allowed MIME types.
pub type ZCodeAgentReadMcpResourceForUiParams = ZCodeAgentReadMcpResourceParams;

/// Plugin UI: a page calls a tool of its own plugin. The call passes no approval; the agent's
/// catalog decides whose tool it is and refuses what it does not know. No Debug: the arguments are
/// whatever a user or a model wrote.
#[derive(Clone, PartialEq)]
pub struct ZCodeAgentCallMcpToolForUiParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The app instance that asks.
    pub instance: McpAppInstance,
    /// The session.
    pub session_id: String,
    /// The plugin's id.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The tool.
    pub tool_name: String,
    /// The tool's arguments.
    pub arguments: Option<Map<String, Value>>,
    /// The call's id, made by the host, for [`ZCodeAgentCancelMcpToolCallForUiParams`].
    pub call_id: String,
}

/// `resources/list` and `resources/templates/list` from a plugin's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentListMcpResourcesForUiParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The app instance that asks.
    pub instance: McpAppInstance,
    /// The session.
    pub session_id: String,
    /// The plugin's id.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// Where the next page begins.
    pub cursor: Option<String>,
}

/// Tools an app provides: an instance is a session, a sandbox scope and a generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentAppToolInstanceForUiParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The app instance.
    pub instance: McpAppInstance,
    /// The session.
    pub session_id: String,
    /// The plugin's id.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The sandbox scope.
    pub scope_id: String,
    /// The generation of the instance.
    pub generation: u64,
}

/// Registers the tools an app provides.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeAgentRegisterAppToolsForUiParams {
    /// The app.
    pub app: ZCodeAgentAppToolInstanceForUiParams,
    /// Its tools.
    pub tools: Vec<McpAppsAppToolDescriptor>,
}

/// Names a call of a tool an app provides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentAppToolCallForUiParams {
    /// The app.
    pub app: ZCodeAgentAppToolInstanceForUiParams,
    /// The call.
    pub call_id: String,
}

/// The error an app answers a tool call with (`{ message: string }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentAppToolCallError {
    /// The message.
    pub message: String,
}

/// Answers a call of a tool an app provides.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeAgentResolveAppToolCallForUiParams {
    /// The call.
    pub call: ZCodeAgentAppToolCallForUiParams,
    /// The result.
    pub result: Option<McpAppsAppToolCallResult>,
    /// The error.
    pub error: Option<ZCodeAgentAppToolCallError>,
}

/// `subscribe` and `unsubscribe` of a resource from a plugin's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentMcpResourceSubscriptionForUiParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The app instance that asks.
    pub instance: McpAppInstance,
    /// The session.
    pub session_id: String,
    /// The plugin's id.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The sandbox scope.
    pub scope_id: String,
    /// The generation of the instance.
    pub generation: u64,
    /// The resource.
    pub uri: String,
}

/// Cancels a tool call a plugin's page made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentCancelMcpToolCallForUiParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The app instance that asks.
    pub instance: McpAppInstance,
    /// The session.
    pub session_id: String,
    /// The plugin's id.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The call.
    pub call_id: String,
}

/// Resolves a suggested plugin to one a conversation can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentResolveSuggestedPluginReferenceParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The plugin's stable id.
    pub stable_id: String,
    /// The operation.
    pub operation_id: String,
    /// The client that asks.
    pub client_mode: V4ClientMode,
    /// How that client receives deliveries.
    pub delivery_kind: ZCodeDeliveryKind,
}

/// Creates an automation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZCodeAgentCreateAutomationParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The project; `null` for none.
    pub project_id: Maybe<String>,
    /// The title.
    pub title: String,
    /// The schedule as a cron expression.
    pub cron_expr: String,
    /// The delay of a run that is given relative to now.
    pub relative_delay_minutes: Option<u64>,
    /// The prompt each run sends.
    pub prompt: String,
    /// The model.
    pub model_selection: Option<ModelSelection>,
    /// The mode.
    pub mode: Option<String>,
    /// Whether it runs again and again.
    pub recurring: Option<bool>,
    /// After how many runs it ends.
    pub max_runs: Option<u64>,
    /// When it ends, in milliseconds since the epoch.
    pub end_at: Option<i64>,
    /// The schedule as the user chose it.
    pub schedule_rule: Option<ZCodeAutomationScheduleRule>,
}

/// Changes an automation: an absent field stays, `null` clears it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZCodeAgentUpdateAutomationParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The automation.
    pub automation_id: String,
    /// The title.
    pub title: Option<String>,
    /// The schedule as a cron expression.
    pub cron_expr: Option<String>,
    /// The prompt.
    pub prompt: Option<String>,
    /// The model.
    pub model_selection: Maybe<ModelSelection>,
    /// The mode.
    pub mode: Maybe<String>,
    /// Whether it runs again and again.
    pub recurring: Option<bool>,
    /// After how many runs it ends.
    pub max_runs: Maybe<u64>,
    /// When it ends, in milliseconds since the epoch.
    pub end_at: Maybe<i64>,
    /// The schedule as the user chose it.
    pub schedule_rule: Maybe<ZCodeAutomationScheduleRule>,
    /// Whether the user changed the schedule by hand.
    pub schedule_edited_by_user: Option<bool>,
}

/// Names an automation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentAutomationIdParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The automation.
    pub automation_id: String,
}

/// Switches an automation on or off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentSetAutomationEnabledParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The automation.
    pub automation_id: String,
    /// Whether it is on.
    pub enabled: bool,
}

/// Deletes the record of one run of an automation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeAgentDeleteAutomationRunParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The run.
    pub run_id: String,
}
