//! Port of part of `apps/zcode-cli/packages/bootstrap/src/app/create-app.ts` (1,300 lines):
//! `decodePromptAttachmentDataUrl` (original lines 120 to 151), the opening of `createZCodeApp`
//! (lines 153 to 203, [`open_zcode_app`]), its storage roots (lines 208 to 213,
//! [`resolve_zcode_app_storage`]), its agents, plugins and bundled skills (lines 214 to 252,
//! [`load_zcode_app_plugins`]), its session store, the project's saved mode and the runtime
//! configuration (lines 253 to 278, [`open_zcode_app_session`]), the browser broker of node_repl
//! (lines 279 to 303, [`connect_zcode_app_browser_broker`]), the startup mark of the runtime
//! configuration and the plugins a conversation can refer to (lines 304 to 312,
//! [`complete_zcode_app_runtime_config`]), the security of the workspace's hooks (lines 313 to 358,
//! [`secure_zcode_app_workspace_hooks`]), its ports (lines 359 to 447, [`build_zcode_app_ports`],
//! whose comment names two members that the adapters do not take), the resume of a session and the
//! boundary before a user's first execution (lines 448 to 539, [`ZCodeAppResume`]), the model
//! adapter and the model runtime with the switch of the model records (lines 541 to 570 without 560,
//! 1010 and 1011, [`ZCodeAppModel`]), the construction of the agent runtime,
//! `new AgentRuntime(sessionId, runtimeConfig, {...})` (lines 740 to 793), the attachments of the app
//! object (lines 895 to 931 and 1012 to 1118,
//! [`ZCodeAppAttachments`]), and of the failure path (lines 1290 to 1298,
//! [`fail_zcode_app_startup`]) what the ported ranges need.
//!
//! `createZCodeApp` is ported in steps, one function for each range of its lines. A step hands on
//! a struct whose members carry the names of the original's locals, and keeps the order of every
//! statement that can be seen from outside.
//!
//! The deps the original assembles above line 740 are the input
//! [`CreateAgentRuntimeInput`]; [`assemble_agent_runtime_deps`] maps them onto
//! `AgentRuntimeDeps` field by field in the original's order, and [`create_agent_runtime`]
//! constructs the runtime.
//!
//! Dep fields left `None` (with the reason at the field):
//! - `modelRequestAdmission`, `workflowPort`, `dynamicWorkflowRunPort`,
//!   `dynamicWorkflowSnippetPort`: their builders are skeletons
//!   (app/workflow_concurrency_governor.rs, app/script_workflow_runtime.rs,
//!   app/dynamic_workflow_run_service.rs, app/dynamic_workflow_snippet_service.rs).
//! - `modelCatalogPort`: its builder stands (app/model_catalog_port.rs), the lines that call it
//!   (728 to 739) are not ported.
//! - `offPeakPort`: docs/PORTING.md section 7.
//!
//! Different from the TypeScript: a broker whose socket cannot be bound logs that before the range
//! ends, not on a later turn of the event loop, so its line stands before that of a failed start.
//!
//! Not ported yet (original line ranges of `createZCodeApp`): 560 (the governor of the workflows),
//! 571 to 739 (the workflow bridges), 794 to 894, 932 to 1009 and 1119 to 1289 (startup completion
//! and the app object).

use std::collections::BTreeSet;
use std::error::Error;
use std::mem;
use std::sync::{Arc, OnceLock, Weak};

use serde_json::{Map, Value, json};
use zc_adapters::config::config_factory::{ConfigFactoryOptions, ConfigResult, create_config};
use zc_adapters::config::file_config_adapter::resolve_path;
use zc_adapters::context::index::{
    NodeContextSourceAdapterOptions, create_node_context_source_adapter, resolve,
};
use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_adapters::exec::node_execution_adapter::create_node_execution_adapter;
use zc_adapters::fs::index::{NodeFileSystemAdapterOptions, create_node_file_system_adapter};
use zc_adapters::http::index::{
    NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter,
};
use zc_adapters::image::index::create_jimp_image_processor_adapter;
use zc_adapters::logging::index::{NodeLoggerFactoryOptions, create_node_logger_factory};
use zc_adapters::mailbox::index::{NodeSessionMailboxOptions, create_node_session_mailbox_adapter};
use zc_adapters::mcp::index::{CreateMcpAdapterOptions, create_mcp_adapter};
use zc_adapters::network::subprocess_env::NetworkEgressEnvPolicy;
use zc_adapters::pdf::index::{
    PopplerPdfDocumentAdapterOptions, create_poppler_pdf_document_adapter,
};
use zc_adapters::skills::index::{NodeSkillAdapterOptions, create_node_skill_adapter};
use zc_adapters::skills::roots::SkillRootResolutionOptions;
use zc_adapters::storage::index::{NodeToolArtifactStoreOptions, create_node_tool_artifact_store};
use zc_contracts::events::in_memory_session_event_store::create_in_memory_session_event_store;
use zc_contracts::events::session_events::{
    CreateSessionEventOptions, SessionEventType, create_session_event,
};
use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::file_system_port::{
    FileSystemNodeKind, FileSystemOperationOptions, FileSystemPort, FileSystemReadBytesRequest,
    FileSystemStatRequest,
};
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::input_history_port::InputHistoryStorePort;
use zc_contracts::interfaces::mcp_port::{McpPort, McpServerConfig};
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::session_mailbox_port::SessionMailboxPort;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::{
    LocalSettingStorePort, MessagePart, SessionStorePort,
};
use zc_contracts::interfaces::shared::{JsRecord, ProjectId, SessionId, create_session_id};
use zc_contracts::interfaces::tool_artifact_store_port::{
    MediaAttachmentPathEnsureRequest, MediaAttachmentPathPrimeRequest, MediaAttachmentPathResult,
    ToolArtifactReadRequest, ToolArtifactReadResult, ToolArtifactRetention,
    ToolArtifactStatRequest, ToolArtifactStoreOptionalMethod, ToolArtifactStorePort,
    ToolArtifactWriteRequest,
};
use zc_contracts::logging::logger::{LogContext, Logger, LoggerFactory};
use zc_contracts::plugins::index::{PluginLoadOutcome, PluginReferenceCatalog};
use zc_contracts::skills::index::{SkillPort, SkillRoot};
use zc_contracts::tracing::tracer::{
    CreateRootTraceContextOptions, TraceContext, create_root_trace_context,
    trace_context_to_log_context,
};
use zc_core::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
use zc_core::permission::service::{PermissionConfig, PermissionService};
use zc_core::plugin_reference::catalog::build_plugin_reference_catalog;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::deps::join;
use zc_core::runtime::helpers::attachment_data_url::is_strict_base64_payload;
use zc_core::runtime::methods::events::append_event;
use zc_core::runtime::methods::workspace_fork::on_runtime::file_system_error;
use zc_core::runtime::types::{
    AgentRuntimeConfig, AgentRuntimeDeps, RuntimeError, RuntimeFeatures, RuntimeModelFactory,
    ThrownError,
};
use zc_json::number::is_js_whitespace;
use zc_libs::codec::{base64_decode_lenient, base64_encode};
use zc_libs::node_os::tmpdir;
use zc_libs::posix_path::is_absolute;
use zc_rt::registry::Registry;
use zc_rt::{CancelReason, CancelToken, Clock, SystemClock};
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::official_platform_policy::{
    read_official_service_switches_from_env, set_official_service_switches,
};
use zc_shared::remote_workspace_identity::is_remote_workspace_identity;
use zc_shared::runtime_env::{EnvRecord, ZCodeRuntimeEnv, resolve_zcode_runtime_env};
use zc_shared::subagent_profile::AgentProfile;
use zc_shared::zcode_protocol_v4::attachment_faults::{
    ZCodeAttachmentFaultCode, ZCodeAttachmentFaultError, ZCodeAttachmentFaultErrorOptions,
};

use super::app_config_options::{
    create_config_cli_overrides, is_message_enabled, resolve_effective_config_result,
};
use super::built_in_node_repl::{
    BUILT_IN_NODE_REPL_SERVER_NAME, resolve_built_in_node_repl_mcp_servers,
};
use super::bundled_skills::{ResolveBundledSkillRootsOptions, resolve_bundled_skill_roots};
use super::node_repl_browser_broker::{
    CreateNodeReplBrowserBrokerInput, NodeReplBrowserBroker, create_node_repl_browser_broker,
    inject_node_repl_browser_broker,
};
use super::paths::{get_cli_storage_root, get_model_io_dir, project_id_from_directory};
use super::plugin_runtime_features::resolve_plugin_runtime_features;
use super::runtime_config::{
    ResolveAppRuntimeConfigInput, convert_mcp_servers, resolve_app_runtime_config,
    runtime_config_log_context,
};
use super::session_store::{
    as_input_history_store, as_local_setting_store, open_startup_session_store,
    read_project_permission_mode,
};
use super::startup_marks::{
    McpAdapterMark, ResolveStartupPluginsInput, StorageAdaptersMark, debug_runtime_config_resolved,
    mark_configuration_loaded, mark_mcp_adapter_initialized, mark_storage_adapters_initialized,
    resolve_startup_plugins, start_app_startup,
};
use super::types::{
    PromptAttachmentContent, PromptAttachmentInput, PromptAttachmentPreviewSource,
    PromptAttachmentStat, ZCodeAppOptions,
};
use super::workspace_hook_review_types::WorkspaceHookReviewLifecycleEvent;
use super::workspace_hook_trust::{
    EmitWorkspaceHookAdmissionEvent, EmitWorkspaceHookReviewEvent, WorkspaceHookRuntimeSecurity,
    WorkspaceHookRuntimeSecurityInput, create_workspace_hook_runtime_security,
};
use crate::plugins::ZCodePluginsHost;
use crate::startup_logging::{StartupClock, StartupTimer, StartupTimerLogOptions};
use crate::subagents::{
    LoadPluginAgentProfilesInput, LoadZCodeAgentProfilesInput, LoadZCodeAgentProfilesResult,
    load_plugin_agent_templates, load_zcode_agent_profiles, resolve_plugin_agent_profiles,
};

/// How the address of an artifact begins.
const ARTIFACT_SCHEME: &str = "zcode-artifact://";

/// The attachments of the app object, original lines 895 to 931 and 1012 to 1118: the locals those
/// lines close over, and each member one method. Nothing in the program calls it yet.
///
/// Every call of a store or of the file system gets a cancel token of its own that nobody holds:
/// a member that has begun cannot be stopped from outside. The original hands in no signal either.
pub struct ZCodeAppAttachments {
    /// `sessionStore`.
    pub session_store: Arc<dyn SessionStorePort>,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `artifactStore`.
    pub artifact_store: Arc<dyn ToolArtifactStorePort>,
    /// `fileSystemPort`.
    pub file_system_port: Arc<dyn FileSystemPort>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `Date.now()` of the call id of an upload.
    pub clock: Arc<dyn Clock>,
    /// The random number behind the last eight digits of that call id.
    pub random: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Where the thread that primes a derived media file is registered: the program's registry, or
    /// one of a test's own.
    pub threads: Registry,
}

/// What `resolvePromptAttachment` answers.
struct ResolvedPromptAttachment {
    /// `ref`.
    ref_: String,
    /// `mediaType`.
    media_type: String,
    /// `artifactUri`, never empty.
    artifact_uri: Option<String>,
}

impl ZCodeAppAttachments {
    /// `resolvePromptAttachment(input)`, original lines 895 to 931: the attachment that the saved
    /// message holds at that index, its artifact before its path. Until its part is saved, and
    /// without a message or an index, the given reference stands.
    fn resolve_prompt_attachment(
        &self,
        input: &PromptAttachmentInput,
    ) -> Result<ResolvedPromptAttachment, RuntimeError> {
        let given = ResolvedPromptAttachment {
            ref_: input.ref_.clone(),
            media_type: input.mime.clone(),
            artifact_uri: None,
        };
        let message_id = input.message_id.as_ref().filter(|id| !id.is_empty());
        let (Some(message_id), Some(index)) = (message_id, input.attachment_index) else {
            return Ok(given);
        };
        let message = self
            .session_store
            .message_with_parts(&self.session_id, message_id)?;
        let mut files = message
            .iter()
            .flat_map(|message| &message.parts)
            .filter_map(|part| match part {
                MessagePart::File(file) => Some(file),
                _ => None,
            });
        let Some(file) = files.nth(index) else {
            return Ok(given);
        };
        let saved_uri = file
            .metadata
            .as_ref()
            .and_then(|it| it.artifact_uri.clone());
        let artifact_uri = saved_uri
            .or_else(|| Some(file.url.clone()).filter(|url| url.starts_with(ARTIFACT_SCHEME)));
        let ref_ = match &artifact_uri {
            Some(uri) => uri.clone(),
            None if file.url.starts_with("data:") => given.ref_,
            None => file.url.clone(),
        };
        Ok(ResolvedPromptAttachment {
            ref_,
            media_type: file.mime.clone(),
            artifact_uri: artifact_uri.filter(|uri| !uri.is_empty()),
        })
    }

    /// `readToolResultArtifact(uri)`, original lines 1012 and 1013.
    pub fn read_tool_result_artifact(
        &self,
        uri: &str,
    ) -> Result<ToolArtifactReadResult, RuntimeError> {
        let request = ToolArtifactReadRequest {
            uri: uri.to_string(),
            trace: Some(self.trace_context.clone()),
        };
        Ok(self
            .artifact_store
            .read_tool_result_artifact(&request, &CancelToken::new())?)
    }

    /// `writePromptAttachment(input)`, original lines 1016 to 1041: the whole content as a data
    /// URL in the artifact store; the answer is its address. The original takes a `fileName` too
    /// and does not read it.
    ///
    /// The media file derived from it is only a copy that can be made again: a thread of its own
    /// makes it, the answer does not wait for that, and its failure is dropped, as the original
    /// drops it (line 1038).
    ///
    /// The last part of the call id has eight digits here; the original's has fewer where the
    /// random fraction ends early.
    pub fn write_prompt_attachment(
        &self,
        mime: &str,
        bytes: &[u8],
    ) -> Result<String, RuntimeError> {
        let now = to_base36(u64::try_from(self.clock.wall_ms()).unwrap_or(0), 1);
        let digits = to_base36((self.random)() % 36_u64.pow(8), 8);
        let request = ToolArtifactWriteRequest {
            session_id: self.session_id.clone(),
            turn_id: None,
            tool_call_id: format!("prompt-attachment-upload-{now}-{digits}"),
            tool_name: "prompt-attachment:upload".to_string(),
            content: format!("data:{mime};base64,{}", base64_encode(bytes)),
            content_type: Some("text/plain".to_string()),
            retention: Some(ToolArtifactRetention::Session),
            trace: Some(self.trace_context.clone()),
        };
        let artifact = self
            .artifact_store
            .write_tool_result_artifact(&request, &CancelToken::new())?;
        let essence = mime.split(';').next().unwrap_or_default();
        let has_media_file = mime.starts_with("image/")
            || mime.starts_with("video/")
            || essence.trim_matches(is_js_whitespace).to_lowercase() == "application/pdf";
        if has_media_file
            && self
                .artifact_store
                .implements(ToolArtifactStoreOptionalMethod::PrimeMediaAttachmentPath)
        {
            let store = self.artifact_store.clone();
            let request = MediaAttachmentPathPrimeRequest {
                uri: artifact.uri.clone(),
                bytes: bytes.to_vec(),
                media_type: mime.to_string(),
            };
            // A thread that cannot start is a copy that was not made.
            let _ = self.threads.try_spawn("attachment-media-prime", move || {
                let _ = store.prime_media_attachment_path(&request);
            });
        }
        Ok(artifact.uri)
    }

    /// `readPromptAttachment(input)`, original lines 1042 to 1059: an artifact through the store of
    /// the session, a path through the file system of the session.
    pub fn read_prompt_attachment(
        &self,
        input: &PromptAttachmentInput,
        max_bytes: i64,
    ) -> Result<PromptAttachmentContent, RuntimeError> {
        let resolved = self.resolve_prompt_attachment(input)?;
        if resolved.ref_.starts_with(ARTIFACT_SCHEME) {
            let artifact = self.read_tool_result_artifact(&resolved.ref_)?;
            return decode_prompt_attachment_data_url(
                &artifact.content,
                &resolved.media_type,
                max_bytes,
            );
        }
        let request = FileSystemReadBytesRequest {
            path: resolved.ref_,
            max_bytes: Some(max_bytes),
            trace: Some(self.trace_context.clone()),
        };
        let options = FileSystemOperationOptions::default();
        let file = self
            .file_system_port
            .read_binary_file(&request, &options, &CancelToken::new())
            .map_err(file_system_error)?;
        Ok(PromptAttachmentContent {
            bytes: file.content,
            media_type: resolved.media_type,
        })
    }

    /// `statPromptAttachment(input)`, original lines 1060 to 1087. An artifact that no saved
    /// message names is taken for a path, as in the original.
    pub fn stat_prompt_attachment(
        &self,
        input: &PromptAttachmentInput,
    ) -> Result<PromptAttachmentStat, RuntimeError> {
        let resolved = self.resolve_prompt_attachment(input)?;
        let trace = Some(self.trace_context.clone());
        if let Some(uri) = resolved.artifact_uri {
            let method = ToolArtifactStoreOptionalMethod::StatToolResultArtifact;
            if !self.artifact_store.implements(method) {
                return Err(attachment_fault(ZCodeAttachmentFaultCode::StatUnsupported));
            }
            let request = ToolArtifactStatRequest { uri, trace };
            let facts = self
                .artifact_store
                .stat_tool_result_artifact(&request, &CancelToken::new())?;
            let content_type = Some(facts.content_type).filter(|it| !it.is_empty());
            return Ok(PromptAttachmentStat {
                total_bytes: facts.bytes,
                media_type: content_type.unwrap_or(resolved.media_type),
                mtime_ms: facts.mtime_ms,
            });
        }
        let request = FileSystemStatRequest {
            path: resolved.ref_,
            trace,
        };
        let options = FileSystemOperationOptions::default();
        let facts = self
            .file_system_port
            .stat(&request, &options, &CancelToken::new())
            .map_err(file_system_error)?;
        if facts.kind != FileSystemNodeKind::File {
            return Err(attachment_fault(ZCodeAttachmentFaultCode::StatNotFile));
        }
        Ok(PromptAttachmentStat {
            total_bytes: facts.size_bytes,
            media_type: resolved.media_type,
            mtime_ms: facts.mtime_ms,
        })
    }

    /// `resolvePromptAttachmentPreviewSource(input)`, original lines 1088 to 1118: where a video
    /// can be played from; every other attachment, and a video whose copy cannot be made, is read
    /// by chunks.
    pub fn resolve_prompt_attachment_preview_source(
        &self,
        input: &PromptAttachmentInput,
    ) -> Result<PromptAttachmentPreviewSource, RuntimeError> {
        let resolved = self.resolve_prompt_attachment(input)?;
        let media_type = resolved.media_type;
        if !media_type.starts_with("video/") {
            return Ok(PromptAttachmentPreviewSource::Chunked);
        }
        let path = if let Some(uri) = resolved.artifact_uri {
            let method = ToolArtifactStoreOptionalMethod::EnsureMediaAttachmentPath;
            if !self.artifact_store.implements(method) {
                return Ok(PromptAttachmentPreviewSource::Chunked);
            }
            let request = MediaAttachmentPathEnsureRequest {
                uri,
                media_type: media_type.clone(),
            };
            match self.artifact_store.ensure_media_attachment_path(&request) {
                Ok(MediaAttachmentPathResult::Ready { path }) => {
                    Some(path).filter(|path| !path.trim_matches(is_js_whitespace).is_empty())
                }
                _ => None,
            }
        } else {
            Some(resolved.ref_).filter(|path| is_absolute(path))
        };
        Ok(match path {
            Some(path) => PromptAttachmentPreviewSource::LocalPath { path, media_type },
            None => PromptAttachmentPreviewSource::Chunked,
        })
    }
}

/// `new ZCodeAttachmentFaultError(code)` as the runtime's error.
fn attachment_fault(code: ZCodeAttachmentFaultCode) -> RuntimeError {
    let error = ZCodeAttachmentFaultError::new(code, ZCodeAttachmentFaultErrorOptions::default());
    RuntimeError::Thrown(ThrownError {
        name: ZCodeAttachmentFaultError::NAME.to_string(),
        message: error.message().to_string(),
        code: Some(code.as_str().to_string()),
        ..ThrownError::default()
    })
}

/// `number.toString(36)`, filled with zeros on the left up to `width` digits.
fn to_base36(mut number: u64, width: usize) -> String {
    let mut digits = Vec::new();
    while number > 0 || digits.len() < width {
        let digit = u32::try_from(number % 36).unwrap_or(0);
        digits.push(char::from_digit(digit, 36).unwrap_or('0'));
        number /= 36;
    }
    digits.iter().rev().collect()
}

/// `decodePromptAttachmentDataUrl`: the bytes and the media type of a media attachment that is
/// stored as a base64 data URL. `fallback_mime` stands in for a header without a media type.
fn decode_prompt_attachment_data_url(
    content: &str,
    fallback_mime: &str,
    max_bytes: i64,
) -> Result<PromptAttachmentContent, RuntimeError> {
    let comma_index = content.find(',');
    let has_scheme = content
        .get(.."data:".len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
    let header = comma_index
        .filter(|_| has_scheme)
        .map(|comma_index| &content["data:".len()..comma_index]);
    let mut header_parts = header.into_iter().flat_map(|header| header.split(';'));
    let media_type = header_parts
        .next()
        .map(|part| part.trim_matches(is_js_whitespace))
        .filter(|media_type| !media_type.is_empty())
        .unwrap_or(fallback_mime);
    let media_type = media_type.split(';').next().unwrap_or_default();
    let media_type = media_type.to_lowercase();
    let payload = comma_index.map_or("", |comma_index| &content[comma_index + 1..]);
    let is_base64 = header_parts.next_back().is_some_and(|part| {
        part.trim_matches(is_js_whitespace)
            .eq_ignore_ascii_case("base64")
    });
    if !is_base64 || !is_strict_base64_payload(payload) {
        return Err(RuntimeError::new("fault.attachment.previewArtifactInvalid"));
    }
    if !media_type.starts_with("image/")
        && !media_type.starts_with("video/")
        && media_type != "application/pdf"
    {
        return Err(RuntimeError::new("fault.attachment.previewNotMedia"));
    }
    let bytes = base64_decode_lenient(payload);
    if i64::try_from(bytes.len()).unwrap_or(i64::MAX) > max_bytes {
        return Err(RuntimeError::new("fault.attachment.previewTooLarge"));
    }
    Ok(PromptAttachmentContent { bytes, media_type })
}

/// What the original asks its own process for while it opens the app.
pub struct ZCodeAppProcess<'a> {
    /// `process.env`: not `options.env`, which a host may hand in changed.
    pub env: &'a EnvRecord,
    /// The home directory.
    pub home: &'a str,
    /// The locale `Intl` answers.
    pub intl_locale: Option<&'a str>,
    /// `startupNow`.
    pub startup_clock: StartupClock,
}

/// The locals of `createZCodeApp` that its opening (original lines 153 to 203) hands on, by their
/// names there.
pub struct ZCodeAppOpening {
    /// `appVersion`.
    pub app_version: String,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `workingDirectory`: absolute and normalized.
    pub working_directory: String,
    /// `configResult`, with a locale instead of `auto`.
    pub config_result: Arc<ConfigResult>,
    /// `loggerFactory`.
    pub logger_factory: Arc<dyn LoggerFactory>,
    /// `logger`, of the module `bootstrap`.
    pub logger: Arc<dyn Logger>,
    /// `startupTimer`.
    pub startup_timer: Arc<StartupTimer>,
    /// `modelLogger`, of the module `adapters.model`.
    pub model_logger: Arc<dyn Logger>,
}

