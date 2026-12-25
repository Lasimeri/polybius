//! Port of `packages/shared/src/mcp.ts`: the MCP (Model Context Protocol) types of ZCode, the
//! zcode-cua server matcher and the conversion of a stored server configuration into the server
//! DTO the ZCode Agent takes.
//!
//! Differences from the TypeScript:
//! - [`McpServerConfig`] has an index signature (`[key: string]: any`) in TypeScript: its named
//!   fields are typed here and every other key lands in `extra` (`alwaysLoad`, `timeoutMs`,
//!   `isolation`, `protocolVersion` and provider specific keys are read from there, as the
//!   TypeScript reads them through the index signature). `oauth` is kept as JSON because the
//!   conversion validates it at run time (`isValidMcpOAuthConfig`) instead of trusting the type.
//! - `Record<string, string>` is [`WireRecord<String>`] (input order kept), `Date` is milliseconds.
//! - The fields of [`ZCodeAgentMcpServer`] follow the key order of the objects the conversion
//!   builds (that order reaches the wire); the TypeScript declaration lists them differently.
//! - The Windows check (`process.platform === "win32"` or the browser platform) is
//!   `cfg!(windows)`.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_net::url::address_for_message;

use crate::remote_target::presence;
use crate::settings_source::SettingsDirectoryLocation;
use crate::zcode_protocol::index::{
    McpServerFailureKind, WireRecord, ZCodeMcpIsolation, ZCodeMcpProtocolVersion,
    ZCodeMcpRemoteTransport, ZCodeMcpServerAuthorization, ZCodeProtocolMcpEntry,
};

// The identity constants of the CUA official plugin (ported from feat; shared by the UI settings
// panel and bootstrap so the literals cannot drift).
/// The plugin id of the official Computer Use plugin.
pub const ZCODE_CUA_OFFICIAL_PLUGIN_ID: &str = "computer-use@zcode-plugins-official";
// The CUA server identity strings (ported from feat mcp.ts): server key = the tool prefix segment
// the model sees (deliberately without zcode-); namespace name = the runtime namespace of the
// official plugin, plugin:<pluginId>:<serverKey>.
/// The runtime namespace of the official Computer Use MCP server.
pub const ZCODE_CUA_OFFICIAL_MCP_NAMESPACE_NAME: &str = "plugin:computer-use:computer-use";
// The plugin identity env key: the resolver (adapters/src/plugins/mcp.ts) writes loaded.id
// authoritatively and manifest/user env cannot override it. bootstrap and
// cli/plugin-host-command.ts reuse this constant to recognise the official zcode-cua plugin
// server, so the literal cannot drift.
/// The environment variable that carries the plugin id to a plugin MCP server.
pub const ZCODE_PLUGIN_ID_ENV_KEY: &str = "ZCODE_PLUGIN_ID";

crate::wire_string_enum! {
    /// Where an MCP server configuration comes from (`McpSource`).
    pub enum McpSource {
        /// The ZCode configuration.
        Mcp = "mcp",
        /// The ZCode Agent configuration.
        Zcodeagentmcp = "zcodeagentmcp",
        /// The Claude CLI configuration.
        Claudeclimcp = "claudeclimcp",
        /// The Gemini CLI configuration.
        Geminiclimcp = "geminiclimcp",
        /// The Codex CLI configuration.
        Codexclimcp = "codexclimcp",
        /// The OpenCode configuration.
        Opencodemcp = "opencodemcp",
    }
}

crate::wire_string_enum! {
    /// A CLI source of MCP server configurations (`CliMcpSource`: every source but `mcp`).
    pub enum CliMcpSource {
        /// The ZCode Agent configuration.
        Zcodeagentmcp = "zcodeagentmcp",
        /// The Claude CLI configuration.
        Claudeclimcp = "claudeclimcp",
        /// The Gemini CLI configuration.
        Geminiclimcp = "geminiclimcp",
        /// The Codex CLI configuration.
        Codexclimcp = "codexclimcp",
        /// The OpenCode configuration.
        Opencodemcp = "opencodemcp",
    }
}

crate::wire_string_enum! {
    /// The scope of an MCP server configuration (`McpScope`).
    pub enum McpScope {
        /// Shared by all agents.
        Common = "common",
        /// The user.
        User = "user",
        /// The workspace.
        Workspace = "workspace",
    }
}

crate::wire_string_enum! {
    /// The format of an MCP configuration file (`McpFileFormat`).
    pub enum McpFileFormat {
        /// JSON.
        Json = "json",
        /// TOML.
        Toml = "toml",
    }
}

/// The length of a text that can hold a secret, for a debug text.
struct Length(usize);

impl fmt::Debug for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// The length of a JSON value, for a debug text: of a text its own, else that of its JSON.
fn value_length(value: &Value) -> Length {
    match value {
        Value::String(text) => Length(text.len()),
        other => Length(other.to_string().len()),
    }
}

/// The names of an environment or of headers with the length of each value, for a debug text.
struct NamedLengths<'a>(Vec<(&'a str, Length)>);

impl fmt::Debug for NamedLengths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let entries = self.0.iter().map(|(name, length)| (name, length));
        f.debug_map().entries(entries).finish()
    }
}

