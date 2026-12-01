//! MCP on the chat screen, stage 1 (lanes/t2/BRIEF-13.md, design "Brief 12 part 2" in
//! lanes/t2/STATUS.md): the servers the user declared, their connections and their tools, behind
//! the calls the screen makes (lanes/t2/REQUESTS.md R26).
//!
//! - [`McpServers::load`]: the original's own declaration files only (decision O1; the list is
//!   [`declaration_files`]): `<home>/.zcodium/cli/config.json`, then `zcode.json` and
//!   `.zcode/config.json` of every directory from the nearest one holding `.git` down to the
//!   working directory. As adapters/src/config (schema.ts `normalizeMcpServerConfigInput` and
//!   the strict server schemas, project-config.adapter.ts, config-merger.ts, config-factory.ts
//!   `resolveEffectiveMcpServers`): the legacy keys (`environment`, `enable`, `timeout`,
//!   `startup_timeout_sec`, type `remote`, `http_headers`, no type), an invalid server skipped
//!   with `config_mcp_server_invalid`, a project stdio server's `cwd` resolved against its
//!   file's directory, of several project files only the last one with an `mcp` object counts
//!   (the original's merge quirk), user servers shadow project servers of the same name,
//!   `features.mcp: false` turns MCP off. Differences: only the `features.mcp` and `mcp` parts
//!   of a file are read (a file invalid elsewhere would be dropped whole by the original);
//!   a file that is not JSON gives `config_file_invalid` with the parser's message.
//! - Decision O2 (DEVIATION, on purpose): a server declared in a WORKSPACE file starts only after
//!   the user's word ([`WorkspaceServerQuestion`], [`WorkspaceServerAnswer`]); "always" is kept
//!   per project by name and declaration digest (`chat_store::ScreenStore::
//!   trust_workspace_server`), or for the run when nothing is saved. Until then the server is
//!   listed `untrusted` and starts no process. A user-file server starts as in the original.
//!   Reason: a cloned project must not run a command on this machine merely by being opened.
//! - [`McpSession`]: the adapter (zc-adapters `mcp`), its servers started in parallel when the
//!   session starts, [`McpSession::wait_ready`] before the first request, the tool entries
//!   (zc-core `mcp`), the rows' `display` and `serialization`, `/mcp` with the original's texts
//!   (cli command-center handlers/mcp.ts), the sidebar section's lines (tui
//!   app-sidebar-mcp.tsx with the en-US copy), shutdown.
//! - O7: a call's `_meta` carries what the original sends (session id, turn id, workspace path).
//!   Stage 1 has stdio servers the user declared or confirmed only; this MUST be decided again
//!   before an HTTP or SSE server is supported.
//! - Not in stage 1: HTTP, SSE, OAuth, images on the wire (an image reaches the model as its
//!   stored text, O4), MCP Apps, elicitation, resources and prompts, plugin servers, tool search.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_adapters::mcp::index::{
    CreateMcpAdapterOptions, McpAdapter, create_mcp_adapter, stdio_declaration_digest,
};
use zc_contracts::interfaces::mcp_port::{
    McpConnectOptions, McpPort, McpServerConfig, McpServerStatus, McpServerStatusKind,
    McpServerTransportType,
};
use zc_core::mcp::index::{
    RegisterMcpToolsOptions, mcp_tool_entries, mcp_tool_presentation, serialize_mcp_tool_result,
};
use zc_core::tool::types::ToolEntry;
use zc_rt::registry::Handle;
use zc_rt::{CancelReason, CancelToken, Clock, SystemClock};
use zc_schema::schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, preprocess, record,
    strict_object, string, union,
};
use zc_shared::runtime_env::EnvRecord;
use zc_tui::app_terminal_width::{display_width, truncate_display};

use crate::chat_store::{ScreenStore, ToolResultFields};

/// The usage line of `/mcp`.
pub const MCP_USAGE: &str = "Usage: /mcp [list|status|connect <server>|disconnect <server>]";
/// `/mcp list` when MCP is off (`features.mcp: false`: the original has no MCP port then).
pub const MCP_NOT_AVAILABLE: &str = "MCP is not available in this client.";
/// The help line of `/mcp` (the original's command center).
pub const MCP_HELP_LINE: &str = "/mcp [list|status|connect|disconnect]  Show or manage MCP servers";
/// The user file under the home directory.
pub const USER_CONFIG_FILE: &str = ".zcodium/cli/config.json";

// =============================================================================================
// Declarations (O1)
// =============================================================================================

/// Where a server was declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpServerSource {
    /// The user's file: starts without asking.
    User,
    /// A workspace file: starts after the user's word (O2).
    Project {
        /// The file.
        file: String,
    },
}

/// One declared server.
#[derive(Debug, Clone, PartialEq)]
pub struct DeclaredServer {
    /// Its name (the key under `mcp.servers`).
    pub name: String,
    /// The normalized declaration.
    pub config: McpServerConfig,
    /// Its file.
    pub source: McpServerSource,
}

/// A problem in a declaration file (`ConfigDiagnostic`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDiagnostic {
    /// `config_mcp_server_invalid` or `config_file_invalid`.
    pub code: String,
    /// What is wrong.
    pub message: String,
    /// The key path (`mcp.servers.bad`).
    pub path: Option<String>,
    /// The file.
    pub file_path: String,
}

/// The servers of a working directory.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct McpServers {
    /// Project servers first (the last project file's order), then the user's own; a user
    /// server of a project server's name takes its place.
    pub servers: Vec<DeclaredServer>,
    /// The files' problems.
    pub diagnostics: Vec<ConfigDiagnostic>,
    /// `features.mcp` (default true).
    pub enabled: bool,
}

/// The files the screen reads declarations from (O1): the user file, then the project files
/// from the repository root down to `cwd`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclarationFiles {
    /// `<home>/.zcodium/cli/config.json`.
    pub user: Option<PathBuf>,
    /// `zcode.json` then `.zcode/config.json` of each directory, outermost first.
    pub project: Vec<PathBuf>,
}

/// O1: the one place that names the files (the original's own only).
pub fn declaration_files(home: Option<&str>, cwd: &str) -> DeclarationFiles {
    let start = Path::new(cwd);
    let mut chain: Vec<&Path> = Vec::new();
    let mut current = Some(start);
    let mut rooted = false;
    while let Some(directory) = current {
        chain.push(directory);
        if directory.join(".git").exists() {
            rooted = true;
            break;
        }
        current = directory.parent();
    }
    if !rooted {
        chain = vec![start];
    }
    let project = chain
        .iter()
        .rev()
        .flat_map(|directory| {
            [
                directory.join("zcode.json"),
                directory.join(".zcode/config.json"),
            ]
        })
        .collect();
    DeclarationFiles {
        user: home.map(|home| Path::new(home).join(USER_CONFIG_FILE)),
        project,
    }
}

/// What one file declares.
struct ParsedFile {
    features_mcp: Option<bool>,
    servers: Option<Vec<(String, McpServerConfig)>>,
}