/// The opening of `createZCodeApp`, original lines 153 to 203: the switches of the process, the
/// ids, the configuration, the loggers and the first two lines of the startup.
///
/// The error of a call without a provider registry (lines 157 to 159) has no counterpart: the
/// options cannot be made without one. Public only until `create_zcode_app` stands.
pub fn open_zcode_app(options: &ZCodeAppOptions, process: &ZCodeAppProcess<'_>) -> ZCodeAppOpening {
    // CLI and headless: the features of the official platform are off by default; the variables
    // ZCODIUM_ENABLE_OFFICIAL_* turn them on.
    set_official_service_switches(&json!(read_official_service_switches_from_env(process.env)));

    let startup_started_at = (process.startup_clock)();
    let app_version = options.version.clone().unwrap_or_else(|| "0.0.0".into());
    let session_id = options
        .session_id
        .clone()
        .unwrap_or_else(|| create_session_id(None));
    let trace_context = options.trace_context.clone().unwrap_or_else(|| {
        create_root_trace_context(CreateRootTraceContextOptions {
            session_id: Some(session_id.clone()),
            ..CreateRootTraceContextOptions::default()
        })
    });
    let runtime_config = options.runtime_config.as_ref();
    // An empty path resolves to the working directory of the process, as no path does.
    let working_directory = runtime_config
        .and_then(|config| config.working_directory.as_deref())
        .unwrap_or_default();
    let working_directory = resolve(working_directory).display().to_string();
    let config_result = resolve_effective_config_result(
        &Arc::new(create_config(&ConfigFactoryOptions {
            env: options.env.clone().into_iter().collect(),
            project_config_path: options.project_config_path.clone(),
            working_directory: Some(working_directory.clone()),
            workspace_identity: runtime_config
                .and_then(|config| config.memory.as_ref())
                .and_then(|memory| memory.workspace_identity.clone()),
            skip_user_config: options.skip_user_config.unwrap_or_default(),
            user_config_path: options.user_config_path.clone(),
            cli_overrides: create_config_cli_overrides(options).map(|overrides| json!(overrides)),
            logger_factory: None,
            home: process.home.into(),
        })),
        options,
        process.intl_locale,
    );
    let logger_factory = options.logger_factory.clone().unwrap_or_else(|| {
        Arc::new(create_node_logger_factory(NodeLoggerFactoryOptions {
            env: Some(options.env.clone()),
            ..NodeLoggerFactoryOptions::default()
        }))
    });
    // The literal members win over an attribute of the trace context with their name.
    let log_context = |module: &str| {
        let mut context = trace_context_to_log_context(&trace_context);
        context.extra.remove("module");
        context.module = Some(module.into());
        context
    };
    let logger = logger_factory
        .create_logger("zcode")
        .child(&log_context("bootstrap"));
    let mut startup_context = log_context("bootstrap");
    startup_context
        .extra
        .insert("startupKind".into(), json!("zcode_app"));
    let startup_timer = Arc::new(StartupTimer::new(
        logger.clone(),
        startup_context,
        process.startup_clock.clone(),
        Some(startup_started_at),
    ));
    start_app_startup(
        options.model_adapter.is_some(),
        options.resume == Some(true),
        &startup_timer,
    );
    mark_configuration_loaded(&config_result, &startup_timer);
    let model_logger = logger_factory
        .create_logger("zcode")
        .child(&log_context("adapters.model"));
    ZCodeAppOpening {
        app_version,
        session_id,
        trace_context,
        working_directory,
        config_result,
        logger_factory,
        logger,
        startup_timer,
        model_logger,
    }
}

/// The locals of `createZCodeApp` that its lines 208 to 213 hand on, by their names there.
pub struct ZCodeAppStorage {
    /// `storageRoot`: the data root.
    pub storage_root: String,
    /// `cliStorageRoot`.
    pub cli_storage_root: String,
    /// `modelIoDir`.
    pub model_io_dir: String,
}

/// The storage roots of `createZCodeApp`, original lines 208 to 213. They name directories and
/// make none. Public only until `create_zcode_app` stands.
pub fn resolve_zcode_app_storage(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    config_result: &ConfigResult,
) -> ZCodeAppStorage {
    let storage_root = resolve_path(&config_result.config.storage.dir, process.home);
    let cli_storage_root = get_cli_storage_root(&storage_root);
    let model_io_dir = get_model_io_dir(
        &cli_storage_root,
        resolve_zcode_runtime_env(&options.env, None) == ZCodeRuntimeEnv::Development,
    );
    ZCodeAppStorage {
        storage_root,
        cli_storage_root,
        model_io_dir,
    }
}

/// What ends the start of the app: the original throws whatever its callee threw.
pub type ZCodeAppError = Box<dyn Error + Send + Sync>;

/// The locals of `createZCodeApp` that its lines 214 to 252 hand on, by their names there.
pub struct ZCodeAppPlugins {
    /// `zcodeSubagentProfileOutcome`: the agents of the user and of the project.
    pub zcode_subagent_profile_outcome: LoadZCodeAgentProfilesResult,
    /// `pluginOutcome`.
    pub plugin_outcome: PluginLoadOutcome,
    /// `bundledSkillRoots`.
    pub bundled_skill_roots: Vec<SkillRoot>,
    /// `pluginRuntimeFeatures`.
    pub plugin_runtime_features: RuntimeFeatures,
    /// `builtInMcpServers`.
    pub built_in_mcp_servers: JsRecord<McpServerConfig>,
    /// `subagentProfiles`: the agents of the user and of the project, then those of the plugins.
    pub subagent_profiles: Vec<AgentProfile>,
}

/// The agents, the plugins and the bundled skills of `createZCodeApp`, original lines 214 to 252.
/// Public only until `create_zcode_app` stands.
pub fn load_zcode_app_plugins(
    options: &ZCodeAppOptions,
    host: &ZCodePluginsHost,
    opening: &ZCodeAppOpening,
    storage: &ZCodeAppStorage,
) -> Result<ZCodeAppPlugins, ZCodeAppError> {
    let logger = Some(opening.logger.as_ref());
    let zcode_subagent_profile_outcome = load_zcode_agent_profiles(
        LoadZCodeAgentProfilesInput {
            // The added directories widen what is discovered; configuration, hooks and MCP still
            // come from the chain of the working directory.
            additional_directories: options
                .additional_directories
                .as_deref()
                .unwrap_or_default(),
            logger,
            storage_root: &storage.storage_root,
            working_directory: &opening.working_directory,
        },
        &CancelToken::new(),
    )?;
    let zcode_subagent_profiles = &zcode_subagent_profile_outcome.resolved.profiles;
    let plugin_outcome = resolve_startup_plugins(
        &ResolveStartupPluginsInput {
            cli_storage_root: &storage.cli_storage_root,
            config_result: &opening.config_result,
            env: Some(&options.env),
            logger,
            options,
            startup_timer: &opening.startup_timer,
            working_directory: &opening.working_directory,
        },
        host,
    )?;
    // The skill pack that comes with the program belongs to no plugin: the user can neither switch
    // it off nor remove it.
    let bundled_skill_roots = resolve_bundled_skill_roots(
        &ResolveBundledSkillRootsOptions {
            cli_storage_root: storage.cli_storage_root.clone(),
            logger: Some(opening.logger.clone()),
        },
        &host.bundled,
    )?;
    let plugin_templates = load_plugin_agent_templates(&plugin_outcome.plugins, logger);
    let reserved_profile_names = zcode_subagent_profiles.iter();
    let reserved_profile_names: Vec<String> = reserved_profile_names
        .map(|profile| profile.name.clone())
        .collect();
    let plugin_subagent_profiles = resolve_plugin_agent_profiles(
        &LoadPluginAgentProfilesInput {
            logger,
            plugins: &plugin_outcome.plugins,
            reserved_profile_names: &reserved_profile_names,
            model_selection_overrides: &zcode_subagent_profile_outcome
                .resolved
                .plugin_agent_model_selection_overrides,
        },
        &plugin_templates,
    )
    .resolved
    .profiles;
    let plugin_runtime_features = resolve_plugin_runtime_features(&plugin_outcome.plugins);
    let built_in_mcp_servers = resolve_built_in_node_repl_mcp_servers(
        &plugin_outcome.plugins,
        &opening.working_directory,
        &host.bundled.process,
    );
    // The user's directory was migrated in place before the loader ran: old identities of a
    // project or of a plugin get no way around that in memory.
    let mut subagent_profiles = zcode_subagent_profiles.clone();
    subagent_profiles.extend(plugin_subagent_profiles);
    Ok(ZCodeAppPlugins {
        zcode_subagent_profile_outcome,
        plugin_outcome,
        bundled_skill_roots,
        plugin_runtime_features,
        built_in_mcp_servers,
        subagent_profiles,
    })
}

/// The locals of `createZCodeApp` that its lines 253 to 278 hand on, by their names there.
pub struct ZCodeAppSession {
    /// `ownsSessionStore`: no store was handed in, the app closes the one it opened.
    pub owns_session_store: bool,
    /// `sessionStore`.
    pub session_store: Arc<dyn SessionStorePort>,
    /// `localSettingStore`: the session store, when it keeps local settings.
    pub local_setting_store: Option<Arc<dyn LocalSettingStorePort>>,
    /// `projectID`.
    pub project_id: ProjectId,
    /// `persistedMode`: read only where the options name no mode.
    pub persisted_mode: Option<CollaborationMode>,
    /// `configuredMcpServers`.
    pub configured_mcp_servers: JsRecord<McpServerConfig>,
    /// `runtimeConfig`.
    pub runtime_config: AgentRuntimeConfig,
    /// `untrustedProjectMcpServers`.
    pub untrusted_project_mcp_servers: BTreeSet<String>,
}

/// The session store, the project's saved mode and the runtime configuration of `createZCodeApp`,
/// original lines 253 to 278. Public only until `create_zcode_app` stands.
pub fn open_zcode_app_session(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    opening: &ZCodeAppOpening,
    storage: &ZCodeAppStorage,
    plugins: &ZCodeAppPlugins,
) -> Result<ZCodeAppSession, ZCodeAppError> {
    let owns_session_store = options.session_store.is_none();
    let session_store = match &options.session_store {
        Some(given) => given.clone(),
        None => Arc::new(open_startup_session_store(
            &opening.config_result,
            process.home,
            &opening.startup_timer,
        )?),
    };
    let local_setting_store = as_local_setting_store(&session_store);
    let project_id = project_id_from_directory(&opening.working_directory);
    let requested = options.runtime_config.as_ref();
    let persisted_mode = if requested.is_some_and(|config| config.mode.is_some()) {
        None
    } else {
        read_project_permission_mode(local_setting_store.as_deref(), &project_id)?
    };
    let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
        cli_storage_root: storage.cli_storage_root.clone(),
        config_result: &opening.config_result,
        options,
        persisted_mode,
        plugin_hooks: Some(plugins.plugin_outcome.hooks.clone()),
        plugin_mcp_servers: Some(plugins.plugin_outcome.mcp_servers.clone()),
        built_in_mcp_servers: Some(plugins.built_in_mcp_servers.clone()),
        plugin_runtime_features: Some(plugins.plugin_runtime_features.clone()),
        built_in_subagent_model_selection_overrides: Some(
            plugins
                .zcode_subagent_profile_outcome
                .resolved
                .built_in_model_selection_overrides
                .clone(),
        ),
        subagent_output_root_dir: join(&[&storage.cli_storage_root, "agents"]),
        subagent_profiles: Some(plugins.subagent_profiles.clone()),
        storage_root: Some(storage.storage_root.clone()),
        working_directory: opening.working_directory.clone(),
        workspace_identity: requested
            .and_then(|config| config.memory.as_ref()?.workspace_identity.clone()),
    })?;
    Ok(ZCodeAppSession {
        owns_session_store,
        session_store,
        local_setting_store,
        project_id,
        persisted_mode,
        configured_mcp_servers: resolved.configured_mcp_servers,
        runtime_config: resolved.runtime_config,
        untrusted_project_mcp_servers: resolved.untrusted_project_mcp_servers,
    })
}

/// The brokers of `createZCodeApp`, by the names of its lines 204 and 205.
#[derive(Default)]
pub struct ZCodeAppBrowserBroker {
    /// `nodeReplBrowserBroker`: the one in use, the host's or the app's own.
    pub node_repl_browser_broker: Option<Arc<NodeReplBrowserBroker>>,
    /// `ownedNodeReplBrowserBroker`: the one made here, which the app closes.
    pub owned_node_repl_browser_broker: Option<Arc<NodeReplBrowserBroker>>,
}

/// The browser broker of `createZCodeApp`, original lines 279 to 303: both sets of servers of
/// `session` tell the node_repl server where the broker listens. A broker whose socket cannot be
/// bound has logged that, and the start goes on. Public only until `create_zcode_app` stands.
pub fn connect_zcode_app_browser_broker(
    options: &ZCodeAppOptions,
    opening: &ZCodeAppOpening,
    plugins: &ZCodeAppPlugins,
    session: &mut ZCodeAppSession,
) -> Result<ZCodeAppBrowserBroker, ZCodeAppError> {
    let create = create_node_repl_browser_broker;
    connect_browser_broker(options, opening, plugins, session, create)
}

/// [`connect_zcode_app_browser_broker`] with the maker of an owned broker handed in.
fn connect_browser_broker(
    options: &ZCodeAppOptions,
    opening: &ZCodeAppOpening,
    plugins: &ZCodeAppPlugins,
    session: &mut ZCodeAppSession,
    create: impl FnOnce(CreateNodeReplBrowserBrokerInput) -> NodeReplBrowserBroker,
) -> Result<ZCodeAppBrowserBroker, ZCodeAppError> {
    let Some(browser_control_port) = &options.browser_control_port else {
        return Ok(ZCodeAppBrowserBroker::default());
    };
    if plugins.plugin_runtime_features.browser_use != Some(true) {
        return Ok(ZCodeAppBrowserBroker::default());
    }
    let Some(mcp) = &mut session.runtime_config.mcp else {
        return Ok(ZCodeAppBrowserBroker::default());
    };
    let servers: JsRecord<McpServerConfig> =
        convert_mcp_servers(mcp.servers.clone().unwrap_or_default())?;
    let node_repl = servers.get(BUILT_IN_NODE_REPL_SERVER_NAME);
    if !matches!(node_repl, Some(McpServerConfig::Stdio(_))) {
        return Ok(ZCodeAppBrowserBroker::default());
    }
    let (broker, owned) = match &options.node_repl_browser_broker {
        Some(given) => (given.clone(), None),
        None => {
            let owned = Arc::new(create(CreateNodeReplBrowserBrokerInput {
                browser_control_port: browser_control_port.clone(),
                logger: opening.logger.clone(),
                platform: options.platform.clone(),
            }));
            (owned.clone(), Some(owned))
        }
    };
    let configured = mem::take(&mut session.configured_mcp_servers);
    session.configured_mcp_servers = inject_node_repl_browser_broker(configured, Some(&broker));
    let servers = inject_node_repl_browser_broker(servers, Some(&broker));
    mcp.servers = Some(convert_mcp_servers(servers)?);
    Ok(ZCodeAppBrowserBroker {
        node_repl_browser_broker: Some(broker),
        owned_node_repl_browser_broker: owned,
    })
}

/// The runtime configuration is told to the startup log and gets the plugins a conversation can
/// refer to, original lines 304 to 312. The answer is the original's `pluginReferenceCatalog`.
/// Public only until `create_zcode_app` stands.
pub fn complete_zcode_app_runtime_config(
    opening: &ZCodeAppOpening,
    plugins: &ZCodeAppPlugins,
    session: &mut ZCodeAppSession,
) -> PluginReferenceCatalog {
    opening.startup_timer.mark(
        "ZCode runtime configuration resolved",
        StartupTimerLogOptions {
            context: Some(LogContext {
                extra: runtime_config_log_context(
                    &session.runtime_config,
                    &opening.working_directory,
                ),
                ..LogContext::default()
            }),
            event: "bootstrap.app.startup.runtime_config.completed",
            stage: "resolve_runtime_config",
        },
    );
    // The identities are frozen once, as the app is made: a cold resume makes a new app and with it
    // a new catalog, a session that runs does not take up a new plugin.
    let plugin_reference_catalog = build_plugin_reference_catalog(&plugins.plugin_outcome.plugins);
    session.runtime_config.plugin_reference_catalog = Some(plugin_reference_catalog.clone());
    plugin_reference_catalog
}

/// `let runtime: AgentRuntime | undefined` (line 313): empty until the runtime is constructed.
///
/// A `Weak`, for the runtime holds the admission of the workspace's hooks, whose emit holds this
/// slot: with an `Arc` in it the runtime would own itself through it. The app owns the runtime.
pub type ZCodeAppRuntimeSlot = Arc<OnceLock<Weak<AgentRuntime>>>;

/// The locals of `createZCodeApp` that its lines 313 to 358 hand on, by their names there.
pub struct ZCodeAppWorkspaceHooks {
    /// `runtime`.
    pub runtime: ZCodeAppRuntimeSlot,
    /// `workspaceHookRuntimeSecurity`: `None` for a workspace without hooks.
    pub workspace_hook_runtime_security: Option<WorkspaceHookRuntimeSecurity>,
}

/// The security of the workspace's hooks, original lines 313 to 358. `life` is the life of the
/// app, which the original has no name for: it ends a wait for another toggle of the same
/// workspace. The only error is a policy that the schema refuses; the failure path has nothing to
/// undo for this step, whose threads end when its answer is dropped.
///
/// The original's fallback for a configuration without a runtime root (lines 322 to 331) has no
/// counterpart (READ, NOT PROBED: no option leads the original there, its configuration always
/// sets one too): `ProjectConfigSourceInfo::workspace_hook_runtime_root`, crates/zc-adapters
/// src/config/config_factory.rs line 157, is no `Option` and is set in line 425.
/// Public only until `create_zcode_app` stands.
pub fn secure_zcode_app_workspace_hooks(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    opening: &ZCodeAppOpening,
    life: &CancelToken,
) -> Result<ZCodeAppWorkspaceHooks, ZCodeAppError> {
    let runtime = ZCodeAppRuntimeSlot::default();
    let (slot, session_id) = (runtime.clone(), opening.session_id.clone());
    let trace_context = opening.trace_context.clone();
    let append = Arc::new(move |type_: SessionEventType, payload: Value| {
        let Some(runtime) = slot.get().and_then(Weak::upgrade) else {
            return Err(RuntimeError::new("ZCode runtime is not initialized yet."));
        };
        let event = create_session_event(
            &SystemClock::new(),
            type_,
            &session_id,
            &payload,
            CreateSessionEventOptions {
                trace_id: Some(trace_context.trace_id.clone()),
                ..CreateSessionEventOptions::default()
            },
        );
        append_event(&runtime, event, &trace_context)
    });
    let append_review = append.clone();
    let emit_review_event: EmitWorkspaceHookReviewEvent = Arc::new(move |event| match event {
        WorkspaceHookReviewLifecycleEvent::Requested { request } => append_review(
            SessionEventType::WorkspaceHookReviewRequested,
            json!({ "request": request }),
        ),
        WorkspaceHookReviewLifecycleEvent::Settled(payload) => {
            append_review(SessionEventType::WorkspaceHookReviewSettled, json!(payload))
        }
        WorkspaceHookReviewLifecycleEvent::Superseded(payload) => append_review(
            SessionEventType::WorkspaceHookReviewSuperseded,
            json!(payload),
        ),
        WorkspaceHookReviewLifecycleEvent::AdmissionUpdated(payload) => append_review(
            SessionEventType::WorkspaceHookAdmissionUpdated,
            json!(payload),
        ),
    });
    let emit_admission_event: EmitWorkspaceHookAdmissionEvent = Arc::new(move |payload| {
        append(
            SessionEventType::WorkspaceHookAdmissionUpdated,
            json!(payload),
        )
    });
    let has_host = options.workspace_hook_review_host.is_some();
    let sources = &opening.config_result.sources;
    let security = create_workspace_hook_runtime_security(WorkspaceHookRuntimeSecurityInput {
        app_version: Some(opening.app_version.clone()),
        emit_admission_event: has_host.then_some(emit_admission_event),
        emit_review_event: has_host.then_some(emit_review_event),
        logger: opening.logger.clone(),
        project_config_path: options.project_config_path.clone(),
        policy: options.workspace_hook_policy.clone(),
        policy_provider: options.workspace_hook_policy_provider.clone(),
        review_host: options.workspace_hook_review_host.clone(),
        workspace_hook_trust_enabled: options.workspace_hook_trust_enabled,
        runtime_root: sources.project.workspace_hook_runtime_root,
        session_id: opening.session_id.to_string(),
        snapshot: sources.project.workspace_hook_snapshot.clone(),
        user_config_path: sources.user.path.clone(),
        working_directory: opening.working_directory.clone(),
        home_dir: Some(process.home.to_string()),
        clock: Arc::new(SystemClock::new()),
        cancel: life.clone(),
    })?;
    Ok(ZCodeAppWorkspaceHooks {
        runtime,
        workspace_hook_runtime_security: security,
    })
}

/// The locals of `createZCodeApp` that its lines 359 to 447 hand on, by their names there.
pub struct ZCodeAppPorts {
    /// `permissionService`.
    pub permission_service: Arc<PermissionService>,
    /// `inputHistoryStore`: given, or the session store when it keeps the input history.
    pub input_history_store: Option<Arc<dyn InputHistoryStorePort>>,
    /// `artifactStore`.
    pub artifact_store: Arc<dyn ToolArtifactStorePort>,
    /// `imageProcessorPort`.
    pub image_processor_port: Arc<dyn ImageProcessorPort>,
    /// `sessionMailboxPort`: given, or built when messages are switched on.
    pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
    /// `mcpPort`: none when MCP is switched off and no port was handed in.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// `ownsMcpPort`: the app closes the port, also one that the host's factory made.
    pub owns_mcp_port: bool,
    /// `executionPort`.
    pub execution_port: Arc<dyn ExecutionPort>,
    /// `ownsExecutionPort`.
    pub owns_execution_port: bool,
    /// `pdfDocumentPort`.
    pub pdf_document_port: Arc<dyn PdfDocumentPort>,
    /// `fileSystemPort`.
    pub file_system_port: Arc<dyn FileSystemPort>,
    /// `httpClientPort`.
    pub http_client_port: Arc<dyn HttpClientPort>,
}

/// What the original lines 359 to 435 hand to the builders of the ports, each as the options of
/// its own builder. The builder of the PDF port takes the execution port, the image processor and
/// the file system take nothing.
struct ZCodeAppPortArguments {
    permission: PermissionConfig,
    artifact_store: NodeToolArtifactStoreOptions,
    /// None when messages are switched off.
    session_mailbox: Option<NodeSessionMailboxOptions>,
    mcp: CreateMcpAdapterOptions,
    execution: NodeExecutionAdapterOptions,
    http_client: NodeHttpClientAdapterOptions,
}