fn record_lengths(record: &WireRecord<String>) -> NamedLengths<'_> {
    let entries = record.0.iter();
    NamedLengths(
        entries
            .map(|(name, value)| (name.as_str(), Length(value.len())))
            .collect(),
    )
}

/// The count of arguments with the length of each, for a debug text.
struct ArgumentLengths<'a>(&'a [String]);

impl fmt::Debug for ArgumentLengths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ", self.0.len())?;
        let lengths = self.0.iter().map(|argument| Length(argument.len()));
        f.debug_list().entries(lengths).finish()
    }
}

/// The configuration of one MCP server (`McpServerConfig`). Its debug text holds no secret: keys
/// are present or absent, the API endpoint is cut, the other carriers are named by their lengths
/// (the server's address too: its path can hold a key).
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    /// The transport: stdio, http, sse, streamableHttp and so on.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    /// The HTTP/SSE server URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The stdio server command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The stdio server arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// The stdio server environment variables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<WireRecord<String>>,
    /// The HTTP/SSE server request headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<WireRecord<String>>,
    /// The old field kept for compatibility: historic BigModel MCP configurations write the
    /// authentication headers here.
    #[serde(
        rename = "http_headers",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub http_headers: Option<WireRecord<String>>,
    /// The HTTP/SSE OAuth machine credential configuration (validated on conversion).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<Value>,
    /// Linear: the API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Linear: the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Linear: the issue type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue_type: Option<String>,
    /// Figma: the personal access token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_access_token: Option<String>,
    /// Figma: the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    /// Figma: the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    /// Sentry: the organization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization_name: Option<String>,
    /// Sentry: the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// Sentry: the DSN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsn: Option<String>,
    /// Context7: the API endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_endpoint: Option<String>,
    /// Every other key (the index signature).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl fmt::Debug for McpServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let address = |url: &Option<String>| url.as_deref().map(address_for_message);
        let command = self.command.as_ref();
        let extra = self.extra.iter();
        let extra = extra.map(|(name, value)| (name.as_str(), value_length(value)));
        let token = presence(&self.personal_access_token);
        f.debug_struct("McpServerConfig")
            .field("type_", &self.type_)
            .field("url", &self.url.as_ref().map(|url| Length(url.len())))
            .field("command", &command.map(|text| Length(text.len())))
            .field("args", &self.args.as_deref().map(ArgumentLengths))
            .field("env", &self.env.as_ref().map(record_lengths))
            .field("headers", &self.headers.as_ref().map(record_lengths))
            .field(
                "http_headers",
                &self.http_headers.as_ref().map(record_lengths),
            )
            .field("oauth", &self.oauth.as_ref().map(value_length))
            .field("api_key", &format_args!("{}", presence(&self.api_key)))
            .field("project_id", &self.project_id)
            .field("issue_type", &self.issue_type)
            .field("personal_access_token", &format_args!("{token}"))
            .field("file_id", &self.file_id)
            .field("node_id", &self.node_id)
            .field("organization_name", &self.organization_name)
            .field("project_name", &self.project_name)
            .field("dsn", &format_args!("{}", presence(&self.dsn)))
            .field("api_endpoint", &address(&self.api_endpoint))
            .field("extra", &NamedLengths(extra.collect()))
            .finish()
    }
}

crate::wire_string_enum! {
    /// The connection state of an MCP server (`McpServerStatus`).
    pub enum McpServerStatus {
        /// Connected.
        Connected = "connected",
        /// Disconnected.
        Disconnected = "disconnected",
        /// Failed.
        Error = "error",
        /// Connecting.
        Connecting = "connecting",
        /// Not known.
        Unknown = "unknown",
    }
}

/// The MCP configuration of a CLI (`CliMcpConfig`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliMcpConfig {
    /// The servers by name.
    pub mcp_servers: WireRecord<McpServerConfig>,
    /// The servers of every project, by project path and name.
    pub projects: WireRecord<WireRecord<McpServerConfig>>,
}

crate::wire_string_enum! {
    /// What a CLI MCP save does.
    pub enum SaveCliMcpAction {
        /// Insert or update.
        Upsert = "upsert",
        /// Delete.
        Delete = "delete",
        /// Enable or disable.
        SetEnabled = "set-enabled",
    }
}

/// A request to save a CLI MCP server into the user directory
/// (`SaveCliMcpToUserDirectoryRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCliMcpToUserDirectoryRequest {
    /// The action.
    pub action: SaveCliMcpAction,
    /// The CLI.
    pub source: CliMcpSource,
    /// The server name.
    pub name: String,
    /// The configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<McpServerConfig>,
    /// Whether the server is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// The settings directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<SettingsDirectoryLocation>,
}

/// The file a native MCP server configuration lives in (`NativeMcpFileReference`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMcpFileReference {
    /// The format.
    pub format: McpFileFormat,
    /// The file.
    pub file_path: String,
}

/// One native MCP server configuration (`NativeMcpServerRecord`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMcpServerRecord {
    /// The source.
    pub source: McpSource,
    /// The scope.
    pub scope: McpScope,
    /// The server name.
    pub name: String,
    /// The configuration.
    pub config: McpServerConfig,
    /// Whether the server is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// The settings directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<SettingsDirectoryLocation>,
    /// The file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<NativeMcpFileReference>,
}