impl McpServers {
    /// Reads the declarations of `cwd` (`home` is the home directory; none: no user file).
    pub fn load(home: Option<&str>, cwd: &str) -> McpServers {
        let files = declaration_files(home, cwd);
        let mut diagnostics = Vec::new();
        let user = files
            .user
            .as_deref()
            .and_then(|path| read_config_file(path, &mut diagnostics));
        let mut project_servers: Option<(PathBuf, Vec<(String, McpServerConfig)>)> = None;
        let mut enabled = user.as_ref().and_then(|file| file.features_mcp);
        for path in &files.project {
            let Some(parsed) = read_config_file(path, &mut diagnostics) else {
                continue;
            };
            enabled = parsed.features_mcp.or(enabled);
            if let Some(servers) = parsed.servers {
                let base = project_base_dir(path);
                let servers = servers
                    .into_iter()
                    .map(|(name, config)| (name, normalize_project_server(config, &base)))
                    .collect();
                project_servers = Some((path.clone(), servers));
            }
        }
        let mut servers: Vec<DeclaredServer> = Vec::new();
        let mut put = |name: String, config: McpServerConfig, source: McpServerSource| {
            let server = DeclaredServer {
                name: name.clone(),
                config,
                source,
            };
            match servers.iter_mut().find(|known| known.name == name) {
                Some(slot) => *slot = server,
                None => servers.push(server),
            }
        };
        if let Some((file, declared)) = project_servers {
            for (name, config) in declared {
                let source = McpServerSource::Project {
                    file: file.display().to_string(),
                };
                put(name, config, source);
            }
        }
        for (name, config) in user.and_then(|file| file.servers).into_iter().flatten() {
            put(name, config, McpServerSource::User);
        }
        McpServers {
            servers,
            diagnostics,
            enabled: enabled.unwrap_or(true),
        }
    }
}

/// The directory a project file's relative `cwd` starts from: the file's directory, or the
/// parent of `.zcode`.
fn project_base_dir(path: &Path) -> PathBuf {
    let directory = path.parent().unwrap_or(Path::new("/"));
    if directory.file_name().is_some_and(|name| name == ".zcode") {
        directory.parent().unwrap_or(directory).to_path_buf()
    } else {
        directory.to_path_buf()
    }
}

/// `normalizeProjectMcpServer`: a stdio server's `cwd` (default `.`) resolved against `base`.
fn normalize_project_server(config: McpServerConfig, base: &Path) -> McpServerConfig {
    let McpServerConfig::Stdio(mut stdio) = config else {
        return config;
    };
    let cwd = stdio.cwd.clone().unwrap_or_else(|| ".".to_string());
    stdio.cwd = Some(if cwd.starts_with('/') {
        cwd
    } else {
        posix_resolve(&base.display().to_string(), &cwd)
    });
    McpServerConfig::Stdio(stdio)
}

/// `path.resolve(base, path)` for POSIX paths.
fn posix_resolve(base: &str, path: &str) -> String {
    let joined = format!("{base}/{path}");
    let mut parts: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

/// One declaration file's `features.mcp` and `mcp.servers` (`normalizeConfigFileInput`), or
/// none when it is missing or not JSON.
fn read_config_file(path: &Path, diagnostics: &mut Vec<ConfigDiagnostic>) -> Option<ParsedFile> {
    let text = std::fs::read_to_string(path).ok()?;
    let file_path = path.display().to_string();
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            diagnostics.push(ConfigDiagnostic {
                code: "config_file_invalid".to_string(),
                message: error.to_string(),
                path: None,
                file_path,
            });
            return None;
        }
    };
    let features_mcp = value
        .get("features")
        .and_then(|features| features.get("mcp"))
        .and_then(Value::as_bool);
    let Some(mcp) = value.get("mcp").and_then(Value::as_object) else {
        return Some(ParsedFile {
            features_mcp,
            servers: None,
        });
    };
    let servers = match mcp.get("servers") {
        None => Vec::new(),
        Some(Value::Object(servers)) => servers
            .iter()
            .filter_map(|(name, server)| {
                let parsed = mcp_server_schema()
                    .parse(server)
                    .map_err(|error| error.issues)
                    .and_then(|value| {
                        serde_json::from_value::<McpServerConfig>(value)
                            .map_err(|error| vec![zc_schema::Issue::custom(error.to_string())])
                    });
                match parsed {
                    Ok(config) => Some((name.clone(), config)),
                    Err(issues) => {
                        diagnostics.push(ConfigDiagnostic {
                            code: "config_mcp_server_invalid".to_string(),
                            message: format_mcp_server_error(&issues),
                            path: Some(format!("mcp.servers.{name}")),
                            file_path: file_path.clone(),
                        });
                        None
                    }
                }
            })
            .collect(),
        Some(_) => {
            diagnostics.push(ConfigDiagnostic {
                code: "config_mcp_server_invalid".to_string(),
                message: "mcp.servers must be a JSON object; ignoring all MCP servers.".to_string(),
                path: Some("mcp.servers".to_string()),
                file_path,
            });
            Vec::new()
        }
    };
    Some(ParsedFile {
        features_mcp,
        servers: Some(servers),
    })
}