/// The arguments of the builders of [`build_zcode_app_ports`]. It reads and builds nothing.
fn zcode_app_port_arguments(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    opening: &ZCodeAppOpening,
    storage: &ZCodeAppStorage,
) -> ZCodeAppPortArguments {
    let config = &opening.config_result.config;
    let permission = &config.permission;
    let network = &config.network;
    let below_cli = |name: &str| join(&[&storage.storage_root, "cli", name]);
    let session_mailbox = is_message_enabled(&options.env).then(|| {
        let default = format!("~/{ZCODE_DATA_ROOT_DIR_NAME}/mailbox");
        let root = options.env.get("ZCODE_MAILBOX_ROOT").unwrap_or(&default);
        NodeSessionMailboxOptions {
            root_dir: resolve_path(root, process.home),
        }
    });
    ZCodeAppPortArguments {
        permission: PermissionConfig {
            allowed_tools: permission.allowed_tools.iter().cloned().collect(),
            auto_approve_high_risk: permission.auto_approve_high_risk,
            disallowed_tools: permission.disallowed_tools.iter().cloned().collect(),
            allow_medium_risk_in_auto_mode: permission.allow_medium_risk_in_auto,
        },
        artifact_store: NodeToolArtifactStoreOptions {
            image_cache_root_dir: below_cli("image-cache"),
            pdf_cache_root_dir: Some(below_cli("pdf-cache")),
            root_dir: below_cli("artifacts"),
            video_cache_root_dir: below_cli("video-cache"),
        },
        session_mailbox,
        mcp: CreateMcpAdapterOptions {
            client_version: opening.app_version.clone(),
            env: options.env.clone(),
            working_directory: Some(opening.working_directory.clone()),
            ..CreateMcpAdapterOptions::default()
        },
        execution: NodeExecutionAdapterOptions {
            network: Some(NetworkEgressEnvPolicy {
                http_proxy: network.http_proxy.clone(),
                no_proxy: network.no_proxy.clone(),
                ca_cert_file: network.ca_cert_file.clone(),
            }),
            output_root_dir: Some(below_cli("exec")),
            bash_output_temp_dir: Some(tmpdir(process.env)),
            process_env: Some(options.env.clone()),
            ..NodeExecutionAdapterOptions::default()
        },
        http_client: NodeHttpClientAdapterOptions {
            env: Some(options.env.clone()),
            timeout_ms: Some(network.timeout),
            proxy_url: network.http_proxy.clone(),
            no_proxy: network.no_proxy.clone(),
            ca_cert_file: network.ca_cert_file.clone(),
            ..NodeHttpClientAdapterOptions::default()
        },
    }
}

/// The ports of `createZCodeApp`, original lines 359 to 447, with the startup marks of the storage
/// and of MCP and the debug line of the configuration. Public only until `create_zcode_app`
/// stands.
///
/// Proven by lanes/t23/app_ports_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
/// measured): which port is given, built, the factory's or none, who owns two of them, the
/// arguments of the builders and what is logged. READ ONLY: that each of the arguments reaches its
/// own builder.
///
/// - Line 419, `tmpdir()`, asks the process, so it reads [`ZCodeAppProcess::env`]. The others read
///   `options.env`, for which the original falls back to `process.env` (lines 375, 381, 420, 430)
///   but not for MCP (line 399); here a host always hands one in, so no row is without it.
/// - LOST, lines 400 to 405: the `logger` and the `network` of the MCP adapter, which
///   `CreateMcpAdapterOptions` does not take. The proxy and the CA file of the user's
///   configuration do not reach the MCP servers, and the adapter logs nothing.
/// - LOST, line 412: `onToolExecResource`, which `NodeExecutionAdapterOptions` does not take.
/// - Lines 396 to 397: a factory that answers nothing falls through to the program's own adapter.
///   `McpPortFactory` always answers a port, so that case cannot exist here.
pub fn build_zcode_app_ports(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    opening: &ZCodeAppOpening,
    storage: &ZCodeAppStorage,
    session: &ZCodeAppSession,
) -> ZCodeAppPorts {
    let arguments = zcode_app_port_arguments(options, process, opening, storage);
    let permission_service = Arc::new(PermissionService::new(arguments.permission));
    let input_history_store = options
        .input_history_store
        .clone()
        .or_else(|| as_input_history_store(&session.session_store));
    let artifact_store = options.artifact_store.clone().unwrap_or_else(|| {
        Arc::new(create_node_tool_artifact_store(&arguments.artifact_store)) as _
    });
    let image_processor_port = options
        .image_processor_port
        .clone()
        .unwrap_or_else(|| Arc::new(create_jimp_image_processor_adapter()) as _);
    let session_mailbox_port = options.session_mailbox_port.clone().or_else(|| {
        let root = arguments.session_mailbox?;
        Some(Arc::new(create_node_session_mailbox_adapter(root)) as _)
    });
    mark_storage_adapters_initialized(
        &StorageAdaptersMark {
            cli_storage_root: &storage.cli_storage_root,
            has_injected_artifact_store: options.artifact_store.is_some(),
            has_injected_session_store: options.session_store.is_some(),
            storage_root: &storage.storage_root,
        },
        &opening.startup_timer,
    );
    let mcp = session.runtime_config.mcp.as_ref();
    let mcp_enabled = mcp.and_then(|mcp| mcp.enabled) != Some(false);
    let mcp_port: Option<Arc<dyn McpPort>> = match (&options.mcp_port, &options.mcp_port_factory) {
        (Some(given), _) => Some(given.clone()),
        (None, _) if !mcp_enabled => None,
        (None, Some(factory)) => Some(factory(Some(&opening.working_directory))),
        (None, None) => Some(create_mcp_adapter(arguments.mcp)),
    };
    let owns_mcp_port = options.mcp_port.is_none() && mcp_port.is_some();
    let execution_port = options
        .execution_port
        .clone()
        .unwrap_or_else(|| create_node_execution_adapter(arguments.execution));
    let owns_execution_port = options.execution_port.is_none();
    let pdf_document_port = options.pdf_document_port.clone().unwrap_or_else(|| {
        Arc::new(create_poppler_pdf_document_adapter(
            PopplerPdfDocumentAdapterOptions {
                execution_port: execution_port.clone(),
                temp_root: None,
            },
        )) as _
    });
    let file_system_port = options.file_system_port.clone().unwrap_or_else(|| {
        let options = NodeFileSystemAdapterOptions::default();
        Arc::new(create_node_file_system_adapter(options)) as _
    });
    let http_client_port = options
        .http_client_port
        .clone()
        .unwrap_or_else(|| create_node_web_fetch_http_client_adapter(arguments.http_client));
    mark_mcp_adapter_initialized(
        &McpAdapterMark {
            configured_mcp_servers: &session.configured_mcp_servers,
            has_injected_mcp_port: options.mcp_port.is_some(),
            mcp_enabled,
            trusted_mcp_server_count: mcp
                .and_then(|mcp| mcp.servers.as_ref())
                .map_or(0, |servers| servers.len()),
        },
        &opening.startup_timer,
    );
    debug_runtime_config_resolved(
        &opening.config_result,
        opening.logger.as_ref(),
        &session.runtime_config,
    );
    ZCodeAppPorts {
        permission_service,
        input_history_store,
        artifact_store,
        image_processor_port,
        session_mailbox_port,
        mcp_port,
        owns_mcp_port,
        execution_port,
        owns_execution_port,
        pdf_document_port,
        file_system_port,
        http_client_port,
    }
}

/// The failure path of the whole `createZCodeApp`, original lines 1290 to 1298; the later ranges
/// add to it. Its statements in the original's order:
/// 1. `providerModelRuntime?.dispose()` (line 1291): `model` is `None` where the start failed before
///    lines 541 to 570. That it comes before the error line is read, not rowed.
/// 2. `void ownedNodeReplBrowserBroker?.close()` (line 1292): the original starts the closing and
///    does not wait for it, and its first effect comes after the error line: the socket is still
///    there when that is written (app_broker_probe.out). Here it follows the error line, and it does
///    not wait for the clients either.
/// 3. `startupTimer.fail(..)` (lines 1293 to 1297). The caller hands the error on (line 1298).
pub fn fail_zcode_app_startup(
    opening: &ZCodeAppOpening,
    broker: &ZCodeAppBrowserBroker,
    model: Option<&ZCodeAppModel>,
    error: &(dyn Error + 'static),
) {
    if let Some(model) = model {
        model.dispose();
    }
    opening.startup_timer.fail(
        "ZCode app startup failed",
        error,
        StartupTimerLogOptions {
            context: Some(LogContext {
                session_id: Some(opening.session_id.to_string()),
                extra: Map::from_iter([(
                    "workingDirectory".to_string(),
                    json!(opening.working_directory),
                )]),
                ..LogContext::default()
            }),
            event: "bootstrap.app.startup.failed",
            stage: "total",
        },
    );
    if let Some(owned) = &broker.owned_node_repl_browser_broker {
        let no_wait = CancelToken::new();
        no_wait.cancel(CancelReason::Shutdown);
        // Nobody waits for the closing in the original, and nobody hears of its error.
        let _ = owned.close(&no_wait);
    }
}

/// The deps `createZCodeApp` has assembled when it constructs the runtime.
#[derive(Clone)]
pub struct CreateAgentRuntimeInput {
    /// `sessionId`.
    pub session_id: SessionId,
    /// `runtimeConfig` (from `resolveAppRuntimeConfig`).
    pub runtime_config: AgentRuntimeConfig,
    /// `options`.
    pub options: ZCodeAppOptions,
    /// `configResult`.
    pub config_result: Arc<ConfigResult>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// `sessionMailboxPort`.
    pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `executionPort`.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// `workspaceHookRuntimeSecurity?.admission`.
    pub workspace_hook_admission: Option<Arc<dyn WorkspaceHookRuntimeAdmissionPort>>,
    /// `workspaceHookRuntimeSecurity?.snapshot`.
    pub workspace_hook_snapshot: Option<WorkspaceHookBundleSnapshot>,
    /// `fileSystemPort`.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// `httpClientPort`.
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// `imageProcessorPort`.
    pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
    /// `pdfDocumentPort`.
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// `artifactStore`.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// `mcpPort`.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// `modelFactory` (`providerModelRuntime.modelFactory`).
    pub model_factory: RuntimeModelFactory,
    /// `modelIoDir`.
    pub model_io_dir: Option<String>,
    /// `permissionService`.
    pub permission_service: Option<Arc<PermissionService>>,
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// The home directory the default skill roots resolve against.
    pub home_directory: Option<String>,
    /// `pluginOutcome.skillRoots` followed by `bundledSkillRoots`.
    pub extra_resolved_skill_roots: Vec<SkillRoot>,
    /// The disabled skill paths: `collectDisabledPaths(configResult.config.skillOverrides)`
    /// and, when dynamic workflows are off, the dynamic workflow skill paths. Computed by the
    /// caller: skill_command_overrides.rs and app/bundled_skills.rs are not ported.
    pub disabled_skill_paths: Vec<String>,
}

/// The skill port of the runtime: the options' port or a Node skill adapter when skills are
/// enabled, nothing otherwise.
fn resolve_skill_port(input: &CreateAgentRuntimeInput) -> Option<Arc<dyn SkillPort>> {
    let config = &input.config_result.config;
    if !(config.features.skill && config.skills.enabled) {
        return None;
    }
    if let Some(skill_port) = &input.options.skill_port {
        return Some(skill_port.clone());
    }
    Some(Arc::new(create_node_skill_adapter(
        NodeSkillAdapterOptions {
            roots: SkillRootResolutionOptions {
                home_directory: input.home_directory.clone(),
                additional_directories: input.options.additional_directories.clone(),
                extra_roots: Some(config.skills.roots.clone()),
                extra_resolved_roots: Some(input.extra_resolved_skill_roots.clone()),
                ..Default::default()
            },
            disabled_paths: input.disabled_skill_paths.clone(),
        },
    )))
}

/// The `AgentRuntimeDeps` object of `new AgentRuntime(sessionId, runtimeConfig, {...})`.
pub fn assemble_agent_runtime_deps(input: &CreateAgentRuntimeInput) -> AgentRuntimeDeps {
    let options = &input.options;
    let workspace_identity = input
        .runtime_config
        .memory
        .as_ref()
        .and_then(|memory| memory.workspace_identity.clone())
        .unwrap_or_default();
    AgentRuntimeDeps {
        get_agent_definitions: None,
        load_agent_definitions: None,
        agent_telemetry: None,
        agent_telemetry_causation: None,
        agent_telemetry_causation_mode: None,
        app_version: input.app_version.clone(),
        event_store: options
            .event_store
            .clone()
            .unwrap_or_else(|| Arc::new(create_in_memory_session_event_store(None))),
        session_store: input.session_store.clone(),
        session_mailbox_port: input.session_mailbox_port.clone(),
        model_factory: input.model_factory.clone(),
        resolve_effective_model_selection: options.resolve_effective_model_selection.clone(),
        model_io_dir: input.model_io_dir.clone(),
        provider_runtime_headers_port: options.provider_runtime_headers_port.clone(),
        permission_service: input.permission_service.clone(),
        permission_broker: options.permission_broker.clone(),
        tool_scheduler: None,
        tool_registry: None,
        tool_executor: None,
        hook_runner: None,
        workspace_hook_admission: input.workspace_hook_admission.clone(),
        workspace_hook_snapshot: input.workspace_hook_snapshot.clone(),
        execution_port: input.execution_port.clone(),
        browser_control_port: options.browser_control_port.clone(),
        file_system_port: input.file_system_port.clone(),
        http_client_port: input.http_client_port.clone(),
        image_processor_port: input.image_processor_port.clone(),
        pdf_document_port: input.pdf_document_port.clone(),
        skill_port: resolve_skill_port(input),
        mcp_port: input.mcp_port.clone(),
        subagent_port: None,
        coordinator_response_port: None,
        workflow_submit_port: None,
        workflow_submit_schema: None,
        workflow_escalate_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs
        // (getWorkflowConcurrencyGovernor().observer()); without it no admission gate.
        model_request_admission: None,
        // docs/PORTING.md section 7: the off-peak lifecycle callback is not ported.
        on_off_peak_lifecycle_event: None,
        // WAITS ON: crates/zc-bootstrap/src/app/script_workflow_runtime.rs
        // (createScriptWorkflowBridge(...).workflowPort); without it no workflow tools.
        workflow_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/dynamic_workflow_run_service.rs
        // (createDynamicWorkflowRunService); without it CreateWorkflow keeps its diagnostic.
        dynamic_workflow_run_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/dynamic_workflow_snippet_service.rs
        // (createDynamicWorkflowSnippetService); without it no workflow snippets.
        dynamic_workflow_snippet_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/model_catalog_port.rs (createModelCatalogPort);
        // without it model names in workflow runs are not resolved.
        model_catalog_port: None,
        runtime_task_registry: None,
        artifact_store: input.artifact_store.clone(),
        automation_port: options.automation_port.clone(),
        // docs/PORTING.md section 7: the off-peak port is an account feature, not ported.
        off_peak_port: None,
        topic_resource_port: None,
        context_source_port: Some(options.context_source_port.clone().unwrap_or_else(|| {
            Arc::new(create_node_context_source_adapter(
                NodeContextSourceAdapterOptions {
                    env: Some(options.env.clone()),
                },
            ))
        })),
        event_sink: options.event_sink.clone(),
        logger: input.logger.clone(),
        trace_context: Some(input.trace_context.clone()),
        context_builder: None,
        now: None,
        is_remote_workspace: Some(Arc::new(move || {
            is_remote_workspace_identity(&workspace_identity)
        })),
        memory_root: None,
    }
}

/// `runtime = new AgentRuntime(sessionId, runtimeConfig, {...})`.
pub fn create_agent_runtime(
    input: &CreateAgentRuntimeInput,
) -> Result<Arc<AgentRuntime>, RuntimeError> {
    AgentRuntime::new(
        input.session_id.clone(),
        input.runtime_config.clone(),
        assemble_agent_runtime_deps(input),
    )
}

pub use model::ZCodeAppModel;
pub use resume::ZCodeAppResume;

/// The model of `createZCodeApp`, original lines 541 to 570 without line 560.
///
/// Proven by lanes/t23/app_model_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
/// measured). READ ONLY: that the options of [`adapter_options`] reach the adapter that is built,
/// which tells nothing of itself but its switch.
///
/// - LACKING, line 560: the governor of the workflows (app/workflow_concurrency_governor.rs, a
///   skeleton that waits on workflow_default_concurrency.rs).
/// - LEFT OUT: the headers the original makes of the version, the title and the facts of its
///   process (the deviation in model_config.rs). The version and the title are handed on as the
///   original hands them; the facts, which nothing else needs, are not read. No endpoint routing
///   port is handed in, here as there.
/// - The time limit of the network settings, which the original hands on and its builder drops, has
///   no member in `AiSdkNetworkConfig`.
mod model {
    use std::sync::Arc;

    use zc_adapters::model::model_execution::{AiSdkModelExecutionConfig, AiSdkNetworkConfig};
    use zc_adapters::model::runner::AiSdkModelAdapter;
    use zc_core::runtime::types::RuntimeModelFactory;
    use zc_shared::errors::SharedError;

    use super::{ZCodeAppOpening, ZCodeAppStorage};
    use crate::app::provider_registry_model_runtime::{
        ApiProviderModelRuntime, ApiProviderModelRuntimeOptions,
    };
    use crate::app::types::ZCodeAppOptions;
    use crate::model_config::{
        RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
    };
    use crate::model_factory::{CreateModelAdapterOptions, create_model_adapter};
    use crate::runtime_platform_headers::RuntimePlatformFacts;

    /// `modelAdapter` and `providerModelRuntime`. Public only until `create_zcode_app` stands:
    /// nothing calls it.
    ///
    /// The adapter holds an environment, and so do the options below: none has a debug text, and no
    /// error text of this step quotes a value of that environment.
    pub struct ZCodeAppModel {
        pub(super) model_adapter: Arc<AiSdkModelAdapter>,
        model_runtime: ApiProviderModelRuntime,
    }

    /// The second argument of `createRuntimeAiSdkModelExecutionConfig`, lines 541 to 545.
    pub(super) fn execution_options(
        options: &ZCodeAppOptions,
        opening: &ZCodeAppOpening,
    ) -> RuntimeExecutionConfigOptions {
        let network = &opening.config_result.config.network;
        RuntimeExecutionConfigOptions {
            app_version: Some(opening.app_version.clone()),
            endpoint_routing_port: None,
            network: Some(AiSdkNetworkConfig {
                ca_cert_file: network.ca_cert_file.clone(),
                http_proxy: network.http_proxy.clone(),
                no_proxy: network.no_proxy.clone(),
            }),
            source_title: options.source_title,
            argv: Vec::new(),
            platform: RuntimePlatformFacts {
                platform: String::new(),
                arch: String::new(),
                os_release: None,
            },
            locale: None,
            time_zone: None,
        }
    }

    /// The argument of `createModelAdapter`, lines 548 to 555.
    pub(super) fn adapter_options(
        options: &ZCodeAppOptions,
        opening: &ZCodeAppOpening,
        storage: &ZCodeAppStorage,
        execution_config: AiSdkModelExecutionConfig,
    ) -> CreateModelAdapterOptions {
        let idle_timeout_ms = opening.config_result.config.model_stream.idle_timeout_ms;
        CreateModelAdapterOptions {
            env: Some(options.env.clone()),
            logger: Some(opening.model_logger.clone()),
            model_io_dir: Some(storage.model_io_dir.clone()),
            model_io_full_retention_enabled: options.model_io_full_retention_enabled,
            stream_idle_timeout_ms: Some(idle_timeout_ms as f64),
            status_sink: None,
            execution_config,
        }
    }

    impl ZCodeAppModel {
        /// Lines 541 to 566. An adapter that the host hands in is taken as it is: of the options
        /// only the switch reaches it, off where they name none.
        pub fn new(
            options: &ZCodeAppOptions,
            opening: &ZCodeAppOpening,
            storage: &ZCodeAppStorage,
        ) -> Result<Self, SharedError> {
            let execution_config = create_runtime_ai_sdk_model_execution_config(
                &options.env,
                &execution_options(options, opening),
            )?;
            let model_adapter = options.model_adapter.clone().unwrap_or_else(|| {
                let options = adapter_options(options, opening, storage, execution_config);
                Arc::new(create_model_adapter(options))
            });
            model_adapter.set_model_io_full_retention_enabled(
                options.model_io_full_retention_enabled.unwrap_or(false),
            );
            let model_runtime = ApiProviderModelRuntime::new(ApiProviderModelRuntimeOptions {
                registry: options.provider_registry.clone(),
                model_adapter: model_adapter.clone(),
            });
            model_runtime.start();
            Ok(Self {
                model_adapter,
                model_runtime,
            })
        }

        /// `modelFactory`, line 570: every caller shares the one runtime, so a model made after a
        /// change of the registry sees the change.
        pub fn model_factory(&self) -> RuntimeModelFactory {
            self.model_runtime.model_factory()
        }

        /// `setModelIoFullRetentionEnabled(enabled)`, lines 1010 and 1011.
        pub fn set_model_io_full_retention_enabled(&self, enabled: bool) {
            self.model_adapter
                .set_model_io_full_retention_enabled(enabled);
        }

        /// `providerModelRuntime.dispose()`, lines 1124 and 1291. It ends one thing, the start of
        /// the runtime: from then on every factory it gave refuses. The adapter, its switch and
        /// the registry stay as they are, and a second call changes nothing.
        pub fn dispose(&self) {
            self.model_runtime.dispose();
        }
    }
}

/// The resume of `createZCodeApp`, original lines 448 to 539.
mod resume {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, OnceLock, Weak};

    use serde_json::{Map, json};
    use zc_adapters::exec::bash_shell_provider::{
        EffectiveBashShellResolveOptions, resolve_effective_bash_shell_selection,
    };
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::execution_port::ExecutionShellSelection;
    use zc_contracts::interfaces::session_port::SessionEventSink;
    use zc_contracts::interfaces::session_store_port::SessionStorePort;
    use zc_contracts::interfaces::shared::SessionId;
    use zc_contracts::logging::logger::{LogContext, Logger};
    use zc_contracts::model::model::ModelSelection;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_core::runtime::agent_runtime::AgentRuntime;
    use zc_core::runtime::internal_methods::{
        AgentRuntimeCoreMethods, ShellSelectionArg, Unsubscribe,
    };
    use zc_core::runtime::types::{ResumeSessionOptions, ResumeSessionResult, RuntimeError};
    use zc_libs::node_os::platform;
    use zc_rt::CancelToken;

    use super::ZCodeAppRuntimeSlot;
    use crate::app::session_store::read_session_model_selection;
    use crate::app::types::{
        PromptBoundaryOptions, ResumeOptions, SessionEventCallback, ZCodeAppOptions,
    };

    /// What the closures of the original's lines 448 to 539 close over, and their two `let`s; each
    /// closure is a method. Public only until `create_zcode_app` stands: nothing calls it.
    ///
    /// It holds the options and with them an environment: it has no debug text, and no error text
    /// of its methods quotes a value of that environment.
    ///
    /// NAMED DEBT: the host's shell resolver (`ResolveInitialBashShellSelection` in app/types.rs)
    /// takes no cancel token, as the original's takes no signal: a cancelled boundary still waits
    /// for it. The token of a resume reaches the runtime's own resume.
    ///
    /// Two boundaries at the same time resume twice, as in the original, which sets
    /// `resumePrepared` only after its resume has answered (read, not rowed).
    pub struct ZCodeAppResume {
        options: ZCodeAppOptions,
        runtime: ZCodeAppRuntimeSlot,
        session_store: Arc<dyn SessionStorePort>,
        session_id: SessionId,
        logger: Arc<dyn Logger>,
        trace_context: TraceContext,
        /// `initialShellSelectionPromise`: the answer is kept, a failure too.
        initial_shell_selection: OnceLock<Result<ExecutionShellSelection, RuntimeError>>,
        /// `resumePrepared`.
        resume_prepared: AtomicBool,
    }

    /// `{ onSessionEvent: resumeOptions.onEvent }`.
    struct ResumeListener(SessionEventCallback);

    impl SessionEventSink for ResumeListener {
        fn on_session_event(&self, event: &SessionEvent) {
            (self.0)(event);
        }
    }

    /// `finally { unsubscribe?.(); }`: calls the subscription's end on every way out.
    struct EndOfSubscription(Option<Unsubscribe>);

    impl Drop for EndOfSubscription {
        fn drop(&mut self) {
            if let Some(unsubscribe) = self.0.take() {
                unsubscribe();
            }
        }
    }

    impl ZCodeAppResume {
        /// The range's surroundings, by their names in `createZCodeApp`.
        pub fn new(
            options: ZCodeAppOptions,
            runtime: ZCodeAppRuntimeSlot,
            session_store: Arc<dyn SessionStorePort>,
            session_id: SessionId,
            logger: Arc<dyn Logger>,
            trace_context: TraceContext,
        ) -> Self {
            Self {
                options,
                runtime,
                session_store,
                session_id,
                logger,
                trace_context,
                initial_shell_selection: OnceLock::new(),
                resume_prepared: AtomicBool::new(false),
            }
        }

        /// `getRuntime()`.
        pub fn get_runtime(&self) -> Result<Arc<AgentRuntime>, RuntimeError> {
            let runtime = self.runtime.get().and_then(Weak::upgrade);
            runtime.ok_or_else(|| RuntimeError::new("ZCode runtime is not initialized yet."))
        }

        /// `resolveDefaultShellSelection()`.
        fn resolve_default_shell_selection(&self) -> ExecutionShellSelection {
            resolve_effective_bash_shell_selection(&EffectiveBashShellResolveOptions {
                env: &self.options.env,
                platform: self.options.platform.as_deref().unwrap_or(platform()),
                exists: None,
                override_: None,
            })
            .selection
        }

        /// `resolveInitialShellSelection()`: the host is asked once; a second caller waits for the
        /// first and gets the same answer.
        fn resolve_initial_shell_selection(&self) -> Result<ExecutionShellSelection, RuntimeError> {
            let resolve = || {
                let resolver = self.options.resolve_initial_bash_shell_selection.as_ref();
                let given = resolver.map_or(Ok(None), |resolve| resolve())?;
                Ok(given.unwrap_or_else(|| self.resolve_default_shell_selection()))
            };
            self.initial_shell_selection.get_or_init(resolve).clone()
        }

        /// `initializeSessionShellEnvironment()`.
        pub fn initialize_session_shell_environment(&self) -> Result<(), RuntimeError> {
            let runtime = self.get_runtime()?;
            let selection = self.resolve_initial_shell_selection()?;
            runtime.initialize_session_shell_environment_if_needed(ShellSelectionArg::Value(
                selection,
            ))?;
            Ok(())
        }

        /// `restorePersistedModelSelection()`: the saved choice, also one that the registry
        /// refuses; only a choice that it accepts is bound to the runtime. A host shows the saved
        /// choice and can resolve it again after its configuration has changed.
        pub fn restore_persisted_model_selection(
            &self,
        ) -> Result<Option<ModelSelection>, RuntimeError> {
            // A choice that cannot be read must not stop the resume of the history. The store's
            // own error is logged; no older message and no default model hides it.
            let selection = read_session_model_selection(&*self.session_store, &self.session_id)
                .unwrap_or_else(|error| {
                    self.logger.warn(
                        "Session model selection restore failed",
                        Some(&LogContext {
                            session_id: Some(self.session_id.to_string()),
                            event: Some("session.model_selection.restore_failed".to_string()),
                            extra: Map::from_iter([(
                                "error".to_string(),
                                json!(RuntimeError::from(error).message()),
                            )]),
                            ..LogContext::default()
                        }),
                    );
                    None
                });
            let registry = &self.options.provider_registry;
            // Whether the model exists is not enough: a choice without its level is not bound.
            let bound = selection
                .clone()
                .filter(|selection| registry.validate_selection(selection).is_ok());
            self.get_runtime()?.set_session_model_selection(bound);
            Ok(selection)
        }

        /// `resumeFromStore(resumeOptions?)`.
        pub fn resume_from_store(
            &self,
            resume_options: Option<&ResumeOptions>,
        ) -> Result<ResumeSessionResult, RuntimeError> {
            let runtime = self.get_runtime()?;
            let on_event = resume_options.and_then(|options| options.on_event.clone());
            let _end_of_subscription = EndOfSubscription(
                on_event
                    .map(|on_event| runtime.subscribe_events(Arc::new(ResumeListener(on_event)))),
            );
            let trace_context = resume_options
                .and_then(|options| options.trace_context.as_ref())
                .unwrap_or(&self.trace_context);
            let model_selection = self.restore_persisted_model_selection()?;
            self.initialize_session_shell_environment()?;
            let config = self.options.runtime_config.as_ref();
            let result = runtime.resume_from_store(Some(ResumeSessionOptions {
                abort_signal: resume_options.and_then(|options| options.abort_signal.clone()),
                // Only the caller's own mode: a default of the project or of the user is no
                // override, or an interactive resume would lose the mode the session was saved with.
                mode_override: config.and_then(|config| config.mode),
                persisted_messages: resume_options
                    .and_then(|options| options.persisted_messages.clone()),
                trace_context: Some(trace_context.clone()),
                execution_state_override: None,
            }))?;
            runtime.activate_paused_target_after_resume(trace_context)?;
            self.resume_prepared.store(true, Ordering::SeqCst);
            Ok(ResumeSessionResult {
                model_selection,
                ..result
            })
        }

        /// `prepareResume(submitTraceContext?, abortSignal?)`.
        pub fn prepare_resume(
            &self,
            submit_trace_context: Option<&TraceContext>,
            abort_signal: Option<&CancelToken>,
        ) -> Result<(), RuntimeError> {
            if self.options.resume != Some(true) || self.resume_prepared.load(Ordering::SeqCst) {
                return Ok(());
            }
            self.resume_from_store(Some(&ResumeOptions {
                abort_signal: abort_signal.cloned(),
                trace_context: submit_trace_context.cloned(),
                ..ResumeOptions::default()
            }))?;
            Ok(())
        }

        /// `prepareUserExecutionBoundary(boundaryOptions?)`: the shell is settled before the resume
        /// and before any context, for every first execution of a user (a prompt, `/expert`, a
        /// script workflow), so that the shell the model is told of is the one that runs.
        pub fn prepare_user_execution_boundary(
            &self,
            boundary_options: Option<&PromptBoundaryOptions>,
        ) -> Result<(), RuntimeError> {
            self.initialize_session_shell_environment()?;
            self.prepare_resume(
                boundary_options.and_then(|options| options.trace_context.as_ref()),
                boundary_options.and_then(|options| options.abort_signal.as_ref()),
            )
        }
    }
}