/// A request to load the CLI MCP servers of the user directory
/// (`LoadCliMcpFromUserDirectoryRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadCliMcpFromUserDirectoryRequest {
    /// The workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
}

/// The CLI MCP servers of the user directory (`LoadCliMcpFromUserDirectoryResult`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LoadCliMcpFromUserDirectoryResult {
    /// The servers.
    pub servers: Vec<NativeMcpServerRecord>,
}

/// A request to migrate the legacy common MCP servers (`MigrateLegacyCommonMcpRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrateLegacyCommonMcpRequest {
    /// The legacy storage directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_storage_dir: Option<String>,
}

/// The result of migrating the legacy common MCP servers (`MigrateLegacyCommonMcpResult`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrateLegacyCommonMcpResult {
    /// The servers by name.
    pub servers: WireRecord<McpServerConfig>,
    /// The file they came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// The number of MCP configurations found in the old data.
    pub total_count: u64,
    /// The number imported.
    pub imported_count: u64,
    /// The number skipped because they already existed.
    pub skipped_count: u64,
}

/// The ZCode MCP servers of the `mcp` source.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConfigServers {
    /// The servers by name.
    pub mcp_servers: WireRecord<McpServerConfig>,
}

/// The MCP configuration of every source (`McpConfig`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct McpConfig {
    /// The ZCode servers.
    pub mcp: McpConfigServers,
    /// The ZCode Agent servers.
    pub zcodeagentmcp: CliMcpConfig,
    /// The Claude CLI servers.
    pub claudeclimcp: CliMcpConfig,
    /// The Gemini CLI servers.
    pub geminiclimcp: CliMcpConfig,
    /// The Codex CLI servers.
    pub codexclimcp: CliMcpConfig,
    /// The OpenCode servers.
    pub opencodemcp: CliMcpConfig,
}

/// An MCP server as the app shows it (`ZCodeMcpServer`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpServer {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The configuration.
    pub config: McpServerConfig,
    /// Whether it is enabled.
    pub enabled: bool,
    /// Whether it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<bool>,
    /// The connection state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<McpServerStatus>,
    /// When it last connected (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected: Option<i64>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The failure kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_kind: Option<McpServerFailureKind>,
    /// The request id reported by the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_request_id: Option<String>,
    /// Tools offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_count: Option<u64>,
    /// A pending OAuth authorization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization: Option<ZCodeMcpServerAuthorization>,
    /// The source.
    pub source: McpSource,
    /// The project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// The scope.
    pub scope: McpScope,
    /// The settings directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<SettingsDirectoryLocation>,
    /// The file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<NativeMcpFileReference>,
}

/// One row of the MCP server list (`McpServerListItem`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerListItem {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The connection state.
    pub status: McpServerStatus,
    /// Whether it has a configuration.
    pub has_config: bool,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Tools offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_count: Option<u64>,
    /// The source.
    pub source: McpSource,
    /// The project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// The scope.
    pub scope: McpScope,
    /// The file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<NativeMcpFileReference>,
}

/// One tool reported by an MCP connection test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpTestTool {
    /// The tool.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The input schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Value>,
}

/// The server reported by an MCP connection test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTestServerInfo {
    /// The name.
    pub name: String,
    /// The version.
    pub version: String,
}

/// The result of an MCP connection test (`McpTestResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTestResult {
    /// Whether the test passed.
    pub success: bool,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<McpTestTool>>,
    /// The server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_info: Option<McpTestServerInfo>,
    /// The response time.
    #[serde(
        rename = "response_time",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub response_time: Option<f64>,
}

fn entry_lengths(entries: &[ZCodeProtocolMcpEntry]) -> NamedLengths<'_> {
    let entries = entries.iter();
    NamedLengths(
        entries
            .map(|entry| (entry.name.as_str(), Length(entry.value.len())))
            .collect(),
    )
}

/// A local (stdio) server of the ZCode Agent. Its debug text names the command, the arguments
/// and the values of the environment by their lengths.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAgentMcpStdioServer {
    /// The server name.
    pub name: String,
    /// The command.
    pub command: String,
    /// The arguments.
    pub args: Vec<String>,
    /// The environment.
    pub env: Vec<ZCodeProtocolMcpEntry>,
    /// Whether the tools load without deferral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_load: Option<bool>,
    /// The request timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// The isolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<ZCodeMcpIsolation>,
    /// The protocol version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<ZCodeMcpProtocolVersion>,
}

impl fmt::Debug for ZCodeAgentMcpStdioServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeAgentMcpStdioServer")
            .field("name", &self.name)
            .field("command", &Length(self.command.len()))
            .field("args", &ArgumentLengths(&self.args))
            .field("env", &entry_lengths(&self.env))
            .field("always_load", &self.always_load)
            .field("timeout_ms", &self.timeout_ms)
            .field("isolation", &self.isolation)
            .field("protocol_version", &self.protocol_version)
            .finish()
    }
}