/// `formatMcpServerError`: `<path>: <message>` per issue (`<server>` for the root), joined by
/// `; `.
fn format_mcp_server_error(issues: &[zc_schema::Issue]) -> String {
    issues
        .iter()
        .map(|issue| {
            let path = if issue.path.is_empty() {
                "<server>".to_string()
            } else {
                issue.path_string()
            };
            format!("{path}: {}", issue.message)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// `mcpServerSchema`: the legacy normalization, then the strict stdio, http and sse schemas.
fn mcp_server_schema() -> Schema {
    let positive = || number().finite().positive();
    let base = |mut fields: Vec<(&'static str, Schema)>| {
        let mut all = vec![
            ("alwaysLoad", boolean().optional()),
            (
                "protocolVersion",
                enum_(&["auto", "legacy", "2026-07-28"]).optional(),
            ),
            ("enabled", boolean().optional()),
            ("timeoutMs", positive().optional()),
        ];
        all.append(&mut fields);
        strict_object(all)
    };
    let string_record = || record(string(), string());
    let oauth = union(vec![
        strict_object([
            ("type", literal("client_credentials")),
            ("clientId", string().min(1)),
            ("clientSecret", string().min(1)),
            ("clientName", string().min(1).optional()),
            ("scope", string().optional()),
        ]),
        strict_object([
            ("type", literal("authorization_code")),
            ("clientId", string().min(1).optional()),
            ("clientSecret", string().min(1).optional()),
            ("clientName", string().min(1).optional()),
            ("redirectPath", string().min(1).optional()),
            ("scope", string().optional()),
        ]),
    ]);
    let stdio = base(vec![
        ("type", literal("stdio")),
        ("command", string().min(1)),
        ("args", array(string()).optional()),
        ("cwd", string().min(1).optional()),
        ("env", string_record().optional()),
    ]);
    let remote = |kind: &'static str| {
        base(vec![
            ("type", literal(kind)),
            ("url", string().min(1)),
            ("headers", string_record().optional()),
            ("oauth", oauth.clone().optional()),
        ])
    };
    preprocess(
        normalize_mcp_server_config_input,
        discriminated_union("type", vec![stdio, remote("http"), remote("sse")]),
    )
}

/// `normalizeMcpServerConfigInput`: the legacy keys of older and imported declarations.
fn normalize_mcp_server_config_input(value: &Value) -> Value {
    let Some(source) = value.as_object() else {
        return value.clone();
    };
    let mut server: Map<String, Value> = source.clone();
    if !server.contains_key("env")
        && let Some(environment) = server.get("environment").cloned()
    {
        server.insert("env".into(), environment);
    }
    server.remove("environment");
    let enable = server.get("enable").and_then(Value::as_bool);
    let enabled = server.get("enabled").cloned();
    if enable.is_some() || enabled.as_ref().is_some_and(Value::is_boolean) {
        let value = if enable == Some(false) {
            Value::Bool(false)
        } else {
            enabled.unwrap_or(Value::Bool(true))
        };
        server.insert("enabled".into(), value);
    }
    server.remove("enable");
    server.remove("timeout");
    server.remove("startup_timeout_sec");
    let non_blank = |key: &str| {
        server.get(key).and_then(Value::as_str).is_some_and(|text| {
            !text
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
        })
    };
    match server.get("type") {
        Some(Value::String(kind)) if kind == "remote" => {
            server.insert("type".into(), Value::from("http"));
        }
        Some(Value::String(_)) => {}
        _ => {
            if non_blank("command") {
                server.insert("type".into(), Value::from("stdio"));
            } else if non_blank("url") {
                server.insert("type".into(), Value::from("http"));
            }
        }
    }
    let remote = matches!(
        server.get("type").and_then(Value::as_str),
        Some("http" | "sse")
    );
    if remote
        && !server.contains_key("headers")
        && let Some(headers) = server.get("http_headers").cloned()
    {
        server.insert("headers".into(), headers);
    }
    server.remove("http_headers");
    Value::Object(server)
}

// =============================================================================================
// Workspace servers (O2)
// =============================================================================================

/// The user's answer to a workspace server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceServerAnswer {
    /// Start it for this run of the screen.
    StartOnce,
    /// Start it now and in later runs, while its declaration stays the same.
    AlwaysInProject,
    /// Leave it stopped.
    DoNotStart,
}

/// The question about one workspace server (the panel is lane t3's, R26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceServerQuestion {
    /// The server.
    pub name: String,
    /// The file that declares it.
    pub file: String,
    /// The command and its arguments as one line.
    pub command_line: String,
    /// The directory it would start in.
    pub cwd: Option<String>,
    /// The names of the variables the declaration sets.
    pub env_keys: Vec<String>,
    /// The declaration's digest ("always" is kept for it).
    pub digest: String,
}

impl WorkspaceServerQuestion {
    /// The answers, in the panel's order.
    pub const OPTIONS: [(&'static str, WorkspaceServerAnswer); 3] = [
        ("Start once", WorkspaceServerAnswer::StartOnce),
        (
            "Always start in this project",
            WorkspaceServerAnswer::AlwaysInProject,
        ),
        ("Do not start", WorkspaceServerAnswer::DoNotStart),
    ];

    /// The panel's title.
    pub fn title(&self) -> String {
        format!("Start MCP server {}?", self.name)
    }

    /// The panel's rows: where it is declared and what it would run.
    pub fn rows(&self) -> Vec<String> {
        let mut rows = vec![
            format!("Declared in {}", self.file),
            format!("Command: {}", self.command_line),
        ];
        if let Some(cwd) = &self.cwd {
            rows.push(format!("Directory: {cwd}"));
        }
        if !self.env_keys.is_empty() {
            rows.push(format!("Environment: {}", self.env_keys.join(", ")));
        }
        rows.push(
            "A project file declares this server; it runs a program on this machine.".to_string(),
        );
        rows
    }
}

/// The question about `server` when it is a workspace stdio server not trusted under its
/// current digest, else none.
fn workspace_question(
    server: &DeclaredServer,
    trusted: &[(String, String)],
) -> Option<WorkspaceServerQuestion> {
    let McpServerSource::Project { file } = &server.source else {
        return None;
    };
    let McpServerConfig::Stdio(stdio) = &server.config else {
        return None;
    };
    if stdio.base.enabled == Some(false) {
        return None;
    }
    let digest = stdio_declaration_digest(&server.config)?;
    if trusted
        .iter()
        .any(|(name, known)| *name == server.name && *known == digest)
    {
        return None;
    }
    let mut env_keys: Vec<String> = stdio
        .env
        .iter()
        .flat_map(|env| env.keys().cloned())
        .collect();
    env_keys.sort();
    let command_line = std::iter::once(stdio.command.clone())
        .chain(stdio.args.iter().flatten().cloned())
        .collect::<Vec<_>>()
        .join(" ");
    Some(WorkspaceServerQuestion {
        name: server.name.clone(),
        file: file.clone(),
        command_line,
        cwd: stdio.cwd.clone(),
        env_keys,
        digest,
    })
}

// =============================================================================================
// The session
// =============================================================================================

/// The tone of a sidebar line (the original's palette roles).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTone {
    /// `palette.text`.
    Text,
    /// `palette.muted`.
    Muted,
    /// `palette.success` (connected).
    Success,
    /// `palette.accent` (connecting).
    Accent,
    /// `palette.danger` (failed).
    Danger,
    /// `palette.warning` (untrusted, an error line).
    Warning,
}

/// One line of the sidebar's MCP section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarLine {
    /// The text (at most 40 cells).
    pub text: String,
    /// Its tone.
    pub tone: SidebarTone,
}

#[derive(Default)]
struct SessionState {
    held: Vec<WorkspaceServerQuestion>,
    declined: HashSet<String>,
    run_trusted: Vec<(String, String)>,
    pending: usize,
    revision: u64,
    threads: Vec<Handle<()>>,
    presentations: Vec<(String, Value)>,
}

/// The MCP servers of one chat session.
pub struct McpSession {
    adapter: Arc<McpAdapter>,
    clock: Arc<dyn Clock>,
    declared: Vec<DeclaredServer>,
    enabled: bool,
    directory: String,
    state: Mutex<SessionState>,
    changed: Condvar,
}