#[cfg(test)]
mod resume_tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    use serde::de::DeserializeOwned;
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::execution_port::{
        ExecutionRequest, ExecutionResult, ExecutionRunOptions, ExecutionShellSelection,
    };
    use zc_contracts::interfaces::permission_port::PermissionRuleset;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::interfaces::session_store_port::{
        self, AccountTargetUsageInput, CopyFrom, CreateSessionInput, CreateTargetInput,
        ListSessionsInput, MessageInfo, MessageWithParts, RevertSummary, SessionEntryInfo,
        SessionInfo, SessionInputRecord, SessionInputStatus, SessionRevert, SetTargetInput,
        UpdateSessionInput,
    };
    use zc_contracts::interfaces::shared::{MessageId, PartId};
    use zc_contracts::model::model::ModelSelection;
    use zc_contracts::tools::target::{GoalStatus, SessionGoal};
    use zc_contracts::tools::todo::TodoItem;
    use zc_core::runtime::internal_methods::AgentRuntimeCoreMethods;
    use zc_core::runtime::types::ResumeSessionResult;
    use zc_provider::registry::{ModelSelectionValidation, ProviderRegistryView};
    use zc_provider::resolver::{Provider, ProviderModel};
    use zc_provider::sources::Subscription;

    use super::*;
    use crate::app::provider_registry_model_runtime::ProviderRegistryModelSource;
    use crate::app::runtime_config::tests::{options, scratch};
    use crate::app::types::{PromptBoundaryOptions, ResumeOptions, SessionEventCallback};

    /// The rows of the original (node 26; its own 24.14.0 is not measured).
    const ROWS: &str = include_str!("../../../../lanes/t23/app_resume_probe.out");
    /// The hard limit of a row.
    const LIMIT: Duration = Duration::from_secs(30);

    /// What a row tells, in its order.
    #[derive(Clone, Default)]
    struct Told(Arc<Mutex<Vec<Value>>>);

    impl Told {
        fn add(&self, entry: Value) {
            self.0.lock().expect("the log").push(entry);
        }
    }

    impl Logger for Told {
        fn debug(&self, _: &str, _: Option<&LogContext>) {
            unreachable!("the range has no such line")
        }
        fn info(&self, _: &str, _: Option<&LogContext>) {
            unreachable!("the range has no such line")
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!({ "warn": [message, context] }));
        }
        fn error(&self, _: &str, _: Option<&(dyn Error + 'static)>, _: Option<&LogContext>) {
            unreachable!("the range has no such line")
        }
        fn child(&self, _: &LogContext) -> Arc<dyn Logger> {
            unreachable!("the range asks for no logger")
        }
    }

    /// No program is started: a request is told and refused.
    impl ExecutionPort for Told {
        fn run(
            &self,
            _: &ExecutionRequest,
            _: &ExecutionRunOptions,
            _: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            self.add(json!({ "execution": ["run"] }));
            Err(PortError::failed("this range asks no execution for it"))
        }
    }

    /// The registry of a row: its verdict alone.
    struct Verdict {
        valid: bool,
        told: Told,
    }

    impl ProviderRegistryModelSource for Verdict {
        fn get_view(&self) -> Arc<ProviderRegistryView> {
            unreachable!("the range asks for a verdict")
        }
        fn get_provider(&self, _: &str) -> Option<Provider> {
            unreachable!("the range asks for a verdict")
        }
        fn get_model(&self, _: &str, _: &str) -> Option<ProviderModel> {
            unreachable!("the range asks for a verdict")
        }
        fn validate_selection(&self, selection: &ModelSelection) -> ModelSelectionValidation {
            self.told.add(json!({ "validate": selection }));
            if self.valid {
                return ModelSelectionValidation::Ok;
            }
            ModelSelectionValidation::ModelNotFound {
                provider_id: "p".to_string(),
                model_id: "m1".to_string(),
            }
        }
        fn on_did_change(&self, _: Arc<dyn Fn() + Send + Sync>) -> Subscription {
            unreachable!("the range asks for a verdict")
        }
    }

    fn typed<T: DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).expect("the type")
    }

    fn some<T: DeserializeOwned>(value: &Value) -> Option<T> {
        (!value.is_null()).then(|| typed(value))
    }

    fn messages_of(texts: &Value) -> Vec<MessageWithParts> {
        let texts = texts.as_array().into_iter().flatten().enumerate();
        let messages = texts.map(|(at, text)| {
            let (id, part) = (format!("msg_{}", at + 1), format!("part_{}", at + 1));
            typed(&json!({
                "info": {
                    "id": id, "sessionID": "sess_a", "role": "user", "time": { "created": at + 1 },
                    "agent": "build",
                },
                "parts": [{
                    "id": part, "sessionID": "sess_a", "messageID": id, "type": "text", "text": text,
                }],
            }))
        });
        messages.collect()
    }

    /// The session store of a row: it tells what it is asked.
    struct SavedStore {
        kept: Value,
        directory: String,
        failures: AtomicUsize,
        told: Told,
    }

    impl SavedStore {
        fn asked(&self, method: &str, argument: Value) {
            self.told.add(json!({ "store": [method, argument] }));
        }

        fn failing(&self, member: &str) -> Result<(), PortError> {
            match self.kept[member].as_str() {
                Some(message) => Err(PortError::failed(message)),
                None => Ok(()),
            }
        }
    }

    /// Members of the store that the range does not ask.
    macro_rules! unasked {
        ($($name:ident($($argument:ty),*) -> $answer:ty;)*) => {
            $(fn $name(&self, $(_: $argument),*) -> Result<$answer, PortError> {
                self.told.add(json!({ "store": [stringify!($name)] }));
                Err(PortError::failed("this range asks no store for it"))
            })*
        };
    }

    impl SessionStorePort for SavedStore {
        /// The recorder of the probe has every member.
        fn implements(&self, _: session_store_port::SessionStoreOptionalMethod) -> bool {
            true
        }
        fn get_session(&self, session: &SessionId) -> Result<Option<SessionInfo>, PortError> {
            self.asked("getSession", json!(session));
            if self.kept["session"] == false {
                return Ok(None);
            }
            let mut info = json!({
                "id": "sess_a", "projectID": "project", "taskType": "interactive", "slug": "slug",
                "directory": self.directory, "title": "a title", "version": "0.0.0",
                "time": { "created": 1, "updated": 2 },
            });
            for (name, member) in self.kept["session"].as_object().into_iter().flatten() {
                info[name] = member.clone();
            }
            Ok(Some(typed(&info)))
        }
        fn messages(&self, session: &SessionId) -> Result<Vec<MessageWithParts>, PortError> {
            self.asked("messages", json!({ "sessionID": session }));
            let earlier = self.failures.fetch_add(1, Ordering::SeqCst);
            if self.kept["once"] != true || earlier == 0 {
                self.failing("messagesFail")?;
            }
            Ok(messages_of(&self.kept["messages"]))
        }
        fn session_entries(
            &self,
            session: &SessionId,
            type_: Option<&str>,
        ) -> Result<Vec<SessionEntryInfo>, PortError> {
            let asked = json!({ "sessionID": session, "type": type_ });
            self.asked("sessionEntries", asked);
            let kept = match type_ {
                Some("runtime/model_selection") => {
                    self.failing("entriesFail")?;
                    self.kept["entries"].as_array().cloned().unwrap_or_default()
                }
                Some("runtime/execution_state") => some(&self.kept["execution"])
                    .into_iter()
                    .collect::<Vec<Value>>(),
                _ => Vec::new(),
            };
            let entries = kept.iter().enumerate().map(|(at, data)| {
                typed(&json!({
                    "id": format!("entry_{at}"), "sessionID": session, "type": type_,
                    "time": { "created": at, "updated": at }, "data": data,
                }))
            });
            Ok(entries.collect())
        }
        fn list_session_inputs(
            &self,
            session: &SessionId,
            status: Option<SessionInputStatus>,
        ) -> Result<Vec<SessionInputRecord>, PortError> {
            let asked = json!({ "sessionID": session, "status": status });
            self.asked("listSessionInputs", asked);
            Ok(Vec::new())
        }
        fn read_todos(&self, session: &SessionId) -> Result<Vec<TodoItem>, PortError> {
            self.asked("readTodos", json!({ "sessionID": session }));
            Ok(Vec::new())
        }
        fn read_target(&self, session: &SessionId) -> Result<Option<SessionGoal>, PortError> {
            self.asked("readTarget", json!({ "sessionID": session }));
            self.failing("targetFail")?;
            Ok(some(&self.kept["target"]))
        }
        unasked! {
            create_session(&CreateSessionInput) -> SessionInfo;
            update_session(&UpdateSessionInput) -> SessionInfo;
            list_sessions(&ListSessionsInput) -> Vec<SessionInfo>;
            save_message(&MessageInfo, Option<&CopyFrom>) -> ();
            remove_message(&SessionId, &MessageId) -> ();
            save_part(&MessagePart, Option<&CopyFrom>) -> ();
            remove_part(&SessionId, &MessageId, &PartId) -> ();
            message_with_parts(&SessionId, &MessageId) -> Option<MessageWithParts>;
            update_todos(&SessionId, &[TodoItem]) -> ();
            set_target(&SetTargetInput) -> SessionGoal;
            create_target(&CreateTargetInput) -> Option<SessionGoal>;
            update_target_status(&SessionId, GoalStatus) -> Option<SessionGoal>;
            account_target_usage(&AccountTargetUsageInput) -> Option<SessionGoal>;
            update_target_summary_title(&SessionId, &str, &str) -> Option<SessionGoal>;
            clear_target(&SessionId) -> bool;
            get_project_permission(&ProjectId) -> Option<PermissionRuleset>;
            save_project_permission(&ProjectId, &PermissionRuleset) -> PermissionRuleset;
            set_revert(&SessionId, &SessionRevert, Option<&RevertSummary>) -> ();
            clear_revert(&SessionId) -> ();
        }
    }

    /// An object without its members of null, as `JSON.stringify` leaves out what is undefined.
    fn present(value: Value) -> Value {
        let Value::Object(members) = value else {
            return value;
        };
        Value::Object(members.into_iter().filter(|(_, v)| !v.is_null()).collect())
    }

    fn told_result(result: &ResumeSessionResult) -> Value {
        present(json!({
            "appliedMessageCount": result.applied_message_count,
            "interruptedToolCount": result.interrupted_tool_count,
            "messageCount": result.message_count,
            "partCount": result.part_count,
            "directory": result.directory,
            "persistedMessagesReloadRequired": result.persisted_messages_reload_required,
            "readFileStateRestoredCount": result.read_file_state_restored_count,
            "readFileStateSkippedRangeReadCount": result.read_file_state_skipped_range_read_count,
            "readFileStateSkippedUnreadableEditCount":
                result.read_file_state_skipped_unreadable_edit_count,
            "traceId": result.trace_id,
            "modelSelection": result.model_selection,
        }))
    }

    /// The runtime of a row: no model, no program, no context source, the row's store.
    fn runtime_of(place: &str, store: Arc<SavedStore>, told: &Told) -> Arc<AgentRuntime> {
        let config_result = Arc::new(create_config(&ConfigFactoryOptions {
            skip_user_config: true,
            working_directory: Some(place.to_string()),
            home: place.to_string(),
            ..ConfigFactoryOptions::default()
        }));
        let input = CreateAgentRuntimeInput {
            session_id: "sess_a".to_string(),
            runtime_config: AgentRuntimeConfig {
                working_directory: Some(place.to_string()),
                mode: some(&json!("build")),
                ..AgentRuntimeConfig::default()
            },
            options: options(false),
            config_result,
            session_store: Some(store),
            session_mailbox_port: None,
            logger: None,
            execution_port: Some(Arc::new(told.clone())),
            workspace_hook_admission: None,
            workspace_hook_snapshot: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            artifact_store: None,
            mcp_port: None,
            model_factory: Arc::new(|_| Err(RuntimeError::new("no model"))),
            model_io_dir: None,
            permission_service: None,
            app_version: None,
            trace_context: typed(&json!({
                "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
            })),
            home_directory: Some(place.to_string()),
            extra_resolved_skill_roots: Vec::new(),
            disabled_skill_paths: Vec::new(),
        };
        let deps = AgentRuntimeDeps {
            context_source_port: None,
            skill_port: None,
            ..assemble_agent_runtime_deps(&input)
        };
        AgentRuntime::new(input.session_id.clone(), input.runtime_config.clone(), deps)
            .expect("the runtime constructs")
    }

    /// A step that is not `runtime`.
    fn act(range: &ZCodeAppResume, step: &Value, told: &Told) -> Result<Value, RuntimeError> {
        let trace_context: Option<TraceContext> = step["trace"].as_str().map(|trace| {
            typed(&json!({ "traceId": trace, "spanId": "span_b", "sessionId": "sess_a" }))
        });
        let abort_signal = (step["aborted"] == true).then(|| {
            let fired = CancelToken::new();
            fired.cancel(CancelReason::Shutdown);
            fired
        });
        match step["do"].as_str().expect("a step") {
            "shell" => range.initialize_session_shell_environment()?,
            "model" => return Ok(json!(range.restore_persisted_model_selection()?)),
            "boundary" => range.prepare_user_execution_boundary(Some(&PromptBoundaryOptions {
                abort_signal,
                trace_context,
            }))?,
            "prepare" => range.prepare_resume(trace_context.as_ref(), abort_signal.as_ref())?,
            _ => {
                let listener = step["listen"].clone();
                let told = told.clone();
                let on_event: SessionEventCallback = Arc::new(move |event: &SessionEvent| {
                    let event = json!(event);
                    told.add(json!({ "event": {
                        "listener": listener, "type": event["type"],
                        "sessionId": event["sessionId"], "traceId": event["traceId"],
                    }}));
                });
                let given = step["messages"].is_array();
                let result = range.resume_from_store(Some(&ResumeOptions {
                    abort_signal,
                    trace_context,
                    on_event: (!step["listen"].is_null()).then(|| on_event.clone()),
                    persisted_messages: given.then(|| messages_of(&step["messages"])),
                }));
                let holders = Arc::strong_count(&on_event);
                assert_eq!(holders, 1, "the runtime still holds the listener of {step}");
                return Ok(told_result(&result?));
            }
        }
        Ok(Value::Null)
    }

    /// Everything the port tells for a row.
    fn play(row: &Value) -> Vec<Value> {
        let place = scratch(&format!(
            "app-resume-{}",
            row["case"].as_str().expect("a name")
        ));
        let told = Told::default();
        let (given, kept) = (&row["options"], &row["store"]);
        let store = Arc::new(SavedStore {
            kept: kept.clone(),
            directory: place.clone(),
            failures: AtomicUsize::new(0),
            told: told.clone(),
        });
        let mut options = options(false);
        options.env = typed(&given["env"]);
        options.platform = some(&given["platform"]);
        options.resume = some(&given["resume"]);
        options.runtime_config = some(&given["mode"]).map(|mode| AgentRuntimeConfig {
            mode: Some(mode),
            ..AgentRuntimeConfig::default()
        });
        options.provider_registry = Arc::new(Verdict {
            valid: kept["valid"] != false,
            told: told.clone(),
        });
        options.resolve_initial_bash_shell_selection = given.get("shell").map(|shell| {
            let (shell, told) = (shell.clone(), told.clone());
            let resolve = move || {
                told.add(json!({ "shell": "asked" }));
                match shell["throws"].as_str() {
                    Some(message) => Err(RuntimeError::new(message)),
                    None => Ok(some::<ExecutionShellSelection>(&shell)),
                }
            };
            Arc::new(resolve) as _
        });
        let slot = ZCodeAppRuntimeSlot::default();
        let range = ZCodeAppResume::new(
            options,
            slot.clone(),
            store.clone(),
            typed(&json!("sess_a")),
            Arc::new(told.clone()),
            typed(&json!({ "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a" })),
        );
        let mut runtime: Option<Arc<AgentRuntime>> = None;
        for step in row["steps"].as_array().expect("steps") {
            let answer = if step["do"] == "runtime" {
                let made = runtime_of(&place, store.clone(), &told);
                assert!(slot.set(made.weak()).is_ok(), "the slot was empty");
                runtime = Some(made);
                Ok(Value::Null)
            } else {
                act(&range, step, &told)
            };
            told.add(match answer {
                Ok(answer) => json!({ "answer": answer }),
                Err(error) => {
                    json!({ "throws": { "name": error.name(), "message": error.message() } })
                }
            });
            if let Some(runtime) = &runtime {
                let shell = runtime.get_session_shell_selection();
                told.add(json!({ "after": present(json!({
                    "bound": runtime.get_session_model_selection(),
                    "shell": shell.map(|shell| shell.display.name),
                    "mode": runtime.get_mode(),
                })) }));
            }
        }
        let log = json!(*told.0.lock().expect("the log")).to_string();
        typed(&serde_json::from_str(&log.replace(&place, "SCRATCH/w")).expect("a log"))
    }

    /// Plays the row of that name on a thread of its own, within the limit.
    fn play_in_time(row: &Value) -> Vec<Value> {
        let (sender, receiver) = mpsc::channel();
        let row = row.clone();
        std::thread::spawn(move || sender.send(play(&row)));
        receiver.recv_timeout(LIMIT).expect("an end in time")
    }

    fn rows() -> Vec<Value> {
        let rows: Result<Vec<Value>, _> = ROWS.lines().map(serde_json::from_str).collect();
        rows.expect("the rows")
    }

    /// All rows of lanes/t23/app_resume_probe.out: what the store, the registry and the host are
    /// asked and in which order, the warnings, the events, the answers and errors, and the model,
    /// the shell and the mode of the runtime after each step.
    #[test]
    fn the_resume_of_the_app_is_that_of_the_original() {
        let rows = rows();
        assert_eq!(rows.len(), 23);
        let mut differ = Vec::new();
        for row in &rows {
            let ours = play_in_time(row);
            let theirs = row["log"].as_array().expect("a log");
            if &ours != theirs {
                let at = ours.iter().zip(theirs).take_while(|(a, b)| a == b).count();
                differ.push(format!(
                    "{} at {at}: ours {:?}, theirs {:?}",
                    row["case"],
                    ours.get(at).map(ToString::to_string),
                    theirs.get(at).map(ToString::to_string),
                ));
            }
        }
        assert!(differ.is_empty(), "{} differ: {differ:#?}", differ.len());
    }

    /// A host whose resolver fails is asked once, and every later step gets that same error.
    #[test]
    fn a_failure_of_the_hosts_shell_is_kept() {
        let rows = rows();
        let row = rows.iter().find(|row| row["case"] == "the-host-fails");
        let ours = play_in_time(row.expect("the row"));
        let asked = ours.iter().filter(|entry| entry["shell"] == "asked");
        assert_eq!(asked.count(), 1, "the resolver is asked once");
        let failed = ours
            .iter()
            .filter(|entry| entry["throws"]["message"] == "no shell here");
        assert_eq!(failed.count(), 4, "each step fails with its error");
    }

    /// A listener hears its own resume alone: after one that ends and after one that fails it is
    /// gone. `act` counts the holders of each listener besides.
    #[test]
    fn a_listener_ends_with_its_resume() {
        let rows = rows();
        for (case, first, second) in [
            ("a-resume-that-fails-before-one-that-ends", 0, 2),
            ("a-resume-by-hand-twice", 2, 1),
        ] {
            let row = rows.iter().find(|row| row["case"] == case);
            let ours = play_in_time(row.expect("the row"));
            let heard = |listener: i64| {
                let events = ours.iter().filter(|e| e["event"]["listener"] == listener);
                events.count()
            };
            assert_eq!((heard(1), heard(2)), (first, second), "{case}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::ptr;
    use std::sync::{Mutex, MutexGuard, mpsc};
    use std::time::Duration;

    use zc_adapters::model::runner::AiSdkModelAdapter;
    use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
    use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::browser_control_port::{
        BrowserBackendDescriptor, BrowserCommandResult, BrowserControlExecuteInput,
        BrowserControlListInput, BrowserControlPort,
    };
    use zc_contracts::interfaces::input_history_port::{
        InputHistoryEntry, RecallPreviousInputHistoryInput, RecordInputHistoryInput,
    };
    use zc_contracts::interfaces::permission_port::PermissionRuleset;
    use zc_contracts::interfaces::session_port::{PortError, SessionEventSink};
    use zc_contracts::interfaces::session_store_port::{
        AccountTargetUsageInput, CopyFrom, CreateSessionInput, CreateTargetInput,
        ListSessionsInput, MessageInfo, MessagePart, MessageWithParts, RevertSummary, SessionInfo,
        SessionRevert, SetTargetInput, UpdateSessionInput,
    };
    use zc_contracts::interfaces::shared::{MessageId, PartId};
    use zc_contracts::logging::logger::{LogContext, LogLevel};
    use zc_contracts::tools::target::{GoalStatus, SessionGoal};
    use zc_contracts::tools::todo::TodoItem;
    use zc_core::hooks::workspace_hook_policy::{
        InMemoryWorkspaceHookPolicyProvider, WorkspaceHookPolicyProvider,
    };
    use zc_core::hooks::workspace_hook_runtime_admission::{
        WorkspaceHookActivationSource, WorkspaceHookDispatchDecision, WorkspaceHookDispatchInput,
    };
    use zc_core::runtime::types::{
        AgentRuntimeMcpConfig, MemoryRuntimeConfig, MidConversationSystemConfig,
        RuntimeModelFactoryInput,
    };
    use zc_shared::data_root::ORIGINAL_DATA_ROOT_DIR_NAME;
    use zc_shared::official_platform_policy::get_official_service_switches;
    use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};
    use zc_shared::zcode_protocol_v4::workspace_hook_review::{
        WorkspaceHookReviewAction, WorkspaceHookReviewDecision, WorkspaceHookReviewRequestPayload,
    };

    use super::*;
    use crate::app::node_repl_browser_broker::{
        create_node_repl_browser_broker_at, create_node_repl_browser_broker_in,
    };
    use crate::app::provider_registry_model_runtime::{
        ApiProviderModelRuntime, ApiProviderModelRuntimeOptions,
    };
    use crate::app::runtime_config::tests::{options, scratch};
    use crate::app::types::WorkspaceHookReviewHostContext;
    use crate::app::workspace_hook_review_request::to_workspace_hook_review_target;
    use crate::app::workspace_hook_review_types::WorkspaceHookReviewCommandResult;
    use crate::model_config::{
        RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
    };
    use crate::model_factory::{CreateModelAdapterOptions, create_model_adapter};
    use crate::plugins::tests::{plugins_host, write_files};
    use crate::runtime_platform_headers::RuntimePlatformFacts;

    /// `open_zcode_app` sets the switches of the official platform, which the whole process
    /// shares: the tests that open the app run one at a time.
    fn switches_lock() -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    mod model_tests {
        use zc_adapters::model::model_execution::AiSdkModelExecutionConfig;

        use super::*;
        use crate::app::create_app::model::{adapter_options, execution_options};
        use crate::model_config::ModelProviderSourceTitle;

        fn told<T: Into<Value>>(value: Option<T>) -> Value {
            value.map_or_else(|| json!("undefined"), Into::into)
        }

        /// The name and the text of the error for a selection that the registry does not know.
        fn refusal(model: &ZCodeAppModel) -> Value {
            let unknown = json!({ "providerId": "nobody", "modelId": "none" });
            let answer = model.model_factory()(RuntimeModelFactoryInput {
                selection: read(&unknown).expect("a selection"),
                request_dependencies: None,
            });
            let error = answer.err().expect("the factory makes no model");
            json!([error.name(), error.message()])
        }

        /// What the port hands to the two builders and does to its adapter, in the words of the
        /// record: [calls, adapter, network of the execution configuration, factory].
        fn play(row: &Value, place: &str) -> [Value; 4] {
            for (path, text) in row["files"].as_object().expect("files") {
                let path = format!("{place}/{path}");
                let parent = Path::new(&path).parent().expect("a directory");
                std::fs::create_dir_all(parent).expect("a directory");
                std::fs::write(&path, text.as_str().expect("a text")).expect("a file");
            }
            // A given adapter comes with its switch on, so that a switch nobody set is seen.
            let given = (row["given"] == true).then(|| Arc::new(adapter(EnvRecord::new())));
            if let Some(given) = &given {
                given.set_model_io_full_retention_enabled(true);
            }
            let options = ZCodeAppOptions {
                session_id: Some("sess_a".into()),
                runtime_config: Some(AgentRuntimeConfig {
                    working_directory: Some("/w/Project One".into()),
                    ..AgentRuntimeConfig::default()
                }),
                user_config_path: Some(format!("{place}/user/config.json")),
                logger_factory: Some(Arc::new(Events::default())),
                model_adapter: given.clone(),
                model_io_full_retention_enabled: row["retention"].as_bool(),
                source_title: match row["title"].as_str() {
                    Some("cli") => Some(ModelProviderSourceTitle::Cli),
                    Some("electron") => Some(ModelProviderSourceTitle::Electron),
                    _ => None,
                },
                ..ZCodeAppOptions::new(
                    options(false).provider_registry,
                    read(&row["env"]).expect("an environment"),
                )
            };
            let process_env = EnvRecord::new();
            let process = ZCodeAppProcess {
                env: &process_env,
                home: place,
                intl_locale: Some("en-US"),
                startup_clock: Arc::new(|| 0.0),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);

            let execution = execution_options(&options, &opening);
            let network = execution.network.clone();
            let mut calls = vec![json!([
                "createRuntimeAiSdkModelExecutionConfig",
                ["options.env", {
                    "appVersion": told(execution.app_version.clone()),
                    "network": {
                        "httpProxy": told(network.as_ref().and_then(|n| n.http_proxy.clone())),
                        "noProxy": told(network.as_ref().and_then(|n| n.no_proxy.clone())),
                        "caCertFile": told(network.as_ref().and_then(|n| n.ca_cert_file.clone())),
                    },
                    "sourceTitle": told(execution.source_title.map(|title| title.as_str())),
                }],
            ])];
            let config = create_runtime_ai_sdk_model_execution_config(&options.env, &execution)
                .expect("the execution configuration");
            assert!(config.env.as_ref() == Some(&options.env), "options.env");
            let made = config.network.as_ref().map(|network| {
                let members = [
                    ("caCertFile", &network.ca_cert_file),
                    ("httpProxy", &network.http_proxy),
                    ("noProxy", &network.no_proxy),
                ];
                members
                    .into_iter()
                    .filter_map(|(name, value)| Some((name.to_string(), json!(value.clone()?))))
                    .collect::<Map<String, Value>>()
            });
            if given.is_none() {
                calls.push(told_adapter_options(&options, &opening, &storage, config));
            }

            let model = ZCodeAppModel::new(&options, &opening, &storage).expect("the model");
            let mut switch = || {
                calls.push(json!([
                    "the switch",
                    model.model_adapter.model_io_full_retention_enabled()
                ]))
            };
            switch();
            for enabled in [true, false] {
                model.set_model_io_full_retention_enabled(enabled);
                switch();
            }
            let is_given = given.is_some_and(|given| Arc::ptr_eq(&given, &model.model_adapter));
            let mut factory = vec![refusal(&model)];
            for _ in 0..2 {
                model.dispose();
                factory.push(refusal(&model));
            }
            [
                Value::Array(calls),
                json!(if is_given { "given" } else { "built" }),
                told(made),
                Value::Array(factory),
            ]
        }

        fn told_adapter_options(
            options: &ZCodeAppOptions,
            opening: &ZCodeAppOpening,
            storage: &ZCodeAppStorage,
            config: AiSdkModelExecutionConfig,
        ) -> Value {
            let made = adapter_options(options, opening, storage, config);
            assert!(made.status_sink.is_none(), "no status sink is handed in");
            let is_env = made.env.as_ref() == Some(&options.env);
            let logger = made.logger.as_ref();
            let is_logger = logger.is_some_and(|logger| is_one(logger, &opening.model_logger));
            json!(["createModelAdapter", {
                "env": if is_env { "options.env" } else { "another" },
                "logger": if is_logger { "the model logger" } else { "another" },
                "modelIoDir": told(made.model_io_dir),
                "modelIoFullRetentionEnabled": told(made.model_io_full_retention_enabled),
                "executionConfig": "the execution configuration",
                "streamIdleTimeoutMs": told(made.stream_idle_timeout_ms.map(|limit| limit as i64)),
            }])
        }

        /// Line 1291: a start that fails after the model ends the model's runtime. The text of the
        /// refusal is the record's, for a factory after a disposal.
        #[test]
        fn a_failed_start_ends_the_runtime_of_the_model() {
            let _one_at_a_time = switches_lock();
            let place = scratch("app-model-failed");
            let options = ZCodeAppOptions {
                skip_user_config: Some(true),
                logger_factory: Some(Arc::new(Events::default())),
                ..ZCodeAppOptions::new(options(false).provider_registry, EnvRecord::new())
            };
            let process = ZCodeAppProcess {
                env: &options.env,
                home: &place,
                intl_locale: Some("en-US"),
                startup_clock: Arc::new(|| 0.0),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let model = ZCodeAppModel::new(&options, &opening, &storage).expect("the model");
            let record = include_str!("../../../../lanes/t23/app_model_probe.out");
            let row = record.lines().next().expect("a row");
            let row: Value = serde_json::from_str(row).expect("a row");
            assert_eq!(refusal(&model), row["factory"][0], "before the failure");
            let no_broker = ZCodeAppBrowserBroker::default();
            let error = RuntimeError::new("a later step failed");
            fail_zcode_app_startup(&opening, &no_broker, Some(&model), &error);
            assert_eq!(refusal(&model), row["factory"][1], "after the failure");
        }

        /// lanes/t23/app_model_probe.out: lines 541 to 570 of the original in 16 cases, with the
        /// app's own switch and two disposals. No adapter is asked for a model.
        ///
        /// Not compared: the time limit among the network settings, which the original's builder
        /// drops and the port does not hand on. The original refuses a user file with an empty
        /// value of the network, so no row holds one.
        #[test]
        fn the_model_of_the_app_is_that_of_the_original() {
            let _one_at_a_time = switches_lock();
            let place = scratch("app-model");
            let (mut asked, mut wrong) = (0, Vec::new());
            for line in include_str!("../../../../lanes/t23/app_model_probe.out").lines() {
                let case = serde_json::from_str::<Value>(line).expect("a row")["case"].clone();
                let case = case.as_str().expect("a case");
                let place = format!("{place}/{case}");
                let mut row: Value =
                    serde_json::from_str(&line.replace("SCRATCH", &place)).expect("a row");
                let network = &mut row["calls"][0][1][1]["network"];
                network
                    .as_object_mut()
                    .expect("a network")
                    .remove("timeout");
                let got = play(&row, &place);
                let expected = [
                    &row["calls"],
                    &row["adapter"],
                    &row["execution"]["network"],
                    &row["factory"],
                ];
                let members = ["calls", "adapter", "network", "factory"];
                for ((member, got), expected) in members.iter().zip(&got).zip(expected) {
                    if got != expected {
                        wrong.push(format!("{case}: {member}"));
                    }
                }
                asked += 1;
            }
            let first = &wrong[..wrong.len().min(8)];
            assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
            assert_eq!(asked, 16);
        }
    }

    /// lanes/t23/attachment_decode_probe.out: the original's function on 63 contents.
    #[test]
    fn attachments_are_decoded_as_in_the_original() {
        let record = include_str!("../../../../lanes/t23/attachment_decode_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let text = |key: &str| row[key].as_str().expect("a text");
            let max_bytes = row["max"].as_i64().expect("a limit");
            let got =
                decode_prompt_attachment_data_url(text("content"), text("fallback"), max_bytes);
            let (key, got) = match got {
                Ok(PromptAttachmentContent { bytes, media_type }) => {
                    let hex = bytes.iter().map(|byte| format!("{byte:02x}"));
                    let hex = hex.collect::<String>();
                    ("answer", json!({ "mediaType": media_type, "hex": hex }))
                }
                Err(error) => ("error", json!([error.name(), error.message()])),
            };
            asked += 1;
            if row[key] != got {
                wrong.push(text("name").to_string());
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} of {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 63);
    }

    /// The attachments of the app object, on ports that answer as a row of the probe says.
    mod attachments {
        use zc_contracts::interfaces::file_system_port::{
            FileSystemCreateDirectoryRequest, FileSystemCreateDirectoryResult,
            FileSystemErrorDetails, FileSystemListDirectoryRequest, FileSystemListDirectoryResult,
            FileSystemOperationOptions, FileSystemPortError, FileSystemReadBytesRequest,
            FileSystemReadBytesResult, FileSystemReadTextRangeRequest,
            FileSystemReadTextRangeResult, FileSystemReadTextRequest, FileSystemReadTextResult,
            FileSystemRemoveFileRequest, FileSystemRemoveFileResult, FileSystemSearchFilesRequest,
            FileSystemSearchFilesResult, FileSystemSearchTextRequest, FileSystemSearchTextResult,
            FileSystemStatRequest, FileSystemStatResult, FileSystemWriteTextRequest,
            FileSystemWriteTextResult,
        };
        use zc_contracts::interfaces::tool_artifact_store_port::{
            MediaAttachmentPathEnsureRequest, MediaAttachmentPathPrimeRequest,
            MediaAttachmentPathResult, ToolArtifactReadRequest, ToolArtifactReadResult,
            ToolArtifactStatRequest, ToolArtifactStatResult, ToolArtifactStoreOptionalMethod,
            ToolArtifactWriteRequest, ToolArtifactWriteResult,
        };
        use zc_rt::FakeClock;
        use zc_rt::registry::Registry;

        use super::*;
        use crate::app::types::{PromptAttachmentInput, PromptAttachmentPreviewSource};

        const URI: &str = "zcode-artifact://sess_a/one";
        const LIMIT: Duration = Duration::from_secs(10);

        /// The artifact store and the file system of a row.
        struct RowPorts {
            row: Value,
            events: Events,
            /// Disconnected once the copy that never settles may end.
            gate: Mutex<mpsc::Receiver<()>>,
        }

        /// One character for a byte, as the probe tells bytes.
        fn latin1(bytes: &[u8]) -> String {
            bytes.iter().map(|byte| char::from(*byte)).collect()
        }

        fn bytes_of(text: &str) -> Vec<u8> {
            let byte = |unit: char| u8::try_from(u32::from(unit)).expect("a byte");
            text.chars().map(byte).collect()
        }

        impl RowPorts {
            /// What the row says that `port` answers: a value, or [message, name, code].
            fn answer(&self, port: &str) -> Result<&Value, &Value> {
                let answer = self.row.get(port).expect("a port that may be asked");
                answer.get("error").map_or(Ok(answer), Err)
            }

            fn artifact(&self, port: &str) -> Result<&Value, PortError> {
                self.answer(port).map_err(|failure| PortError::Failed {
                    name: failure[1].as_str().unwrap_or("StoreError").to_string(),
                    message: failure[0].as_str().expect("a message").to_string(),
                })
            }

            fn file(&self, port: &str) -> Result<&Value, FileSystemPortError> {
                self.answer(port).map_err(|failure| {
                    FileSystemPortError::new(FileSystemErrorDetails {
                        code: read(&failure[2]).expect("a code"),
                        path: None,
                        message: failure[0].as_str().expect("a message").to_string(),
                        cause: None,
                    })
                })
            }
        }

        impl ToolArtifactStorePort for RowPorts {
            fn implements(&self, method: ToolArtifactStoreOptionalMethod) -> bool {
                let port = match method {
                    ToolArtifactStoreOptionalMethod::StatToolResultArtifact => "stat",
                    ToolArtifactStoreOptionalMethod::EnsureMediaAttachmentPath => "media",
                    ToolArtifactStoreOptionalMethod::PrimeMediaAttachmentPath => "prime",
                    _ => return false,
                };
                self.row[port] != "absent"
            }

            fn write_tool_result_artifact(
                &self,
                request: &ToolArtifactWriteRequest,
                _: &CancelToken,
            ) -> Result<ToolArtifactWriteResult, PortError> {
                assert_eq!(request.turn_id, None);
                // 1795591047087 in base 36, and the given digits.
                let is_its_id =
                    request.tool_call_id == "prompt-attachment-upload-mwvsjr1r-0000001j";
                self.events.add(json!(["writeToolResultArtifact", {
                    "content": request.content, "contentType": request.content_type,
                    "retention": request.retention, "sessionId": request.session_id,
                    "toolName": request.tool_name, "trace": request.trace,
                    "toolCallId": is_its_id,
                }]));
                if self.row.get("artifact").is_some() {
                    self.artifact("artifact")?;
                }
                Ok(ToolArtifactWriteResult {
                    id: "one".to_string(),
                    uri: URI.to_string(),
                    path: None,
                    bytes: 0,
                    content_type: "text/plain".to_string(),
                    created_at: 0,
                })
            }

            fn read_tool_result_artifact(
                &self,
                request: &ToolArtifactReadRequest,
                _: &CancelToken,
            ) -> Result<ToolArtifactReadResult, PortError> {
                let asked = json!({ "uri": request.uri, "trace": request.trace });
                self.events.add(json!(["readToolResultArtifact", asked]));
                let content = self.artifact("artifact")?.as_str().expect("a content");
                Ok(ToolArtifactReadResult {
                    uri: URI.to_string(),
                    content: content.to_string(),
                    content_type: "text/plain".to_string(),
                    bytes: 0,
                    path: None,
                })
            }

            fn stat_tool_result_artifact(
                &self,
                request: &ToolArtifactStatRequest,
                _: &CancelToken,
            ) -> Result<ToolArtifactStatResult, PortError> {
                let asked = json!({ "uri": request.uri, "trace": request.trace });
                self.events.add(json!(["statToolResultArtifact", asked]));
                let facts = self.artifact("stat")?;
                Ok(ToolArtifactStatResult {
                    uri: URI.to_string(),
                    bytes: facts["bytes"].as_i64().expect("a size"),
                    content_type: facts["contentType"].as_str().expect("a type").to_string(),
                    path: None,
                    mtime_ms: facts["mtimeMs"].as_f64(),
                })
            }

            fn prime_media_attachment_path(
                &self,
                request: &MediaAttachmentPathPrimeRequest,
            ) -> Result<MediaAttachmentPathResult, PortError> {
                self.events.add(json!(["primeMediaAttachmentPath", {
                    "mediaType": request.media_type, "uri": request.uri,
                    "bytes": latin1(&request.bytes),
                }]));
                if self.row["prime"] == "never" {
                    let gate = self.gate.lock().expect("the gate");
                    let _ = gate.recv_timeout(LIMIT);
                }
                if self.row["prime"] == "ready" {
                    let path = "/x".to_string();
                    return Ok(MediaAttachmentPathResult::Ready { path });
                }
                Err(PortError::failed("disk"))
            }

            fn ensure_media_attachment_path(
                &self,
                request: &MediaAttachmentPathEnsureRequest,
            ) -> Result<MediaAttachmentPathResult, PortError> {
                let asked = json!({ "uri": request.uri, "mediaType": request.media_type });
                self.events.add(json!(["ensureMediaAttachmentPath", asked]));
                Ok(read(self.artifact("media")?).expect("a copy"))
            }
        }

        impl FileSystemPort for RowPorts {
            fn stat(
                &self,
                request: &FileSystemStatRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemStatResult, FileSystemPortError> {
                self.events.add(json!(["stat", request]));
                let facts = self.file("file")?;
                Ok(FileSystemStatResult {
                    path: request.path.clone(),
                    kind: read(&facts["kind"]).expect("a kind"),
                    size_bytes: facts["sizeBytes"].as_i64().expect("a size"),
                    mtime_ms: facts["mtimeMs"].as_f64(),
                    revision: None,
                })
            }

            fn read_binary_file(
                &self,
                request: &FileSystemReadBytesRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemReadBytesResult, FileSystemPortError> {
                self.events.add(json!(["readBinaryFile", request]));
                let content = self.file("bytes")?.as_str().expect("a content");
                Ok(FileSystemReadBytesResult {
                    path: request.path.clone(),
                    content: bytes_of(content),
                    bytes_read: 0,
                    size_bytes: 0,
                    revision: None,
                })
            }

            fn create_directory(
                &self,
                _: &FileSystemCreateDirectoryRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemCreateDirectoryResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }

            fn read_text_file(
                &self,
                _: &FileSystemReadTextRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemReadTextResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }

            fn read_text_file_range(
                &self,
                _: &FileSystemReadTextRangeRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemReadTextRangeResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }

            fn write_text_file(
                &self,
                _: &FileSystemWriteTextRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemWriteTextResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }

            fn remove_file(
                &self,
                _: &FileSystemRemoveFileRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemRemoveFileResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }

            fn list_directory(
                &self,
                _: &FileSystemListDirectoryRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemListDirectoryResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }

            fn search_files(
                &self,
                _: &FileSystemSearchFilesRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemSearchFilesResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }

            fn search_text(
                &self,
                _: &FileSystemSearchTextRequest,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<FileSystemSearchTextResult, FileSystemPortError> {
                unreachable!("no attachment asks for it")
            }
        }

        /// The `out` of a row: what the member that it names answers.
        fn ask(app: &ZCodeAppAttachments, row: &Value) -> Result<Value, RuntimeError> {
            let given = &row["input"];
            let text = |key: &str| given[key].as_str().unwrap_or_default();
            let input = PromptAttachmentInput {
                ref_: text("ref").to_string(),
                mime: text("mime").to_string(),
                message_id: read(&given["messageId"]),
                attachment_index: read(&given["attachmentIndex"]),
            };
            Ok(match row["call"].as_str().expect("a member") {
                "readToolResultArtifact" => {
                    let artifact = app.read_tool_result_artifact(text("uri"))?;
                    json!({ "uri": artifact.uri, "content": artifact.content })
                }
                "writePromptAttachment" => {
                    json!({ "ref": app.write_prompt_attachment(&input.mime, &bytes_of(text("bytes")))? })
                }
                "readPromptAttachment" => {
                    let max_bytes = given["maxBytes"].as_i64().expect("a limit");
                    let content = app.read_prompt_attachment(&input, max_bytes)?;
                    json!({ "bytes": latin1(&content.bytes), "mediaType": content.media_type })
                }
                "statPromptAttachment" => {
                    let facts = app.stat_prompt_attachment(&input)?;
                    let mut told =
                        json!({ "totalBytes": facts.total_bytes, "mediaType": facts.media_type });
                    if let Some(mtime_ms) = facts.mtime_ms {
                        told["mtimeMs"] = json!(mtime_ms);
                    }
                    told
                }
                "resolvePromptAttachmentPreviewSource" => {
                    match app.resolve_prompt_attachment_preview_source(&input)? {
                        PromptAttachmentPreviewSource::Chunked => json!({ "kind": "chunked" }),
                        PromptAttachmentPreviewSource::LocalPath { path, media_type } => {
                            json!({ "kind": "local_path", "path": path, "mediaType": media_type })
                        }
                    }
                }
                other => panic!("no member {other}"),
            })
        }

        /// lanes/t23/app_attachments_probe.out: the original's members on 58 rows, what they answer
        /// and what they ask of the ports, in order. The probe ran under node 26.15.0; 24.14.0 is
        /// not measured. The id of an upload is held there by its form, here by the given clock and
        /// digits.
        #[test]
        fn the_attachments_of_the_app_are_those_of_the_original() {
            let record = include_str!("../../../../lanes/t23/app_attachments_probe.out");
            let (mut asked, mut wrong) = (0, Vec::new());
            for line in record.lines() {
                let row: Value = serde_json::from_str(line).expect("a row");
                let events = Events::default();
                let (open_gate, gate) = mpsc::channel();
                let ports = Arc::new(RowPorts {
                    row: row.clone(),
                    events: events.clone(),
                    gate: Mutex::new(gate),
                });
                let app = ZCodeAppAttachments {
                    session_store: Arc::new(GivenStore {
                        keeps_settings: false,
                        keeps_history: false,
                        answer: row["message"].clone(),
                        events: events.clone(),
                    }),
                    session_id: "sess_a".to_string(),
                    artifact_store: ports.clone(),
                    file_system_port: ports,
                    trace_context: read(&json!({ "traceId": "trace_a" })).expect("a trace"),
                    clock: Arc::new(FakeClock::new(1_795_591_047_087)),
                    random: Arc::new(|| 55),
                    threads: Registry::new(),
                };
                let out = match ask(&app, &row) {
                    Ok(value) => json!({ "value": value }),
                    Err(error) => {
                        json!({ "error": [error.name(), error.message(), error.code()] })
                    }
                };
                // The copy that never settles is still at work when the answer is there.
                let at_work = app.threads.live().len();
                let waits = usize::from(row["prime"] == "never");
                drop(open_gate);
                let left = app.threads.shutdown(LIMIT);
                let mut expected = row["out"].clone();
                if let Some(mtime_ms) = expected.pointer_mut("/value/mtimeMs") {
                    *mtime_ms = json!(mtime_ms.as_f64());
                }
                let calls = json!(events.0.lock().expect("the events").0);
                asked += 1;
                if out != expected || calls != row["calls"] || at_work < waits || left != 0 {
                    wrong.push(row["case"].to_string());
                }
            }
            let first = &wrong[..wrong.len().min(5)];
            assert!(wrong.is_empty(), "{} of {asked}: {first:?}", wrong.len());
            assert_eq!(asked, 58);
        }
    }

    /// The loggers of the probe: each is known by its number.
    /// An error line also tells the text of its error, and whether the watched file is there.
    #[derive(Clone, Default)]
    struct Events(Arc<Mutex<(Vec<Value>, usize)>>, Arc<Mutex<Option<String>>>);

    impl Events {
        fn add(&self, event: Value) {
            self.0.lock().expect("the events").0.push(event);
        }

        /// The clock of the probes: 0, 10, 20 and so on, each reading an event.
        fn stepped_clock(&self) -> StartupClock {
            let events = self.clone();
            let readings = Mutex::new(0.0);
            Arc::new(move || {
                events.add(json!(["clock"]));
                let mut now = readings.lock().expect("the clock");
                *now += 10.0;
                *now - 10.0
            })
        }

        /// The next logger, once `event` has told of it.
        fn logger(&self, event: impl FnOnce(usize) -> Value) -> Arc<dyn Logger> {
            let mut events = self.0.lock().expect("the events");
            let number = events.1;
            events.1 += 1;
            events.0.push(event(number));
            let events = self.clone();
            Arc::new(NumberedLogger { number, events })
        }
    }

    impl LoggerFactory for Events {
        fn create_logger(&self, category: &str) -> Arc<dyn Logger> {
            self.logger(|number| json!(["create", category, number]))
        }
        fn with_context(&self, _context: &LogContext) -> Arc<dyn Logger> {
            unreachable!("the opening asks for no logger with a context")
        }
        fn set_level(&self, _level: LogLevel) {}
    }

    struct NumberedLogger {
        number: usize,
        events: Events,
    }

    impl NumberedLogger {
        fn add(&self, level: &str, message: &str, context: Option<&LogContext>) {
            self.events
                .add(json!([level, self.number, message, context]));
        }
    }

    impl Logger for NumberedLogger {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.add("debug", message, context);
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.add("info", message, context);
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.add("warn", message, context);
        }
        fn error(
            &self,
            message: &str,
            error: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            let error = error.map(ToString::to_string);
            let watched = self.events.1.lock().expect("the watched file").clone();
            let is_there = watched.map(|path| Path::new(&path).exists());
            self.events.add(json!([
                "error",
                self.number,
                message,
                context,
                error,
                is_there
            ]));
        }
        fn child(&self, context: &LogContext) -> Arc<dyn Logger> {
            let of = self.number;
            self.events
                .logger(|number| json!(["child", of, context, number]))
        }
    }

    /// A member of a row's options, absent when the row has none.
    fn read<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
        (!value.is_null()).then(|| serde_json::from_value(value.clone()).expect("the type"))
    }

    /// The options of a row of app_opening_probe.out.
    fn opening_options(row: &Value, events: &Events) -> ZCodeAppOptions {
        let given = &row["options"];
        let config = &given["runtimeConfig"];
        let identity: Option<String> = read(&config["memory"]["workspaceIdentity"]);
        ZCodeAppOptions {
            session_id: read(&given["sessionId"]),
            resume: read(&given["resume"]),
            version: read(&given["version"]),
            trace_context: read(&given["traceContext"]),
            runtime_config: (!config.is_null()).then(|| AgentRuntimeConfig {
                working_directory: read(&config["workingDirectory"]),
                memory: identity.map(|identity| MemoryRuntimeConfig {
                    workspace_identity: Some(identity),
                    ..MemoryRuntimeConfig::default()
                }),
                mode: read(&config["mode"]),
                tool_allowlist: read(&config["toolAllowlist"]),
                tool_disallowlist: read(&config["toolDisallowlist"]),
                ..AgentRuntimeConfig::default()
            }),
            model_adapter: (row["adapter"] == true).then(|| Arc::new(adapter(EnvRecord::new()))),
            logger_factory: Some(Arc::new(events.clone())),
            project_config_path: read(&given["projectConfigPath"]),
            skip_user_config: read(&given["skipUserConfig"]),
            user_config_path: read(&given["userConfigPath"]),
            ui_locale: read(&given["uiLocale"]),
            ui_detected_locale: given.get("uiDetectedLocale").map(read),
            ..ZCodeAppOptions::new(
                options(false).provider_registry,
                read(&given["env"]).expect("an environment"),
            )
        }
    }

    /// The form of a generated id: x for each digit of base 16 in a run of nothing else.
    fn shape(id: &str) -> String {
        let runs = id.split_inclusive(['-', '_']).map(|run| {
            let digits = run.trim_end_matches(['-', '_']);
            let is_run = digits.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
            // A run is followed by a dash or by the end.
            if is_run && !run.ends_with('_') {
                run.replace(digits, &"x".repeat(digits.len()))
            } else {
                run.to_string()
            }
        });
        runs.collect()
    }

    /// lanes/t23/app_opening_probe.out: lines 153 to 203 of the original in 28 cases, the locals
    /// they hand on and what they do to the clock and to the loggers, in its order.
    #[test]
    fn the_app_opens_as_in_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_opening_probe.out");
        let cwd = std::env::current_dir().expect("a working directory");
        let above = cwd.parent().expect("a directory above").display();
        let (cwd, above) = (cwd.display().to_string(), above.to_string());
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-opening-{case}"));
            let home = scratch("app-opening-home");
            let line = line
                .replace("SCRATCH", &place)
                .replace("DATAROOT", &format!("{home}/{ZCODE_DATA_ROOT_DIR_NAME}"))
                .replace("CWD", &cwd)
                .replace("ABOVE", &above);
            let mut row: Value = serde_json::from_str(&line).expect("a row");
            for (file, content) in row["files"].as_object().expect("files") {
                std::fs::write(format!("{place}/{file}"), content.to_string()).expect("a file");
            }
            let events = Events::default();
            let opening = open_zcode_app(
                &opening_options(&row, &events),
                &ZCodeAppProcess {
                    env: &read(&row["processEnv"]).unwrap_or_default(),
                    home: &home,
                    intl_locale: Some("en-US"),
                    startup_clock: events.stepped_clock(),
                },
            );
            let switches = get_official_service_switches();
            let seen = events.0.lock().expect("the events").0.clone();
            // A logger tells its number by a line of its own.
            let number = |logger: &Arc<dyn Logger>| {
                logger.debug("who", None);
                let events = events.0.lock().expect("the events");
                events.0.last().expect("the line")[1].clone()
            };
            let ZCodeAppOpening {
                trace_context,
                config_result,
                ..
            } = &opening;
            let sources = &config_result.sources;
            let snapshot = sources.project.workspace_hook_snapshot.as_ref();
            let mut got = json!({
                "appVersion": opening.app_version,
                "sessionId": opening.session_id,
                "traceContext": trace_context,
                "workingDirectory": opening.working_directory,
                "sameFactory": number(&opening.logger_factory.create_logger("who"))
                    == json!(4),
                "logger": number(&opening.logger),
                "modelLogger": number(&opening.model_logger),
                "config": {
                    "locale": config_result.config.ui.locale,
                    "permission": config_result.config.permission,
                    "env": sources.env,
                    "user": [sources.user.path, sources.user.loaded],
                    "project": [sources.project.path, sources.project.loaded],
                    "identity": snapshot.map(|snapshot| &snapshot.workspace_identity),
                },
                "switches": switches,
            });
            got = json!({ "events": seen, "answer": got });
            // The ids the step made itself: their form is the row's, their text is a word there.
            let mut text = got.to_string();
            for (word, id) in [
                ("SESSION", Some(&opening.session_id)),
                ("TRACE", Some(&trace_context.trace_id)),
                ("SPAN", trace_context.span_id.as_ref()),
            ] {
                if let Some(form) = row["shapes"][word].as_str() {
                    let id = id.expect("a generated id");
                    assert_eq!(shape(id), form, "{case}");
                    text = text.replace(id.as_str(), word);
                }
            }
            got = serde_json::from_str(&text).expect("JSON");
            asked += 1;
            for member in ["events", "answer"] {
                let (want, got) = (row[member].take(), &got[member]);
                let keys: Vec<String> = match &want {
                    Value::Array(_) => (0..9).map(|at| at.to_string()).collect(),
                    want => want.as_object().expect("locals").keys().cloned().collect(),
                };
                for key in keys {
                    let at = format!("/{key}");
                    if want.pointer(&at) != got.pointer(&at) {
                        wrong.push(format!("{case}: {member}{at}"));
                    }
                }
                if want.as_array().map(Vec::len) != got.as_array().map(Vec::len) {
                    wrong.push(format!("{case}: the number of the {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 28);
    }

    /// lanes/t23/app_storage_probe.out: lines 208 to 213 of the original in 22 cases. One has no
    /// `options.env`, so the original reads the environment of the process; the port's option is
    /// required, and its host hands that environment in.
    #[test]
    fn the_storage_roots_are_those_of_the_original() {
        let record = include_str!("../../../../lanes/t23/app_storage_probe.out");
        let cwd = std::env::current_dir().expect("a working directory");
        let cwd = cwd.display().to_string();
        let place = scratch("app-storage");
        let home = scratch("app-storage-home");
        let process_env = EnvRecord::new();
        let process = ZCodeAppProcess {
            env: &process_env,
            home: &home,
            intl_locale: Some("en-US"),
            startup_clock: Arc::new(|| 0.0),
        };
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let line = line
                .replace("SCRATCH", &place)
                .replace("DATAROOT", &format!("{home}/{ZCODE_DATA_ROOT_DIR_NAME}"))
                .replace("CWD", &cwd)
                .replace("HOME", &home);
            let row: Value = serde_json::from_str(&line).expect("a row");
            let case = row["case"].as_str().expect("a case");
            let file = format!("{place}/{case}.json");
            let dir: Option<String> = read(&row["dir"]);
            let config = dir.map_or(json!({}), |dir| json!({ "storage": { "dir": dir } }));
            std::fs::write(&file, config.to_string()).expect("a file");
            let env = read(&row["env"]).or_else(|| read(&row["processEnv"]));
            let options = ZCodeAppOptions {
                user_config_path: Some(file),
                ..ZCodeAppOptions::new(options(false).provider_registry, env.expect("a map"))
            };
            let config_result = create_config(&ConfigFactoryOptions {
                user_config_path: options.user_config_path.clone(),
                working_directory: Some(place.clone()),
                env: options.env.clone().into_iter().collect(),
                home: home.clone(),
                ..ConfigFactoryOptions::default()
            });
            let storage = resolve_zcode_app_storage(&options, &process, &config_result);
            asked += 1;
            for (member, got) in [
                ("storageRoot", storage.storage_root),
                ("cliStorageRoot", storage.cli_storage_root),
                ("modelIoDir", storage.model_io_dir),
            ] {
                if row["answer"][member] != got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 22);
    }

    /// lanes/t23/app_plugins_probe.out: lines 214 to 252 of the original in 12 cases, the locals
    /// they hand on and what they tell the clock and the logger, in its order.
    #[test]
    fn the_plugins_of_the_app_are_those_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_plugins_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let line = line.replace("PROJECTDIR", PROJECT_DIR_NAME);
            let mut row: Value = serde_json::from_str(&line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-plugins-{case}"));
            write_files(Path::new(&place), &row["files"]);
            let given = row["options"].to_string().replace("SCRATCH", &place);
            let given: Value = serde_json::from_str(&given).expect("options");
            let given = json!({
                "sessionId": "sess_a",
                "traceContext": { "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a" },
                "env": {},
                "userConfigPath": format!("{place}/user/config.json"),
                "runtimeConfig": { "workingDirectory": format!("{place}/work") },
                "additionalDirectories": given["additionalDirectories"],
            });
            let events = Events::default();
            let mut options = opening_options(&json!({ "options": given }), &events);
            options.additional_directories = read(&given["additionalDirectories"]);
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let told = events.0.lock().expect("the events").0.len();
            let made = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let made = made.expect("the plugins");
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let agents = &made.zcode_subagent_profile_outcome;
            let mut outcome = crate::runtime_subagents::index::tests::members(&agents.resolved);
            outcome["diagnostics"] = json!(agents.diagnostics);
            let plugins = made.plugin_outcome.plugins.iter();
            let features = &made.plugin_runtime_features;
            let mut runtime_features = json!({});
            for (name, value) in [
                ("nodeRepl", json!(features.node_repl)),
                ("browserUse", json!(features.browser_use)),
                ("computerUse", json!(features.computer_use)),
                (
                    "browserDocumentationRoot",
                    json!(features.browser_documentation_root),
                ),
            ] {
                if !value.is_null() {
                    runtime_features[name] = value;
                }
            }
            let got = json!({
                "opening": told,
                "events": seen,
                "zcodeSubagentProfileOutcome": outcome,
                "pluginOutcome": plugins.map(|it| json!([it.id, it.enabled])).collect::<Vec<_>>(),
                "bundledSkillRoots": made.bundled_skill_roots,
                "pluginRuntimeFeatures": runtime_features,
                "builtInMcpServers": made.built_in_mcp_servers,
                "subagentProfiles": made.subagent_profiles,
            });
            let got: Value =
                serde_json::from_str(&got.to_string().replace(&place, "SCRATCH")).expect("JSON");
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                let want = match member.as_str() {
                    "opening" | "events" => row[member].take(),
                    local => row["answer"][local].take(),
                };
                if want != *got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 12);
    }

    /// A session store that a host hands in: it answers for the project's mode alone.
    struct GivenStore {
        /// Whether it has the methods of a store of local settings.
        keeps_settings: bool,
        /// Whether it has both methods of a store of the input history.
        keeps_history: bool,
        /// A mode, null, "PROMISE" or "THROWS".
        answer: Value,
        events: Events,
    }

    fn unasked<T>() -> Result<T, PortError> {
        Err(PortError::failed("this range asks no store for it"))
    }

    impl LocalSettingStorePort for GivenStore {
        fn get_project_permission_mode(
            &self,
            project_id: &ProjectId,
        ) -> Result<Option<CollaborationMode>, PortError> {
            self.events
                .add(json!(["store", "getProjectPermissionMode", project_id]));
            match self.answer.as_str() {
                Some("THROWS") => Err(PortError::failed("the mode cannot be read")),
                // The original counts a promise as no answer. The method here cannot give one.
                Some("PROMISE") => Ok(None),
                _ => Ok(read(&self.answer)),
            }
        }
        fn save_project_permission_mode(
            &self,
            _: CollaborationMode,
            _: &ProjectId,
        ) -> Result<CollaborationMode, PortError> {
            unasked()
        }
    }

    impl InputHistoryStorePort for GivenStore {
        fn record_input_history(
            &self,
            _: RecordInputHistoryInput,
        ) -> Result<Option<InputHistoryEntry>, PortError> {
            unasked()
        }
        fn recall_previous_input_history(
            &self,
            _: RecallPreviousInputHistoryInput,
        ) -> Result<Option<InputHistoryEntry>, PortError> {
            unasked()
        }
    }

    impl SessionStorePort for GivenStore {
        fn local_setting_store(self: Arc<Self>) -> Option<Arc<dyn LocalSettingStorePort>> {
            self.keeps_settings.then_some(self as _)
        }
        fn input_history_store(self: Arc<Self>) -> Option<Arc<dyn InputHistoryStorePort>> {
            self.keeps_history.then_some(self as _)
        }
        fn create_session(&self, _: &CreateSessionInput) -> Result<SessionInfo, PortError> {
            unasked()
        }
        fn update_session(&self, _: &UpdateSessionInput) -> Result<SessionInfo, PortError> {
            unasked()
        }
        fn get_session(&self, _: &SessionId) -> Result<Option<SessionInfo>, PortError> {
            unasked()
        }
        fn list_sessions(&self, _: &ListSessionsInput) -> Result<Vec<SessionInfo>, PortError> {
            unasked()
        }
        fn save_message(&self, _: &MessageInfo, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unasked()
        }
        fn remove_message(&self, _: &SessionId, _: &MessageId) -> Result<(), PortError> {
            unasked()
        }
        fn save_part(&self, _: &MessagePart, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unasked()
        }
        fn remove_part(&self, _: &SessionId, _: &MessageId, _: &PartId) -> Result<(), PortError> {
            unasked()
        }
        /// `answer` is null, { error: [message] } or the parts, [type, mime or text, url,
        /// artifactUri], of which a fourth member of null is metadata without an address.
        fn message_with_parts(
            &self,
            session: &SessionId,
            message: &MessageId,
        ) -> Result<Option<MessageWithParts>, PortError> {
            let asked = json!({ "sessionID": session, "messageID": message });
            self.events.add(json!(["messageWithParts", asked]));
            if let Some(failure) = self.answer.get("error") {
                return Err(PortError::Failed {
                    name: "StoreError".to_string(),
                    message: failure[0].as_str().expect("a message").to_string(),
                });
            }
            let Some(parts) = self.answer.as_array() else {
                return Ok(None);
            };
            let parts = parts.iter().map(|part| {
                let mut told = json!({ "id": "part", "type": part[0] });
                told["sessionID"] = json!(session);
                told["messageID"] = json!(message);
                if part[0] == "text" {
                    told["text"] = part[1].clone();
                    return told;
                }
                told["mime"] = part[1].clone();
                told["url"] = part[2].clone();
                match part.get(3) {
                    Some(Value::Null) => told["metadata"] = json!({}),
                    Some(uri) => told["metadata"] = json!({ "artifactUri": uri }),
                    None => {}
                }
                told
            });
            let info = json!({
                "id": message, "sessionID": session, "role": "user", "time": { "created": 5 },
                "agent": "build",
            });
            let told = json!({ "info": info, "parts": parts.collect::<Vec<_>>() });
            Ok(Some(serde_json::from_value(told).expect("a message")))
        }
        fn messages(&self, _: &SessionId) -> Result<Vec<MessageWithParts>, PortError> {
            unasked()
        }
        fn read_todos(&self, _: &SessionId) -> Result<Vec<TodoItem>, PortError> {
            unasked()
        }
        fn update_todos(&self, _: &SessionId, _: &[TodoItem]) -> Result<(), PortError> {
            unasked()
        }
        fn read_target(&self, _: &SessionId) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn set_target(&self, _: &SetTargetInput) -> Result<SessionGoal, PortError> {
            unasked()
        }
        fn create_target(&self, _: &CreateTargetInput) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn update_target_status(
            &self,
            _: &SessionId,
            _: GoalStatus,
        ) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn account_target_usage(
            &self,
            _: &AccountTargetUsageInput,
        ) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn update_target_summary_title(
            &self,
            _: &SessionId,
            _: &str,
            _: &str,
        ) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn clear_target(&self, _: &SessionId) -> Result<bool, PortError> {
            unasked()
        }
        fn get_project_permission(
            &self,
            _: &ProjectId,
        ) -> Result<Option<PermissionRuleset>, PortError> {
            unasked()
        }
        fn save_project_permission(
            &self,
            _: &ProjectId,
            _: &PermissionRuleset,
        ) -> Result<PermissionRuleset, PortError> {
            unasked()
        }
        fn set_revert(
            &self,
            _: &SessionId,
            _: &SessionRevert,
            _: Option<&RevertSummary>,
        ) -> Result<(), PortError> {
            unasked()
        }
        fn clear_revert(&self, _: &SessionId) -> Result<(), PortError> {
            unasked()
        }
    }

    /// The members of the runtime configuration that app_session_store_probe.out holds.
    fn told_runtime_config(config: &AgentRuntimeConfig) -> Value {
        let memory = config.memory.as_ref().expect("the memory");
        let mut told_memory = json!({
            "cliStorageRoot": memory.cli_storage_root,
            "enabled": memory.enabled,
            "storageRoot": memory.storage_root,
            "use": memory.use_,
        });
        if let Some(identity) = &memory.workspace_identity {
            told_memory["workspaceIdentity"] = json!(identity);
        }
        let subagents = config.subagents.as_ref().expect("the subagents");
        let profiles = subagents.profiles.iter().flatten();
        json!({
            "mode": config.mode,
            "workingDirectory": config.working_directory,
            "additionalDirectories": config.additional_directories,
            "mcpServers": config.mcp.as_ref().and_then(|mcp| mcp.servers.clone()),
            "memory": told_memory,
            "hooks": config.hooks.as_ref().map(|hooks| json!({
                "enabled": hooks.enabled,
                "events": hooks.events,
            })),
            "subagents": {
                "outputRootDir": subagents.output_root_dir,
                "builtInModelSelectionOverrides": subagents.built_in_model_selection_overrides,
                "profiles": profiles.map(|profile| &profile.name).collect::<Vec<_>>(),
            },
        })
    }

    /// lanes/t23/app_session_store_probe.out: lines 253 to 278 of the original in 19 cases, with
    /// a store of its own, with stores handed in, and what each tells the clock and the logger.
    #[test]
    fn the_session_of_the_app_is_that_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_session_store_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let line = line.replace("PROJECTDIR", PROJECT_DIR_NAME);
            let row: Value = serde_json::from_str(&line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-session-{case}"));
            write_files(Path::new(&place), &row["files"]);
            for saved in row["saved"].as_array().expect("the saved modes") {
                let before = SqliteSessionStore::open(
                    &SqliteSessionStoreOptions {
                        db_path: Some(format!("{place}/db/s.sqlite")),
                        ..SqliteSessionStoreOptions::default()
                    },
                    None,
                )
                .expect("the store opens");
                let mode = read(&saved[1]).expect("a mode");
                let project = project_id_from_directory(saved[0].as_str().expect("a project"));
                let kept = before.save_project_permission_mode(mode, &project);
                kept.expect("the mode is saved");
                before.close().expect("the store closes");
            }
            let given = row["options"].to_string().replace("SCRATCH", &place);
            let given: Value = serde_json::from_str(&given).expect("options");
            let mut runtime_config = given["runtimeConfig"].clone();
            if runtime_config.is_null() {
                runtime_config = json!({});
            }
            runtime_config["workingDirectory"] = json!("/w/Project One");
            let events = Events::default();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": runtime_config,
                }}),
                &events,
            );
            options.additional_directories = read(&given["additionalDirectories"]);
            options.session_store = row["store"]["has"].as_array().map(|has| {
                Arc::new(GivenStore {
                    keeps_settings: has.len() == 2,
                    keeps_history: false,
                    answer: row["store"]["answer"].clone(),
                    events: events.clone(),
                }) as _
            });
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let plugins = plugins.expect("the plugins");
            let told = events.0.lock().expect("the events").0.len();
            let made = open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let seen = seen.into_iter().map(|event| match event[0].as_str() {
                Some("clock" | "store") => event,
                _ => json!([event[0], event[2], event[3]["stage"], event[3]["phase"]]),
            });
            let seen = Value::Array(seen.collect());
            let got = match made {
                Err(error) if options.session_store.is_some() => {
                    // The error of a port prints its name before its message.
                    let error = error.to_string();
                    json!({ "events": seen, "error": error.split_once(": ") })
                }
                Err(_) => json!({ "events": seen, "error": "rejects" }),
                Ok(made) => {
                    let store = Arc::as_ptr(&made.session_store).cast::<()>();
                    let is_given = |given: &Arc<_>| Arc::ptr_eq(given, &made.session_store);
                    let settings = made.local_setting_store.as_ref().map(|settings| {
                        let same = Arc::as_ptr(settings).cast::<()>() == store;
                        if same { "the session store" } else { "another" }
                    });
                    json!({ "events": seen, "answer": {
                        "ownsSessionStore": made.owns_session_store,
                        "sessionStore": match &options.session_store {
                            Some(given) if is_given(given) => "given",
                            Some(_) => "another",
                            None => "opened",
                        },
                        "localSettingStore": settings,
                        "projectID": made.project_id,
                        "persistedMode": made.persisted_mode,
                        "configuredMcpServers": made.configured_mcp_servers,
                        "untrustedProjectMcpServers": made.untrusted_project_mcp_servers,
                        "runtimeConfig": told_runtime_config(&made.runtime_config),
                    }})
                }
            };
            let got = got.to_string().replace(&place, "SCRATCH");
            let got: Value = serde_json::from_str(&got).expect("JSON");
            asked += 1;
            for member in ["events", "error"] {
                if row[member] != got[member] {
                    wrong.push(format!("{case}: {member}"));
                }
            }
            for (member, want) in row["answer"].as_object().into_iter().flatten() {
                if *want != got["answer"][member] {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 19);
    }

    /// A model adapter that nothing asks.
    /// The browser control port of app_broker_probe.mjs: it knows one browser.
    struct OneBrowser;

    impl BrowserControlPort for OneBrowser {
        fn list(
            &self,
            _: &BrowserControlListInput,
            _: &CancelToken,
        ) -> Result<Vec<BrowserBackendDescriptor>, PortError> {
            let browser = json!([{
                "id": "iab-1", "generation": 7, "type": "iab", "name": "Browser",
                "capabilities": { "browser": [], "tab": [] },
            }]);
            Ok(serde_json::from_value(browser).expect("a browser"))
        }
        fn execute(
            &self,
            _: &BrowserControlExecuteInput,
            _: &CancelToken,
        ) -> Result<BrowserCommandResult, PortError> {
            unasked()
        }
    }

    /// What a broker answers to the list request of the probe.
    fn list_browsers(broker: &NodeReplBrowserBroker) -> String {
        let mut socket = UnixStream::connect(&broker.socket_path).expect("a connection");
        let request = json!({
            "id": "3f0c2a52-8a63-4d0e-9b55-0c6a6a1f7d11", "op": "list", "runtimeScope": "main",
            "sessionId": "s-1", "token": broker.token,
        });
        writeln!(socket, "{request}").expect("the request is sent");
        let mut answer = String::new();
        let read = socket.read_to_string(&mut answer);
        read.expect("the answer");
        answer
    }

    /// Both sets of servers in the form of the record, with its placeholders.
    fn told_servers(
        session: &ZCodeAppSession,
        broker: Option<&NodeReplBrowserBroker>,
        place: &str,
    ) -> Value {
        let mcp = session.runtime_config.mcp.as_ref().expect("the servers");
        let servers =
            json!({ "configured": session.configured_mcp_servers, "runtime": mcp.servers });
        let mut text = servers.to_string().replace(place, "SCRATCH");
        if let Some(broker) = broker {
            text = text.replace(&broker.socket_path, "SOCKET");
            text = text.replace(&broker.token, "TOKEN");
        }
        serde_json::from_str(&text).expect("JSON")
    }

    /// lanes/t23/app_broker_probe.out: lines 279 to 303 and the failure path of the original in 20
    /// cases, recorded under node v26.15.0 (24.14.0 is not measured).
    #[test]
    fn the_browser_broker_of_the_app_is_that_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_broker_probe.out");
        // The address of a socket holds 107 bytes: the scratch directory goes by a short name.
        let directory = File::open(scratch("app-broker-sockets")).expect("the directory");
        let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-broker-{case}"));
            write_files(Path::new(&place), &row["files"]);
            let events = Events::default();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": { "workingDirectory": "/w/Project One" },
                }}),
                &events,
            );
            if let Some(servers) = row["options"]["runtimeConfig"]["mcp"].get("servers") {
                let config = options.runtime_config.as_mut().expect("the configuration");
                config.mcp = Some(AgentRuntimeMcpConfig {
                    servers: read(servers),
                    ..AgentRuntimeMcpConfig::default()
                });
            }
            options.session_store = Some(Arc::new(GivenStore {
                keeps_settings: false,
                keeps_history: false,
                answer: Value::Null,
                events: events.clone(),
            }));
            let port: Arc<dyn BrowserControlPort> = Arc::new(OneBrowser);
            options.browser_control_port = (row["port"] == true).then(|| port.clone());
            options.node_repl_browser_broker = (row["given"] == true).then(|| {
                let input = CreateNodeReplBrowserBrokerInput {
                    browser_control_port: port.clone(),
                    logger: Events::default().create_logger("given"),
                    platform: None,
                };
                Arc::new(create_node_repl_browser_broker_in(input, &sockets))
            });
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let plugins = plugins.expect("the plugins");
            let session = open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
            let mut session = session.expect("the session");
            let before = told_servers(&session, None, &place);
            let told = events.0.lock().expect("the events").0.len();
            let made =
                connect_browser_broker(&options, &opening, &plugins, &mut session, |input| {
                    let directory = match row["temporary"].as_str() {
                        Some("missing") => format!("{sockets}/none"),
                        Some("a file") => "/proc/self/exe".to_string(),
                        Some("taken") => {
                            let path = format!("{sockets}/taken.sock");
                            std::fs::write(&path, "").expect("the file is written");
                            return create_node_repl_browser_broker_at(input, path);
                        }
                        _ => sockets.clone(),
                    };
                    create_node_repl_browser_broker_in(input, &directory)
                })
                .expect("the range");
            let used = made.node_repl_browser_broker.as_deref();
            let owned = made.owned_node_repl_browser_broker.as_deref();
            let is_same = |other: &NodeReplBrowserBroker| used.is_some_and(|it| ptr::eq(it, other));
            let given = options.node_repl_browser_broker.as_deref();
            let mcp = session.runtime_config.mcp.as_ref().expect("the servers");
            let runtime_members = [
                ("enabled", mcp.enabled.is_some()),
                ("servers", mcp.servers.is_some()),
                (
                    "trustedOfficialCuaServerNames",
                    mcp.trusted_official_cua_server_names.is_some(),
                ),
            ];
            let mut after = told_servers(&session, used, &place);
            after["runtimeMembers"] = json!(
                runtime_members
                    .iter()
                    .filter_map(|(name, is_there)| is_there.then_some(name))
                    .collect::<Vec<_>>()
            );
            let mut got = json!({
                "browserUse": plugins.plugin_runtime_features.browser_use,
                "before": before,
                "after": after,
                "broker": match (given, owned) {
                    (Some(given), None) if is_same(given) => json!("given"),
                    (_, Some(owned)) if is_same(owned) => json!("owned"),
                    (_, None) if used.is_none() => Value::Null,
                    _ => json!("another"),
                },
            });
            if case == "owned" {
                got["exchange"] = json!(list_browsers(owned.expect("a broker")));
            }
            if row["fails"] == true {
                let path = owned.map(|owned| owned.socket_path.clone());
                *events.1.lock().expect("the watched file") = path.clone();
                let error = std::io::Error::other("the start fails here");
                fail_zcode_app_startup(&opening, &made, None, &error);
                got["closed"] = json!({
                    "givenCloses": given.map(|given| {
                        usize::from(!Path::new(&given.socket_path).exists())
                    }),
                    "socketAtTheLog": events.0.lock().expect("the events").0.last().expect("one")[5],
                    "socketAfter": path.map(|path| Path::new(&path).exists()),
                    "unhandled": [],
                });
            }
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let seen = seen.into_iter().map(|event| {
                if event[0] == "clock" {
                    return event;
                }
                let mut error = event[4].as_str().map(str::to_string);
                if let (Some(text), Some(used)) = (&mut error, used) {
                    *text = text.replace(&used.socket_path, "SOCKET");
                }
                json!([event[0], event[2], error, event[3]])
            });
            got["events"] = Value::Array(seen.collect());
            let mut want = row.clone();
            if case == "fails-with-an-owned-broker-that-cannot-listen" {
                // The port binds before the range ends, the original on a later turn of its loop.
                let events = want["events"].as_array_mut().expect("the events");
                events.rotate_right(1);
            }
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                if want[member] != *got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 20);
    }

    /// lanes/t23/app_runtime_config_probe.out: lines 304 to 312 of the original in 14 cases,
    /// recorded under node v26.15.0 (24.14.0 is not measured).
    #[test]
    fn the_runtime_configuration_of_the_app_is_told_as_in_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_runtime_config_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-runtime-config-{case}"));
            write_files(Path::new(&place), &row["files"]);
            let events = Events::default();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": { "workingDirectory": "/w/Project One" },
                }}),
                &events,
            );
            let given = &row["options"]["runtimeConfig"];
            let config = options.runtime_config.as_mut().expect("the configuration");
            config.mode = read(&given["mode"]);
            config.model_selection = read(&given["modelSelection"]);
            config.mcp = given.get("mcp").map(|mcp| AgentRuntimeMcpConfig {
                servers: read(&mcp["servers"]),
                ..AgentRuntimeMcpConfig::default()
            });
            config.memory = given.get("memory").map(|memory| MemoryRuntimeConfig {
                enabled: read(&memory["enabled"]),
                extraction_enabled: read(&memory["extractionEnabled"]),
                use_: read(&memory["use"]),
                workspace_identity: read(&memory["workspaceIdentity"]),
                ..MemoryRuntimeConfig::default()
            });
            config.mid_conversation_system =
                given
                    .get("midConversationSystem")
                    .map(|config| MidConversationSystemConfig {
                        mode: read(&config["mode"]),
                    });
            options.session_store = Some(Arc::new(GivenStore {
                keeps_settings: false,
                keeps_history: false,
                answer: Value::Null,
                events: events.clone(),
            }));
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let plugins = plugins.expect("the plugins");
            let session = open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
            let mut session = session.expect("the session");
            let had = session.runtime_config.plugin_reference_catalog.is_some();
            let told = events.0.lock().expect("the events").0.len();
            let catalog = complete_zcode_app_runtime_config(&opening, &plugins, &mut session);
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let seen = seen.into_iter().map(|event| match event[0].as_str() {
                Some("clock") => event,
                _ => json!([event[0], event[2], event[3]]),
            });
            let got = json!({
                "had": had,
                "same": session.runtime_config.plugin_reference_catalog.as_ref() == Some(&catalog),
                "catalog": catalog,
                "events": seen.collect::<Vec<_>>(),
            });
            let got: Value = serde_json::from_str(&got.to_string().replace(&place, "SCRATCH"))
                .expect("the answer is JSON");
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                if row[member] != *got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 14);
    }

    /// Whether two ports are one object.
    fn is_one<A: ?Sized, B: ?Sized>(one: &Arc<A>, other: &Arc<B>) -> bool {
        Arc::as_ptr(one).cast::<()>() == Arc::as_ptr(other).cast::<()>()
    }

    /// Where a port of the app comes from, in the words of app_ports_probe.mjs.
    fn origin<T: ?Sized>(
        port: &Arc<T>,
        given: Option<&Arc<T>>,
        member: &str,
        builder: &str,
    ) -> String {
        match given {
            Some(given) if is_one(port, given) => format!("given {member}"),
            _ => format!("built {builder}"),
        }
    }

    /// The arguments of the builders in the names and the order of the original, but for the three
    /// that the port's adapters do not take.
    fn told_arguments(arguments: &ZCodeAppPortArguments, execution_port: &Value) -> Value {
        let known = |value: &Option<String>| match value {
            Some(value) => json!(value),
            None => json!("undefined"),
        };
        let sorted = |set: &std::collections::HashSet<String>| json!(BTreeSet::from_iter(set));
        let permission = &arguments.permission;
        let artifacts = &arguments.artifact_store;
        let network = arguments.execution.network.as_ref().expect("a network");
        let web = &arguments.http_client;
        json!({
            "PermissionService": {
                "allowedTools": sorted(&permission.allowed_tools),
                "autoApproveHighRisk": permission.auto_approve_high_risk,
                "disallowedTools": sorted(&permission.disallowed_tools),
                "allowMediumRiskInAutoMode": permission.allow_medium_risk_in_auto_mode,
            },
            "createNodeToolArtifactStore": {
                "imageCacheRootDir": artifacts.image_cache_root_dir,
                "pdfCacheRootDir": artifacts.pdf_cache_root_dir,
                "rootDir": artifacts.root_dir,
                "videoCacheRootDir": artifacts.video_cache_root_dir,
            },
            "createJimpImageProcessorAdapter": "undefined",
            "createNodeSessionMailboxAdapter": {
                "rootDir": arguments.session_mailbox.as_ref().map(|mailbox| &mailbox.root_dir),
            },
            "createMcpAdapter": {
                "clientVersion": arguments.mcp.client_version,
                "env": arguments.mcp.env,
                "workingDirectory": arguments.mcp.working_directory,
            },
            "createNodeExecutionAdapter": {
                "network": {
                    "httpProxy": known(&network.http_proxy),
                    "noProxy": known(&network.no_proxy),
                    "caCertFile": known(&network.ca_cert_file),
                },
                "outputRootDir": arguments.execution.output_root_dir,
                "bashOutputTempDir": arguments.execution.bash_output_temp_dir,
                "processEnv": arguments.execution.process_env,
            },
            "createPopplerPdfDocumentAdapter": { "executionPort": execution_port },
            "createNodeFileSystemAdapter": "undefined",
            "createNodeWebFetchHttpClientAdapter": {
                "env": web.env,
                "timeoutMs": web.timeout_ms,
                "proxyUrl": known(&web.proxy_url),
                "noProxy": known(&web.no_proxy),
                "caCertFile": known(&web.ca_cert_file),
            },
        })
    }

    /// What the MCP factory of a row was called with, and the port it made.
    type FactoryCall = (Value, Arc<dyn McpPort>);

    /// The ports that a row of app_ports_probe.out hands in, real ones, put into the options. The
    /// answer is what the factory of the row was called with and the ports it made.
    fn hand_in_ports(
        options: &mut ZCodeAppOptions,
        given: &Value,
        events: &Events,
    ) -> Arc<Mutex<Vec<FactoryCall>>> {
        let factory: Arc<Mutex<Vec<FactoryCall>>> = Arc::default();
        for member in given.as_array().expect("the given members") {
            match member.as_str().expect("a member") {
                "inputHistoryStore" => {
                    options.input_history_store = Some(Arc::new(GivenStore {
                        keeps_settings: false,
                        keeps_history: true,
                        answer: Value::Null,
                        events: events.clone(),
                    }));
                }
                "artifactStore" => {
                    let nowhere = NodeToolArtifactStoreOptions {
                        image_cache_root_dir: "/nowhere".to_string(),
                        pdf_cache_root_dir: None,
                        root_dir: "/nowhere".to_string(),
                        video_cache_root_dir: "/nowhere".to_string(),
                    };
                    let store = create_node_tool_artifact_store(&nowhere);
                    options.artifact_store = Some(Arc::new(store));
                }
                "imageProcessorPort" => {
                    let port = create_jimp_image_processor_adapter();
                    options.image_processor_port = Some(Arc::new(port));
                }
                "sessionMailboxPort" => {
                    let root_dir = "/nowhere".to_string();
                    let mailbox = NodeSessionMailboxOptions { root_dir };
                    let port = create_node_session_mailbox_adapter(mailbox);
                    options.session_mailbox_port = Some(Arc::new(port));
                }
                "mcpPort" => {
                    let port = create_mcp_adapter(CreateMcpAdapterOptions::default());
                    options.mcp_port = Some(port);
                }
                "mcpPortFactory" => {
                    let calls = factory.clone();
                    options.mcp_port_factory = Some(Arc::new(move |directory| {
                        let port: Arc<dyn McpPort> =
                            create_mcp_adapter(CreateMcpAdapterOptions::default());
                        let input = json!({ "workingDirectory": directory });
                        let mut calls = calls.lock().expect("the calls");
                        calls.push((input, port.clone()));
                        port
                    }));
                }
                "executionPort" => {
                    let port =
                        create_node_execution_adapter(NodeExecutionAdapterOptions::default());
                    options.execution_port = Some(port);
                }
                "pdfDocumentPort" => {
                    let pdf = PopplerPdfDocumentAdapterOptions {
                        execution_port: create_node_execution_adapter(
                            NodeExecutionAdapterOptions::default(),
                        ),
                        temp_root: None,
                    };
                    let port = create_poppler_pdf_document_adapter(pdf);
                    options.pdf_document_port = Some(Arc::new(port));
                }
                "fileSystemPort" => {
                    let port =
                        create_node_file_system_adapter(NodeFileSystemAdapterOptions::default());
                    options.file_system_port = Some(Arc::new(port));
                }
                "httpClientPort" => {
                    let web = NodeHttpClientAdapterOptions::default();
                    options.http_client_port = Some(create_node_web_fetch_http_client_adapter(web));
                }
                other => panic!("a member of an unknown name: {other}"),
            }
        }
        factory
    }

    /// The origin of each port, by the names of the original's locals.
    fn told_ports(
        ports: &ZCodeAppPorts,
        options: &ZCodeAppOptions,
        session: &ZCodeAppSession,
        made: &[FactoryCall],
    ) -> Value {
        let history = ports.input_history_store.as_ref();
        let history = history.map(|store| match &options.input_history_store {
            Some(given) if is_one(store, given) => "given inputHistoryStore",
            _ if is_one(store, &session.session_store) => "the session store",
            _ => "another",
        });
        let mailbox = ports.session_mailbox_port.as_ref().map(|port| {
            let given = options.session_mailbox_port.as_ref();
            let builder = "createNodeSessionMailboxAdapter";
            origin(port, given, "sessionMailboxPort", builder)
        });
        let mcp = ports.mcp_port.as_ref().map(|port| {
            if made.iter().any(|(_, made)| is_one(port, made)) {
                return "the factory's".to_string();
            }
            origin(
                port,
                options.mcp_port.as_ref(),
                "mcpPort",
                "createMcpAdapter",
            )
        });
        json!({
            "permissionService": "built PermissionService",
            "inputHistoryStore": history.unwrap_or("none"),
            "artifactStore": origin(
                &ports.artifact_store, options.artifact_store.as_ref(),
                "artifactStore", "createNodeToolArtifactStore",
            ),
            "imageProcessorPort": origin(
                &ports.image_processor_port, options.image_processor_port.as_ref(),
                "imageProcessorPort", "createJimpImageProcessorAdapter",
            ),
            "sessionMailboxPort": mailbox.unwrap_or("none".to_string()),
            "mcpPort": mcp.unwrap_or("none".to_string()),
            "executionPort": origin(
                &ports.execution_port, options.execution_port.as_ref(),
                "executionPort", "createNodeExecutionAdapter",
            ),
            "pdfDocumentPort": origin(
                &ports.pdf_document_port, options.pdf_document_port.as_ref(),
                "pdfDocumentPort", "createPopplerPdfDocumentAdapter",
            ),
            "fileSystemPort": origin(
                &ports.file_system_port, options.file_system_port.as_ref(),
                "fileSystemPort", "createNodeFileSystemAdapter",
            ),
            "httpClientPort": origin(
                &ports.http_client_port, options.http_client_port.as_ref(),
                "httpClientPort", "createNodeWebFetchHttpClientAdapter",
            ),
        })
    }

    /// lanes/t23/app_ports_probe.out: lines 359 to 447 of the original in 27 cases, recorded under
    /// node v26.15.0 (24.14.0, which the original pins, is not measured).
    #[test]
    fn the_ports_of_the_app_are_those_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_ports_probe.out");
        let original_root = format!("HOME/{ORIGINAL_DATA_ROOT_DIR_NAME}/");
        let own_root = format!("HOME/{ZCODE_DATA_ROOT_DIR_NAME}/");
        // A relative root of the mailbox starts at the directory of the process, which was
        // SCRATCH for the original.
        let here = std::env::current_dir().expect("a directory");
        let here = here.to_string_lossy().into_owned();
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let line = line.replace(&original_root, &own_root);
            let mut row: Value = serde_json::from_str(&line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-ports-{case}"));
            write_files(Path::new(&place), &row["files"]);
            let events = Events::default();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": row["env"],
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": { "workingDirectory": "/w/Project One" },
                }}),
                &events,
            );
            options.session_store = row["store"].as_array().map(|methods| {
                Arc::new(GivenStore {
                    keeps_settings: false,
                    keeps_history: methods.len() == 2,
                    answer: Value::Null,
                    events: events.clone(),
                }) as _
            });
            let factory = hand_in_ports(&mut options, &row["given"], &events);
            let host = plugins_host(&place);
            let process_env: EnvRecord = read(&row["tmp"]).expect("the variables");
            let process = ZCodeAppProcess {
                env: &process_env,
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let plugins = plugins.expect("the plugins");
            let session = open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
            let mut session = session.expect("the session");
            complete_zcode_app_runtime_config(&opening, &plugins, &mut session);
            let heard = events.0.lock().expect("the events").0.len();
            let ports = build_zcode_app_ports(&options, &process, &opening, &storage, &session);
            let seen = events.0.lock().expect("the events").0[heard..].to_vec();
            let seen = seen.into_iter().map(|event| match event[0].as_str() {
                Some("clock") => event,
                _ => json!([event[0], event[2], event[3]]),
            });
            let made = factory.lock().expect("the calls");
            let told = told_ports(&ports, &options, &session, &made);
            let arguments = zcode_app_port_arguments(&options, &process, &opening, &storage);
            let arguments = told_arguments(&arguments, &told["executionPort"]);
            let mut built = Vec::new();
            for (local, _) in row["ports"].as_object().expect("the ports") {
                let origin = told[local].as_str().expect("an origin");
                if let Some(builder) = origin.strip_prefix("built ") {
                    built.push(json!([builder, arguments[builder]]));
                }
            }
            let got = json!({
                "ports": told,
                "owns": {
                    "ownsMcpPort": ports.owns_mcp_port,
                    "ownsExecutionPort": ports.owns_execution_port,
                },
                "built": built,
                "factory": made.iter().map(|(input, _)| input).collect::<Vec<_>>(),
                "events": seen.collect::<Vec<_>>(),
            });
            let got = got.to_string().replace(&host.home, "HOME");
            let got = got.replace(&place, "SCRATCH").replace(&here, "SCRATCH");
            let got: Value = serde_json::from_str(&got).expect("the answer is JSON");
            // What the port's adapters do not take, by the header of the function; and a set has no
            // order here.
            for call in row["built"].as_array_mut().expect("the calls") {
                let lost: &[&str] = match call[0].as_str().expect("a builder") {
                    "createMcpAdapter" => &["logger", "network"],
                    "createNodeExecutionAdapter" => &["onToolExecResource"],
                    _ => &[],
                };
                for member in lost {
                    let input = call[1].as_object_mut().expect("an argument");
                    input.remove(*member).expect("the member stands in the row");
                }
                for list in ["allowedTools", "disallowedTools"] {
                    if let Some(tools) = call[1].get_mut(list).and_then(Value::as_array_mut) {
                        tools.sort_by_key(|tool| tool.to_string());
                    }
                }
            }
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                if row[member] != *got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 27);
    }

    /// The hard limit of a case of the workspace's hooks.
    const HOOKS_LIMIT: Duration = Duration::from_secs(30);

    /// Runs `work` on a thread of its own; fails when it has no answer in time.
    fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || sender.send(work()));
        receiver.recv_timeout(HOOKS_LIMIT).expect("an end in time")
    }

    /// Tells the runtime's events among the lines of the loggers.
    struct EventsOfTheRuntime {
        events: Events,
        requests: Arc<Mutex<Vec<WorkspaceHookReviewRequestPayload>>>,
    }

    impl SessionEventSink for EventsOfTheRuntime {
        fn on_session_event(&self, event: &SessionEvent) {
            let event = json!(event);
            if let Some(request) = event["payload"].get("request") {
                let request = read(request).expect("a request");
                self.requests.lock().expect("the requests").push(request);
            }
            let names = ["type", "sessionId", "turnId", "traceId", "payload"];
            let told = names.iter().filter_map(|name| {
                let member = event.get(*name).filter(|member| !member.is_null());
                member.map(|member| (name.to_string(), member.clone()))
            });
            let told: Map<String, Value> = told.collect();
            self.events.add(json!({ "append": told }));
        }
    }

    /// The app of a row up to its eighth step, and a runtime for it.
    struct HookedApp {
        place: String,
        events: Events,
        requests: Arc<Mutex<Vec<WorkspaceHookReviewRequestPayload>>>,
        options: ZCodeAppOptions,
        opening: ZCodeAppOpening,
        hooks: Result<ZCodeAppWorkspaceHooks, ZCodeAppError>,
        life: CancelToken,
        /// How many events stood there before the step.
        told: usize,
    }

    impl HookedApp {
        fn new(row: &Value, name: &str) -> Self {
            let place = scratch(&format!("app-hook-security-{name}"));
            std::fs::create_dir_all(format!("{place}/w/.git")).expect("a directory");
            let files = row["files"].as_object().expect("files").iter();
            let ours = files.map(|(path, text)| {
                let path = path.replace(ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME);
                (path, text.clone())
            });
            write_files(Path::new(&place), &Value::Object(ours.collect()));
            let given = &row["options"];
            let events = Events::default();
            let requests: Arc<Mutex<Vec<WorkspaceHookReviewRequestPayload>>> = Arc::default();
            let explicit = given["explicit"].as_str();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "version": given["version"],
                    "userConfigPath": format!("{place}/user/config.json"),
                    "projectConfigPath": explicit.map(|path| format!("{place}/{path}")),
                    "runtimeConfig": { "workingDirectory": format!("{place}/w") },
                }}),
                &events,
            );
            options.workspace_hook_policy = read(&given["policy"]);
            options.workspace_hook_policy_provider = read(&given["provider"]).map(|policy| {
                let provider = InMemoryWorkspaceHookPolicyProvider::new(Some(policy));
                let provider: Arc<dyn WorkspaceHookPolicyProvider> =
                    Arc::new(provider.expect("a provider"));
                provider
            });
            options.workspace_hook_trust_enabled = given["trust"].as_bool();
            options.workspace_hook_review_host =
                (given["host"] == true).then(|| WorkspaceHookReviewHostContext {
                    task_id: "task-1".to_string(),
                    run_id: "run-1".to_string(),
                    workspace_label: "w".to_string(),
                    remote_session_id: None,
                });
            options.event_sink = Some(Arc::new(EventsOfTheRuntime {
                events: events.clone(),
                requests: requests.clone(),
            }));
            let home = format!("{place}/home");
            let env = EnvRecord::new();
            let process = ZCodeAppProcess {
                env: &env,
                home: &home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let told = events.0.lock().expect("the events").0.len();
            let life = CancelToken::new();
            let hooks = secure_zcode_app_workspace_hooks(&options, &process, &opening, &life);
            Self {
                place,
                events,
                requests,
                options,
                opening,
                hooks,
                life,
                told,
            }
        }

        fn hooks(&self) -> &ZCodeAppWorkspaceHooks {
            let Ok(hooks) = &self.hooks else {
                panic!("the step has failed");
            };
            hooks
        }

        fn security(&self) -> &WorkspaceHookRuntimeSecurity {
            let security = self.hooks().workspace_hook_runtime_security.as_ref();
            security.expect("a security")
        }

        /// What line 740 will do: the runtime with this step's admission, and the slot filled.
        fn make_runtime(&self) -> Arc<AgentRuntime> {
            let model_runtime = ApiProviderModelRuntime::new(ApiProviderModelRuntimeOptions {
                registry: self.options.provider_registry.clone(),
                model_adapter: Arc::new(adapter(EnvRecord::new())),
            });
            let runtime = create_agent_runtime(&CreateAgentRuntimeInput {
                session_id: self.opening.session_id.to_string(),
                runtime_config: self
                    .options
                    .runtime_config
                    .clone()
                    .expect("a configuration"),
                options: self.options.clone(),
                config_result: self.opening.config_result.clone(),
                session_store: None,
                session_mailbox_port: None,
                logger: None,
                execution_port: None,
                workspace_hook_admission: Some(self.security().admission.clone()),
                workspace_hook_snapshot: Some(self.security().snapshot.clone()),
                file_system_port: None,
                http_client_port: None,
                image_processor_port: None,
                pdf_document_port: None,
                artifact_store: None,
                mcp_port: None,
                model_factory: model_runtime.model_factory(),
                model_io_dir: None,
                permission_service: None,
                app_version: Some(self.opening.app_version.clone()),
                trace_context: self.opening.trace_context.clone(),
                home_directory: Some(format!("{}/home", self.place)),
                extra_resolved_skill_roots: Vec::new(),
                disabled_skill_paths: Vec::new(),
            });
            let runtime = runtime.expect("the runtime constructs");
            let slot = &self.hooks().runtime;
            let held = Arc::strong_count(&runtime);
            assert!(slot.set(runtime.weak()).is_ok(), "the slot was empty");
            assert_eq!(Arc::strong_count(&runtime), held, "the slot keeps it");
            runtime
        }

        fn request(&self) -> Result<Value, RuntimeError> {
            let snapshot = &self.security().snapshot;
            let (identity, digest) = (&snapshot.workspace_identity, &snapshot.bundle_digest);
            let answer = self
                .security()
                .request_review(identity, digest, &self.life)?;
            Ok(answer_of_a_review(answer))
        }

        fn activate(&self) -> Result<Value, RuntimeError> {
            let source = WorkspaceHookActivationSource::Startup;
            let done = self.security().admission.activate(source, Some(&self.life));
            done.map(|()| Value::Null).map_err(RuntimeError::Cancelled)
        }

        /// A step of a row that is not `runtime`.
        fn act(&self, step: &Value) -> Result<Value, RuntimeError> {
            let security = self.security();
            let hook =
                || &security.snapshot.hooks[step["item"].as_u64().expect("a place") as usize];
            let target = || {
                let requests = self.requests.lock().expect("the requests");
                to_workspace_hook_review_target(requests.last().expect("a request"))
            };
            match step["do"].as_str().expect("a step") {
                "activate" => self.activate(),
                "request" => self.request(),
                "reload" => security.reload_trust(&self.life).map(|()| Value::Null),
                "dispatch" => {
                    let decision =
                        security
                            .admission
                            .evaluate_dispatch(&WorkspaceHookDispatchInput {
                                bundle_digest: None,
                                hook_declaration_digest: hook().hook_declaration_digest.clone(),
                                review_item_id: hook().review_item_id.clone(),
                            });
                    Ok(match decision.expect("a decision") {
                        WorkspaceHookDispatchDecision::Allowed => json!({ "allowed": true }),
                        WorkspaceHookDispatchDecision::Denied { reason_code, .. } => {
                            json!({ "allowed": false, "reasonCode": reason_code })
                        }
                    })
                }
                "respond" => {
                    let decision = WorkspaceHookReviewDecision {
                        action: WorkspaceHookReviewAction::TrustSelected,
                        review_item_ids: vec![hook().review_item_id.clone()],
                    };
                    let answer = security.respond(&target(), &decision, &self.life)?;
                    Ok(answer_of_a_review(answer))
                }
                "toggle" => {
                    let (item, enabled) = (&hook().review_item_id, step["enabled"] == true);
                    let answer = security.toggle(&target(), item, enabled, &self.life)?;
                    let mut told = answer_of_a_review(answer.result);
                    if let Some(request) = answer.request {
                        told["request"] = json!(request);
                    }
                    Ok(told)
                }
                other => panic!("no step {other}"),
            }
        }

        /// The masks of the record.
        fn masked(&self, value: Value, key: &str) -> Value {
            match value {
                Value::Array(list) => {
                    let list = list.into_iter();
                    list.map(|item| self.masked(item, "")).collect()
                }
                Value::Object(members) => {
                    let members = members.into_iter().map(|(key, item)| {
                        let item = self.masked(item, &key);
                        (
                            key.replace(PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME),
                            item,
                        )
                    });
                    Value::Object(members.collect())
                }
                _ if key.ends_with("At") => json!("<time>"),
                Value::String(text) => {
                    let text = text.replace(&self.place, "SCRATCH");
                    let text = text.replace(PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME);
                    json!(without_ids_and_digests(&text))
                }
                value => value,
            }
        }

        /// The log of a row: the entries since the step, without the clock's readings.
        fn log(&self) -> Value {
            let events = self.events.0.lock().expect("the events").0[self.told..].to_vec();
            let told = events.into_iter().filter_map(|event| {
                let level = event.get(0).and_then(Value::as_str);
                match level {
                    None => Some(event),
                    Some("clock") => None,
                    Some("error") => {
                        let context = event[3].as_object().expect("a context");
                        let mut keys: Vec<&String> = context.keys().collect();
                        keys.sort();
                        Some(json!({ "level": level, "message": event[2], "keys": keys }))
                    }
                    Some(_) => {
                        Some(json!({ "level": level, "message": event[2], "context": event[3] }))
                    }
                }
            });
            self.masked(told.collect(), "")
        }

        fn after(&self) -> Value {
            let store = format!("{}/store/security/workspace-hook-trust-v1.json", self.place);
            let store: Value = std::fs::read_to_string(store).map_or(Value::Null, |text| {
                serde_json::from_str(&text).expect("a store of JSON")
            });
            let names = [
                format!("{PROJECT_DIR_NAME}/config.json"),
                "own.json".to_string(),
            ];
            let project = names.into_iter().filter_map(|name| {
                let text = std::fs::read_to_string(format!("{}/w/{name}", self.place));
                text.ok().map(|text| (name, json!(text)))
            });
            let project: Map<String, Value> = project.collect();
            self.masked(json!({ "store": store, "project": project }), "")
        }
    }

    fn answer_of_a_review(answer: WorkspaceHookReviewCommandResult) -> Value {
        match answer {
            WorkspaceHookReviewCommandResult::Accepted { review_item_ids } => {
                json!({ "accepted": true, "reviewItemIds": review_item_ids })
            }
            WorkspaceHookReviewCommandResult::Refused { reason_code } => {
                json!({ "accepted": false, "reasonCode": reason_code })
            }
        }
    }

    /// `<id>` for a random UUID, `<digest>` for twelve or more hexadecimal digits in a row.
    fn without_ids_and_digests(text: &str) -> String {
        let is_hex = |unit: &char| matches!(unit, '0'..='9' | 'a'..='f');
        let units: Vec<char> = text.chars().collect();
        let (mut out, mut place) = (String::new(), 0);
        while place < units.len() {
            let rest = &units[place..];
            let is_uuid = rest.len() >= 36
                && rest[..36].iter().enumerate().all(|(at, unit)| match at {
                    8 | 13 | 18 | 23 => *unit == '-',
                    _ => is_hex(unit),
                });
            let digits = rest.iter().take_while(|unit| is_hex(unit)).count();
            let (told, length) = match (is_uuid, digits) {
                (true, _) => ("<id>", 36),
                (false, 12..) => ("<digest>", digits),
                _ => ("", 1),
            };
            if told.is_empty() {
                out.push(rest[0]);
            }
            out.push_str(told);
            place += length;
        }
        out
    }

    /// Plays a row; the member that differs, and for the log the first such place.
    fn play_hooks(row: &Value) -> Option<String> {
        let mut row = row.clone();
        let app = HookedApp::new(&row, row["case"].as_str().expect("a case"));
        let made = match &app.hooks {
            Ok(hooks) if hooks.workspace_hook_runtime_security.is_some() => json!("security"),
            Ok(_) => json!("none"),
            Err(error) => {
                let no_broker = ZCodeAppBrowserBroker::default();
                fail_zcode_app_startup(&app.opening, &no_broker, None, &**error);
                let error = error.downcast_ref::<RuntimeError>();
                // The logger of the port gets the error itself; the row's name of it is that of
                // the error that is handed on. Three members are undefined there, absent here.
                let line = row["log"][0].as_object_mut().expect("a line");
                let name = line.remove("error");
                let absent = ["parentSpanId", "queryId", "turnId"];
                let keys = line["keys"].as_array_mut().expect("the keys");
                keys.retain(|key| !absent.iter().any(|name| key == name));
                assert_eq!(name, error.map(|error| json!(error.name())));
                json!({ "throws": error.map(RuntimeError::name) })
            }
        };
        if made != row["made"] {
            return Some(format!("made: {made}"));
        }
        let mut runtime = None;
        for step in row["steps"].as_array().expect("steps") {
            let answer = if step["do"] == "runtime" {
                runtime = Some(app.make_runtime());
                Ok(Value::Null)
            } else {
                app.act(step)
            };
            app.events.add(match answer {
                Ok(answer) => json!({ "answer": answer }),
                Err(error) => {
                    json!({ "throws": { "name": error.name(), "message": error.message() } })
                }
            });
        }
        drop(runtime);
        let (log, after) = (app.log(), app.after());
        let (got, expected) = (log.as_array()?, row["log"].as_array()?);
        let end = got.len().max(expected.len());
        if let Some(place) = (0..end).find(|place| got.get(*place) != expected.get(*place)) {
            let short = |entry: Option<&Value>| -> String {
                json!(entry).to_string().chars().take(240).collect()
            };
            let (got, expected) = (short(got.get(place)), short(expected.get(place)));
            return Some(format!("log {place}: {got} against {expected}"));
        }
        let members = ["store", "project"];
        let differs = members
            .iter()
            .find(|name| after[**name] != row["after"][**name]);
        differs.map(|name| format!("after: {name}"))
    }

    /// lanes/t23/app_hook_security_probe.out: lines 313 to 358 of the original in 11 cases,
    /// recorded under node v26.15.0 (24.14.0 is not measured).
    #[test]
    fn the_security_of_the_hooks_of_the_app_is_that_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_hook_security_probe.out");
        let mut asked = 0;
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].to_string();
            assert_eq!(within(move || play_hooks(&row)), None, "{case}");
            asked += 1;
        }
        assert_eq!(asked, 11);
    }

    /// Not a row: the ground for the `Weak` in the slot. The runtime holds the admission, whose
    /// emit holds the slot; neither the slot nor an emit adds an owner of the runtime, which is
    /// freed with its one owner while the security it was built with still stands.
    #[test]
    fn the_slot_of_the_runtime_keeps_no_runtime_alive() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_hook_security_probe.out");
        let mut rows = record
            .lines()
            .map(|line| -> Value { serde_json::from_str(line).expect("a row") });
        let row = rows
            .find(|row| row["case"] == "the-whole-way")
            .expect("the row");
        within(move || {
            let app = HookedApp::new(&row, "freed");
            let runtime = app.make_runtime();
            app.activate().expect("an activation");
            app.request().expect("a review");
            assert_eq!(Arc::strong_count(&runtime), 1, "an emit keeps it");
            let kept = runtime.weak();
            drop(runtime);
            assert!(kept.upgrade().is_none(), "the runtime is freed");
        });
    }

    fn adapter(env: EnvRecord) -> AiSdkModelAdapter {
        let execution_config = create_runtime_ai_sdk_model_execution_config(
            &env,
            &RuntimeExecutionConfigOptions {
                app_version: Some("0.0.0".into()),
                endpoint_routing_port: None,
                network: None,
                source_title: None,
                argv: Vec::new(),
                platform: RuntimePlatformFacts {
                    platform: "linux".into(),
                    arch: "x64".into(),
                    os_release: None,
                },
                locale: None,
                time_zone: None,
            },
        )
        .expect("the execution config builds");
        create_model_adapter(CreateModelAdapterOptions {
            env: Some(env),
            logger: None,
            model_io_dir: None,
            model_io_full_retention_enabled: None,
            stream_idle_timeout_ms: None,
            status_sink: None,
            execution_config,
        })
    }

    /// Configuration, registry, model factory and runtime, assembled the way `createZCodeApp`
    /// assembles them; nothing contacts the provider (no request is made).
    #[test]
    fn the_runtime_is_constructed_from_the_assembled_deps() {
        let options = options(true);
        let working_directory = scratch("create-app");
        let config_result = Arc::new(create_config(&ConfigFactoryOptions {
            skip_user_config: true,
            working_directory: Some(working_directory.clone()),
            home: scratch("create-app-home"),
            ..ConfigFactoryOptions::default()
        }));
        let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
            cli_storage_root: scratch("create-app-cli"),
            config_result: &config_result,
            options: &options,
            persisted_mode: None,
            built_in_mcp_servers: None,
            built_in_subagent_model_selection_overrides: None,
            plugin_hooks: None,
            plugin_mcp_servers: None,
            plugin_runtime_features: None,
            subagent_output_root_dir: scratch("create-app-subagents"),
            subagent_profiles: None,
            storage_root: None,
            working_directory: working_directory.clone(),
            workspace_identity: None,
        })
        .expect("the runtime config resolves");
        let model_runtime = ApiProviderModelRuntime::new(ApiProviderModelRuntimeOptions {
            registry: options.provider_registry.clone(),
            model_adapter: Arc::new(adapter(EnvRecord::new())),
        });
        let model_factory = model_runtime.model_factory();
        let selection = resolved
            .runtime_config
            .model_selection
            .clone()
            .expect("the registry fallback selected a model");
        let before_start = model_factory(RuntimeModelFactoryInput {
            selection: selection.clone(),
            request_dependencies: None,
        });
        assert!(before_start.is_err(), "the factory refuses before start()");
        model_runtime.start();
        let model = model_factory(RuntimeModelFactoryInput {
            selection,
            request_dependencies: None,
        })
        .expect("the factory creates the model");
        assert_eq!(model.model_id().as_str(), "m1");
        let runtime = create_agent_runtime(&CreateAgentRuntimeInput {
            session_id: "ses_t17".to_string(),
            runtime_config: resolved.runtime_config,
            options: options.clone(),
            config_result,
            session_store: None,
            session_mailbox_port: None,
            logger: None,
            execution_port: None,
            workspace_hook_admission: None,
            workspace_hook_snapshot: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            artifact_store: None,
            mcp_port: None,
            model_factory,
            model_io_dir: None,
            permission_service: None,
            app_version: Some("0.0.0".into()),
            trace_context: serde_json::from_value(serde_json::json!({"traceId": "trace_t17"}))
                .expect("a trace context"),
            home_directory: Some(scratch("create-app-home")),
            extra_resolved_skill_roots: Vec::new(),
            disabled_skill_paths: Vec::new(),
        });
        assert!(runtime.is_ok(), "the runtime constructs");
        model_runtime.dispose();
    }
}