/// A remote (HTTP or SSE) server of the ZCode Agent. Its debug text names the address, the values
/// of the headers and the OAuth configuration by their lengths.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAgentMcpRemoteServer {
    /// The server name.
    pub name: String,
    /// The transport.
    #[serde(rename = "type")]
    pub type_: ZCodeMcpRemoteTransport,
    /// The URL.
    pub url: String,
    /// The headers.
    pub headers: Vec<ZCodeProtocolMcpEntry>,
    /// The OAuth configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<Value>,
    /// Whether the tools load without deferral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_load: Option<bool>,
    /// The request timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// The isolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<ZCodeMcpIsolation>,
    /// The protocol version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<ZCodeMcpProtocolVersion>,
}

impl fmt::Debug for ZCodeAgentMcpRemoteServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeAgentMcpRemoteServer")
            .field("name", &self.name)
            .field("type_", &self.type_)
            .field("url", &Length(self.url.len()))
            .field("headers", &entry_lengths(&self.headers))
            .field("oauth", &self.oauth.as_ref().map(value_length))
            .field("always_load", &self.always_load)
            .field("timeout_ms", &self.timeout_ms)
            .field("isolation", &self.isolation)
            .field("protocol_version", &self.protocol_version)
            .finish()
    }
}

/// A server configuration as the ZCode Agent takes it (`ZCodeAgentMcpServer`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeAgentMcpServer {
    /// A local server.
    Stdio(ZCodeAgentMcpStdioServer),
    /// A remote server.
    Remote(ZCodeAgentMcpRemoteServer),
}

/// The client credentials OAuth configuration (`McpClientCredentialsOAuthConfig`). Its debug text
/// does not show the client secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "client_credentials", rename_all = "camelCase")]
pub struct McpClientCredentialsOAuthConfig {
    /// The client id.
    pub client_id: String,
    /// The client secret.
    pub client_secret: String,
    /// The client name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
    /// The scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

impl fmt::Debug for McpClientCredentialsOAuthConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpClientCredentialsOAuthConfig")
            .field("client_id", &self.client_id)
            .field("client_secret", &format_args!("present"))
            .field("client_name", &self.client_name)
            .field("scope", &self.scope)
            .finish()
    }
}

/// The authorization code OAuth configuration (`McpAuthorizationCodeOAuthConfig`). Its debug text
/// says only whether a client secret is there, and names the redirect path by its length.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "authorization_code", rename_all = "camelCase")]
pub struct McpAuthorizationCodeOAuthConfig {
    /// The client id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The client secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// The client name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
    /// The redirect path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_path: Option<String>,
    /// The scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

impl fmt::Debug for McpAuthorizationCodeOAuthConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secret = presence(&self.client_secret);
        let path = self.redirect_path.as_ref();
        f.debug_struct("McpAuthorizationCodeOAuthConfig")
            .field("client_id", &self.client_id)
            .field("client_secret", &format_args!("{secret}"))
            .field("client_name", &self.client_name)
            .field("redirect_path", &path.map(|path| Length(path.len())))
            .field("scope", &self.scope)
            .finish()
    }
}

/// The OAuth configuration of a remote MCP server (`McpOAuthConfig`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum McpOAuthConfig {
    /// The authorization code grant.
    AuthorizationCode(McpAuthorizationCodeOAuthConfig),
    /// The client credentials grant.
    ClientCredentials(McpClientCredentialsOAuthConfig),
}

/// The request headers of a server: `headers`, else the legacy `http_headers`.
pub fn get_mcp_server_request_headers(config: &McpServerConfig) -> Option<&WireRecord<String>> {
    config.headers.as_ref().or(config.http_headers.as_ref())
}

// The single source of truth for recognising the zcode-cua MCP server. The desktop product broker
// resolver (mcpBrokerInjection of @zcode/services) and the CLI bootstrap (mcp-config of
// apps/zcode-cli) must decide exactly alike; otherwise the same MCP configuration behaves
// differently per entry, the product broker may not be injected, and Python/uvx would hold the
// macOS TCC permission itself (breaking the fail-closed boundary). Changing this changes both.
fn zcode_cua_arg_leaf(value: &str) -> &str {
    // Strip trailing path separators before taking the leaf: splitting `.../zcode-cua/` directly
    // gives an empty leaf, a miss, and fail-open.
    let trimmed = value.trim_end_matches(['\\', '/']);
    trimmed.rsplit(['\\', '/']).next().unwrap_or(value)
}

// Whether one candidate is a package spec of zcode-cua. PyPI treats `_` and `-` alike, so
// underscores become dashes first (zcode_cua -> zcode-cua); covers `@version` of uv/npm,
// `==version` of pip, extras `[...]`, `.git`/`.git@` of git, and dotted submodules like
// `python -m zcode_cua.server` (`zcode-cua.<submodule>`). The fail-closed boundary prefers a false
// match to a miss; `zcode-cua-proxy` still does not match (a dash continues the name, it is not a
// `.`/`@`/`[`/`==` boundary).
fn matches_zcode_cua_spec(candidate: &str) -> bool {
    let c = candidate.replace('_', "-");
    c == "zcode-cua"
        || c.starts_with("zcode-cua[")
        || c.starts_with("zcode-cua@")
        || c.starts_with("zcode-cua==")
        // The `.` branch covers both `zcode-cua.git` / `zcode-cua.git@v1` and python submodules
        // like `zcode-cua.server`.
        || c.starts_with("zcode-cua.")
}