impl McpSession {
    /// Starts the session's servers in parallel on a thread of their own: every user server,
    /// every workspace server `trusted` names with its current digest (from
    /// `ScreenStore::trusted_workspace_servers`); the other workspace servers wait for
    /// [`McpSession::answer`]. `env` is the environment the servers inherit, `directory` the
    /// session's working directory; `client_version` goes into `clientInfo` (O8: name
    /// `polybius`).
    pub fn start(
        servers: McpServers,
        trusted: &[(String, String)],
        env: EnvRecord,
        directory: &str,
        client_version: &str,
    ) -> Arc<McpSession> {
        let adapter = create_mcp_adapter(CreateMcpAdapterOptions {
            client_name: "polybius".to_string(),
            client_version: client_version.to_string(),
            env,
            working_directory: Some(directory.to_string()),
        });
        let declared = if servers.enabled {
            servers.servers
        } else {
            Vec::new()
        };
        let held: Vec<WorkspaceServerQuestion> = declared
            .iter()
            .filter_map(|server| workspace_question(server, trusted))
            .collect();
        let session = Arc::new(McpSession {
            adapter,
            clock: Arc::new(SystemClock::new()),
            enabled: servers.enabled,
            directory: directory.to_string(),
            state: Mutex::new(SessionState {
                held,
                ..SessionState::default()
            }),
            changed: Condvar::new(),
            declared,
        });
        let start: Vec<(String, McpServerConfig)> = {
            let state = session.lock();
            session
                .declared
                .iter()
                .filter(|server| !state.held.iter().any(|held| held.name == server.name))
                .map(|server| (server.name.clone(), server.config.clone()))
                .collect()
        };
        if !start.is_empty() {
            session.spawn_connect(start, true);
        }
        session
    }

    fn lock(&self) -> MutexGuard<'_, SessionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Connects `servers` on a registered thread; [`McpSession::wait_ready`] waits for it. The
    /// first start connects them all in their order (`connectConfiguredServers`); a server the
    /// user allows later is connected alone (its tools then come after those already offered).
    fn spawn_connect(self: &Arc<Self>, servers: Vec<(String, McpServerConfig)>, initial: bool) {
        let session = self.clone();
        self.lock().pending += 1;
        let handle = zc_rt::registry::spawn("mcp-connect", move || {
            let options = McpConnectOptions {
                working_directory: Some(session.directory.clone()),
                ..McpConnectOptions::default()
            };
            let never = CancelToken::new();
            if initial {
                let _ = session
                    .adapter
                    .connect_configured_servers(&servers, &options, &never);
            } else {
                for (name, config) in &servers {
                    let _ = session
                        .adapter
                        .connect_server(name, config, &options, &never);
                }
            }
            let mut state = session.lock();
            state.pending -= 1;
            state.revision += 1;
            drop(state);
            session.changed.notify_all();
        });
        self.lock().threads.push(handle);
    }

