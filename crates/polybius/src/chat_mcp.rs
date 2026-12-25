//! MCP on the chat screen, stage 1 (lanes/t2/BRIEF-13.md, design "Brief 12 part 2" in
//! lanes/t2/STATUS.md): the servers the user declared, their connections and their tools, behind
//! the calls the screen makes (lanes/t2/REQUESTS.md R26).
//!
//! - [`McpServers::from_config`] (R-CFG-14): the declarations come from the screen's ONE loaded
//!   configuration, lane t4's `chat_config::ScreenConfig` (zc-adapters `config`, the port of
//!   the original's `createConfig`; decision O1: the original's own files only). It gives
//!   `features.mcp`, the merged servers (legacy keys normalized, an invalid server skipped with
//!   `config_mcp_server_invalid`, a project stdio server's `cwd` resolved against its file's
//!   directory, the last loaded project file with an `mcp` object supplying every project
//!   server, user servers shadowing project servers of the same name), each server's source,
//!   and the files' diagnostics (a file invalid anywhere is dropped whole with
//!   `config_file_invalid`, as the original). It is the only entry point (seventeenth brief
//!   part 2: the former wrapper `McpServers::load` lost its last caller and is gone); a process
//!   without any home directory hands it `ScreenConfig::load_without_home` (R-CFG-22: no user
//!   file read, its one `config_file_invalid` diagnostic with node's `os.homedir()` failure,
//!   the project servers as the original's `createConfig` with an explicit user path loads
//!   them, lanes/t4/scratch/nohome-out/1796210167498.txt line `H.createConfig.userPath`).
//!   The file a project server was declared in (the O2 question's "Declared in") is not part of
//!   the original's configuration: it is `ScreenConfig::project_mcp_file` (R-CFG-21), the last
//!   loaded project file with an own `mcp` object; the project files are read once.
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
//!   It was decided for stdio servers only; since run 14 of lane t18 HTTP and SSE servers get
//!   the same. OPEN for the owner of the project (lanes/t18/STATUS.md, run 14).
//! - HTTP, SSE and OAuth servers (lane t22's adapter, run 14 of lane t18): [`McpRemote`].
//! - Not in stage 1: images on the wire (an image reaches the model as its
//!   stored text, O4), MCP Apps, elicitation, resources and prompts, plugin servers, tool search.