/// Whether the command of an MCP server points at zcode-cua. The same package spec rule as for
/// args (also comparing the path leaf) covers `command: "zcode-cua"`, `/opt/bin/zcode-cua` and a
/// package spec used directly as the command (`zcode-cua@1.2.3` and so on). The fail-closed
/// boundary prefers a false match to a miss.
pub fn is_zcode_cua_mcp_command(command: &str) -> bool {
    matches_zcode_cua_spec(command) || matches_zcode_cua_spec(zcode_cua_arg_leaf(command))
}

/// Whether one arg is a package spec of zcode-cua. Covers `zcode-cua`, `zcode-cua[macos]`,
/// `zcode-cua@1.2.3`, `zcode-cua==1.2.3`, `zcode_cua` and the git / local path forms
/// (`.../zcode-cua`, `zcode-cua.git`, `git+https://.../zcode-cua.git@v1`). Compares both the raw
/// value and the path leaf, covering `--from <path>` and `--from <git-url>`.
pub fn is_zcode_cua_mcp_package_arg(value: &str) -> bool {
    matches_zcode_cua_spec(value) || matches_zcode_cua_spec(zcode_cua_arg_leaf(value))
}

fn entries(record: &WireRecord<String>) -> Vec<ZCodeProtocolMcpEntry> {
    record
        .iter()
        .map(|(key, value)| ZCodeProtocolMcpEntry {
            name: key.clone(),
            value: value.clone(),
        })
        .collect()
}

/// Converts a stored server configuration into the DTO of the ZCode Agent; `None` when it is
/// neither a stdio server with a command nor a server with a URL.
pub fn convert_to_zcode_agent_mcp_server(
    name: &str,
    config: &McpServerConfig,
) -> Option<ZCodeAgentMcpServer> {
    convert_for_platform(name, config, cfg!(windows))
}

fn convert_for_platform(
    name: &str,
    config: &McpServerConfig,
    is_win32: bool,
) -> Option<ZCodeAgentMcpServer> {
    let mut inferred_type = config.type_.clone().filter(|t| !t.is_empty());
    if inferred_type.is_none() {
        if config.command.as_deref().is_some_and(|c| !c.is_empty()) {
            inferred_type = Some("stdio".to_string());
        } else if config.url.as_deref().is_some_and(|u| !u.is_empty()) {
            inferred_type = Some("http".to_string());
        }
    }

    let always_load = config.extra.get("alwaysLoad").and_then(Value::as_bool);
    let timeout_ms = config.extra.get("timeoutMs").and_then(valid_mcp_timeout_ms);
    let isolation = config.extra.get("isolation").and_then(mcp_isolation);
    let protocol_version = config
        .extra
        .get("protocolVersion")
        .and_then(mcp_protocol_version);

    let is_stdio = inferred_type.as_deref() == Some("stdio");
    match (&config.command, &config.url) {
        (Some(command), _) if is_stdio && !command.is_empty() => {
            // On Windows the agent usually starts child processes with shell: true, and
            // "cmd /c npx ..." would be wrapped twice into "cmd.exe /c cmd /c npx ...", which
            // fails to connect. The cmd /c wrapper is taken off here and the inner command used.
            let mut command = command.clone();
            let mut args = config.args.clone().unwrap_or_default();
            if is_win32 {
                let lower_cmd = command.to_lowercase();
                let unwrapped_command = args.get(1).filter(|c| !c.is_empty()).cloned();
                if (lower_cmd == "cmd" || lower_cmd == "cmd.exe")
                    && args.first().map(String::as_str) == Some("/c")
                    && let Some(unwrapped) = unwrapped_command
                {
                    command = unwrapped;
                    args = args.split_off(2);
                }
            }
            Some(ZCodeAgentMcpServer::Stdio(ZCodeAgentMcpStdioServer {
                name: name.to_string(),
                command,
                args,
                env: config.env.as_ref().map(entries).unwrap_or_default(),
                // Why: rebuilding the DTO field by field once lost alwaysLoad; only a boolean is
                // passed through, keeping an explicit false.
                always_load,
                // The MCP settings page writes timeoutMs into config; session/create goes through
                // the protocol DTO and may only pass positive integers, otherwise the strict
                // protocol schema turns stored invalid configuration from "ignored" into "create
                // failed".
                timeout_ms,
                isolation,
                protocol_version,
            }))
        }
        (_, Some(url)) if !url.is_empty() && inferred_type.is_some() => {
            let type_ = if inferred_type.as_deref() == Some("sse") {
                ZCodeMcpRemoteTransport::Sse
            } else {
                ZCodeMcpRemoteTransport::Http
            };
            let headers = get_mcp_server_request_headers(config);
            Some(ZCodeAgentMcpServer::Remote(ZCodeAgentMcpRemoteServer {
                name: name.to_string(),
                type_,
                url: url.clone(),
                headers: headers.map(entries).unwrap_or_default(),
                oauth: config.oauth.clone().filter(is_valid_mcp_oauth_config),
                // HTTP/SSE use the same rule as stdio, so configuration is not lost before it
                // reaches the Agent.
                always_load,
                // HTTP/SSE MCP keeps the timeout like stdio, so a real session does not lose the
                // field the UI saved.
                timeout_ms,
                isolation,
                protocol_version,
            }))
        }
        _ => None,
    }
}