    /// Blocks until no server is connecting any more (the first request of a turn waits, as
    /// `initializeMcp` does), or until `cancel` fires.
    pub fn wait_ready(&self, cancel: &CancelToken) -> Result<(), CancelReason> {
        let mut state = self.lock();
        while state.pending > 0 {
            if let Some(reason) = cancel.reason() {
                return Err(reason);
            }
            state = self
                .changed
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        Ok(())
    }

    /// Changes whenever the offered tools may have changed (a connect finished, a server was
    /// disconnected, a server announced `tools/list_changed`): the screen registers
    /// [`McpSession::tool_entries`] again before the next request when it differs.
    pub fn revision(&self) -> u64 {
        let own = self.lock().revision;
        own + u64::try_from(self.adapter.tool_list_revision().unwrap_or(0)).unwrap_or(0)
    }

    /// The tool entries of every connected server's tools (project servers first, then user
    /// servers; each server's `tools/list` order). Register them after the built-in and memory
    /// tools (O5).
    pub fn tool_entries(&self) -> Vec<ToolEntry> {
        let descriptors = self.adapter.list_tools().unwrap_or_default();
        let entries = mcp_tool_entries(
            self.adapter.clone(),
            self.clock.clone(),
            &descriptors,
            &RegisterMcpToolsOptions::default(),
        );
        let presentations = descriptors
            .iter()
            .map(|descriptor| {
                (
                    zc_core::mcp::name::to_mcp_tool_name(descriptor),
                    mcp_tool_presentation(descriptor),
                )
            })
            .collect();
        self.lock().presentations = presentations;
        entries
    }

    /// The names [`McpSession::tool_entries`] gave last (for removing them again).
    pub fn tool_names(&self) -> Vec<String> {
        self.lock()
            .presentations
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The saved row fields of an MCP call (D6): `display` (`kind: "mcp_tool"`), and for a
    /// completed call its `serialization` (`truncated`, `originalBytes`, `returnedBytes`,
    /// `budgetStrategy: "truncate"`). None for a tool that is not an MCP tool.
    pub fn result_fields(
        &self,
        tool_name: &str,
        output: Option<&Value>,
    ) -> Option<ToolResultFields> {
        let display = self
            .lock()
            .presentations
            .iter()
            .find(|(name, _)| name == tool_name)
            .map(|(_, display)| display.clone())?;
        let serialization = output.map(|output| {
            let serialized = serialize_mcp_tool_result(output);
            json!({
                "truncated": serialized.truncated,
                "originalBytes": serialized.original_bytes,
                "returnedBytes": serialized.returned_bytes,
                "budgetStrategy": "truncate",
            })
        });
        Some(ToolResultFields {
            serialization,
            display: Some(display),
            ..ToolResultFields::default()
        })
    }

    /// The servers and their states in declaration order; a workspace server waiting for the
    /// user's word is `untrusted`.
    pub fn status(&self) -> Vec<(String, McpServerStatus)> {
        let statuses = self.adapter.status().unwrap_or_default();
        let held: Vec<String> = self.lock().held.iter().map(|q| q.name.clone()).collect();
        self.declared
            .iter()
            .filter_map(|server| {
                let status = statuses.get(&server.name).cloned().or_else(|| {
                    held.contains(&server.name)
                        .then(|| untrusted_status(&server.config))
                })?;
                Some((server.name.clone(), status))
            })
            .collect()
    }

    /// The workspace servers waiting for the user's word.
    pub fn questions(&self) -> Vec<WorkspaceServerQuestion> {
        self.lock().held.clone()
    }

    /// The user's answer to a workspace server: start it now (and, for "always", keep the
    /// trust in `store`, or for the run when there is no saving store), or leave it. The text
    /// is a notice for the screen.
    pub fn answer(
        self: &Arc<Self>,
        name: &str,
        answer: WorkspaceServerAnswer,
        store: Option<&ScreenStore>,
    ) -> String {
        let question = {
            let mut state = self.lock();
            let Some(index) = state.held.iter().position(|q| q.name == name) else {
                return format!("MCP server is not waiting for an answer: {name}");
            };
            let question = state.held.remove(index);
            if answer == WorkspaceServerAnswer::DoNotStart {
                state.declined.insert(name.to_string());
                state.held.insert(index, question);
                drop(state);
                self.changed.notify_all();
                return format!("MCP server {name} was not started.");
            }
            question
        };
        let mut notice = format!("Starting MCP server {name}.");
        if answer == WorkspaceServerAnswer::AlwaysInProject {
            let saved = store
                .filter(|store| store.saving())
                .map(|store| store.trust_workspace_server(&self.directory, name, &question.digest));
            match saved {
                Some(Ok(())) => {}
                Some(Err(error)) => notice = format!("{notice} Saving failed: {error}"),
                None => self
                    .lock()
                    .run_trusted
                    .push((name.to_string(), question.digest.clone())),
            }
        }
        if let Some(server) = self.declared.iter().find(|server| server.name == name) {
            self.spawn_connect(vec![(name.to_string(), server.config.clone())], false);
        }
        notice
    }

    /// `/mcp [list|status|connect <server>|disconnect <server>]` with the original's texts. A
    /// `connect` blocks until the server answered or failed (run it off the drawing thread);
    /// `connect` of a workspace server waiting for the user's word starts it once (the user
    /// named it).
    pub fn command(self: &Arc<Self>, args: &str) -> String {
        let parts: Vec<String> = args
            .split(zc_json::number::is_js_whitespace)
            .filter(|part| !part.is_empty())
            .enumerate()
            .map(|(index, part)| {
                if index == 0 {
                    part.to_lowercase()
                } else {
                    part.to_string()
                }
            })
            .collect();
        let action = parts.first().map_or("list", String::as_str);
        let server = parts.get(1).map(String::as_str);
        match (action, server) {
            ("list" | "status", _) if !self.enabled => MCP_NOT_AVAILABLE.to_string(),
            ("list" | "status", _) => format_status_list(&self.status()),
            ("connect", Some(name)) => self.connect_command(name),
            ("disconnect", Some(name)) => match self.adapter.disconnect_server(name) {
                Ok(Some(status)) => {
                    self.bump();
                    format!("MCP server {}.", format_status_line(name, &status))
                }
                _ => format!("MCP server is not connected: {name}"),
            },
            _ => MCP_USAGE.to_string(),
        }
    }

    fn bump(&self) {
        self.lock().revision += 1;
        self.changed.notify_all();
    }

    fn connect_command(self: &Arc<Self>, name: &str) -> String {
        let Some(server) = self.declared.iter().find(|server| server.name == name) else {
            return format!(
                "Unable to connect MCP server {name}: MCP server is not configured: {name}"
            );
        };
        {
            let mut state = self.lock();
            state.held.retain(|question| question.name != name);
            state.declined.remove(name);
        }
        let options = McpConnectOptions {
            working_directory: Some(self.directory.clone()),
            ..McpConnectOptions::default()
        };
        let connected =
            self.adapter
                .connect_server(name, &server.config, &options, &CancelToken::new());
        self.bump();
        match connected {
            Ok(status) => format!("MCP server {}.", format_status_line(name, &status)),
            Err(error) => format!("Unable to connect MCP server {name}: {}", error.message()),
        }
    }

    /// The sidebar section's lines under its `MCP` header (app-sidebar-mcp.tsx `mcpLines`, the
    /// en-US copy): the summary row, up to five servers by name (each failed one followed by
    /// its error), `+<n> more`; while the first connects run and nothing is known: `Loading MCP
    /// status...`; none: `No MCP servers configured.`.
    pub fn sidebar_lines(&self) -> Vec<SidebarLine> {
        let mut entries = self.status();
        entries.sort_by(|(left, _), (right, _)| locale_compare(left, right));
        let connected = entries
            .iter()
            .filter(|(_, status)| status.status == McpServerStatusKind::Connected)
            .count();
        let summary = format!("{connected}/{} connected", entries.len());
        let mut lines = vec![SidebarLine {
            text: format!(
                "{} {}",
                pad_end_display("Servers", SIDEBAR_LABEL_WIDTH),
                truncate_display(&summary, SIDEBAR_CONTENT_WIDTH - SIDEBAR_LABEL_WIDTH - 1)
            ),
            tone: SidebarTone::Text,
        }];
        let loading = self.lock().pending > 0;
        let line = |text: &str, tone| SidebarLine {
            text: text.to_string(),
            tone,
        };
        if entries.is_empty() {
            let text = if loading {
                "Loading MCP status..."
            } else {
                "No MCP servers configured."
            };
            lines.push(line(text, SidebarTone::Muted));
            return lines;
        }
        for (name, status) in entries.iter().take(MCP_SERVER_ROW_LIMIT) {
            let meta = format!(
                "{} {}",
                transport_name(status.transport),
                tools_text(status.tool_count)
            );
            lines.push(SidebarLine {
                text: format!(
                    "{} {} {}",
                    pad_end_display(status_name(status.status), MCP_STATUS_WIDTH),
                    truncate_display(name, MCP_NAME_WIDTH),
                    truncate_display(&meta, MCP_META_WIDTH)
                ),
                tone: status_tone(status.status),
            });
            if let Some(error) = status.error.as_deref().filter(|e| !e.is_empty()) {
                lines.push(line(
                    &truncate_display(error, SIDEBAR_CONTENT_WIDTH),
                    SidebarTone::Warning,
                ));
            }
        }
        if entries.len() > MCP_SERVER_ROW_LIMIT {
            let more = format!("+{} more", entries.len() - MCP_SERVER_ROW_LIMIT);
            lines.push(line(&more, SidebarTone::Muted));
        }
        lines
    }

    /// Stops every server's process tree and waits for the connect threads (app close, `/new`,
    /// leaving the screen).
    pub fn shut_down(&self) {
        let _ = self.adapter.close();
        let threads = std::mem::take(&mut self.lock().threads);
        for thread in threads {
            let _ = thread.join();
        }
        let _ = self.adapter.close();
    }
}

const MCP_SERVER_ROW_LIMIT: usize = 5;
const MCP_STATUS_WIDTH: usize = 12;
const MCP_META_WIDTH: usize = 13;
const SIDEBAR_CONTENT_WIDTH: usize = 40;
const MCP_NAME_WIDTH: usize = SIDEBAR_CONTENT_WIDTH - MCP_STATUS_WIDTH - MCP_META_WIDTH - 2;
const SIDEBAR_LABEL_WIDTH: usize = 9;

fn untrusted_status(config: &McpServerConfig) -> McpServerStatus {
    McpServerStatus {
        status: McpServerStatusKind::Untrusted,
        transport: match config {
            McpServerConfig::Stdio(_) => McpServerTransportType::Stdio,
            McpServerConfig::Http(_) => McpServerTransportType::Http,
            McpServerConfig::Sse(_) => McpServerTransportType::Sse,
        },
        tool_count: 0,
        updated_at: zc_json::date::to_iso(SystemClock::new().wall_ms()),
        error: None,
        failure_kind: None,
        server_request_id: None,
        protocol_era: None,
        authorization: None,
    }
}

fn status_name(status: McpServerStatusKind) -> &'static str {
    match status {
        McpServerStatusKind::Connecting => "connecting",
        McpServerStatusKind::Connected => "connected",
        McpServerStatusKind::Disabled => "disabled",
        McpServerStatusKind::Disconnected => "disconnected",
        McpServerStatusKind::Failed => "failed",
        McpServerStatusKind::Untrusted => "untrusted",
    }
}

fn status_tone(status: McpServerStatusKind) -> SidebarTone {
    match status {
        McpServerStatusKind::Connected => SidebarTone::Success,
        McpServerStatusKind::Connecting => SidebarTone::Accent,
        McpServerStatusKind::Failed => SidebarTone::Danger,
        McpServerStatusKind::Untrusted => SidebarTone::Warning,
        _ => SidebarTone::Muted,
    }
}

fn transport_name(transport: McpServerTransportType) -> &'static str {
    match transport {
        McpServerTransportType::Stdio => "stdio",
        McpServerTransportType::Http => "http",
        McpServerTransportType::Sse => "sse",
    }
}