use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};
use zc_adapters::config::config_factory::McpServerConfigSource;
use zc_adapters::config::schema::ConfigDiagnosticCode;
use zc_adapters::mcp::index::{
    CreateMcpAdapterOptions, McpAdapter, McpRemoteOptions, create_mcp_adapter,
    stdio_declaration_digest,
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
use zc_shared::runtime_env::EnvRecord;
use zc_tui::app_terminal_width::{display_width, truncate_display};

use crate::chat_config::ScreenConfig;
use crate::chat_store::{ScreenStore, ToolResultFields};

/// The usage line of `/mcp`.
pub const MCP_USAGE: &str = "Usage: /mcp [list|status|connect <server>|disconnect <server>]";
/// `/mcp list` when MCP is off (`features.mcp: false`: the original has no MCP port then).
pub const MCP_NOT_AVAILABLE: &str = "MCP is not available in this client.";
/// The help line of `/mcp` (the original's command center).
pub const MCP_HELP_LINE: &str = "/mcp [list|status|connect|disconnect]  Show or manage MCP servers";
/// The user file under the home directory.
pub const USER_CONFIG_FILE: &str = concat!(zc_shared::data_root_dir_name!(), "/cli/config.json");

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

impl McpServers {
    /// The servers of the screen's loaded configuration (R-CFG-14, module text): in the
    /// configuration's order (project servers first, a user server in the place of a project
    /// server of its name); a server of the user file, the environment or the command line
    /// starts without asking (`McpServerSource::User`), a project server after the user's word
    /// (O2). `diagnostics` are the configuration's `config_mcp_server_invalid` and
    /// `config_file_invalid` diagnostics (user file, then project files); they are also among
    /// `ScreenConfig::notices`, so a screen shows one of the two lists, not both.
    pub fn from_config(config: &ScreenConfig) -> McpServers {
        let sources = config.sources();
        // R-CFG-21: the last loaded project file with an own `mcp` object (the merge keeps that
        // object whole; lanes/t2/config_reader_probe.ts cases e, f, h; section M of
        // lanes/t4/config_sources_probe.ts). A project server implies such a file, so `None`
        // (no file) is never named for a server.
        let project_file = config.project_mcp_file().unwrap_or_default().to_string();
        let servers = config
            .config()
            .mcp
            .servers
            .iter()
            .map(|(name, server)| DeclaredServer {
                name: name.clone(),
                config: server.clone(),
                source: match sources.mcp.server_sources.get(name) {
                    Some(McpServerConfigSource::Project) => McpServerSource::Project {
                        file: project_file.clone(),
                    },
                    _ => McpServerSource::User,
                },
            })
            .collect();
        let diagnostics = sources
            .user
            .diagnostics
            .iter()
            .chain(&sources.project.diagnostics)
            .filter(|diagnostic| {
                matches!(
                    diagnostic.code,
                    ConfigDiagnosticCode::ConfigMcpServerInvalid
                        | ConfigDiagnosticCode::ConfigFileInvalid
                )
            })
            .map(|diagnostic| ConfigDiagnostic {
                code: diagnostic.code.as_str().to_string(),
                message: diagnostic.message.clone(),
                path: diagnostic.path.clone(),
                file_path: diagnostic.file_path.clone().unwrap_or_default(),
            })
            .collect();
        McpServers {
            servers,
            diagnostics,
            enabled: config.config().features.mcp,
        }
    }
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
    /// (run 14) The remote servers whose authorization waits for the user's browser.
    authorizing: HashSet<String>,
    /// (run 14) Lines for the transcript ([`McpSession::take_notices`]).
    notices: Vec<String>,
}

/// (run 14) Opens an address in the user's browser; `Err` says why it did not.
pub type AddressOpener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// (run 14) What [`McpSession::start`] gives its adapter for remote servers.
#[derive(Clone)]
pub struct McpRemote {
    /// Opens the authorization address (the screen: [`system_opener`]; a test: its own).
    pub opener: AddressOpener,
    /// Where the credentials are kept (`None`: the shared store under the data root).
    pub credential_store:
        Option<Arc<dyn zc_adapters::mcp::oauth_credentials::McpOAuthCredentialStore>>,
}

/// (run 14) The system's browser (`zc_adapters::auth::browser::open_url_in_browser`).
pub fn system_opener() -> AddressOpener {
    Arc::new(|url| {
        let result = zc_adapters::auth::browser::open_url_in_browser(
            url,
            zc_adapters::auth::credential_cipher::node_platform(),
            &zc_adapters::auth::browser::SystemBrowserSpawner,
        );
        if result.opened {
            return Ok(());
        }
        let reason = result.reason.unwrap_or_else(|| "no reason given".into());
        Err(format!("{}: {reason}", result.command))
    })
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
        let remote = McpRemote {
            opener: system_opener(),
            credential_store: None,
        };
        McpSession::start_with(servers, trusted, env, directory, client_version, remote)
    }

    /// (run 14) [`McpSession::start`] with the opener and the credential store of remote
    /// servers. A server that asks for an authorization gets its address opened and a line with
    /// the address for the transcript; the connect thread waits for the answer (300 s at most,
    /// the adapter's limit), turns do not ([`McpSession::wait_ready`]), and
    /// [`McpSession::cancel_authorizations`] ends the wait.
    pub fn start_with(
        servers: McpServers,
        trusted: &[(String, String)],
        env: EnvRecord,
        directory: &str,
        client_version: &str,
        remote: McpRemote,
    ) -> Arc<McpSession> {
        let adapter = create_mcp_adapter(CreateMcpAdapterOptions {
            client_name: "polybius".to_string(),
            client_version: client_version.to_string(),
            env,
            network: None,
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
        let waiting = Arc::downgrade(&session);
        let opener = remote.opener;
        session.adapter.set_remote_options(McpRemoteOptions {
            credential_store: remote.credential_store,
            open_authorization_url: Some(Arc::new(move |context| {
                // The line first: the address must be there when no browser opens.
                if let Some(session) = waiting.upgrade() {
                    session.authorization_asked(&context.server_name, &context.authorization_url);
                }
                if let Err(reason) = opener(&context.authorization_url)
                    && let Some(session) = waiting.upgrade()
                {
                    session
                        .lock()
                        .notices
                        .push(format!("The browser did not open ({reason})."));
                }
                Ok(())
            })),
            ..McpRemoteOptions::default()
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

    /// A remote server's connect waits for the user's authorization at `url`.
    fn authorization_asked(&self, name: &str, url: &str) {
        let mut state = self.lock();
        state.authorizing.insert(name.to_string());
        state.notices.push(format!(
            "MCP server {name} asks for your authorization. If no browser opens, open this address yourself (Esc cancels):\n{url}"
        ));
        drop(state);
        self.changed.notify_all();
    }

    /// (run 14) The lines for the transcript since the last call.
    pub fn take_notices(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().notices)
    }

    /// (run 14) Ends every wait for an authorization (the screen's Escape): each such server is
    /// disconnected, which aborts its connect; the other servers are untouched. Returns whether
    /// one waited.
    pub fn cancel_authorizations(self: &Arc<Self>) -> bool {
        let names: Vec<String> = self.lock().authorizing.drain().collect();
        for name in &names {
            let _ = self.adapter.disconnect_server(name);
            self.lock().notices.push(format!(
                "Authorization of MCP server {name} cancelled. /mcp connect {name} asks again."
            ));
        }
        if !names.is_empty() {
            self.bump();
        }
        !names.is_empty()
    }

    /// Whether every server still connecting waits for the user's authorization only.
    fn only_authorizations_wait(&self) -> bool {
        let authorizing = self.lock().authorizing.clone();
        if authorizing.is_empty() {
            return false;
        }
        let statuses = self.adapter.status().unwrap_or_default();
        self.declared.iter().all(|server| {
            authorizing.contains(&server.name)
                || statuses
                    .get(&server.name)
                    .is_none_or(|status| status.status != McpServerStatusKind::Connecting)
        })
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
            for (name, _) in &servers {
                state.authorizing.remove(name);
            }
            state.pending -= 1;
            state.revision += 1;
            drop(state);
            session.changed.notify_all();
        });
        self.lock().threads.push(handle);
    }

    /// Blocks until no server is connecting any more (the first request of a turn waits, as
    /// `initializeMcp` does), or until `cancel` fires. (run 14) A server that waits for the
    /// user's authorization is not waited for: its tools come with a later request.
    pub fn wait_ready(&self, cancel: &CancelToken) -> Result<(), CancelReason> {
        let mut state = self.lock();
        while state.pending > 0 {
            if let Some(reason) = cancel.reason() {
                return Err(reason);
            }
            if !state.authorizing.is_empty() {
                drop(state);
                if self.only_authorizations_wait() {
                    return Ok(());
                }
                state = self.lock();
            }
            state = self
                .changed
                .wait_timeout(state, Duration::from_millis(50))
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        Ok(())
    }

    /// Run 8 (R-T18-14): the session's MCP client, read-only (the runtime path serves its
    /// `McpPort` over the same client the screen connected).
    pub fn adapter(&self) -> Arc<McpAdapter> {
        self.adapter.clone()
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
        self.lock().authorizing.remove(name);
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

/// `left.localeCompare(right)` for the names of servers.
fn locale_compare(left: &str, right: &str) -> std::cmp::Ordering {
    zc_libs::locale_compare::locale_compare(left, right, Default::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_config::ScreenConfigInputs;
    use std::path::{Path, PathBuf};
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
        std::fs::create_dir_all(root.join("home/.polybius/cli")).expect("home");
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

    /// The servers of the configuration loaded for the scratch home `home` and the working
    /// directory `cwd` (no environment, no options): `ScreenConfig::load`, then
    /// `McpServers::from_config`, the screen's own path.
    fn load(home: &Path, cwd: &str) -> McpServers {
        McpServers::from_config(&ScreenConfig::load(&ScreenConfigInputs {
            home: text(home),
            working_directory: cwd.to_string(),
            ..ScreenConfigInputs::default()
        }))
    }

    /// Phase C of lanes/t2/mcp_probe.ts (C.sub, C.repo, C.deeper): the same files, the same
    /// servers, sources, diagnostic and project files, through `ScreenConfig::load` and
    /// `McpServers::from_config` (R-CFG-14).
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
            let config = ScreenConfig::load(&ScreenConfigInputs {
                home: home_text.clone(),
                working_directory: text(&cwd),
                ..ScreenConfigInputs::default()
            });
            let loaded = McpServers::from_config(&config);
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
            assert_eq!(config.sources().project.paths.len(), files);
        }
        write(
            repo.join("sub/.zcode/config.json"),
            json!({"features": {"mcp": false}}),
        );
        let off = load(&home, &text(&repo.join("sub")));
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
        let servers = load(&home, &directory);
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
        let digest =
            stdio_declaration_digest(&load(&home, &directory).servers[0].config).expect("a digest");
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
            load(&home, &directory),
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
            load(&home, &directory),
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

    /// R-MCP-1 on the screen's path, 50 times: zc-core's entry (with the session's clock)
    /// calls, through the session's adapter, a tool the stand-in never answers, under a tool
    /// timeout of 40 ms. Every call fails with the executor's text and the server receives
    /// `notifications/cancelled` with the executor's reason (the original's texts, pinned by
    /// lanes/t2/mcp_probe.ts T2 with 2000 ms), never the adapter's `MCP error -32001`.
    #[test]
    fn a_call_that_outlives_its_timeout_ends_with_the_executors_text_every_time() {
        let s = scratch("race");
        let home = s.root.join("home");
        let directory = text(&s.root.join("repo"));
        write(
            home.join(USER_CONFIG_FILE),
            json!({"mcp": {"servers": {"mine": {"command": "sh", "args": [text(&s.root.join("server.sh")), text(&s.log), "small"]}}}}),
        );
        let env: EnvRecord = std::env::vars()
            .filter(|(key, _)| key == "PATH")
            .chain([("HOME".to_string(), text(&home))])
            .collect();
        let servers = load(&home, &directory);
        let session = McpSession::start(servers, &[], env, &directory, "1.2.3");
        session.wait_ready(&CancelToken::new()).expect("ready");
        let mut hang = session
            .adapter
            .list_tools()
            .expect("tools")
            .into_iter()
            .find(|descriptor| descriptor.tool_name == "echo")
            .expect("echo");
        hang.tool_name = "hang".to_string();
        hang.name = None;
        hang.timeout_ms = Some(40);
        let entries = mcp_tool_entries(
            session.adapter.clone(),
            session.clock.clone(),
            &[hang],
            &RegisterMcpToolsOptions::default(),
        );
        assert_eq!(entries[0].metadata.name, "mcp__mine__hang");
        let mut outcomes = std::collections::BTreeMap::<String, usize>::new();
        for _ in 0..50 {
            let context = zc_core::tool::types::ToolExecutionContext::new(
                "call_placeholder",
                "sess_placeholder",
                directory.clone(),
                directory.clone(),
                CancelToken::new(),
            );
            let outcome = match (entries[0].handler)(&json!({}), &context) {
                Ok(output) => format!("answered {output}"),
                Err(error) => format!("{:?}: {}", error.type_, error.message),
            };
            *outcomes.entry(outcome).or_default() += 1;
        }
        assert_eq!(
            outcomes.into_iter().collect::<Vec<_>>(),
            [(
                "ToolTimeout: Tool execution timed out after 40ms".to_string(),
                50
            )]
        );
        let cancelled = |log: &Path| -> Vec<String> {
            std::fs::read_to_string(log)
                .unwrap_or_default()
                .lines()
                .filter(|line| line.contains("notifications/cancelled"))
                .map(str::to_string)
                .collect()
        };
        let started = std::time::Instant::now();
        while cancelled(&s.log).len() < 50 && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let lines = cancelled(&s.log);
        let executors = r#""reason":"Error: Tool execution timed out after 40ms""#;
        assert_eq!(
            (
                lines.len(),
                lines.iter().filter(|l| l.contains(executors)).count()
            ),
            (50, 50)
        );
        let groups = spawned(&s.log);
        session.shut_down();
        assert_eq!(living(&groups), 0, "no server process is left");
    }

    /// The outline a case is compared by: enabled flag, servers with their source, diagnostics
    /// (the scratch root written `<R>`).
    fn outline(servers: &McpServers, root: &Path) -> String {
        let root = text(root);
        let listed: Vec<String> = servers
            .servers
            .iter()
            .map(|d| {
                let source = match &d.source {
                    McpServerSource::User => "user".to_string(),
                    McpServerSource::Project { file } => format!("project:{file}"),
                };
                let config = serde_json::to_string(&d.config).expect("json");
                format!("{}={config} [{source}]", d.name).replace(&root, "<R>")
            })
            .collect();
        let diagnostics: Vec<String> = servers
            .diagnostics
            .iter()
            .map(|d| {
                format!("{} {:?} {} @{}", d.code, d.path, d.message, d.file_path)
                    .replace(&root, "<R>")
            })
            .collect();
        expected_outline(
            servers.enabled,
            &listed.iter().map(String::as_str).collect::<Vec<_>>(),
            &diagnostics.iter().map(String::as_str).collect::<Vec<_>>(),
        )
    }

    fn expected_outline(enabled: bool, servers: &[&str], diagnostics: &[&str]) -> String {
        format!("enabled={enabled} servers={servers:?} diagnostics={diagnostics:?}")
    }

    /// R-CFG-14: 16 cases against the original's `createConfig` (lanes/t2/config_reader_probe.ts,
    /// printout lanes/t2/scratch/cfg-out/1796189789565.txt), loaded through `ScreenConfig::load`
    /// and `McpServers::from_config`. Ten are where
    /// this module's former own reader disagreed with the original: a file invalid anywhere is
    /// dropped whole with `config_file_invalid` (a, c, i, k, l; the own reader kept its servers
    /// or said nothing), the parser's texts are node's (b, j: engine_errors_callers_probe.out of
    /// lane t23, v26.15.0; 24.14.0, which the original's package names, is not measured), and the
    /// file named for a
    /// project server is the last project file with an `mcp` object (e; `sources().project.path`
    /// would name the later file without one; since R-CFG-21 `ScreenConfig::project_mcp_file`).
    /// The files named in f, h, n, p, q are that file too (the original names none; the
    /// servers, sources and flags are the original's).
    #[test]
    fn the_configuration_decides_as_the_original() {
        let user_file = "@<R>/home/.polybius/cli/config.json";
        let invalid =
            |message: &str, file: &str| format!("config_file_invalid None {message} {file}");
        let in_repo = "@<R>/repo/zcode.json";
        let expected: Vec<(&str, String)> = vec![
            (
                "a-user-invalid-elsewhere",
                expected_outline(
                    true,
                    &[],
                    &[&invalid(
                        r#"ui.theme: Invalid option: expected one of "auto"|"dark"|"light""#,
                        user_file,
                    )],
                ),
            ),
            (
                "b-user-not-json",
                expected_outline(
                    true,
                    &[],
                    &[&invalid(
                        "Expected property name or '}' in JSON at position 9 (line 1 column 10)",
                        user_file,
                    )],
                ),
            ),
            (
                "c-features-mcp-string",
                expected_outline(
                    true,
                    &[],
                    &[&invalid(
                        "features.mcp: Invalid input: expected boolean, received string",
                        user_file,
                    )],
                ),
            ),
            (
                "d-servers-array",
                expected_outline(
                    true,
                    &[],
                    &[&format!(
                        r#"config_mcp_server_invalid Some("mcp.servers") mcp.servers must be a JSON object; ignoring all MCP servers. {user_file}"#
                    )],
                ),
            ),
            (
                "e-last-project-without-mcp",
                expected_outline(
                    true,
                    &[
                        r#"p={"type":"stdio","command":"p","cwd":"<R>/repo"} [project:<R>/repo/zcode.json]"#,
                    ],
                    &[],
                ),
            ),
            ("f-empty-mcp-later", expected_outline(true, &[], &[])),
            (
                "g-project-features-off",
                expected_outline(false, &[r#"u={"type":"stdio","command":"x"} [user]"#], &[]),
            ),
            (
                "h-same-dir-both-files",
                expected_outline(
                    true,
                    &[
                        r#"b={"type":"stdio","command":"b","cwd":"<R>/repo"} [project:<R>/repo/.zcode/config.json]"#,
                    ],
                    &[],
                ),
            ),
            (
                "i-project-invalid-elsewhere",
                expected_outline(
                    true,
                    &[],
                    &[&invalid(
                        r#"permission.mode: Invalid option: expected one of "plan"|"build"|"edit"|"yolo"|"guarded"|"auto""#,
                        in_repo,
                    )],
                ),
            ),
            (
                "j-project-not-json",
                expected_outline(
                    true,
                    &[],
                    &[&invalid(
                        r#"Unexpected token 'o', "nope" is not valid JSON"#,
                        in_repo,
                    )],
                ),
            ),
            (
                "k-mcp-not-object",
                expected_outline(
                    true,
                    &[],
                    &[&invalid(
                        "mcp: Invalid input: expected object, received number",
                        user_file,
                    )],
                ),
            ),
            (
                "l-root-array",
                expected_outline(
                    true,
                    &[],
                    &[&invalid(
                        "<config>: Invalid input: expected object, received array",
                        user_file,
                    )],
                ),
            ),
            (
                "n-nested-files",
                expected_outline(
                    true,
                    &[
                        r#"in={"type":"stdio","command":"in","cwd":"<R>/loose/in"} [project:<R>/loose/in/zcode.json]"#,
                    ],
                    &[],
                ),
            ),
            (
                "o-user-unknown-key",
                expected_outline(true, &[r#"u={"type":"stdio","command":"x"} [user]"#], &[]),
            ),
            (
                "p-invalid-user-shadow",
                expected_outline(
                    true,
                    &[
                        r#"s={"type":"stdio","command":"p","cwd":"<R>/repo"} [project:<R>/repo/zcode.json]"#,
                    ],
                    &[&format!(
                        r#"config_mcp_server_invalid Some("mcp.servers.s") command: Invalid input: expected string, received undefined {user_file}"#
                    )],
                ),
            ),
            (
                "q-project-cwd-and-http",
                expected_outline(
                    true,
                    &[
                        r#"c={"type":"stdio","command":"c","cwd":"<R>/x"} [project:<R>/repo/.zcode/config.json]"#,
                        r#"h={"type":"http","url":"http://127.0.0.1:9/m"} [project:<R>/repo/.zcode/config.json]"#,
                    ],
                    &[],
                ),
            ),
        ];
        // (label, user file, project files, working directory)
        type Case<'a> = (&'a str, Option<&'a str>, Vec<(&'a str, &'a str)>, &'a str);
        let cases: Vec<Case> = vec![
            (
                "a-user-invalid-elsewhere",
                Some(r#"{"ui":{"theme":5},"mcp":{"servers":{"u":{"command":"x"}}}}"#),
                vec![],
                "repo",
            ),
            ("b-user-not-json", Some(r#"{"mcp": {"#), vec![], "repo"),
            (
                "c-features-mcp-string",
                Some(r#"{"features":{"mcp":"no"},"mcp":{"servers":{"u":{"command":"x"}}}}"#),
                vec![],
                "repo",
            ),
            (
                "d-servers-array",
                Some(r#"{"mcp":{"servers":[1]}}"#),
                vec![],
                "repo",
            ),
            (
                "e-last-project-without-mcp",
                None,
                vec![
                    (
                        "repo/zcode.json",
                        r#"{"mcp":{"servers":{"p":{"command":"p"}}}}"#,
                    ),
                    ("repo/sub/zcode.json", r#"{"ui":{"locale":"en-US"}}"#),
                ],
                "repo/sub",
            ),
            (
                "f-empty-mcp-later",
                None,
                vec![
                    (
                        "repo/zcode.json",
                        r#"{"mcp":{"servers":{"p":{"command":"p"}}}}"#,
                    ),
                    ("repo/sub/zcode.json", r#"{"mcp":{}}"#),
                ],
                "repo/sub",
            ),
            (
                "g-project-features-off",
                Some(r#"{"features":{"mcp":true},"mcp":{"servers":{"u":{"command":"x"}}}}"#),
                vec![("repo/zcode.json", r#"{"features":{"mcp":false}}"#)],
                "repo",
            ),
            (
                "h-same-dir-both-files",
                None,
                vec![
                    (
                        "repo/zcode.json",
                        r#"{"mcp":{"servers":{"a":{"command":"a"}}}}"#,
                    ),
                    (
                        "repo/.zcode/config.json",
                        r#"{"mcp":{"servers":{"b":{"command":"b"}}}}"#,
                    ),
                ],
                "repo",
            ),
            (
                "i-project-invalid-elsewhere",
                None,
                vec![(
                    "repo/zcode.json",
                    r#"{"permission":{"mode":"bogus"},"mcp":{"servers":{"p":{"command":"p"}}}}"#,
                )],
                "repo",
            ),
            (
                "j-project-not-json",
                None,
                vec![("repo/zcode.json", "nope")],
                "repo",
            ),
            ("k-mcp-not-object", Some(r#"{"mcp":5}"#), vec![], "repo"),
            ("l-root-array", Some("[1,2]"), vec![], "repo"),
            (
                "n-nested-files",
                None,
                vec![
                    (
                        "loose/zcode.json",
                        r#"{"mcp":{"servers":{"up":{"command":"up"}}}}"#,
                    ),
                    (
                        "loose/in/zcode.json",
                        r#"{"mcp":{"servers":{"in":{"command":"in"}}}}"#,
                    ),
                ],
                "loose/in",
            ),
            (
                "o-user-unknown-key",
                Some(r#"{"bogusKey":1,"mcp":{"servers":{"u":{"command":"x"}}}}"#),
                vec![],
                "repo",
            ),
            (
                "p-invalid-user-shadow",
                Some(r#"{"mcp":{"servers":{"s":{"type":"stdio"}}}}"#),
                vec![(
                    "repo/zcode.json",
                    r#"{"mcp":{"servers":{"s":{"command":"p"}}}}"#,
                )],
                "repo",
            ),
            (
                "q-project-cwd-and-http",
                None,
                vec![(
                    "repo/.zcode/config.json",
                    r#"{"mcp":{"servers":{"c":{"command":"c","cwd":"../x"},"h":{"url":"http://127.0.0.1:9/m"}}}}"#,
                )],
                "repo",
            ),
        ];
        assert_eq!(cases.len(), 16);
        let mut matched = 0;
        for ((label, user, project, cwd), (expected_label, expected)) in
            cases.into_iter().zip(&expected)
        {
            assert_eq!(label, *expected_label);
            let s = scratch(&format!("cfg-{label}"));
            let home = s.root.join("home");
            if let Some(user) = user {
                std::fs::write(home.join(USER_CONFIG_FILE), user).expect("user");
            }
            for (path, body) in &project {
                let path = s.root.join(path);
                std::fs::create_dir_all(path.parent().expect("dir")).expect("dir");
                std::fs::write(path, body).expect("project");
            }
            let cwd = text(&s.root.join(cwd));
            std::fs::create_dir_all(&cwd).expect("cwd");
            let config = ScreenConfig::load(&ScreenConfigInputs {
                home: text(&home),
                working_directory: cwd.clone(),
                ..ScreenConfigInputs::default()
            });
            let loaded = McpServers::from_config(&config);
            assert_eq!(outline(&loaded, &s.root), *expected, "{label}");
            matched += 1;
        }
        assert_eq!(matched, 16);
    }

    /// R-CFG-22 (seventeenth brief part 2): a process without any home directory loads with
    /// `ScreenConfig::load_without_home`, which ignores `inputs.home` (here a scratch home WITH a
    /// user file, so a read of it would show its server `u`). Pinned by lane t4's run of the
    /// original without a home (lanes/t4/scratch/nohome-out/1796210167498.txt): line
    /// `H.createConfig.userPath` (user file not loaded, project `repo/zcode.json`, servers
    /// `["p"]`) and line `H.homedir.node` (node's `os.homedir()` failure, the diagnostic's text);
    /// the diagnostic's file is the user file before `~` is expanded (`DEFAULT_BASE_DIR` +
    /// `DEFAULT_CONFIG_FILE`). The same files with the home given show both servers.
    #[test]
    fn a_process_without_a_home_reads_no_user_file() {
        let s = scratch("no-home");
        let home = s.root.join("home");
        std::fs::write(
            home.join(USER_CONFIG_FILE),
            r#"{"mcp":{"servers":{"u":{"command":"x"}}}}"#,
        )
        .expect("user");
        std::fs::write(
            s.root.join("repo/zcode.json"),
            r#"{"mcp":{"servers":{"p":{"command":"y"}}}}"#,
        )
        .expect("project");
        let cwd = text(&s.root.join("repo/sub"));
        let given = load(&home, &cwd);
        let mut names: Vec<&str> = given.servers.iter().map(|s| s.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["p", "u"]);
        assert!(given.diagnostics.is_empty() && given.enabled);
        // The project server as it loads with a home (its `cwd` the file's directory, phase C of
        // lanes/t2/mcp_probe.ts), declared in `repo/zcode.json`.
        let project = given
            .servers
            .iter()
            .find(|s| s.name == "p")
            .cloned()
            .expect("p");
        assert_eq!(
            project.source,
            McpServerSource::Project {
                file: text(&s.root.join("repo/zcode.json")),
            }
        );
        let config = ScreenConfig::load_without_home(&ScreenConfigInputs {
            home: text(&home),
            working_directory: cwd.clone(),
            ..ScreenConfigInputs::default()
        });
        assert_eq!(config.home_dir(), None);
        let no_home = McpServers::from_config(&config);
        assert_eq!(
            no_home,
            McpServers {
                servers: vec![project],
                diagnostics: vec![ConfigDiagnostic {
                    code: "config_file_invalid".to_string(),
                    message: "A system error occurred: uv_os_homedir returned ENOENT (no such file or directory)"
                        .to_string(),
                    path: None,
                    file_path: "~/.polybius/cli/config.json".to_string(),
                }],
                enabled: true,
            }
        );
    }

    /// Every pair of lanes/t23/locale_compare_probe.out, in both directions, as real node answers it.
    /// The configuration takes every text as the name of a server (`servers: z.record(z.string(),
    /// ...)`), so every pair can be asked.
    #[test]
    fn names_are_compared_as_node_compares_them() {
        /// The sign of `left.localeCompare(right)` among the six of a pair.
        const DEFAULT: usize = 3;
        let (mut asked, mut wrong) = (0, 0);
        for line in include_str!("../../../lanes/t23/locale_compare_probe.out").lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            if row["kind"] != "pair" {
                continue;
            }
            let (left, right) = (
                row["left"].as_str().unwrap(),
                row["right"].as_str().unwrap(),
            );
            let node = row["signs"][DEFAULT].as_i64().unwrap().cmp(&0);
            asked += 1;
            wrong += usize::from(
                locale_compare(left, right) != node
                    || locale_compare(right, left) != node.reverse(),
            );
        }
        assert_eq!((asked, wrong), (2103, 0));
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