fn valid_mcp_timeout_ms(value: &Value) -> Option<u64> {
    let n = value.as_f64()?;
    if zc_json::number::is_integer(n) && n > 0.0 && n <= u64::MAX as f64 {
        Some(n as u64)
    } else {
        None
    }
}

fn mcp_isolation(value: &Value) -> Option<ZCodeMcpIsolation> {
    match value.as_str()? {
        "session" => Some(ZCodeMcpIsolation::Session),
        "workspace" => Some(ZCodeMcpIsolation::Workspace),
        _ => None,
    }
}

fn mcp_protocol_version(value: &Value) -> Option<ZCodeMcpProtocolVersion> {
    match value.as_str()? {
        "legacy" => Some(ZCodeMcpProtocolVersion::Legacy),
        "auto" => Some(ZCodeMcpProtocolVersion::Auto),
        "2026-07-28" => Some(ZCodeMcpProtocolVersion::V20260728),
        _ => None,
    }
}

fn is_valid_mcp_oauth_config(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let optional_string = |key: &str| record.get(key).is_none_or(|field| field.is_string());
    let filled_string = |key: &str| {
        record.get(key).and_then(Value::as_str).is_some_and(|text| {
            !text
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
        })
    };
    match record.get("type").and_then(Value::as_str) {
        Some("client_credentials")
            if filled_string("clientId") && filled_string("clientSecret") =>
        {
            optional_string("clientName") && optional_string("scope")
        }
        Some("authorization_code") => {
            optional_string("clientId")
                && optional_string("clientSecret")
                && optional_string("clientName")
                && optional_string("redirectPath")
                && optional_string("scope")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config(value: Value) -> McpServerConfig {
        serde_json::from_value(value).expect("a server configuration")
    }

    fn convert(name: &str, value: Value) -> Value {
        serde_json::to_value(convert_to_zcode_agent_mcp_server(name, &config(value)))
            .expect("serialises")
    }

    #[test]
    fn matches_the_zcode_cua_command_by_leaf_name() {
        assert!(is_zcode_cua_mcp_command("zcode-cua"));
        assert!(is_zcode_cua_mcp_command("/opt/homebrew/bin/zcode-cua"));
        assert!(!is_zcode_cua_mcp_command("uvx"));
        assert!(!is_zcode_cua_mcp_command("zcode-cua-server"));
    }

    #[test]
    fn matches_package_spec_git_and_path_forms() {
        let cases = [
            "zcode-cua",
            "zcode-cua[macos]",
            "zcode-cua@v0.1.3",
            "zcode-cua[macos]@v0.1.3",
            "zcode-cua.git",
            "git+https://github.com/x/zcode-cua.git@v0.1.3",
            "/Users/me/src/zcode-cua",
            "C:\\src\\zcode-cua",
            "zcode-cua==1.2.3",
            "zcode_cua",
            "zcode_cua==1.2.3",
            "zcode_cua@v0.1.3",
            "zcode_cua.server",
            "zcode-cua.server",
            "zcode_cua.main",
            "zcode-cua.__main__",
            "/Users/me/src/zcode-cua/",
            "C:\\src\\zcode-cua\\",
        ];
        for arg in cases {
            assert!(is_zcode_cua_mcp_package_arg(arg), "{arg}");
        }
        for arg in [
            "--from",
            "run",
            "zcode-cua-server",
            "not-zcode-cua",
            "server.js",
        ] {
            assert!(!is_zcode_cua_mcp_package_arg(arg), "{arg}");
        }
        assert!(!is_zcode_cua_mcp_package_arg(
            "/Users/me/src/zcode-cua-proxy/"
        ));
        assert!(is_zcode_cua_mcp_command("/opt/homebrew/bin/zcode-cua/"));
    }

    #[test]
    fn recognises_package_specs_in_command_position_and_rejects_siblings() {
        for command in [
            "zcode-cua@1.2.3",
            "zcode-cua[macos]",
            "zcode-cua.git",
            "/opt/tools/zcode-cua@1.2.3",
            "zcode_cua",
        ] {
            assert!(is_zcode_cua_mcp_command(command), "{command}");
        }
        for value in [
            "zcode-cua-proxy",
            "zcode-cua-proxy@1.0.0",
            "zcode-cua-helper",
        ] {
            assert!(!is_zcode_cua_mcp_command(value), "{value}");
            assert!(!is_zcode_cua_mcp_package_arg(value), "{value}");
        }
    }

    #[test]
    fn passes_legacy_http_headers_and_timeouts_through() {
        assert_eq!(
            convert(
                "web-search-prime",
                json!({
                    "type": "http", "url": "https://bigmodel.example.test/mcp", "timeoutMs": 5000,
                    "http_headers": {"Authorization": "Bearer token"}
                })
            ),
            json!({
                "name": "web-search-prime", "type": "http",
                "url": "https://bigmodel.example.test/mcp",
                "headers": [{"name": "Authorization", "value": "Bearer token"}],
                "timeoutMs": 5000
            })
        );
        assert_eq!(
            convert(
                "context7",
                json!({
                    "type": "stdio", "command": "npx", "args": ["-y", "@upstash/context7-mcp"],
                    "timeoutMs": 3
                })
            ),
            json!({
                "name": "context7", "command": "npx", "args": ["-y", "@upstash/context7-mcp"],
                "env": [], "timeoutMs": 3
            })
        );
        assert_eq!(
            convert(
                "stream",
                json!({"type": "sse", "url": "https://bigmodel.example.test/sse", "timeoutMs": 8000})
            ),
            json!({
                "name": "stream", "type": "sse", "url": "https://bigmodel.example.test/sse",
                "headers": [], "timeoutMs": 8000
            })
        );
        assert_eq!(
            convert(
                "notion",
                json!({"type": "http", "url": "https://mcp.notion.com/mcp", "timeoutMs": 30000})
            ),
            json!({
                "name": "notion", "type": "http", "url": "https://mcp.notion.com/mcp",
                "headers": [], "timeoutMs": 30000
            })
        );
    }

    #[test]
    fn keeps_valid_oauth_and_drops_invalid_timeouts() {
        let out = convert(
            "protected",
            json!({
                "type": "http", "url": "https://mcp.example.test/mcp",
                "oauth": {
                    "type": "client_credentials", "clientId": "zcode-client",
                    "clientSecret": "secret", "scope": "mcp:tools"
                }
            }),
        );
        assert_eq!(out["oauth"]["clientId"], json!("zcode-client"));
        let out = convert(
            "figma",
            json!({
                "type": "http", "url": "https://mcp.figma.com/mcp",
                "oauth": {
                    "type": "authorization_code", "clientName": "ZCode",
                    "redirectPath": "/oauth/callback/mcp/figma", "scope": "mcp:connect"
                }
            }),
        );
        assert_eq!(
            out["oauth"]["redirectPath"],
            json!("/oauth/callback/mcp/figma")
        );
        let out = convert(
            "bad",
            json!({
                "type": "http", "url": "https://mcp.example.test/mcp",
                "oauth": {"type": "client_credentials", "clientId": " ", "clientSecret": "s"}
            }),
        );
        assert!(out.get("oauth").is_none());
        let out = convert(
            "zero",
            json!({"type": "stdio", "command": "npx", "timeoutMs": 0}),
        );
        assert!(out.get("timeoutMs").is_none());
        let out = convert(
            "fractional",
            json!({"type": "http", "url": "https://bigmodel.example.test/mcp", "timeoutMs": 1.5}),
        );
        assert!(out.get("timeoutMs").is_none());
    }

    #[test]
    fn prefers_headers_and_keeps_explicit_always_load() {
        let out = convert(
            "web-reader",
            json!({
                "type": "sse", "url": "https://bigmodel.example.test/sse",
                "headers": {"Authorization": "Bearer fresh"},
                "http_headers": {"Authorization": "Bearer stale"}
            }),
        );
        assert_eq!(
            out["headers"],
            json!([{"name": "Authorization", "value": "Bearer fresh"}])
        );
        for always_load in [true, false] {
            let out = convert(
                "n",
                json!({"type": "stdio", "command": "node", "alwaysLoad": always_load}),
            );
            assert_eq!(out["alwaysLoad"], json!(always_load));
        }
        assert_eq!(convert("none", json!({"type": "stdio"})), Value::Null);
    }

    #[test]
    fn unwraps_cmd_c_on_windows_only() {
        let cfg = config(json!({"command": "cmd", "args": ["/c", "npx", "-y", "pkg"]}));
        let Some(ZCodeAgentMcpServer::Stdio(server)) = convert_for_platform("w", &cfg, true) else {
            panic!("a stdio server");
        };
        assert_eq!(server.command, "npx");
        assert_eq!(server.args, vec!["-y", "pkg"]);
        let Some(ZCodeAgentMcpServer::Stdio(server)) = convert_for_platform("w", &cfg, false)
        else {
            panic!("a stdio server");
        };
        assert_eq!(server.command, "cmd");
    }

    fn debug_of<T: std::fmt::Debug + for<'de> Deserialize<'de>>(value: Value) -> String {
        format!("{:?}", serde_json::from_value::<T>(value).expect("a value"))
    }

    #[test]
    fn the_debug_texts_of_mcp_servers_hold_no_secret() {
        let secret = "invented-secret-0123";
        let map = json!({ "KEY": secret });
        let entries = json!([{ "name": "KEY", "value": secret }]);
        let address = format!("https://u:{secret}@example.com/a?key={secret}");
        let cut = "\"https://example.com/a?...\"";
        let named = "{\"KEY\": 20 bytes}";
        let shared = |value: Value| debug_of::<McpServerConfig>(value);
        let stdio = |command: &str, args: Value, env: Value| json!({ "name": "s", "command": command, "args": args, "env": env });
        let remote = |url: &str, headers: Value, oauth: Value| {
            json!({
                "name": "r", "type": "http", "url": url, "headers": headers, "oauth": oauth,
            })
        };
        let cases = [
            (
                "McpServerConfig.url",
                shared(json!({ "url": address })),
                "url: Some(69 bytes)".to_string(),
            ),
            (
                "McpServerConfig.url, the path",
                shared(json!({ "url": format!("https://example.com/{secret}/mcp") })),
                "url: Some(44 bytes)".to_string(),
            ),
            (
                "ZCodeAgentMcpRemoteServer.url, the path",
                debug_of::<ZCodeAgentMcpRemoteServer>(remote(
                    &format!("https://example.com/{secret}/mcp"),
                    json!([]),
                    Value::Null,
                )),
                "url: 44 bytes, headers: {}, oauth: None".to_string(),
            ),
            (
                "McpServerConfig.command",
                shared(json!({ "command": secret })),
                "command: Some(20 bytes)".to_string(),
            ),
            (
                "McpServerConfig.args",
                shared(json!({ "args": ["-k", secret] })),
                "args: Some(2 [2 bytes, 20 bytes])".to_string(),
            ),
            (
                "McpServerConfig.env",
                shared(json!({ "env": map })),
                format!("env: Some({named})"),
            ),
            (
                "McpServerConfig.headers",
                shared(json!({ "headers": map })),
                format!(" headers: Some({named})"),
            ),
            (
                "McpServerConfig.http_headers",
                shared(json!({ "http_headers": map })),
                format!("http_headers: Some({named})"),
            ),
            (
                "McpServerConfig.oauth",
                shared(json!({ "oauth": map })),
                "oauth: Some(30 bytes)".to_string(),
            ),
            (
                "McpServerConfig.api_key",
                shared(json!({ "apiKey": secret })),
                "api_key: present".to_string(),
            ),
            (
                "McpServerConfig.personal_access_token",
                shared(json!({ "personalAccessToken": secret })),
                "personal_access_token: present".to_string(),
            ),
            (
                "McpServerConfig.dsn",
                shared(json!({ "dsn": address })),
                "dsn: present".to_string(),
            ),
            (
                "McpServerConfig.api_endpoint",
                shared(json!({ "apiEndpoint": address })),
                format!("api_endpoint: Some({cut})"),
            ),
            (
                "McpServerConfig.extra",
                shared(map.clone()),
                format!("extra: {named}"),
            ),
            (
                "ZCodeAgentMcpStdioServer.command",
                debug_of::<ZCodeAgentMcpStdioServer>(stdio(secret, json!([]), json!([]))),
                "command: 20 bytes, args: 0 [], env: {}".to_string(),
            ),
            (
                "ZCodeAgentMcpStdioServer.args",
                debug_of::<ZCodeAgentMcpStdioServer>(stdio("c", json!([secret]), json!([]))),
                "command: 1 bytes, args: 1 [20 bytes], env: {}".to_string(),
            ),
            (
                "ZCodeAgentMcpStdioServer.env",
                debug_of::<ZCodeAgentMcpStdioServer>(stdio("c", json!([]), entries.clone())),
                format!("env: {named}"),
            ),
            (
                "ZCodeAgentMcpRemoteServer.url",
                debug_of::<ZCodeAgentMcpRemoteServer>(remote(&address, json!([]), Value::Null)),
                "url: 69 bytes, headers: {}, oauth: None".to_string(),
            ),
            (
                "ZCodeAgentMcpRemoteServer.headers",
                debug_of::<ZCodeAgentMcpRemoteServer>(remote("u", entries.clone(), Value::Null)),
                format!("headers: {named}"),
            ),
            (
                "ZCodeAgentMcpRemoteServer.oauth",
                debug_of::<ZCodeAgentMcpRemoteServer>(remote("u", json!([]), map.clone())),
                "oauth: Some(30 bytes)".to_string(),
            ),
            (
                "McpClientCredentialsOAuthConfig",
                debug_of::<McpClientCredentialsOAuthConfig>(json!({
                    "type": "client_credentials", "clientId": "id", "clientSecret": secret,
                })),
                "client_id: \"id\", client_secret: present".to_string(),
            ),
            (
                "McpAuthorizationCodeOAuthConfig.client_secret",
                debug_of::<McpAuthorizationCodeOAuthConfig>(json!({
                    "type": "authorization_code", "clientSecret": secret,
                })),
                "client_id: None, client_secret: present".to_string(),
            ),
            (
                "McpAuthorizationCodeOAuthConfig.redirect_path",
                debug_of::<McpAuthorizationCodeOAuthConfig>(json!({
                    "type": "authorization_code", "redirectPath": secret,
                })),
                "client_secret: absent, client_name: None, redirect_path: Some(20 bytes)"
                    .to_string(),
            ),
            (
                "the holder McpOAuthConfig",
                debug_of::<McpOAuthConfig>(json!({
                    "type": "client_credentials", "clientId": "id", "clientSecret": secret,
                })),
                "client_secret: present".to_string(),
            ),
            (
                "the holder ZCodeAgentMcpServer",
                debug_of::<ZCodeAgentMcpServer>(stdio("c", json!([]), entries)),
                format!("env: {named}"),
            ),
        ];
        let leaking: Vec<&str> = cases
            .iter()
            .filter(|(_, text, _)| text.contains(secret))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(leaking.is_empty(), "these hold the secret: {leaking:?}");
        let misshapen: Vec<&str> = cases
            .iter()
            .filter(|(_, text, shape)| !text.contains(shape.as_str()))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(misshapen.is_empty(), "not the expected form: {misshapen:?}");
    }
}