fn tools_text(count: i64) -> String {
    if count == 1 {
        "1 tool".to_string()
    } else {
        format!("{count} tools")
    }
}

/// `padEndDisplay`.
fn pad_end_display(value: &str, cells: usize) -> String {
    let visible = truncate_display(value, cells);
    let width = display_width(&visible);
    format!("{visible}{}", " ".repeat(cells.saturating_sub(width)))
}

/// `formatMcpStatusLine`.
fn format_status_line(name: &str, status: &McpServerStatus) -> String {
    let error = status
        .error
        .as_deref()
        .filter(|error| !error.is_empty())
        .map(|error| format!(" ({error})"))
        .unwrap_or_default();
    format!(
        "{name}: {} via {}; {}{error}",
        status_name(status.status),
        transport_name(status.transport),
        tools_text(status.tool_count)
    )
}

/// `formatMcpStatusList`: by name (`localeCompare`), or `No MCP servers configured.`.
fn format_status_list(statuses: &[(String, McpServerStatus)]) -> String {
    if statuses.is_empty() {
        return "No MCP servers configured.".to_string();
    }
    let mut entries: Vec<&(String, McpServerStatus)> = statuses.iter().collect();
    entries.sort_by(|(left, _), (right, _)| locale_compare(left, right));
    std::iter::once("MCP servers:".to_string())
        .chain(
            entries
                .iter()
                .map(|(name, status)| format!("- {}", format_status_line(name, status))),
        )
        .collect::<Vec<_>>()
        .join("\n")
}

/// `localeCompare` (ICU root collation) for server names: punctuation first (`_`, `-`, `,`,
/// `;`, `:`, `!`, `?`, `.` in that order, other symbols after them), then digits, then letters
/// without case; at equal letters lower case first. Unverified beyond these characters.
fn locale_compare(left: &str, right: &str) -> std::cmp::Ordering {
    fn weight(c: char) -> (u8, u32) {
        const PUNCTUATION: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
        match c {
            '0'..='9' => (2, u32::from(c)),
            'a'..='z' | 'A'..='Z' => (3, u32::from(c.to_ascii_lowercase())),
            other => match PUNCTUATION.find(other) {
                Some(index) => (1, index as u32),
                None => (4, u32::from(other)),
            },
        }
    }
    left.chars()
        .map(weight)
        .cmp(right.chars().map(weight))
        .then_with(|| {
            left.chars()
                .map(|c| c.is_ascii_uppercase())
                .cmp(right.chars().map(|c| c.is_ascii_uppercase()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_adapters::mcp::process_tree::process_table;

    /// A stand-in server (POSIX sh, newline-delimited JSON-RPC; arguments `<log> <set>`):
    /// `initialize`, `tools/list` (`echo`, `slow`, `crash`), `tools/call`. Set `full` starts a
    /// `sleep` child too. It logs `<pid>\tspawn <cwd>` and every line it reads.
    const STAND_IN: &str = r#"log="$1"; set="${2:-full}"
note() { printf '%s\t%s\n' "$$" "$1" >> "$log"; }
send() { printf '%s\n' "$1"; }
note "spawn $(pwd)"
if [ "$set" = full ]; then sleep 300 & fi
while IFS= read -r line; do
  note "recv $line"
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\)}$/\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  result() { send '{"jsonrpc":"2.0","id":'"$id"',"result":'"$1"'}'; }
  case "$method" in
    initialize) result '{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"stand-in","version":"0.0.1"}}' ;;
    tools/list) result '{"tools":[{"name":"echo","description":"Echoes the text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}},"annotations":{"readOnlyHint":true}},{"name":"crash","inputSchema":{"type":"object"}},{"name":"big","description":"Returns 120000 characters.","inputSchema":{"type":"object"}}]}' ;;
    tools/call)
      name=$(printf '%s' "$line" | sed -n 's/.*"params":{"name":"\([^"]*\)".*/\1/p')
      case "$name" in
        echo) text=$(printf '%s' "$line" | sed -n 's/.*"arguments":{"text":"\([^"]*\)".*/\1/p')
              result '{"content":[{"type":"text","text":"echo: '"$text"'"}]}' ;;
        big) result '{"content":[{"type":"text","text":"'"$(head -c 120000 /dev/zero | tr '\000' x)"'"}]}' ;;
        crash) exit 3 ;;
      esac ;;
    ping) result '{}' ;;
  esac
done
"#;

    struct Scratch {
        root: PathBuf,
        log: PathBuf,
    }

    /// A scratch tree beside the test executable: `home/` (the scratch HOME), `repo/.git`,
    /// `repo/sub`, the stand-in and its log.
    fn scratch(tag: &str) -> Scratch {
        let exe = std::env::current_exe().expect("the test executable");
        let root = exe
            .parent()
            .expect("a directory")
            .join(format!("chat-mcp-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("home/.zcodium/cli")).expect("home");
        std::fs::create_dir_all(root.join("repo/.git")).expect("repo");
        std::fs::create_dir_all(root.join("repo/sub/.zcode")).expect("sub");
        std::fs::write(root.join("server.sh"), STAND_IN).expect("stand-in");
        let log = root.join("server.log");
        std::fs::write(&log, "").expect("log");
        Scratch { root, log }
    }

    fn write(path: PathBuf, value: Value) {
        std::fs::write(path, zc_json::stringify::to_string_pretty(&value, 2)).expect("written");
    }

    fn text(path: &Path) -> String {
        path.display().to_string()
    }

    /// Phase C of lanes/t2/mcp_probe.ts (C.sub, C.repo, C.deeper): the same files, the same
    /// servers, sources, diagnostic and project files.
    #[test]
    fn declarations_load_as_the_probe() {
        let s = scratch("load");
        let home = s.root.join("home");
        let repo = s.root.join("repo");
        std::fs::create_dir_all(repo.join("sub/deeper")).expect("deeper");
        write(
            home.join(USER_CONFIG_FILE),
            json!({"mcp": {"servers": {
                "shared": {"type": "stdio", "command": "user-shared"},
                "user-only": {"command": "uo", "environment": {"A": "1"}, "enable": false, "timeout": 5},
                "remote": {"type": "remote", "url": "http://127.0.0.1:9/mcp", "http_headers": {"X": "1"}},
                "bad": {"type": "stdio"},
                "sse1": {"type": "sse", "url": "http://127.0.0.1:9/sse", "headers": {"A": "b"}, "oauth": {"type": "authorization_code"}},
                "both": {"type": "stdio", "command": "user-both", "enabled": true, "enable": false},
            }}}),
        );
        write(
            repo.join("zcode.json"),
            json!({"mcp": {"servers": {"shared": {"command": "root-shared"}, "proj-root": {"command": "pr", "cwd": "tools"}}}}),
        );
        write(
            repo.join("sub/.zcode/config.json"),
            json!({"mcp": {"servers": {"shared": {"command": "sub-shared"}, "proj-sub": {"command": "ps"}, "proj-root": {"command": "pr2"}}}}),
        );
        write(
            repo.join("sub/zcode.json"),
            json!({"mcp": {"servers": {"proj-sub-json": {"command": "psj", "cwd": "/abs/elsewhere"}}}}),
        );
        let home_text = text(&home);
        let user_servers = json!({
            "user-only": {"enabled": false, "type": "stdio", "command": "uo", "env": {"A": "1"}},
            "remote": {"type": "http", "url": "http://127.0.0.1:9/mcp", "headers": {"X": "1"}},
            "sse1": {"type": "sse", "url": "http://127.0.0.1:9/sse", "headers": {"A": "b"}, "oauth": {"type": "authorization_code"}},
            "both": {"enabled": false, "type": "stdio", "command": "user-both"},
        });
        let sub_cwd = text(&repo.join("sub"));
        let cases = [
            (
                repo.join("sub"),
                vec![
                    (
                        "shared",
                        json!({"type": "stdio", "command": "user-shared"}),
                        true,
                    ),
                    (
                        "proj-sub",
                        json!({"type": "stdio", "command": "ps", "cwd": sub_cwd}),
                        false,
                    ),
                    (
                        "proj-root",
                        json!({"type": "stdio", "command": "pr2", "cwd": sub_cwd}),
                        false,
                    ),
                ],
                3,
            ),
            (
                repo.join("sub/deeper"),
                vec![
                    (
                        "shared",
                        json!({"type": "stdio", "command": "user-shared"}),
                        true,
                    ),
                    (
                        "proj-sub",
                        json!({"type": "stdio", "command": "ps", "cwd": sub_cwd}),
                        false,
                    ),
                    (
                        "proj-root",
                        json!({"type": "stdio", "command": "pr2", "cwd": sub_cwd}),
                        false,
                    ),
                ],
                3,
            ),
            (
                repo.clone(),
                vec![
                    (
                        "shared",
                        json!({"type": "stdio", "command": "user-shared"}),
                        true,
                    ),
                    (
                        "proj-root",
                        json!({"type": "stdio", "command": "pr", "cwd": text(&repo.join("tools"))}),
                        false,
                    ),
                ],
                1,
            ),
        ];
        for (cwd, project, files) in cases {
            let loaded = McpServers::load(Some(&home_text), &text(&cwd));
            let names: Vec<&str> = loaded.servers.iter().map(|s| s.name.as_str()).collect();
            let mut expected: Vec<&str> = project.iter().map(|(name, _, _)| *name).collect();
            expected.extend(["user-only", "remote", "sse1", "both"]);
            assert_eq!(names, expected, "{cwd:?}");
            for (name, config, user) in &project {
                let server = loaded
                    .servers
                    .iter()
                    .find(|s| s.name == *name)
                    .expect("declared");
                assert_eq!(
                    &serde_json::to_value(&server.config).expect("json"),
                    config,
                    "{name}"
                );
                assert_eq!(server.source == McpServerSource::User, *user, "{name}");
            }
            for (name, config) in user_servers.as_object().expect("object") {
                let server = loaded
                    .servers
                    .iter()
                    .find(|s| s.name == *name)
                    .expect("declared");
                assert_eq!(
                    &serde_json::to_value(&server.config).expect("json"),
                    config,
                    "{name}"
                );
                assert_eq!(server.source, McpServerSource::User);
            }
            assert!(loaded.enabled);
            assert_eq!(
                loaded.diagnostics,
                [ConfigDiagnostic {
                    code: "config_mcp_server_invalid".to_string(),
                    message: "command: Invalid input: expected string, received undefined"
                        .to_string(),
                    path: Some("mcp.servers.bad".to_string()),
                    file_path: text(&home.join(USER_CONFIG_FILE)),
                }]
            );
            let found = declaration_files(Some(&home_text), &text(&cwd))
                .project
                .iter()
                .filter(|path| path.exists())
                .count();
            assert_eq!(found, files);
        }
        write(
            repo.join("sub/.zcode/config.json"),
            json!({"features": {"mcp": false}}),
        );
        let off = McpServers::load(Some(&home_text), &text(&repo.join("sub")));
        assert!(!off.enabled);
        let session = McpSession::start(off, &[], EnvRecord::new(), &text(&repo), "0.0.0");
        assert_eq!(session.command("list"), MCP_NOT_AVAILABLE);
        session.shut_down();
    }

    fn living(groups: &[i32]) -> usize {
        process_table()
            .iter()
            .filter(|row| groups.contains(&row.pgid) && !row.zombie)
            .count()
    }

    fn spawned(log: &Path) -> Vec<i32> {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("\tspawn "))
            .filter_map(|line| line.split('\t').next()?.parse().ok())
            .collect()
    }

    /// The session against the stand-in with a scratch HOME and a scratch database: a user
    /// server starts, a workspace server waits for the user's word (O2), the tools, a call
    /// through the entry, the row fields, `/mcp`, the sidebar, the stored trust, shutdown with
    /// no server process left.
    #[test]
    fn the_session_starts_asks_calls_and_stops() {
        let s = scratch("session");
        let home = s.root.join("home");
        let repo = s.root.join("repo");
        let server = |set: &str| json!({"command": "sh", "args": [text(&s.root.join("server.sh")), text(&s.log), set]});
        write(
            home.join(USER_CONFIG_FILE),
            json!({"mcp": {"servers": {"mine": server("full"), "gone": {"command": text(&s.root.join("no-such-program"))}}}}),
        );
        write(
            repo.join("zcode.json"),
            json!({"mcp": {"servers": {"proj": server("small")}}}),
        );
        let db = text(&s.root.join("store.sqlite"));
        let store = ScreenStore::open(&db).expect("scratch store");
        let directory = text(&repo);
        let servers = McpServers::load(Some(&text(&home)), &directory);
        let env: EnvRecord = std::env::vars()
            .filter(|(key, _)| key == "PATH")
            .chain([("HOME".to_string(), text(&home))])
            .collect();
        let trusted = store.trusted_workspace_servers(&directory);
        assert!(trusted.is_empty());
        let session = McpSession::start(servers, &trusted, env.clone(), &directory, "1.2.3");
        session.wait_ready(&CancelToken::new()).expect("ready");
        let brief: Vec<(String, McpServerStatusKind, i64)> = session
            .status()
            .into_iter()
            .map(|(name, status)| (name, status.status, status.tool_count))
            .collect();
        assert_eq!(
            brief,
            [
                ("proj".to_string(), McpServerStatusKind::Untrusted, 0),
                ("mine".to_string(), McpServerStatusKind::Connected, 3),
                ("gone".to_string(), McpServerStatusKind::Failed, 0),
            ]
        );
        assert_eq!(
            spawned(&s.log).len(),
            1,
            "the workspace server started nothing"
        );
        let questions = session.questions();
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].title(), "Start MCP server proj?");
        assert_eq!(
            questions[0].rows()[..2],
            [
                format!("Declared in {}", text(&repo.join("zcode.json"))),
                format!(
                    "Command: sh {} {} small",
                    text(&s.root.join("server.sh")),
                    text(&s.log)
                ),
            ]
        );
        assert_eq!(
            session.command("list"),
            format!(
                "MCP servers:\n- gone: failed via stdio; 0 tools (ENOENT: no such file or directory, posix_spawn '{}')\n- mine: connected via stdio; 3 tools\n- proj: untrusted via stdio; 0 tools",
                text(&s.root.join("no-such-program"))
            )
        );
        let sidebar: Vec<String> = session
            .sidebar_lines()
            .into_iter()
            .map(|l| l.text)
            .collect();
        assert_eq!(sidebar[0], "Servers   1/3 connected");
        // The status is padded to 12 cells, the name only cut to 13 (`truncateDisplay`).
        assert_eq!(sidebar[1], "failed       gone stdio 0 tools");
        assert!(sidebar[2].starts_with("ENOENT: no such file or directory"));
        assert_eq!(display_width(&sidebar[2]), 40);
        assert_eq!(sidebar[3], "connected    mine stdio 3 tools");
        assert_eq!(sidebar[4], "untrusted    proj stdio 0 tools");
        assert_eq!(sidebar.len(), 5);

        // The tools and a call through the entry, with the row's fields.
        let entries = session.tool_entries();
        let names: Vec<&str> = entries.iter().map(|e| e.metadata.name.as_str()).collect();
        assert_eq!(
            names,
            ["mcp__mine__echo", "mcp__mine__crash", "mcp__mine__big"]
        );
        let context = zc_core::tool::types::ToolExecutionContext::new(
            "call_placeholder",
            "sess_placeholder",
            directory.clone(),
            directory.clone(),
            CancelToken::new(),
        );
        let output = (entries[0].handler)(&json!({"text": "hi"}), &context).expect("output");
        let format = entries[0]
            .format_model_content
            .clone()
            .expect("a formatter");
        assert_eq!(
            format(&output),
            zc_contracts::model::index::ModelMessageContent::Text("echo: hi".to_string())
        );
        let fields = session
            .result_fields("mcp__mine__echo", Some(&output))
            .expect("fields");
        assert_eq!(
            fields.display,
            Some(
                json!({"kind": "mcp_tool", "serverName": "mine", "toolName": "echo", "description": "Echoes the text back."})
            )
        );
        assert_eq!(
            fields.serialization,
            Some(
                json!({"truncated": false, "originalBytes": 8, "returnedBytes": 8, "budgetStrategy": "truncate"})
            )
        );
        let big = (entries[2].handler)(&json!({}), &context).expect("big");
        let cut = session
            .result_fields("mcp__mine__big", Some(&big))
            .expect("fields");
        assert_eq!(
            cut.serialization,
            Some(
                json!({"truncated": true, "originalBytes": 120000, "returnedBytes": 50000, "budgetStrategy": "truncate"})
            )
        );
        assert_eq!(session.result_fields("Read", None), None);

        // "Always start in this project": stored, connected, tools offered after the user's.
        let before = session.revision();
        assert_eq!(
            session.answer("proj", WorkspaceServerAnswer::AlwaysInProject, Some(&store)),
            "Starting MCP server proj."
        );
        session.wait_ready(&CancelToken::new()).expect("ready");
        assert!(session.revision() > before);
        assert_eq!(session.questions(), []);
        let digest = stdio_declaration_digest(
            &McpServers::load(Some(&text(&home)), &directory).servers[0].config,
        )
        .expect("a digest");
        assert_eq!(
            store.trusted_workspace_servers(&directory),
            [("proj".to_string(), digest)]
        );
        let names: Vec<String> = session
            .tool_entries()
            .iter()
            .map(|e| e.metadata.name.clone())
            .collect();
        assert_eq!(
            names[3..],
            ["mcp__proj__echo", "mcp__proj__crash", "mcp__proj__big"]
        );

        // /mcp disconnect and connect with the original's texts.
        assert_eq!(
            session.command("disconnect proj"),
            "MCP server proj: disconnected via stdio; 0 tools."
        );
        assert_eq!(
            session.command("disconnect nope"),
            "MCP server is not connected: nope"
        );
        assert_eq!(
            session.command("CONNECT proj"),
            "MCP server proj: connected via stdio; 3 tools."
        );
        assert_eq!(
            session.command("connect nope"),
            "Unable to connect MCP server nope: MCP server is not configured: nope"
        );
        assert_eq!(session.command("bogus"), MCP_USAGE);
        assert_eq!(session.command("connect"), MCP_USAGE);

        let groups = spawned(&s.log);
        assert_eq!(groups.len(), 3, "mine, proj, proj again");
        assert!(living(&groups) >= 3, "mine and its child, proj");
        session.shut_down();
        assert_eq!(living(&groups), 0);

        // A new session of the same project starts the trusted server without a question; a
        // changed declaration asks again.
        let again = McpSession::start(
            McpServers::load(Some(&text(&home)), &directory),
            &store.trusted_workspace_servers(&directory),
            env.clone(),
            &directory,
            "1.2.3",
        );
        assert_eq!(again.questions(), []);
        again.wait_ready(&CancelToken::new()).expect("ready");
        again.shut_down();
        write(
            repo.join("zcode.json"),
            json!({"mcp": {"servers": {"proj": server("full")}}}),
        );
        let changed = McpSession::start(
            McpServers::load(Some(&text(&home)), &directory),
            &store.trusted_workspace_servers(&directory),
            env,
            &directory,
            "1.2.3",
        );
        assert_eq!(changed.questions().len(), 1);
        assert_eq!(
            changed.answer("proj", WorkspaceServerAnswer::DoNotStart, None),
            "MCP server proj was not started."
        );
        changed.wait_ready(&CancelToken::new()).expect("ready");
        changed.shut_down();
        let groups = spawned(&s.log);
        assert_eq!(living(&groups), 0, "no server process is left");
    }

    /// Pinned by bun: `[...].sort((a, b) => a.localeCompare(b))`.
    #[test]
    fn names_sort_like_locale_compare() {
        let mut names = vec![
            "stand-in",
            "Probe",
            "probe.two",
            "a_b",
            "a-b",
            "gone",
            "9x",
            "probe",
            "a.b",
            "a,b",
        ];
        names.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(
            names,
            [
                "9x",
                "a_b",
                "a-b",
                "a,b",
                "a.b",
                "gone",
                "probe",
                "Probe",
                "probe.two",
                "stand-in"
            ]
        );
    }
}
