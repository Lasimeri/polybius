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
//! - `modelRequestAdmission`, `dynamicWorkflowRunPort`, `dynamicWorkflowSnippetPort`: their
//!   builders are skeletons (app/workflow_concurrency_governor.rs,
//!   app/dynamic_workflow_run_service.rs, app/dynamic_workflow_snippet_service.rs).
//! - `modelCatalogPort`: its builder stands (app/model_catalog_port.rs), the lines that call it
//!   (728 to 739) are not ported.
//! - `offPeakPort`: docs/PORTING.md section 7.
//!
//! Different from the TypeScript: a broker whose socket cannot be bound logs that before the range
//! ends, not on a later turn of the event loop, so its line stands before that of a failed start.
//!
//! The end of the startup and the input facade (lines 794 to 834) are [`ZCodeAppInput`]. The
//! workflow facade, the session facade and the close (lines 835 to 894) are [`ZCodeAppFacades`].
//! The review of the workspace's hooks (lines 937 to 1009) is [`ZCodeAppHookReview`].
//! The bridge of the script workflows (lines 571 to 593) is [`ZCodeAppScriptWorkflows`]; that the
//! close of the session closes it is the port's own.
//!
//! The app object (lines 932 to 936 and 1119 to 1289 without the dynamic workflows) is
//! [`ZCodeAppObject`]. [`create_zcode_app`] is the maker: it calls the steps in the original's
//! order over a [`ZCodeAppHost`]. The attachments and the plugin facade are made behind the
//! session facade, the original makes the plugin facade inside the object's literal; both only
//! build values (read, not probed).
//!
//! A step of the maker that fails leaves by [`end_zcode_app_startup`], which ends more than the
//! original's failure path does: a recorded deviation, with its reason there.
//!
//! Not ported yet (original line ranges of `createZCodeApp`): 560 (the governor of the workflows),
//! 594 to 739 and 1129 to 1278 (the dynamic workflows).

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
use zc_contracts::config::index::RuntimeConfig;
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
use zc_contracts::interfaces::workflow_port::WorkflowPort;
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
use super::script_workflow_meta::MetaEvaluator;
use super::script_workflow_process::ScriptWorkflowChildStarter;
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
    /// `process.cwd()`: the directory of the process, not the session's.
    pub cwd: &'a str,
    /// `os.availableParallelism()`: the number of processors.
    pub available_parallelism: i64,
}

/// What the program hands the maker of the app beside the app's options: the facts of its process
/// and the parts that the original imports or makes from globals. The program fills it in ONE
/// place, and the maker reads nothing fresh. Nothing calls it yet.
///
/// It has no debug text: its environment holds a user's credentials.
pub struct ZCodeAppHost {
    /// [`ZCodeAppProcess::env`].
    pub env: EnvRecord,
    /// [`ZCodeAppProcess::home`].
    pub home: String,
    /// [`ZCodeAppProcess::intl_locale`].
    pub intl_locale: Option<String>,
    /// [`ZCodeAppProcess::startup_clock`].
    pub startup_clock: StartupClock,
    /// [`ZCodeAppProcess::cwd`].
    pub cwd: String,
    /// [`ZCodeAppProcess::available_parallelism`].
    pub available_parallelism: i64,
    /// What the plugins of the app ask of their host.
    pub plugins_host: Arc<ZCodePluginsHost>,
    /// [`ZCodeAppAttachments::clock`].
    pub clock: Arc<dyn Clock>,
    /// [`ZCodeAppAttachments::random`].
    pub random: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// [`ZCodeAppAttachments::threads`].
    pub threads: Registry,
    /// What starts the child of a script workflow.
    pub child_starter: Arc<dyn ScriptWorkflowChildStarter>,
    /// What evaluates the meta block of a workflow's script.
    pub meta_evaluator: Arc<dyn MetaEvaluator>,
    /// `randomUUID()` of the script workflows.
    pub random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
}

impl ZCodeAppHost {
    /// The facts of the process as the steps of the factory borrow them.
    pub fn process(&self) -> ZCodeAppProcess<'_> {
        ZCodeAppProcess {
            env: &self.env,
            home: &self.home,
            intl_locale: self.intl_locale.as_deref(),
            startup_clock: self.startup_clock.clone(),
            cwd: &self.cwd,
            available_parallelism: self.available_parallelism,
        }
    }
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
fn open_zcode_app(options: &ZCodeAppOptions, process: &ZCodeAppProcess<'_>) -> ZCodeAppOpening {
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
fn resolve_zcode_app_storage(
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
fn load_zcode_app_plugins(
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
    /// `ownsSessionStore` and the store it speaks of: the one the app opened itself, because no
    /// store was handed in, and which the app closes. The original asks its store for a `close`;
    /// the port of a store has none, so the store itself is kept.
    pub owned_session_store:
        Option<Arc<zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore>>,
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
fn open_zcode_app_session(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    opening: &ZCodeAppOpening,
    storage: &ZCodeAppStorage,
    plugins: &ZCodeAppPlugins,
) -> Result<ZCodeAppSession, ZCodeAppError> {
    let (owned_session_store, session_store) = match &options.session_store {
        Some(given) => (None, given.clone()),
        None => {
            let opened = Arc::new(open_startup_session_store(
                &opening.config_result,
                process.home,
                &opening.startup_timer,
            )?);
            (Some(opened.clone()), opened as Arc<dyn SessionStorePort>)
        }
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
        owned_session_store,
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
fn connect_zcode_app_browser_broker(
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
fn complete_zcode_app_runtime_config(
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
fn secure_zcode_app_workspace_hooks(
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
    // Lines 401 to 405 and 413 to 417 name the same three members.
    let egress = NetworkEgressEnvPolicy {
        http_proxy: network.http_proxy.clone(),
        no_proxy: network.no_proxy.clone(),
        ca_cert_file: network.ca_cert_file.clone(),
    };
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
            network: Some(egress.clone()),
            working_directory: Some(opening.working_directory.clone()),
            ..CreateMcpAdapterOptions::default()
        },
        execution: NodeExecutionAdapterOptions {
            network: Some(egress),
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
/// - LOST, line 400: the `logger` of the MCP adapter, which `CreateMcpAdapterOptions` does not
///   take: the adapter logs nothing.
/// - LOST, line 412: `onToolExecResource`, which `NodeExecutionAdapterOptions` does not take.
/// - Lines 396 to 397: a factory that answers nothing falls through to the program's own adapter.
///   `McpPortFactory` always answers a port, so that case cannot exist here.
fn build_zcode_app_ports(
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
fn fail_zcode_app_startup(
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

pub use failure::{ZCodeAppStanding, end_zcode_app_startup};

/// The way out of a failed start of the app.
mod failure {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use zc_rt::{CancelReason, CancelToken};

    use super::{
        ZCodeAppBrowserBroker, ZCodeAppError, ZCodeAppModel, ZCodeAppOpening, ZCodeAppPorts,
        fail_zcode_app_startup,
    };
    use crate::app::session_facade::{
        CloseHook, CloseResource, SessionResourceCloseInput, close_session_resources,
    };

    /// The parts of an app that stand while it is made, each `None` until its step has ended. It
    /// has no debug text: its ports and its model hold an environment.
    #[derive(Default)]
    pub struct ZCodeAppStanding<'a> {
        /// The brokers; only the owned one is ended.
        pub broker: Option<&'a ZCodeAppBrowserBroker>,
        /// The model's adapter and runtime.
        pub model: Option<&'a ZCodeAppModel>,
        /// The token of the app's life.
        pub life: Option<&'a CancelToken>,
        /// The ports; their two marks of ownership say which of them is ended.
        pub ports: Option<&'a ZCodeAppPorts>,
        /// The close of the store that the app opened itself, `None` where the host gave one.
        pub close_session_store: Option<CloseHook>,
    }

    /// Ends what stands of an app whose start failed with `error`, and hands that error back. It
    /// is the only place where a failed start ends a part.
    ///
    /// The order: [`fail_zcode_app_startup`] (the model, the error line, the owned broker), the
    /// token of the app's life, the owned execution port and the owned MCP port at the same time,
    /// each under the limit of [`close_session_resources`], and the store last, without a limit.
    ///
    /// RECORDED DEVIATION: the original (lines 1290 to 1298) ends the model and the owned broker
    /// alone. Here the token, the two ports and the store follow, because either port can hold
    /// children and the drop of its last holder closes nothing. What the options handed in is the
    /// host's and is left.
    ///
    /// A close that fails is one log line that names the resource. The close's own text can hold a
    /// value of the user, so the line has a fixed one in its place.
    pub fn end_zcode_app_startup(
        opening: &ZCodeAppOpening,
        standing: &ZCodeAppStanding<'_>,
        error: ZCodeAppError,
    ) -> ZCodeAppError {
        let no_broker = ZCodeAppBrowserBroker::default();
        let broker = standing.broker.unwrap_or(&no_broker);
        fail_zcode_app_startup(opening, broker, standing.model, &*error);
        if let Some(life) = standing.life {
            life.cancel(CancelReason::Shutdown);
        }
        let mut resources = Vec::new();
        if let Some(ports) = standing.ports {
            if ports.owns_execution_port {
                let port = ports.execution_port.clone();
                resources.push(("execution", without_its_text(move || port.close())));
            }
            if let Some(port) = ports.mcp_port.clone().filter(|_| ports.owns_mcp_port) {
                resources.push(("mcp", without_its_text(move || port.close())));
            }
        }
        let close_store = standing.close_session_store.clone();
        close_session_resources(SessionResourceCloseInput {
            begin_shutdown: Box::new(|| Ok(())),
            resources,
            close_session_store: close_store.map(|close| without_its_text(move || close())),
            logger: opening.logger.clone(),
            timeout_ms: None,
        });
        error
    }

    /// `close` with a fixed text for its error and for its panic.
    fn without_its_text<E>(
        close: impl FnOnce() -> Result<(), E> + Send + 'static,
    ) -> CloseResource {
        Box::new(move || match catch_unwind(AssertUnwindSafe(close)) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err("the close failed".to_string()),
            Err(_) => Err("the close panicked".to_string()),
        })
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
    /// `extraResolvedRoots`: [`ZCodeAppSkillPaths::extra_resolved_roots`].
    pub extra_resolved_skill_roots: Vec<SkillRoot>,
    /// `disabledPaths`: [`ZCodeAppSkillPaths::disabled_paths`].
    pub disabled_skill_paths: Vec<String>,
    /// `scriptWorkflowFacade.workflowPort`; without it the runtime has no script workflows.
    pub workflow_port: Option<Arc<dyn WorkflowPort>>,
}

/// Where the runtime's skill adapter looks beyond its own roots, and what it leaves out.
pub struct ZCodeAppSkillPaths {
    /// `extraResolvedRoots`, line 764: the roots of the plugins, then those of the bundled skills.
    pub extra_resolved_roots: Vec<SkillRoot>,
    /// `disabledPaths`, lines 765 to 772: the skills that the configuration switches off, then,
    /// where the dynamic workflows are off, their skill in each bundled root.
    pub disabled_paths: Vec<String>,
}

/// The two lists of `createNodeSkillAdapter`'s argument, original lines 764 to 772.
/// `dynamic_workflow_enabled` is that of the runtime's configuration: only an explicit `false`
/// takes the skill of the dynamic workflows away, for without their tools a model that read it
/// would call tools that are not there. Public only until `create_zcode_app` stands.
fn zcode_app_skill_paths(
    config: &RuntimeConfig,
    plugin_skill_roots: &[SkillRoot],
    bundled_skill_roots: &[SkillRoot],
    dynamic_workflow_enabled: Option<bool>,
) -> ZCodeAppSkillPaths {
    let mut disabled_paths =
        crate::skill_command_overrides::collect_disabled_paths(Some(&config.skill_overrides));
    if dynamic_workflow_enabled == Some(false) {
        disabled_paths.extend(
            super::dynamic_workflow_gate::collect_dynamic_workflow_disabled_skill_paths(
                bundled_skill_roots,
            ),
        );
    }
    ZCodeAppSkillPaths {
        extra_resolved_roots: [plugin_skill_roots, bundled_skill_roots].concat(),
        disabled_paths,
    }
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
        workflow_port: input.workflow_port.clone(),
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

/// `createZCodeApp(options)`: the app object of `options`, over the process and the parts that
/// `host` lends. Nothing in the program calls it yet.
///
/// It calls the steps of this file in the original's order. The error is the failing step's own.
/// `standing` grows with each step that ends, and each of the six steps that can fail hands it to
/// [`end_zcode_app_startup`], which says what a failure ends and where that differs from the
/// original.
///
/// NOT REACHED BY A TEST, the way out of the model and of the runtime: nothing in the options makes
/// them fail. The model would need a header builder that refuses
/// (`build_cli_zcode_source_headers`, model_config.rs, answers `Ok` on every path), the runtime a
/// context builder ([`assemble_agent_runtime_deps`] hands in none). Their call is the one of the
/// hooks. READ, NOT PROBED: a store that the session's step opened before it failed is not in
/// `standing`; its connection closes when it is dropped.
pub fn create_zcode_app(
    options: &ZCodeAppOptions,
    host: &ZCodeAppHost,
) -> Result<ZCodeAppObject, ZCodeAppError> {
    let process = host.process();
    let opening = open_zcode_app(options, &process);
    let storage = resolve_zcode_app_storage(options, &process, &opening.config_result);
    let mut standing = ZCodeAppStanding::default();
    let plugins = load_zcode_app_plugins(options, &host.plugins_host, &opening, &storage)
        .map_err(|error| end_zcode_app_startup(&opening, &standing, error))?;
    let mut session = open_zcode_app_session(options, &process, &opening, &storage, &plugins)
        .map_err(|error| end_zcode_app_startup(&opening, &standing, error))?;
    standing.close_session_store = session
        .owned_session_store
        .clone()
        .map(|store| Arc::new(move || super::session_store::close_session_store(&store)) as _);
    let browser_broker =
        connect_zcode_app_browser_broker(options, &opening, &plugins, &mut session)
            .map_err(|error| end_zcode_app_startup(&opening, &standing, error))?;
    standing.broker = Some(&browser_broker);
    let plugin_reference_catalog =
        complete_zcode_app_runtime_config(&opening, &plugins, &mut session);
    let life = CancelToken::new();
    standing.life = Some(&life);
    let workspace_hooks = secure_zcode_app_workspace_hooks(options, &process, &opening, &life)
        .map_err(|error| end_zcode_app_startup(&opening, &standing, error))?;
    let slot = workspace_hooks.runtime.clone();
    let ports = build_zcode_app_ports(options, &process, &opening, &storage, &session);
    standing.ports = Some(&ports);
    let model = ZCodeAppModel::new(options, &opening, &storage)
        .map_err(|error| end_zcode_app_startup(&opening, &standing, error.into()))?;
    standing.model = Some(&model);
    let model_factory = model.model_factory();
    let resume = Arc::new(ZCodeAppResume::new(
        options.clone(),
        slot.clone(),
        session.session_store.clone(),
        opening.session_id.clone(),
        opening.logger.clone(),
        opening.trace_context.clone(),
    ));
    let script_workflows = ZCodeAppScriptWorkflows {
        options,
        process: &process,
        opening: &opening,
        storage: &storage,
        plugins: &plugins,
        session: &session,
        ports: &ports,
        resume: &resume,
        model_factory: &model_factory,
    }
    .bridge(
        host.child_starter.clone(),
        host.meta_evaluator.clone(),
        host.random_uuid.clone(),
    );
    let skill_paths = zcode_app_skill_paths(
        &opening.config_result.config,
        &plugins.plugin_outcome.skill_roots,
        &plugins.bundled_skill_roots,
        session.runtime_config.dynamic_workflow_enabled,
    );
    let security = workspace_hooks.workspace_hook_runtime_security.as_ref();
    let runtime_input = CreateAgentRuntimeInput {
        session_id: opening.session_id.clone(),
        runtime_config: session.runtime_config.clone(),
        options: options.clone(),
        config_result: opening.config_result.clone(),
        session_store: Some(session.session_store.clone()),
        session_mailbox_port: ports.session_mailbox_port.clone(),
        logger: Some(opening.logger.clone()),
        execution_port: Some(ports.execution_port.clone()),
        workspace_hook_admission: security.map(|security| security.admission.clone()),
        workspace_hook_snapshot: security.map(|security| security.snapshot.clone()),
        file_system_port: Some(ports.file_system_port.clone()),
        http_client_port: Some(ports.http_client_port.clone()),
        image_processor_port: Some(ports.image_processor_port.clone()),
        pdf_document_port: Some(ports.pdf_document_port.clone()),
        artifact_store: Some(ports.artifact_store.clone()),
        mcp_port: ports.mcp_port.clone(),
        model_factory,
        model_io_dir: Some(storage.model_io_dir.clone()),
        permission_service: Some(ports.permission_service.clone()),
        app_version: Some(opening.app_version.clone()),
        trace_context: opening.trace_context.clone(),
        home_directory: Some(host.home.clone()),
        extra_resolved_skill_roots: skill_paths.extra_resolved_roots,
        disabled_skill_paths: skill_paths.disabled_paths,
        workflow_port: Some(script_workflows.workflow_port()),
    };
    let runtime = create_agent_runtime(&runtime_input)
        .map_err(|error| end_zcode_app_startup(&opening, &standing, error.into()))?;
    // The slot is this app's own and nothing else sets it, so it is empty here.
    let _ = slot.set(Arc::downgrade(&runtime));

    let boundary = resume.clone();
    let input = ZCodeAppInput {
        options: options.clone(),
        session_id: opening.session_id.clone(),
        startup_timer: opening.startup_timer.clone(),
        working_directory: opening.working_directory.clone(),
        logger_factory: opening.logger_factory.clone(),
        logger: opening.logger.clone(),
        artifact_store: ports.artifact_store.clone(),
        input_history_store: ports.input_history_store.clone(),
        prepare_user_execution_boundary: Arc::new(move |options| {
            boundary.prepare_user_execution_boundary(options)
        }),
        runtime: runtime.clone(),
        trace_context: opening.trace_context.clone(),
        dynamic_workflow_enabled: session.runtime_config.dynamic_workflow_enabled,
        plugins_host: host.plugins_host.clone(),
    };
    input.started();
    let input_facade = input.input_facade();
    let facades = ZCodeAppFacades {
        opening: &opening,
        storage: &storage,
        session: &session,
        ports: &ports,
        browser_broker: &browser_broker,
        resume: &resume,
        script_workflows: &script_workflows,
        runtime: &runtime,
        runtime_input: &runtime_input,
        home: &host.home,
        intl_locale: host.intl_locale.as_deref(),
    };
    let workflow_facade = facades.workflow_facade();
    let session_facade = facades.session_facade();
    let attachments = ZCodeAppAttachments {
        session_store: session.session_store.clone(),
        session_id: opening.session_id.clone(),
        artifact_store: ports.artifact_store.clone(),
        file_system_port: ports.file_system_port.clone(),
        trace_context: opening.trace_context.clone(),
        clock: host.clock.clone(),
        random: host.random.clone(),
        threads: host.threads.clone(),
    };
    let plugin_options = super::plugin_facade::PluginFacadeOptions {
        config_result: opening.config_result.clone(),
        env: Some(options.env.clone()),
        official_plugin_roots: options.official_plugin_roots.clone().unwrap_or_default(),
        plugin_storage_root: options.plugin_storage_root.clone(),
        working_directory: opening.working_directory.clone(),
    };
    let head = app_object::ZCodeAppHead {
        session_id: opening.session_id.clone(),
        additional_directories: options.additional_directories.clone(),
        runtime,
        plugin_reference_catalog,
        plugins: super::plugin_facade::PluginFacade::new(
            plugin_options,
            host.plugins_host.as_ref().clone(),
        ),
    };
    let work =
        app_object::ZCodeAppWork::new(attachments, script_workflows, input_facade, workflow_facade);
    Ok(ZCodeAppObject::from_parts(
        session_facade,
        model,
        workspace_hooks,
        life,
        resume,
        opening.trace_context.clone(),
        (head, work),
    ))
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

pub use input::ZCodeAppInput;

/// The end of the startup and the input facade of `createZCodeApp`, original lines 794 to 834.
///
/// - THE PORT'S OWN PARAMETER: the host of the plugins. The original's lines hand none in, its
///   loader finds the plugins that come with the program by itself. It has to be the host that
///   [`load_zcode_app_plugins`] took, so that the catalogue and the resolver see one set.
/// - A custom command that cannot be read ends the prompt with the error of its port, name and
///   message whole (read, no row: no recorded case meets one).
/// - The real logger factory detaches the timer of the cleanup, so the timer outlives
///   [`ZCodeAppInput::started`], as in the original.
/// - Line 1288, which spreads the facade's methods into the app object, is no code here: the app
///   object will hold the facade.
///
/// [`load_zcode_app_plugins`]: super::load_zcode_app_plugins
///
/// Rows: lanes/t23/app_input_probe.out (node 26; 24.14.0 is not measured).
mod input {
    use std::sync::Arc;

    use zc_contracts::interfaces::input_history_port::InputHistoryStorePort;
    use zc_contracts::interfaces::shared::SessionId;
    use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
    use zc_contracts::logging::logger::{Logger, LoggerFactory};
    use zc_contracts::tracing::tracer::TraceContext;

    use crate::app::input_facade::{
        CreateInputFacadeDeps, CustomCommandPromptResolver, InputFacade, InputFacadeRuntime,
        create_input_facade,
    };
    use crate::app::startup_marks::{complete_app_startup, mark_runtime_constructed};
    use crate::app::types::{PrepareUserExecutionBoundary, ZCodeAppOptions};
    use crate::builtin_prompt_command::{
        ResolveZCodeBuiltinPromptCommandOptions, resolve_zcode_builtin_prompt_command,
    };
    use crate::custom_command_prompt::resolve_zcode_custom_command_prompt;
    use crate::custom_commands::ListZCodeCustomCommandsOptions;
    use crate::log_retention::schedule_startup_log_retention_cleanup;
    use crate::plugins::ZCodePluginsHost;
    use crate::startup_logging::StartupTimer;

    /// The locals that the original's lines 794 to 834 close over, by their names there. Public
    /// only until `create_zcode_app` stands: nothing calls it.
    ///
    /// It holds the options and with them an environment: it has no debug text, and no text of its
    /// methods quotes a prompt.
    pub struct ZCodeAppInput {
        /// `options`.
        pub options: ZCodeAppOptions,
        /// `sessionId`.
        pub session_id: SessionId,
        /// `startupTimer`.
        pub startup_timer: Arc<StartupTimer>,
        /// `workingDirectory`.
        pub working_directory: String,
        /// `loggerFactory`.
        pub logger_factory: Arc<dyn LoggerFactory>,
        /// `logger`.
        pub logger: Arc<dyn Logger>,
        /// `artifactStore`.
        pub artifact_store: Arc<dyn ToolArtifactStorePort>,
        /// `inputHistoryStore`.
        pub input_history_store: Option<Arc<dyn InputHistoryStorePort>>,
        /// `prepareUserExecutionBoundary`.
        pub prepare_user_execution_boundary: PrepareUserExecutionBoundary,
        /// `runtime`.
        pub runtime: Arc<dyn InputFacadeRuntime>,
        /// `traceContext`.
        pub trace_context: TraceContext,
        /// `runtimeConfig.dynamicWorkflowEnabled`.
        pub dynamic_workflow_enabled: Option<bool>,
        /// The host of the plugins, the port's own parameter.
        pub plugins_host: Arc<ZCodePluginsHost>,
    }

    impl ZCodeAppInput {
        /// Lines 794 to 804: the runtime stands, the startup is complete, and the cleanup of old
        /// logs is scheduled where the logger factory has one. The app calls it once.
        pub fn started(&self) {
            mark_runtime_constructed(
                self.options.model_adapter.is_some(),
                &self.session_id,
                &self.startup_timer,
            );
            complete_app_startup(
                &self.session_id,
                &self.working_directory,
                &self.startup_timer,
            );
            schedule_startup_log_retention_cleanup(
                self.logger_factory.as_ref(),
                self.logger.as_ref(),
            );
        }

        /// `customCommandPromptResolver`, lines 807 to 827: the built-in prompt first, then the
        /// custom command.
        ///
        /// With the workflows switched off the built-in `/workflow` must not expand. The catalogue
        /// has already left it out of the panel, but a user can still type the name, and both ways
        /// must come to one conclusion. Nothing is gated where the switch is absent, as on the
        /// screen; the headless mode sets it by `--enable-workflow`. A file named `workflow` does
        /// not take its place: the name is reserved.
        fn custom_command_prompt_resolver(&self) -> CustomCommandPromptResolver {
            let builtin = ResolveZCodeBuiltinPromptCommandOptions {
                dynamic_workflow_enabled: self.dynamic_workflow_enabled,
                working_directory: self.working_directory.clone(),
            };
            let custom = ListZCodeCustomCommandsOptions {
                additional_directories: self.options.additional_directories.clone(),
                env: Some(self.options.env.clone()),
                home_directory: None,
                logger: Some(self.logger.clone()),
                project_config_path: self.options.project_config_path.clone(),
                skip_user_config: self.options.skip_user_config.unwrap_or(false),
                user_config_path: self.options.user_config_path.clone(),
                working_directory: Some(self.working_directory.clone()),
            };
            let host = self.plugins_host.clone();
            Arc::new(move |text, _| {
                if let Some(prompt) = resolve_zcode_builtin_prompt_command(text, &builtin) {
                    return Ok(Some(prompt));
                }
                Ok(resolve_zcode_custom_command_prompt(text, &custom, &host)?)
            })
        }

        /// The argument of `createInputFacade`. The original hands no `cliDefaultSelection` in.
        pub(super) fn facade_deps(&self) -> CreateInputFacadeDeps {
            CreateInputFacadeDeps {
                cli_default_selection: None,
                artifact_store: Some(self.artifact_store.clone()),
                custom_command_prompt_resolver: Some(self.custom_command_prompt_resolver()),
                input_history_store: self.input_history_store.clone(),
                logger: self.logger.clone(),
                prepare_user_execution_boundary: self.prepare_user_execution_boundary.clone(),
                runtime: self.runtime.clone(),
                session_id: self.session_id.clone(),
                trace_context: self.trace_context.clone(),
            }
        }

        /// Lines 805 to 834.
        pub fn input_facade(&self) -> InputFacade {
            create_input_facade(self.facade_deps())
        }
    }
}

pub use facades::ZCodeAppFacades;

/// The workflow facade, the session facade and the close of `createZCodeApp`, original lines 835
/// to 894.
///
/// LACKING, each named and none filled:
/// - `closeDynamicWorkflowRuns` is absent: app/dynamic_workflow_run_service.rs is a skeleton. A
///   close stops no workflow run of the session.
/// - The close has no resource `browser_session`: `AgentRuntime::close_browser_session` is
///   compiled out.
///
/// Differences from the TypeScript:
/// - `loggerFactory` is not handed in: the original's session facade declares it and never reads
///   it.
/// - `ownsSessionStore` is the closure that closes the owned store; a given store has none.
/// - The closure of the owned broker waits for its last client without a cancel token, as the
///   original's waits without a signal: the close leaves it behind after 6,000 ms.
/// - Line 894 is no code: the app object will hold the [`SessionFacade`] and call its `close`.
///
/// Rows: lanes/t23/app_facades_probe.out (node 26; 24.14.0 is not measured).
///
/// [`SessionFacade`]: super::session_facade::SessionFacade
mod facades {
    use std::sync::Arc;

    use zc_core::runtime::agent_runtime::AgentRuntime;
    use zc_rt::{CancelReason, CancelToken};

    use super::{
        CreateAgentRuntimeInput, ZCodeAppBrowserBroker, ZCodeAppOpening, ZCodeAppPorts,
        ZCodeAppResume, ZCodeAppSession, ZCodeAppStorage,
    };
    use crate::app::app_config_options::resolve_effective_locale;
    use crate::app::script_workflow_methods::ScriptWorkflowBridge;
    use crate::app::session_facade::{
        CloseHook, CreateSessionFacadeDeps, SessionFacade, create_session_facade,
    };
    use crate::app::session_store::close_session_store;
    use crate::app::types::PrepareUserExecutionBoundary;
    use crate::app::workflow_facade::{CreateWorkflowFacadeDeps, create_workflow_facade};
    use crate::app::workflow_methods::WorkflowFacade;

    /// The locals that the original's lines 835 to 894 close over, each from the step that made it.
    /// Public only until `create_zcode_app` stands: nothing calls it.
    ///
    /// It holds the options and with them an environment: it has no debug text.
    pub struct ZCodeAppFacades<'a> {
        /// The opening, lines 153 to 203.
        pub opening: &'a ZCodeAppOpening,
        /// The storage roots, lines 208 to 213.
        pub storage: &'a ZCodeAppStorage,
        /// The session, lines 253 to 278.
        pub session: &'a ZCodeAppSession,
        /// The ports, lines 359 to 447.
        pub ports: &'a ZCodeAppPorts,
        /// The browser brokers, lines 279 to 303.
        pub browser_broker: &'a ZCodeAppBrowserBroker,
        /// The resume, lines 448 to 539.
        pub resume: &'a Arc<ZCodeAppResume>,
        /// `scriptWorkflowFacade`, lines 571 to 593.
        pub script_workflows: &'a Arc<ScriptWorkflowBridge>,
        /// `runtime`.
        pub runtime: &'a Arc<AgentRuntime>,
        /// What the runtime was assembled from, with the options.
        pub runtime_input: &'a CreateAgentRuntimeInput,
        /// The home directory.
        pub home: &'a str,
        /// The locale `Intl` answers.
        pub intl_locale: Option<&'a str>,
    }

    impl ZCodeAppFacades<'_> {
        /// `prepareUserExecutionBoundary`, for both facades.
        fn prepare_user_execution_boundary(&self) -> PrepareUserExecutionBoundary {
            let resume = self.resume.clone();
            Arc::new(move |options| resume.prepare_user_execution_boundary(options))
        }

        /// `prepareResume`, for the session facade alone.
        fn prepare_resume(&self) -> PrepareUserExecutionBoundary {
            let resume = self.resume.clone();
            Arc::new(move |options| {
                resume.prepare_resume(
                    options.and_then(|options| options.trace_context.as_ref()),
                    options.and_then(|options| options.abort_signal.as_ref()),
                )
            })
        }

        /// `closeNodeReplBrowserBroker`, lines 877 to 879: always handed in, closes an owned broker.
        fn close_node_repl_browser_broker(&self) -> CloseHook {
            let owned = self.browser_broker.owned_node_repl_browser_broker.clone();
            Arc::new(move || match &owned {
                Some(broker) => broker
                    .close(&CancelToken::new())
                    .map_err(|error| error.to_string()),
                None => Ok(()),
            })
        }

        /// The close of the store the app opened itself.
        fn close_session_store(&self) -> Option<CloseHook> {
            let owned = self.session.owned_session_store.clone()?;
            Some(Arc::new(move || close_session_store(&owned)))
        }

        /// The argument of `createWorkflowFacade`.
        pub(super) fn workflow_deps(&self) -> CreateWorkflowFacadeDeps {
            CreateWorkflowFacadeDeps {
                cli_storage_root: self.storage.cli_storage_root.clone(),
                on_workflow_event: self.runtime_input.options.on_workflow_event.clone(),
                parent: self.runtime_input.clone(),
                prepare_user_execution_boundary: self.prepare_user_execution_boundary(),
                runtime: self.runtime.clone(),
                storage_root: self.storage.storage_root.clone(),
                working_directory: self.opening.working_directory.clone(),
            }
        }

        /// Lines 835 to 856.
        pub fn workflow_facade(&self) -> WorkflowFacade {
            create_workflow_facade(self.workflow_deps())
        }

        /// The argument of `createSessionFacade`.
        pub(super) fn session_deps(&self) -> CreateSessionFacadeDeps {
            let options = self.runtime_input.options.clone();
            let intl_locale = self.intl_locale.map(str::to_string);
            let script_workflows = self.script_workflows.clone();
            CreateSessionFacadeDeps {
                // The original hands no `cliDefaultSelection` in.
                cli_default_selection: None,
                close_dynamic_workflow_runs: None,
                close_script_workflows: Some(Arc::new(move |limit| {
                    script_workflows.close(CancelReason::Shutdown, limit)
                })),
                close_node_repl_browser_broker: Some(self.close_node_repl_browser_broker()),
                close_session_store: self.close_session_store(),
                config_result: self.opening.config_result.clone(),
                configured_mcp_servers: self.session.configured_mcp_servers.clone(),
                configured_default_model_selection: options
                    .configured_default_model_selection
                    .clone(),
                execution_port: Some(self.ports.execution_port.clone()),
                home: self.home.to_string(),
                local_setting_store: self.session.local_setting_store.clone(),
                logger: self.opening.logger.clone(),
                mcp_port: self.ports.mcp_port.clone(),
                owns_execution_port: self.ports.owns_execution_port,
                owns_mcp_port: self.ports.owns_mcp_port,
                prepare_user_execution_boundary: self.prepare_user_execution_boundary(),
                prepare_resume: self.prepare_resume(),
                project_id: self.session.project_id.clone(),
                provider_registry: options.provider_registry.clone(),
                resolve_ui_locale: Arc::new(move |locale| {
                    resolve_effective_locale(locale, &options, intl_locale.as_deref())
                }),
                runtime: self.runtime.clone(),
                session_id: self.opening.session_id.clone(),
                session_store: self.session.session_store.clone(),
                trace_context: self.opening.trace_context.clone(),
                untrusted_project_mcp_servers: self.session.untrusted_project_mcp_servers.clone(),
                working_directory: self.opening.working_directory.clone(),
            }
        }

        /// Lines 857 to 892. Its `close` is `closeSession`, line 894.
        pub fn session_facade(&self) -> SessionFacade {
            create_session_facade(self.session_deps())
        }
    }
}

pub use script_workflows::ZCodeAppScriptWorkflows;

/// The bridge of the script workflows, original lines 571 to 593.
///
/// READ ONLY, no row of the original: the range is one call that hands locals on.
///
/// - HANDED IN, not made here: what starts the child of a run, what evaluates the meta of a script
///   and the source of the ids. The port has no one way to find its JavaScript program, and which
///   environment such a child gets is not decided.
/// - THE CONFIGURATION OF THE RUNTIME is asked for each agent that a workflow makes. The original
///   hands its `runtimeConfig` object in, whose `memory` the agent's runtime shares, so that a
///   resume that writes the workspace identity is seen by the bridge; here the runtime owns its
///   copy, and the getter lays the runtime's identity of the moment over the factory's
///   configuration. It takes the runtime's lock: who asks holds none.
/// - `agentTelemetry` and `contextSourcePort` are none: the original hands in neither.
mod script_workflows {
    use std::sync::Arc;

    use zc_core::runtime::agent_runtime::AgentRuntime;
    use zc_core::runtime::methods::config::on_runtime::get_memory_workspace_identity;
    use zc_core::runtime::types::{AgentRuntimeConfig, RuntimeError, RuntimeModelFactory};
    use zc_rt::SystemClock;

    use super::{
        ZCodeAppOpening, ZCodeAppPlugins, ZCodeAppPorts, ZCodeAppProcess, ZCodeAppResume,
        ZCodeAppSession, ZCodeAppStorage,
    };
    use crate::app::script_workflow_meta::MetaEvaluator;
    use crate::app::script_workflow_methods::{ScriptWorkflowBridge, ScriptWorkflowBridgeDeps};
    use crate::app::script_workflow_process::ScriptWorkflowChildStarter;
    use crate::app::types::{PrepareUserExecutionBoundary, ZCodeAppOptions};

    /// The locals that the range hands to the bridge, each from the step that made it. Public only
    /// until `create_zcode_app` stands: nothing calls it.
    ///
    /// It holds the options and with them an environment: it has no debug text.
    pub struct ZCodeAppScriptWorkflows<'a> {
        /// `options`.
        pub options: &'a ZCodeAppOptions,
        /// What the original's bridge asks its own process for.
        pub process: &'a ZCodeAppProcess<'a>,
        /// The opening, lines 153 to 203.
        pub opening: &'a ZCodeAppOpening,
        /// The storage roots, lines 208 to 213.
        pub storage: &'a ZCodeAppStorage,
        /// The plugins, lines 214 to 252.
        pub plugins: &'a ZCodeAppPlugins,
        /// The session with the completed runtime configuration, lines 253 to 312.
        pub session: &'a ZCodeAppSession,
        /// The ports, lines 359 to 447.
        pub ports: &'a ZCodeAppPorts,
        /// The resume, lines 448 to 539, which holds the slot of the runtime.
        pub resume: &'a Arc<ZCodeAppResume>,
        /// `modelFactory`, line 561.
        pub model_factory: &'a RuntimeModelFactory,
    }

    impl ZCodeAppScriptWorkflows<'_> {
        /// `prepareUserExecutionBoundary`.
        fn prepare_user_execution_boundary(&self) -> PrepareUserExecutionBoundary {
            let resume = self.resume.clone();
            Arc::new(move |options| resume.prepare_user_execution_boundary(options))
        }

        /// `getRuntime`.
        fn get_runtime(
            &self,
        ) -> Arc<dyn Fn() -> Result<Arc<AgentRuntime>, RuntimeError> + Send + Sync> {
            let resume = self.resume.clone();
            Arc::new(move || resume.get_runtime())
        }

        /// `runtimeConfig`, as the runtime's resume has left it at the moment of the question.
        /// Without a runtime it is the factory's own.
        fn runtime_config(&self) -> Arc<dyn Fn() -> AgentRuntimeConfig + Send + Sync> {
            let (factory, resume) = (self.session.runtime_config.clone(), self.resume.clone());
            Arc::new(move || {
                let mut config = factory.clone();
                if let (Some(memory), Ok(runtime)) = (&mut config.memory, resume.get_runtime()) {
                    memory.workspace_identity = get_memory_workspace_identity(&runtime);
                }
                config
            })
        }

        /// The argument of `createScriptWorkflowBridge`.
        pub(super) fn deps(
            &self,
            starter: Arc<dyn ScriptWorkflowChildStarter>,
            evaluator: Arc<dyn MetaEvaluator>,
            random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
        ) -> ScriptWorkflowBridgeDeps {
            ScriptWorkflowBridgeDeps {
                agent_telemetry: None,
                app_options: self.options.clone(),
                app_version: self.opening.app_version.clone(),
                artifact_store: Some(self.ports.artifact_store.clone()),
                config_result: self.opening.config_result.clone(),
                context_source_port: None,
                file_system_port: self.ports.file_system_port.clone(),
                http_client_port: Some(self.ports.http_client_port.clone()),
                image_processor_port: self.ports.image_processor_port.clone(),
                pdf_document_port: Some(self.ports.pdf_document_port.clone()),
                logger: self.opening.logger.clone(),
                mcp_port: self.ports.mcp_port.clone(),
                model_factory: self.model_factory.clone(),
                permission_service: self.ports.permission_service.clone(),
                plugin_skill_roots: self.plugins.plugin_outcome.skill_roots.clone(),
                runtime_config: self.runtime_config(),
                session_id: self.opening.session_id.clone(),
                session_store: self.session.session_store.clone(),
                storage_root: self.storage.storage_root.clone(),
                working_directory: self.opening.working_directory.clone(),
                prepare_user_execution_boundary: self.prepare_user_execution_boundary(),
                trace_context: self.opening.trace_context.clone(),
                get_runtime: self.get_runtime(),
                starter,
                evaluator,
                clock: Arc::new(SystemClock::new()),
                random_uuid,
                available_parallelism: self.process.available_parallelism,
                process_cwd: self.process.cwd.to_string(),
                process_env: self.process.env.clone(),
                home_directory: self.process.home.to_string(),
            }
        }

        /// `scriptWorkflowFacade`. Its `workflow_port` goes to the runtime (line 785), its `close`
        /// to the close of the session.
        pub fn bridge(
            &self,
            starter: Arc<dyn ScriptWorkflowChildStarter>,
            evaluator: Arc<dyn MetaEvaluator>,
            random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
        ) -> Arc<ScriptWorkflowBridge> {
            Arc::new(ScriptWorkflowBridge::new(self.deps(
                starter,
                evaluator,
                random_uuid,
            )))
        }
    }
}

pub use hook_review::ZCodeAppHookReview;

/// The five members of the app object that review the workspace's hooks, original lines 937 to
/// 1009. The head of the object, lines 933 to 936, is four values that the app object will hold
/// (`sessionId`, `additionalDirectories`, `traceId`, `runtime`) and no code here.
///
/// Differences from the TypeScript:
/// - The original copies nine named fields of a target, and drops any other; a target is a type
///   here and holds no other. `revokeCurrent` gets its input whole in the original, a further field
///   with it (a row): here that field cannot arrive.
/// - The five of `ZCodeApp` (app/types.rs) have no cancel token of their own, the security's five
///   take one: they get the life of the app, the token that
///   [`secure_zcode_app_workspace_hooks`] was given.
/// - `HookReviewSecurity` is this file's own: [`WorkspaceHookRuntimeSecurity`] is a struct without a
///   seam, and the tests need one to see what it is asked.
/// - The toggle answers with the security's own type, whose `request` is typed; that of `ZCodeApp`
///   holds a JSON value.
///
/// Rows: lanes/t23/app_hook_review_probe.out (node 26; 24.14.0 is not measured).
///
/// [`WorkspaceHookRuntimeSecurity`]: super::workspace_hook_trust::WorkspaceHookRuntimeSecurity
mod hook_review {
    use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookReasonCode;
    use zc_core::hooks::workspace_hook_review_flow::WorkspaceHookReviewTarget;
    use zc_core::runtime::types::RuntimeError;
    use zc_rt::CancelToken;
    use zc_shared::zcode_protocol_v4::workspace_hook_review::{
        WorkspaceHookReviewDecision, WorkspaceHookTrustRevokeTarget,
    };

    use crate::app::types::{
        RespondWorkspaceHookReviewInput, RevokeWorkspaceHookTrustInput,
        ToggleWorkspaceHookReviewItemInput,
    };
    use crate::app::workspace_hook_review_controller::WorkspaceHookReviewToggleResult;
    use crate::app::workspace_hook_review_types::WorkspaceHookReviewCommandResult;
    use crate::app::workspace_hook_trust::WorkspaceHookRuntimeSecurity;

    type CommandAnswer = Result<WorkspaceHookReviewCommandResult, RuntimeError>;
    type ToggleAnswer = Result<WorkspaceHookReviewToggleResult, RuntimeError>;

    /// What the five members ask of the security.
    trait HookReviewSecurity: Send + Sync {
        fn respond(
            &self,
            target: &WorkspaceHookReviewTarget,
            decision: &WorkspaceHookReviewDecision,
            cancel: &CancelToken,
        ) -> CommandAnswer;
        fn toggle(
            &self,
            target: &WorkspaceHookReviewTarget,
            review_item_id: &str,
            enabled: bool,
            cancel: &CancelToken,
        ) -> ToggleAnswer;
        fn revoke(
            &self,
            target: &WorkspaceHookReviewTarget,
            review_item_ids: &[String],
            cancel: &CancelToken,
        ) -> CommandAnswer;
        fn revoke_current(
            &self,
            target: &WorkspaceHookTrustRevokeTarget,
            cancel: &CancelToken,
        ) -> CommandAnswer;
        fn request_review(
            &self,
            workspace_identity: &str,
            bundle_digest: &str,
            cancel: &CancelToken,
        ) -> CommandAnswer;
        fn reload_trust(&self, cancel: &CancelToken) -> Result<(), RuntimeError>;
    }

    impl HookReviewSecurity for WorkspaceHookRuntimeSecurity {
        fn respond(
            &self,
            target: &WorkspaceHookReviewTarget,
            decision: &WorkspaceHookReviewDecision,
            cancel: &CancelToken,
        ) -> CommandAnswer {
            WorkspaceHookRuntimeSecurity::respond(self, target, decision, cancel)
        }

        fn toggle(
            &self,
            target: &WorkspaceHookReviewTarget,
            review_item_id: &str,
            enabled: bool,
            cancel: &CancelToken,
        ) -> ToggleAnswer {
            WorkspaceHookRuntimeSecurity::toggle(self, target, review_item_id, enabled, cancel)
        }

        fn revoke(
            &self,
            target: &WorkspaceHookReviewTarget,
            review_item_ids: &[String],
            cancel: &CancelToken,
        ) -> CommandAnswer {
            WorkspaceHookRuntimeSecurity::revoke(self, target, review_item_ids, cancel)
        }

        fn revoke_current(
            &self,
            target: &WorkspaceHookTrustRevokeTarget,
            cancel: &CancelToken,
        ) -> CommandAnswer {
            WorkspaceHookRuntimeSecurity::revoke_current(self, target, cancel)
        }

        fn request_review(
            &self,
            workspace_identity: &str,
            bundle_digest: &str,
            cancel: &CancelToken,
        ) -> CommandAnswer {
            WorkspaceHookRuntimeSecurity::request_review(
                self,
                workspace_identity,
                bundle_digest,
                cancel,
            )
        }

        fn reload_trust(&self, cancel: &CancelToken) -> Result<(), RuntimeError> {
            WorkspaceHookRuntimeSecurity::reload_trust(self, cancel)
        }
    }

    /// The one local that the original's lines 937 to 1009 close over, and the life of the app.
    /// Public only until `create_zcode_app` stands: nothing calls it.
    pub struct ZCodeAppHookReview<'a> {
        security: Option<&'a dyn HookReviewSecurity>,
        life: CancelToken,
    }

    impl<'a> ZCodeAppHookReview<'a> {
        /// `security` is `workspaceHookRuntimeSecurity`, `None` for a workspace without hooks.
        pub fn new(security: Option<&'a WorkspaceHookRuntimeSecurity>, life: &CancelToken) -> Self {
            Self {
                security: security.map(|security| security as &dyn HookReviewSecurity),
                life: life.clone(),
            }
        }

        /// `respondWorkspaceHookReview`, line 937.
        pub fn respond_workspace_hook_review(
            &self,
            input: &RespondWorkspaceHookReviewInput,
        ) -> CommandAnswer {
            match self.security {
                Some(security) => {
                    security.respond(&review_target(&input.target), &input.decision, &self.life)
                }
                None => Ok(no_trust_capable_host()),
            }
        }

        /// `toggleWorkspaceHookReviewItem`, line 956.
        pub fn toggle_workspace_hook_review_item(
            &self,
            input: &ToggleWorkspaceHookReviewItemInput,
        ) -> ToggleAnswer {
            match self.security {
                Some(security) => security.toggle(
                    &review_target(&input.target),
                    &input.review_item_id,
                    input.enabled,
                    &self.life,
                ),
                None => Ok(no_trust_capable_host().into()),
            }
        }

        /// `revokeWorkspaceHookTrust`, line 976: `"hookDeclarationDigests" in input` is the
        /// variant here. A target of the current snapshot goes on as it is, an empty remote session
        /// with it.
        pub fn revoke_workspace_hook_trust(
            &self,
            input: &RevokeWorkspaceHookTrustInput,
        ) -> CommandAnswer {
            let Some(security) = self.security else {
                return Ok(no_trust_capable_host());
            };
            match input {
                RevokeWorkspaceHookTrustInput::Current(target) => {
                    security.revoke_current(target, &self.life)
                }
                RevokeWorkspaceHookTrustInput::Review {
                    target,
                    review_item_ids,
                } => security.revoke(&review_target(target), review_item_ids, &self.life),
            }
        }

        /// `requestWorkspaceHookReview`, line 997.
        pub fn request_workspace_hook_review(
            &self,
            workspace_identity: &str,
            bundle_digest: &str,
        ) -> CommandAnswer {
            match self.security {
                Some(security) => {
                    security.request_review(workspace_identity, bundle_digest, &self.life)
                }
                None => Ok(no_trust_capable_host()),
            }
        }

        /// `reloadWorkspaceHookTrust`, line 1008. After the settings wrote a trust given in
        /// advance, the server calls it for each session of the workspace: it loads the trust store
        /// into this session's coordinator again and sends the state of the admission again.
        pub fn reload_workspace_hook_trust(&self) -> Result<(), RuntimeError> {
            match self.security {
                Some(security) => security.reload_trust(&self.life),
                None => Ok(()),
            }
        }
    }

    /// The target that respond, toggle and revoke hand on: an empty `remoteSessionId` is left out.
    fn review_target(target: &WorkspaceHookReviewTarget) -> WorkspaceHookReviewTarget {
        WorkspaceHookReviewTarget {
            remote_session_id: target
                .remote_session_id
                .clone()
                .filter(|remote| !remote.is_empty()),
            ..target.clone()
        }
    }

    /// The answer of a workspace without hooks.
    fn no_trust_capable_host() -> WorkspaceHookReviewCommandResult {
        WorkspaceHookReviewCommandResult::Refused {
            reason_code: WorkspaceHookReasonCode::RequireTrustCapableHost,
        }
    }

    #[cfg(test)]
    mod tests {
        use std::sync::Mutex;

        use serde_json::{Value, from_value, json, to_value};
        use zc_rt::CancelReason;
        use zc_shared::zcode_protocol_v4::workspace_hook_review::WorkspaceHookReviewRequestPayload;

        use super::*;

        /// The security of a row: it records what it is asked, and whether the token it was given
        /// is the life of the app, which the test has ended.
        struct Double {
            answer: Value,
            calls: Mutex<Vec<Value>>,
            lives: Mutex<Vec<bool>>,
        }

        impl Double {
            fn asked(&self, call: Value, cancel: &CancelToken) -> Result<Value, RuntimeError> {
                self.calls.lock().unwrap().push(call);
                self.lives.lock().unwrap().push(cancel.is_cancelled());
                match self.answer["error"].as_array() {
                    Some(error) => Err(RuntimeError::named(
                        error[0].as_str().unwrap(),
                        error[1].as_str().unwrap(),
                    )),
                    None => Ok(self.answer["answer"].clone()),
                }
            }
        }

        fn command(answer: &Value) -> WorkspaceHookReviewCommandResult {
            if answer["accepted"] == json!(true) {
                WorkspaceHookReviewCommandResult::Accepted {
                    review_item_ids: from_value(answer["reviewItemIds"].clone()).unwrap(),
                }
            } else {
                WorkspaceHookReviewCommandResult::Refused {
                    reason_code: from_value(answer["reasonCode"].clone()).unwrap(),
                }
            }
        }

        impl HookReviewSecurity for Double {
            fn respond(
                &self,
                target: &WorkspaceHookReviewTarget,
                decision: &WorkspaceHookReviewDecision,
                cancel: &CancelToken,
            ) -> CommandAnswer {
                self.asked(json!(["respond", target, decision]), cancel)
                    .map(|answer| command(&answer))
            }

            fn toggle(
                &self,
                target: &WorkspaceHookReviewTarget,
                review_item_id: &str,
                enabled: bool,
                cancel: &CancelToken,
            ) -> ToggleAnswer {
                self.asked(json!(["toggle", target, review_item_id, enabled]), cancel)
                    .map(|answer| WorkspaceHookReviewToggleResult {
                        result: command(&answer),
                        request: answer
                            .get("request")
                            .map(|request| from_value(request.clone()).unwrap()),
                    })
            }

            fn revoke(
                &self,
                target: &WorkspaceHookReviewTarget,
                review_item_ids: &[String],
                cancel: &CancelToken,
            ) -> CommandAnswer {
                self.asked(json!(["revoke", target, review_item_ids]), cancel)
                    .map(|answer| command(&answer))
            }

            fn revoke_current(
                &self,
                target: &WorkspaceHookTrustRevokeTarget,
                cancel: &CancelToken,
            ) -> CommandAnswer {
                self.asked(json!(["revokeCurrent", target]), cancel)
                    .map(|answer| command(&answer))
            }

            fn request_review(
                &self,
                workspace_identity: &str,
                bundle_digest: &str,
                cancel: &CancelToken,
            ) -> CommandAnswer {
                let target = json!({
                    "workspaceIdentity": workspace_identity,
                    "bundleDigest": bundle_digest,
                });
                self.asked(json!(["requestReview", target]), cancel)
                    .map(|answer| command(&answer))
            }

            fn reload_trust(&self, cancel: &CancelToken) -> Result<(), RuntimeError> {
                self.asked(json!(["reloadTrust"]), cancel).map(|_| ())
            }
        }

        fn command_value(result: &WorkspaceHookReviewCommandResult) -> Value {
            match result {
                WorkspaceHookReviewCommandResult::Accepted { review_item_ids } => {
                    json!({ "accepted": true, "reviewItemIds": review_item_ids })
                }
                WorkspaceHookReviewCommandResult::Refused { reason_code } => {
                    json!({ "accepted": false, "reasonCode": reason_code })
                }
            }
        }

        fn toggle_value(answer: &WorkspaceHookReviewToggleResult) -> Value {
            let mut value = command_value(&answer.result);
            if let Some(request) = &answer.request {
                value["request"] = to_value(request).unwrap();
            }
            value
        }

        fn out(answer: Result<Value, RuntimeError>) -> Value {
            match answer {
                Ok(value) => json!({ "value": value }),
                Err(error) => json!({ "error": [error.name(), error.message()] }),
            }
        }

        fn call(app: &ZCodeAppHookReview<'_>, member: &str, input: &Value) -> Value {
            let target = || from_value::<WorkspaceHookReviewTarget>(input.clone()).unwrap();
            let text = |key: &str| input[key].as_str().unwrap().to_string();
            let answer = match member {
                "respondWorkspaceHookReview" => {
                    app.respond_workspace_hook_review(&RespondWorkspaceHookReviewInput {
                        target: target(),
                        decision: from_value(input["decision"].clone()).unwrap(),
                    })
                }
                "toggleWorkspaceHookReviewItem" => {
                    let answer = app.toggle_workspace_hook_review_item(
                        &ToggleWorkspaceHookReviewItemInput {
                            target: target(),
                            review_item_id: text("reviewItemId"),
                            enabled: input["enabled"].as_bool().unwrap(),
                        },
                    );
                    return out(answer.map(|answer| toggle_value(&answer)));
                }
                "revokeWorkspaceHookTrust" => {
                    let input = if input.get("hookDeclarationDigests").is_some() {
                        RevokeWorkspaceHookTrustInput::Current(from_value(input.clone()).unwrap())
                    } else {
                        RevokeWorkspaceHookTrustInput::Review {
                            target: target(),
                            review_item_ids: from_value(input["reviewItemIds"].clone()).unwrap(),
                        }
                    };
                    app.revoke_workspace_hook_trust(&input)
                }
                "requestWorkspaceHookReview" => app.request_workspace_hook_review(
                    &text("workspaceIdentity"),
                    &text("bundleDigest"),
                ),
                "reloadWorkspaceHookTrust" => {
                    return out(app.reload_workspace_hook_trust().map(|()| Value::Null));
                }
                other => panic!("no such member: {other}"),
            };
            out(answer.map(|answer| command_value(&answer)))
        }

        /// lanes/t23/app_hook_review_probe.out: the original's five members on 39 rows, what the
        /// security is asked and what the member answers. One row hands a further field to
        /// `revokeCurrent`, which the port's type cannot hold: it is taken out of the row.
        #[test]
        fn the_hook_review_members_play_the_rows_of_the_original() {
            let record = include_str!("../../../../lanes/t23/app_hook_review_probe.out");
            let life = CancelToken::new();
            life.cancel(CancelReason::Shutdown);
            let mut failures: Vec<(&str, String)> = Vec::new();
            let (mut rows, mut asked, mut dropped) = (0, 0, 0);
            for line in record.lines() {
                let mut row: Value = serde_json::from_str(line).unwrap();
                let double = Double {
                    answer: row["security"].clone(),
                    calls: Mutex::new(Vec::new()),
                    lives: Mutex::new(Vec::new()),
                };
                let app = ZCodeAppHookReview {
                    security: (!row["security"].is_null())
                        .then_some(&double as &dyn HookReviewSecurity),
                    life: life.clone(),
                };
                let answered = call(&app, row["call"].as_str().unwrap(), &row["input"]);

                if row["calls"][0][0] == json!("revokeCurrent") {
                    let target = row["calls"][0][1].as_object_mut().unwrap();
                    dropped += usize::from(target.remove("further").is_some());
                }
                if let Some(request) = row.pointer_mut("/out/value/request") {
                    // The two times are `f64` in the port's type.
                    let typed: WorkspaceHookReviewRequestPayload =
                        from_value(request.take()).unwrap();
                    *request = to_value(typed).unwrap();
                }
                let name = row["case"].as_str().unwrap();
                if answered != row["out"] {
                    failures.push(("answer", format!("{name}: {answered}")));
                }
                let calls = Value::Array(double.calls.into_inner().unwrap());
                if calls != row["calls"] {
                    failures.push(("calls", format!("{name}: {calls}")));
                }
                let lives = double.lives.into_inner().unwrap();
                if lives.contains(&false) {
                    failures.push(("life", name.to_string()));
                }
                rows += 1;
                asked += lives.len();
            }
            let count = |part| failures.iter().filter(|failure| failure.0 == part).count();
            assert!(
                failures.is_empty(),
                "{} failures (answer {}, calls {}, life {}), the first five: {:#?}",
                failures.len(),
                count("answer"),
                count("calls"),
                count("life"),
                &failures[..failures.len().min(5)],
            );
            assert_eq!((rows, asked, dropped), (39, 33, 1));
        }
    }
}

pub use app_object::ZCodeAppObject;

/// The app object that `createZCodeApp` returns, original lines 932 to 936 and 1119 to 1289. It
/// implements `ZCodeApp` (app/types.rs), and nothing makes it.
///
/// NO MEMBER ANSWERS A STUB: 105 of the 116 are built. The other eleven, those of the dynamic
/// workflows, keep the trait's own answer, none: the files they need are not ported.
///
/// None of the types that hold its parts has a debug text, `ZCodeAppWork` neither.
/// `write_prompt_attachment` drops the name of the file, as the original does.
///
/// THE CLOSE, lines 1120 to 1126, is `try { await closeSession } finally { dispose }`:
/// - A guard disposes the model whatever the close of the session did, behind a panic too, and the
///   panic goes on to the caller.
/// - RECORDED DEVIATION: behind the disposal the guard cancels the life of the app, which the
///   original has no name for, so that a toggle that still waits for another one ends. A member of
///   the hook review that is called behind a close answers what a cancelled token gives.
/// - The disposal stores one flag and cannot panic. A handler of the life can: while a panic of the
///   close is on its way, that second one is caught and dropped, for it would end the process;
///   without a first one it goes on to the caller.
/// - A second close finds the session closed and does nothing more. Behind a close that panicked it
///   panics too, because the `Once` of the session facade is poisoned then.
/// - AN OBJECT THAT IS DROPPED WITHOUT A CLOSE leaves the resources of the session as they are: only
///   the parts with a `Drop` of their own end.
///
/// Another difference from the TypeScript: a request that the toggle answers is typed in the port
/// and becomes the JSON value of `ZCodeApp` here. One that cannot be converted is an error with a
/// fixed text.
///
/// The object has no thread and no lock of its own.
mod app_object {
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::Arc;

    use serde::Serialize;
    use serde_json::Value;
    use zc_contracts::skills::index::SkillLoadOutcome;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_core::runtime::methods::context::get_skill_catalog;
    use zc_core::runtime::types::RuntimeError;
    use zc_rt::{CancelReason, CancelToken};

    use super::{ZCodeAppHookReview, ZCodeAppModel, ZCodeAppResume, ZCodeAppWorkspaceHooks};
    use crate::app::session_facade::SessionFacade;
    use crate::app::types::{
        PromptBoundaryOptions, ToggleWorkspaceHookReviewItemInput,
        ToggleWorkspaceHookReviewItemResult,
    };

    /// What the members of the object read, each part made by its own step. Public only until
    /// `create_zcode_app` stands.
    ///
    /// Its parts hold the options and with them an environment: it has no debug text.
    pub struct ZCodeAppObject {
        /// `sessionFacade`, whose `close` is `closeSession`.
        pub session_facade: SessionFacade,
        /// `providerModelRuntime`.
        pub model: ZCodeAppModel,
        /// `workspaceHookRuntimeSecurity`.
        pub workspace_hooks: ZCodeAppWorkspaceHooks,
        /// The life of the app: the token that the security of the hooks was made with.
        pub life: CancelToken,
        /// `prepareUserExecutionBoundary` and `getRuntime`.
        pub resume: Arc<ZCodeAppResume>,
        /// `traceContext`.
        pub trace_context: TraceContext,
        /// The values of the head and the plugins.
        pub head: ZCodeAppHead,
        /// The attachments and the script workflows.
        pub work: ZCodeAppWork,
    }

    /// `finally { providerModelRuntime?.dispose(); }`, then the end of the life of the app: on
    /// every way out of the close.
    struct EndOfApp<'a>(&'a ZCodeAppObject);

    impl Drop for EndOfApp<'_> {
        fn drop(&mut self) {
            self.0.model.dispose();
            let cancel = || self.0.life.cancel(CancelReason::Shutdown);
            let cancelled = catch_unwind(AssertUnwindSafe(cancel));
            if let Err(panic) = cancelled
                && !std::thread::panicking()
            {
                resume_unwind(panic);
            }
        }
    }

    /// The four values of the head, lines 933 to 936, and what the members of the plugins read.
    /// It holds the options of the plugins and with them an environment: it has no debug text.
    pub struct ZCodeAppHead {
        /// `sessionId`.
        pub session_id: zc_contracts::interfaces::shared::SessionId,
        /// `options.additionalDirectories`.
        pub additional_directories: Option<Vec<String>>,
        /// `runtime`: the one the app was made with. A resume that makes another one does not
        /// change it, as the original's object holds the value of line 936.
        pub runtime: Arc<zc_core::runtime::agent_runtime::AgentRuntime>,
        /// `pluginReferenceCatalog`, the answer of `complete_zcode_app_runtime_config`.
        pub plugin_reference_catalog: zc_contracts::plugins::index::PluginReferenceCatalog,
        /// `createPluginFacadeForApp`, line 1279.
        pub plugins: crate::app::plugin_facade::PluginFacade,
    }

    /// The steps whose members the object hands on as they are. It holds the bridge and with it an
    /// environment: it has no debug text.
    pub struct ZCodeAppWork {
        /// What lines 1012 to 1118 close over.
        pub attachments: super::ZCodeAppAttachments,
        /// `scriptWorkflowFacade`, line 1128.
        pub script_workflows: Arc<crate::app::script_workflow_methods::ScriptWorkflowBridge>,
        /// `inputFacade`, lines 805 to 834, whose methods line 1288 spreads into the object.
        pub input: crate::app::input_facade::InputFacade,
        /// `workflowFacade`, line 1127.
        pub workflows: crate::app::workflow_methods::WorkflowFacade,
    }

    impl ZCodeAppWork {
        /// The work of its parts.
        pub fn new(
            attachments: super::ZCodeAppAttachments,
            script_workflows: Arc<crate::app::script_workflow_methods::ScriptWorkflowBridge>,
            input: crate::app::input_facade::InputFacade,
            workflows: crate::app::workflow_methods::WorkflowFacade,
        ) -> Self {
            Self {
                attachments,
                script_workflows,
                input,
                workflows,
            }
        }
    }

    impl ZCodeAppObject {
        /// The object of its parts. The last two are one pair.
        pub fn from_parts(
            session_facade: SessionFacade,
            model: ZCodeAppModel,
            workspace_hooks: ZCodeAppWorkspaceHooks,
            life: CancelToken,
            resume: Arc<ZCodeAppResume>,
            trace_context: TraceContext,
            (head, work): (ZCodeAppHead, ZCodeAppWork),
        ) -> Self {
            Self {
                session_facade,
                model,
                workspace_hooks,
                life,
                resume,
                trace_context,
                head,
                work,
            }
        }

        /// `close()`, line 1120.
        pub fn close(&self) {
            let _end = EndOfApp(self);
            self.session_facade.close();
        }

        /// `getSkillCatalog()`, line 1281. The catalog belongs to what the context finds when it
        /// starts: a cold resume restores the bounds of the session first, then the snapshot of
        /// the new runtime is read. Nothing scans the old directory past the resume.
        pub fn get_skill_catalog(&self) -> Result<SkillLoadOutcome, RuntimeError> {
            let boundary = PromptBoundaryOptions {
                trace_context: Some(self.trace_context.clone()),
                ..PromptBoundaryOptions::default()
            };
            self.resume
                .prepare_user_execution_boundary(Some(&boundary))?;
            let runtime = self.resume.get_runtime()?;
            get_skill_catalog(&runtime, &self.trace_context)
        }

        /// `toggleWorkspaceHookReviewItem(input)`, line 956.
        pub fn toggle_workspace_hook_review_item(
            &self,
            input: &ToggleWorkspaceHookReviewItemInput,
        ) -> Result<ToggleWorkspaceHookReviewItemResult, RuntimeError> {
            let security = self
                .workspace_hooks
                .workspace_hook_runtime_security
                .as_ref();
            let review = ZCodeAppHookReview::new(security, &self.life);
            let answer = review.toggle_workspace_hook_review_item(input)?;
            Ok(ToggleWorkspaceHookReviewItemResult {
                result: answer.result,
                request: answer.request.as_ref().map(request_value).transpose()?,
            })
        }
    }

    /// `impl ZCodeApp for ZCodeAppObject`. The eleven members of the dynamic workflows are absent
    /// here and keep the trait's own answer, none.
    mod members {
        use std::sync::Arc;

        use serde_json::{Map, Value};
        use zc_contracts::config::index::{SupportedLocale, UiLocale, UiThemePreference};
        use zc_contracts::interfaces::input_history_port::{InputHistoryEntry, InputHistoryKind};
        use zc_contracts::interfaces::mcp_port::{
            McpAppConnection, McpAppConnectionListener, McpListResourceTemplatesResult,
            McpListResourcesResult, McpReadResourceResult, McpServerStatus, McpToolCallResult,
            McpUnsubscribe,
        };
        use zc_contracts::interfaces::session_port::{
            BackgroundTaskCancelResult, CollaborationMode, PortError, TurnSteerResult,
        };
        use zc_contracts::interfaces::shared::{JsRecord, MessageId, SessionId};
        use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactReadResult;
        use zc_contracts::model::model::ModelSelection;
        use zc_contracts::plugins::index::{PluginLoadOutcome, PluginReferenceCatalog};
        use zc_contracts::skills::index::SkillLoadOutcome;
        use zc_contracts::tools::target::{GoalStatus, SessionGoal};
        use zc_contracts::tools::todo::TodoItem;
        use zc_contracts::tracing::tracer::TraceContext;
        use zc_contracts::workflow::index::{WorkflowEvent, WorkflowRunListItem};
        use zc_core::mcp::app_tools::{McpAppProvidedToolDefinition, McpAppProvidedToolExecutor};
        use zc_core::runtime::agent_runtime::AgentRuntime;
        use zc_core::runtime::internal_methods::FollowupMode;
        use zc_core::runtime::internal_turn_methods::ListWorkspaceCheckpointsOptions;
        use zc_core::runtime::methods::sample_model::{SampleModelInput, SampleModelOptions};
        use zc_core::runtime::methods::workspace_generate_text::{
            ModelConnectivityTestInput, WorkspaceGenerateTextInput, WorkspaceGenerateTextResult,
            WorkspaceModelCallOptions,
        };
        use zc_core::runtime::types::{
            ResumeSessionResult, RuntimeError, TurnResult, WorkspaceCheckpointSummary,
            WorkspaceForkResult,
        };
        use zc_rt::CancelToken;
        use zc_shared::background_bash_output::BackgroundBashOutputResult;
        use zc_shared::mcp_apps::contract::McpAppsToolVisibility;
        use zc_shared::mcp_apps::sampling::McpAppsSamplingResult;
        use zc_shared::zcode_protocol::index::ZCodeSessionSubagentsResult;

        use super::{ZCodeAppHookReview, ZCodeAppObject};
        use crate::app::input_facade::RemoveQueueItemOptions;
        use crate::app::session_facade::{
            ModelRequest, SetModeResult, SetModelResult, SetTargetOptions, SetThoughtLevelResult,
        };
        use crate::app::subagent_observation::SubagentTranscriptSnapshot;
        use crate::app::types::{
            PromptAttachmentContent, PromptAttachmentInput, PromptAttachmentPreviewSource,
            PromptAttachmentStat, PromptInput, RespondWorkspaceHookReviewInput, ResumeOptions,
            RevokeWorkspaceHookTrustInput, RunWorkflowScriptInput, SendInputOptions,
            SendInputResult, SetLocaleResult, SteerTurnOptions, SubmitPromptOptions,
            ToggleWorkspaceHookReviewItemInput, ToggleWorkspaceHookReviewItemResult,
            WorkflowCommandOutcome, ZCodeApp, ZCodeModelOption, ZCodePluginSetResult,
            ZCodePluginUninstallResult,
        };
        use crate::app::workflow_methods::{
            WorkflowOptions, WorkflowRetryOptions, WorkflowStartInput,
        };
        use crate::app::workspace_hook_review_types::WorkspaceHookReviewCommandResult;
        use crate::session_transcript::SessionTranscriptMessage;
        use zc_adapters::plugins::source_errors::PluginError;

        /// The step of the hook review over the security of the app and its life.
        fn review(object: &ZCodeAppObject) -> ZCodeAppHookReview<'_> {
            let hooks = &object.workspace_hooks;
            let security = hooks.workspace_hook_runtime_security.as_ref();
            ZCodeAppHookReview::new(security, &object.life)
        }

        impl ZCodeApp for ZCodeAppObject {
            // The head, lines 933 to 936.

            fn session_id(&self) -> &SessionId {
                &self.head.session_id
            }

            fn additional_directories(&self) -> Option<&[String]> {
                self.head.additional_directories.as_deref()
            }

            fn trace_id(&self) -> &str {
                &self.trace_context.trace_id
            }

            fn runtime(&self) -> &Arc<AgentRuntime> {
                &self.head.runtime
            }

            // The review of the hooks and the retention switch, lines 937 to 1011.

            fn respond_workspace_hook_review(
                &self,
                input: &RespondWorkspaceHookReviewInput,
            ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
                review(self).respond_workspace_hook_review(input)
            }

            fn toggle_workspace_hook_review_item(
                &self,
                input: &ToggleWorkspaceHookReviewItemInput,
            ) -> Result<ToggleWorkspaceHookReviewItemResult, RuntimeError> {
                ZCodeAppObject::toggle_workspace_hook_review_item(self, input)
            }

            fn revoke_workspace_hook_trust(
                &self,
                input: &RevokeWorkspaceHookTrustInput,
            ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
                review(self).revoke_workspace_hook_trust(input)
            }

            fn request_workspace_hook_review(
                &self,
                workspace_identity: &str,
                bundle_digest: &str,
            ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
                review(self).request_workspace_hook_review(workspace_identity, bundle_digest)
            }

            fn reload_workspace_hook_trust(&self) -> Result<(), RuntimeError> {
                review(self).reload_workspace_hook_trust()
            }

            fn set_model_io_full_retention_enabled(&self, enabled: bool) {
                self.model.set_model_io_full_retention_enabled(enabled);
            }

            // The close, the plugins, the two catalogs and the resume, lines 1120 and 1279 to 1287.

            fn close(&self) {
                ZCodeAppObject::close(self);
            }

            fn list_plugins(&self) -> Result<PluginLoadOutcome, PluginError> {
                self.head.plugins.list_plugins()
            }

            fn set_plugin_enabled(
                &self,
                plugin: &str,
                enabled: bool,
            ) -> Result<ZCodePluginSetResult, PluginError> {
                self.head.plugins.set_plugin_enabled(plugin, enabled)
            }

            fn uninstall_plugin(
                &self,
                plugin: &str,
            ) -> Result<ZCodePluginUninstallResult, PluginError> {
                self.head.plugins.uninstall_plugin(plugin)
            }

            fn get_plugin_reference_catalog(&self) -> &PluginReferenceCatalog {
                &self.head.plugin_reference_catalog
            }

            fn get_skill_catalog(&self) -> Result<SkillLoadOutcome, RuntimeError> {
                ZCodeAppObject::get_skill_catalog(self)
            }

            fn resume(
                &self,
                options: Option<ResumeOptions>,
            ) -> Result<ResumeSessionResult, RuntimeError> {
                self.resume.resume_from_store(options.as_ref())
            }

            // The attachments, lines 1012 to 1118.

            fn read_tool_result_artifact(
                &self,
                uri: &str,
            ) -> Result<ToolArtifactReadResult, RuntimeError> {
                self.work.attachments.read_tool_result_artifact(uri)
            }

            /// The name of the file is dropped: lines 1014 to 1041 read `input.mime` and
            /// `input.bytes` alone.
            fn write_prompt_attachment(
                &self,
                _file_name: &str,
                mime: &str,
                bytes: &[u8],
            ) -> Result<String, RuntimeError> {
                self.work.attachments.write_prompt_attachment(mime, bytes)
            }

            fn read_prompt_attachment(
                &self,
                input: &PromptAttachmentInput,
                max_bytes: i64,
            ) -> Result<PromptAttachmentContent, RuntimeError> {
                let attachments = &self.work.attachments;
                attachments.read_prompt_attachment(input, max_bytes)
            }

            fn stat_prompt_attachment(
                &self,
                input: &PromptAttachmentInput,
            ) -> Result<PromptAttachmentStat, RuntimeError> {
                self.work.attachments.stat_prompt_attachment(input)
            }

            fn resolve_prompt_attachment_preview_source(
                &self,
                input: &PromptAttachmentInput,
            ) -> Result<PromptAttachmentPreviewSource, RuntimeError> {
                let attachments = &self.work.attachments;
                attachments.resolve_prompt_attachment_preview_source(input)
            }

            // The session.
            // The session, line 1119: what it is, its transcripts and its goal. The rest stands
            // further down.

            fn get_mode(&self) -> CollaborationMode {
                self.session_facade.get_mode()
            }

            fn get_model(&self) -> String {
                self.session_facade.get_model()
            }

            fn get_current_model_option(&self) -> Option<ZCodeModelOption> {
                self.session_facade.get_current_model_option()
            }

            fn get_model_option(&self, selection: &ModelSelection) -> Option<ZCodeModelOption> {
                self.session_facade.get_model_option(selection)
            }

            fn get_locale(&self) -> SupportedLocale {
                self.session_facade.get_locale()
            }

            fn get_theme(&self) -> UiThemePreference {
                self.session_facade.get_theme()
            }

            fn get_default_thought_level(&self) -> Option<String> {
                self.session_facade.get_default_thought_level()
            }

            fn get_thought_level(&self) -> Option<String> {
                self.session_facade.get_thought_level()
            }

            fn load_session_transcript(
                &self,
            ) -> Result<Vec<SessionTranscriptMessage>, RuntimeError> {
                self.session_facade.load_session_transcript()
            }

            fn read_subagents(
                &self,
                ended_cursor: Option<&str>,
                ended_limit: Option<i64>,
            ) -> Result<ZCodeSessionSubagentsResult, PortError> {
                let subagents = &self.session_facade.subagents;
                subagents.read_subagents(ended_cursor, ended_limit)
            }

            fn read_subagent_transcript(
                &self,
                child_session_id: &str,
            ) -> Result<SubagentTranscriptSnapshot, PortError> {
                let subagents = &self.session_facade.subagents;
                subagents.read_subagent_transcript(child_session_id)
            }

            fn read_todos(&self) -> Result<Vec<TodoItem>, RuntimeError> {
                self.session_facade.read_todos()
            }

            fn read_target(&self) -> Result<Option<SessionGoal>, RuntimeError> {
                self.session_facade.read_target()
            }

            fn set_custom_session_title(
                &self,
                title: String,
                trace_context: Option<TraceContext>,
            ) -> Result<(), RuntimeError> {
                self.session_facade
                    .set_custom_session_title(title, trace_context)
            }

            fn set_target(&self, input: SetTargetOptions) -> Result<SessionGoal, RuntimeError> {
                self.session_facade.set_target(input)
            }

            fn update_target_status(
                &self,
                status: GoalStatus,
            ) -> Result<Option<SessionGoal>, RuntimeError> {
                self.session_facade.update_target_status(status)
            }

            fn clear_target(&self) -> Result<bool, RuntimeError> {
                self.session_facade.clear_target()
            }

            // The input, line 1288: the target and the history. The rest stands at the end.

            fn continue_active_target(
                &self,
                options: Option<SubmitPromptOptions>,
            ) -> Result<Option<TurnResult>, RuntimeError> {
                self.work.input.continue_active_target(options)
            }

            fn record_input_history(
                &self,
                input: &PromptInput,
                kind: Option<InputHistoryKind>,
            ) -> Option<InputHistoryEntry> {
                self.work.input.record_input_history(input, kind)
            }

            fn recall_previous_input_history(
                &self,
                skip: Option<i64>,
            ) -> Result<Option<InputHistoryEntry>, RuntimeError> {
                self.work.input.recall_previous_input_history(skip)
            }

            // The session's MCP servers, line 1119.

            fn list_mcp_servers(&self) -> Result<JsRecord<McpServerStatus>, RuntimeError> {
                self.session_facade.list_mcp_servers()
            }

            fn connect_mcp_server(
                &self,
                name: &str,
                cancel: &CancelToken,
            ) -> Result<McpServerStatus, RuntimeError> {
                self.session_facade.connect_mcp_server(name, cancel)
            }

            fn disconnect_mcp_server(
                &self,
                name: &str,
            ) -> Result<Option<McpServerStatus>, RuntimeError> {
                self.session_facade.disconnect_mcp_server(name)
            }

            fn read_mcp_resource(
                &self,
                server_name: &str,
                uri: &str,
                cancel: &CancelToken,
            ) -> Result<McpReadResourceResult, RuntimeError> {
                self.session_facade
                    .read_mcp_resource(server_name, uri, cancel)
            }

            /// The facade has one function for both.
            fn read_mcp_resource_for_ui(
                &self,
                server_name: &str,
                uri: &str,
                cancel: &CancelToken,
            ) -> Result<McpReadResourceResult, RuntimeError> {
                self.session_facade
                    .read_mcp_resource(server_name, uri, cancel)
            }

            fn on_mcp_app_connection_invalidated(
                &self,
                name: &str,
                listener: McpAppConnectionListener,
            ) -> Result<Option<McpUnsubscribe>, RuntimeError> {
                self.session_facade
                    .on_mcp_app_connection_invalidated(name, listener)
            }

            fn get_mcp_app_connection_snapshot(
                &self,
                name: &str,
            ) -> Result<Option<McpAppConnection>, RuntimeError> {
                self.session_facade.get_mcp_app_connection_snapshot(name)
            }

            fn wait_for_mcp_app_connection(
                &self,
                name: &str,
                cancel: &CancelToken,
            ) -> Result<Option<McpAppConnection>, RuntimeError> {
                self.session_facade
                    .wait_for_mcp_app_connection(name, cancel)
            }

            fn call_mcp_tool_for_ui(
                &self,
                server_name: &str,
                tool_name: &str,
                arguments: Option<Map<String, Value>>,
                cancel: &CancelToken,
            ) -> Result<McpToolCallResult, RuntimeError> {
                self.session_facade
                    .call_mcp_tool_for_ui(server_name, tool_name, arguments, cancel)
            }

            fn get_mcp_tool_visibility(
                &self,
                server_name: &str,
                tool_name: &str,
            ) -> Result<Option<Vec<McpAppsToolVisibility>>, RuntimeError> {
                self.session_facade
                    .get_mcp_tool_visibility(server_name, tool_name)
            }

            fn replace_mcp_app_provided_tools(
                &self,
                definitions: Vec<McpAppProvidedToolDefinition>,
                execute: McpAppProvidedToolExecutor,
            ) -> Vec<String> {
                self.session_facade
                    .replace_mcp_app_provided_tools(definitions, execute)
            }

            fn list_mcp_resources_for_ui(
                &self,
                server_name: &str,
                cursor: Option<&str>,
                cancel: &CancelToken,
            ) -> Result<McpListResourcesResult, RuntimeError> {
                self.session_facade
                    .list_mcp_resources_for_ui(server_name, cursor, cancel)
            }

            fn list_mcp_resource_templates_for_ui(
                &self,
                server_name: &str,
                cursor: Option<&str>,
                cancel: &CancelToken,
            ) -> Result<McpListResourceTemplatesResult, RuntimeError> {
                self.session_facade
                    .list_mcp_resource_templates_for_ui(server_name, cursor, cancel)
            }

            fn subscribe_mcp_resource_for_ui(
                &self,
                server_name: &str,
                uri: &str,
                subscriber_key: &str,
                cancel: &CancelToken,
            ) -> Result<(), RuntimeError> {
                let facade = &self.session_facade;
                facade.subscribe_mcp_resource_for_ui(server_name, uri, subscriber_key, cancel)
            }

            fn unsubscribe_mcp_resource_for_ui(
                &self,
                server_name: &str,
                uri: &str,
                subscriber_key: &str,
                cancel: &CancelToken,
            ) -> Result<(), RuntimeError> {
                let facade = &self.session_facade;
                facade.unsubscribe_mcp_resource_for_ui(server_name, uri, subscriber_key, cancel)
            }

            fn unsubscribe_mcp_resources_for_ui(
                &self,
                subscriber_key_prefix: &str,
            ) -> Result<i64, RuntimeError> {
                self.session_facade
                    .unsubscribe_mcp_resources_for_ui(subscriber_key_prefix)
            }

            fn list_models(&self) -> Vec<ZCodeModelOption> {
                self.session_facade.list_models()
            }

            fn list_thought_levels(&self) -> Vec<String> {
                self.session_facade.list_thought_levels()
            }

            fn read_background_bash_output(
                &self,
                work_id: &str,
                session_id: Option<&SessionId>,
            ) -> Result<BackgroundBashOutputResult, RuntimeError> {
                self.session_facade
                    .read_background_bash_output(work_id, session_id)
            }

            fn cancel_background_task(
                &self,
                task_id: &str,
                trace_context: Option<TraceContext>,
            ) -> Result<BackgroundTaskCancelResult, RuntimeError> {
                self.session_facade
                    .cancel_background_task(task_id, trace_context)
            }

            fn list_checkpoints(
                &self,
                options: Option<ListWorkspaceCheckpointsOptions>,
            ) -> Result<Vec<WorkspaceCheckpointSummary>, RuntimeError> {
                self.session_facade.list_checkpoints(options)
            }

            fn fork_from_checkpoint(
                &self,
                target_checkpoint_id: Option<String>,
                target_message_id: Option<MessageId>,
                trace_context: Option<TraceContext>,
            ) -> Result<WorkspaceForkResult, RuntimeError> {
                let facade = &self.session_facade;
                facade.fork_from_checkpoint(target_checkpoint_id, target_message_id, trace_context)
            }

            fn sample_model(
                &self,
                input: SampleModelInput,
                options: SampleModelOptions,
            ) -> Result<McpAppsSamplingResult, RuntimeError> {
                self.session_facade.sample_model(input, options)
            }

            fn generate_workspace_text(
                &self,
                input: WorkspaceGenerateTextInput,
                options: WorkspaceModelCallOptions,
            ) -> Result<WorkspaceGenerateTextResult, RuntimeError> {
                self.session_facade.generate_workspace_text(input, options)
            }

            fn test_model_connectivity(
                &self,
                input: ModelConnectivityTestInput,
                options: WorkspaceModelCallOptions,
            ) -> Result<(), RuntimeError> {
                self.session_facade.test_model_connectivity(input, options)
            }

            fn set_mode(&self, mode: CollaborationMode) -> Result<SetModeResult, RuntimeError> {
                self.session_facade.set_mode(mode)
            }

            fn set_model(
                &self,
                request: &ModelRequest,
                transient: bool,
            ) -> Result<SetModelResult, RuntimeError> {
                self.session_facade.set_model(request, transient)
            }

            fn set_thought_level(
                &self,
                level: &str,
            ) -> Result<SetThoughtLevelResult, RuntimeError> {
                self.session_facade.set_thought_level(level)
            }

            fn set_locale(&self, locale: UiLocale) -> Result<SetLocaleResult, RuntimeError> {
                self.session_facade.set_locale(locale)
            }

            // The command workflows, line 1127.

            fn expert_workflow_status(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
                self.work.workflows.expert_workflow_status(options)
            }

            fn workflow_status(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
                self.work.workflows.workflow_status(options)
            }

            fn retry_workflow(&self, options: &WorkflowRetryOptions) -> WorkflowCommandOutcome {
                self.work.workflows.retry_workflow(options)
            }

            fn list_expert_workflows(
                &self,
                options: &WorkflowOptions,
            ) -> Result<Vec<WorkflowRunListItem>, RuntimeError> {
                self.work.workflows.list_expert_workflows(options)
            }

            fn list_workflows(
                &self,
                options: &WorkflowOptions,
            ) -> Result<Vec<WorkflowRunListItem>, RuntimeError> {
                self.work.workflows.list_workflows(options)
            }

            fn read_expert_workflow_events(
                &self,
                run_id: &str,
                limit: Option<i64>,
                abort_signal: Option<&CancelToken>,
            ) -> Result<Vec<WorkflowEvent>, RuntimeError> {
                let workflows = &self.work.workflows;
                workflows.read_expert_workflow_events(run_id, limit, abort_signal)
            }

            fn read_workflow_events(
                &self,
                run_id: &str,
                limit: Option<i64>,
                abort_signal: Option<&CancelToken>,
            ) -> Result<Vec<WorkflowEvent>, RuntimeError> {
                let workflows = &self.work.workflows;
                workflows.read_workflow_events(run_id, limit, abort_signal)
            }

            fn resume_expert_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
                self.work.workflows.resume_expert_workflow(options)
            }

            fn resume_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
                self.work.workflows.resume_workflow(options)
            }

            fn stop_expert_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
                self.work.workflows.stop_expert_workflow(options)
            }

            fn stop_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
                self.work.workflows.stop_workflow(options)
            }

            fn run_expert_workflow_background(
                &self,
                input: &WorkflowStartInput,
                options: &WorkflowOptions,
            ) -> WorkflowCommandOutcome {
                let workflows = &self.work.workflows;
                workflows.run_expert_workflow_background(input, options)
            }

            fn run_workflow_background(
                &self,
                input: &WorkflowStartInput,
                options: &WorkflowOptions,
            ) -> WorkflowCommandOutcome {
                self.work.workflows.run_workflow_background(input, options)
            }

            fn run_expert_workflow(
                &self,
                input: &WorkflowStartInput,
                options: &WorkflowOptions,
            ) -> WorkflowCommandOutcome {
                self.work.workflows.run_expert_workflow(input, options)
            }

            fn run_workflow(
                &self,
                input: &WorkflowStartInput,
                options: &WorkflowOptions,
            ) -> WorkflowCommandOutcome {
                self.work.workflows.run_workflow(input, options)
            }

            // The script workflows, line 1128.

            fn validate_workflow_script(
                &self,
                script_path: &str,
                cancel: &CancelToken,
            ) -> WorkflowCommandOutcome {
                let bridge = &self.work.script_workflows;
                bridge.validate_workflow_script(script_path, cancel)
            }

            fn run_workflow_script(
                &self,
                input: &RunWorkflowScriptInput,
                options: Option<&SubmitPromptOptions>,
            ) -> WorkflowCommandOutcome {
                let bridge = &self.work.script_workflows;
                bridge.run_workflow_script(input, options)
            }

            fn resume_workflow_script(
                &self,
                run_id: &str,
                options: Option<&SubmitPromptOptions>,
            ) -> WorkflowCommandOutcome {
                let bridge = &self.work.script_workflows;
                bridge.resume_workflow_script(run_id, options)
            }

            fn script_workflow_status(&self, run_id: Option<&str>) -> WorkflowCommandOutcome {
                self.work.script_workflows.script_workflow_status(run_id)
            }

            fn list_script_workflows(&self, limit: Option<i64>) -> WorkflowCommandOutcome {
                self.work.script_workflows.list_script_workflows(limit)
            }

            // The input, line 1288.

            fn send_input(
                &self,
                input: &PromptInput,
                options: Option<SendInputOptions>,
            ) -> Result<SendInputResult, RuntimeError> {
                self.work.input.send_input(input, options)
            }

            fn enqueue_deferred_input(
                &self,
                input: &str,
                options: Option<SteerTurnOptions>,
            ) -> Result<TurnSteerResult, RuntimeError> {
                self.work.input.enqueue_deferred_input(input, options)
            }

            fn steer_turn(
                &self,
                input: &str,
                options: Option<SteerTurnOptions>,
            ) -> Result<TurnSteerResult, RuntimeError> {
                self.work.input.steer_turn(input, options)
            }

            fn remove_queue_item(
                &self,
                pending_input_id: &str,
                options: Option<RemoveQueueItemOptions>,
            ) -> Result<bool, RuntimeError> {
                self.work.input.remove_queue_item(pending_input_id, options)
            }

            fn reserve_queue_item(
                &self,
                pending_input_id: &str,
                reservation_id: &str,
                trace_context: Option<&TraceContext>,
            ) -> Result<bool, RuntimeError> {
                let input = &self.work.input;
                input.reserve_queue_item(pending_input_id, reservation_id, trace_context)
            }

            fn mark_queue_item_promoting(
                &self,
                pending_input_id: &str,
                reservation_id: &str,
                trace_context: Option<&TraceContext>,
            ) -> Result<bool, RuntimeError> {
                let input = &self.work.input;
                input.mark_queue_item_promoting(pending_input_id, reservation_id, trace_context)
            }

            fn release_queue_item_reservation(
                &self,
                pending_input_id: &str,
                reservation_id: &str,
                trace_context: Option<&TraceContext>,
            ) -> Result<bool, RuntimeError> {
                let input = &self.work.input;
                input.release_queue_item_reservation(
                    pending_input_id,
                    reservation_id,
                    trace_context,
                )
            }

            fn edit_queue_item(
                &self,
                pending_input_id: &str,
                new_text: &str,
                trace_context: Option<&TraceContext>,
            ) -> Result<bool, RuntimeError> {
                let input = &self.work.input;
                input.edit_queue_item(pending_input_id, new_text, trace_context)
            }

            fn reorder_queue_item(
                &self,
                pending_input_id: &str,
                before_pending_input_id: Option<&str>,
                trace_context: Option<&TraceContext>,
            ) -> Result<bool, RuntimeError> {
                let input = &self.work.input;
                input.reorder_queue_item(pending_input_id, before_pending_input_id, trace_context)
            }

            fn clear_queue_items(
                &self,
                trace_context: Option<&TraceContext>,
            ) -> Result<usize, RuntimeError> {
                self.work.input.clear_queue_items(trace_context)
            }

            fn set_queue_auto_drain(
                &self,
                auto_drain: bool,
                trace_context: Option<&TraceContext>,
            ) -> Result<(), RuntimeError> {
                let input = &self.work.input;
                input.set_queue_auto_drain(auto_drain, trace_context)
            }

            fn complete_external_queue_drain(&self) {
                self.work.input.complete_external_queue_drain();
            }

            fn set_followup_mode(
                &self,
                mode: FollowupMode,
                trace_context: Option<&TraceContext>,
            ) -> Result<(), RuntimeError> {
                self.work.input.set_followup_mode(mode, trace_context)
            }

            fn submit_prompt(
                &self,
                prompt: &PromptInput,
                options: Option<SubmitPromptOptions>,
            ) -> Result<TurnResult, RuntimeError> {
                self.work.input.submit_prompt(prompt, options)
            }
        }
    }

    /// The JSON value of a request of the review. The error quotes nothing of it.
    pub(super) fn request_value(request: &impl Serialize) -> Result<Value, RuntimeError> {
        serde_json::to_value(request).map_err(|_| {
            RuntimeError::new("The request of the workspace hook review could not be converted.")
        })
    }
}

#[cfg(test)]
mod host_tests {
    use zc_rt::RtResult;
    use zc_rt::child::ChildOutput;

    use super::*;
    use crate::app::runtime_config::tests::scratch;
    use crate::app::script_workflow_process::StartedScriptWorkflowChild;
    use crate::plugins::tests::plugins_host;

    /// Stands where a program would be started.
    struct NoProgram;

    impl ScriptWorkflowChildStarter for NoProgram {
        fn start(&self, _: &str) -> RtResult<StartedScriptWorkflowChild> {
            panic!("a child is started");
        }
    }

    impl MetaEvaluator for NoProgram {
        fn evaluate(&self, _: Vec<u8>, _: &CancelToken) -> RtResult<ChildOutput> {
            panic!("a meta is evaluated");
        }
    }

    /// An invented process whose home and plugins lie below `root`.
    pub(super) fn host(root: &str) -> ZCodeAppHost {
        ZCodeAppHost {
            env: EnvRecord::from([("THE".to_string(), "PROCESS'S".to_string())]),
            home: format!("{root}/home"),
            intl_locale: Some("en-GB".to_string()),
            startup_clock: Arc::new(|| 7.0),
            cwd: format!("{root}/process"),
            available_parallelism: 6,
            plugins_host: Arc::new(plugins_host(root)),
            clock: Arc::new(SystemClock::new()),
            random: Arc::new(|| 1),
            threads: Registry::new(),
            child_starter: Arc::new(NoProgram),
            meta_evaluator: Arc::new(NoProgram),
            random_uuid: Arc::new(|| "uuid".to_string()),
        }
    }

    #[test]
    fn the_host_lends_the_steps_its_process() {
        let host = host(&scratch("app-host"));
        let process = host.process();
        let checks = [
            ("env", *process.env == host.env),
            ("home", process.home == host.home),
            ("intl_locale", process.intl_locale == Some("en-GB")),
            ("startup_clock", (process.startup_clock)() == 7.0),
            ("cwd", process.cwd == host.cwd),
            ("available_parallelism", process.available_parallelism == 6),
        ];
        let wrong = checks.iter().filter(|(_, right)| !right);
        let wrong: Vec<&str> = wrong.map(|(name, _)| *name).collect();
        assert!(wrong.is_empty(), "{} of 6: {wrong:?}", wrong.len());
    }
}

#[cfg(test)]
mod input_tests {
    use std::path::Path;
    use std::sync::Mutex;

    use zc_adapters::model::runner::AiSdkModelAdapter;
    use zc_contracts::interfaces::input_history_port::{
        InputHistoryEntry, RecallPreviousInputHistoryInput, RecordInputHistoryInput,
    };
    use zc_contracts::interfaces::session_port::{PortError, SessionEventSink, TurnSteerResult};
    use zc_contracts::logging::logger::{LogContext, LogLevel};
    use zc_core::agent::turn_state::TurnAttachment;
    use zc_core::runtime::internal_methods::{
        EditPendingInputByIdOptions, PendingInputReservationOptions, RemovePendingInputByIdOptions,
        ReorderPendingInputOptions, SetFollowupModeOptions, SetQueueAutoDrainOptions,
        SteerInputArg, Unsubscribe,
    };
    use zc_core::runtime::types::{
        ContinueActiveTargetLoopOptions, ExecuteTurnOptions, PromptAdmissionOptions,
        PromptAdmissionReceipt, RuntimeError, TurnResult,
    };
    use zc_shared::data_root::{ZCODE_DATA_ROOT_DIR_NAME, port_names};
    use zc_shared::project_names::PROJECT_DIR_NAME;

    use super::*;
    use crate::app::input_facade::InputFacadeRuntime;
    use crate::app::runtime_config::tests::{options, scratch};
    use crate::app::types::{PrepareUserExecutionBoundary, PromptInput};
    use crate::model_config::{
        RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
    };
    use crate::model_factory::{CreateModelAdapterOptions, create_model_adapter};
    use crate::plugins::tests::{plugins_host, write_files};
    use crate::runtime_platform_headers::RuntimePlatformFacts;

    /// The rows of the original (node 26; its own 24.14.0 is not measured).
    const ROWS: &str = include_str!("../../../../lanes/t23/app_input_probe.out");

    /// What the doubles of a row are called with, in its order.
    #[derive(Clone, Default)]
    struct Told(Arc<Mutex<Vec<Value>>>);

    impl Told {
        fn add(&self, entry: Value) {
            self.0.lock().expect("the log").push(entry);
        }
        fn take(&self) -> Vec<Value> {
            std::mem::take(&mut *self.0.lock().expect("the log"))
        }
    }

    /// A logger that tells its label, which a child extends.
    struct Labelled {
        label: String,
        told: Told,
    }

    impl Logger for Labelled {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.told
                .add(json!(["debug", self.label, message, context]));
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.told.add(json!(["info", self.label, message, context]));
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.told.add(json!(["warn", self.label, message, context]));
        }
        fn error(
            &self,
            message: &str,
            _: Option<&(dyn Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            self.told
                .add(json!(["error", self.label, message, context]));
        }
        fn child(&self, context: &LogContext) -> Arc<dyn Logger> {
            self.told.add(json!(["child", self.label, context]));
            Arc::new(Labelled {
                label: format!("{}.child", self.label),
                told: self.told.clone(),
            })
        }
    }

    /// A factory that tells of the cleanup it is asked to schedule, and removes nothing.
    struct Factory {
        cleanup: bool,
        told: Told,
    }

    impl LoggerFactory for Factory {
        fn create_logger(&self, _: &str) -> Arc<dyn Logger> {
            unreachable!("the range makes no logger")
        }
        fn with_context(&self, _: &LogContext) -> Arc<dyn Logger> {
            unreachable!("the range makes no logger")
        }
        fn set_level(&self, _: LogLevel) {
            unreachable!("the range sets no level")
        }
        fn schedule_log_retention_cleanup(
            &self,
        ) -> Option<Box<dyn Fn(Option<Arc<dyn Logger>>) + '_>> {
            self.cleanup.then(|| {
                Box::new(|logger: Option<Arc<dyn Logger>>| {
                    // The label of the logger that arrives is told by a child made of it.
                    let before = self.told.take();
                    logger.expect("a logger").child(&LogContext::default());
                    let label = self.told.take()[0][1].clone();
                    before.into_iter().for_each(|entry| self.told.add(entry));
                    self.told.add(json!(["cleanup", label]));
                }) as Box<dyn Fn(Option<Arc<dyn Logger>>) + '_>
            })
        }
    }

    impl InputHistoryStorePort for Told {
        fn record_input_history(
            &self,
            input: RecordInputHistoryInput,
        ) -> Result<Option<InputHistoryEntry>, PortError> {
            self.add(json!(["recordInputHistory", input]));
            Ok(None)
        }
        fn recall_previous_input_history(
            &self,
            _: RecallPreviousInputHistoryInput,
        ) -> Result<Option<InputHistoryEntry>, PortError> {
            unreachable!("no history is recalled")
        }
    }

    /// The runtime of the turns: it tells what it is asked to run, and runs nothing.
    impl InputFacadeRuntime for Told {
        fn get_project_id(&self) -> ProjectId {
            "project_a".into()
        }
        fn subscribe_events(&self, _: Arc<dyn SessionEventSink>) -> Unsubscribe {
            unreachable!("no row listens")
        }
        fn execute_turn(
            &self,
            input: &str,
            attachments: Option<Vec<TurnAttachment>>,
            options: Option<ExecuteTurnOptions>,
        ) -> Result<TurnResult, RuntimeError> {
            assert!(attachments.is_none(), "no row has an attachment");
            let given = options.expect("the options").base;
            self.add(json!([
                "executeTurn",
                input,
                null,
                given.display_input,
                given.trace_context
            ]));
            Err(RuntimeError::new("no turn runs"))
        }
        fn admit_prompt(
            &self,
            _: &str,
            _: Option<Vec<TurnAttachment>>,
            _: Option<PromptAdmissionOptions>,
        ) -> Result<PromptAdmissionReceipt, RuntimeError> {
            unreachable!()
        }
        fn enqueue_deferred_input(
            &self,
            _: SteerInputArg,
        ) -> Result<TurnSteerResult, RuntimeError> {
            unreachable!()
        }
        fn steer_turn(&self, _: SteerInputArg) -> Result<TurnSteerResult, RuntimeError> {
            unreachable!()
        }
        fn continue_active_target_loop(
            &self,
            _: ContinueActiveTargetLoopOptions,
        ) -> Result<Option<TurnResult>, RuntimeError> {
            unreachable!()
        }
        fn remove_pending_input_by_id(
            &self,
            _: RemovePendingInputByIdOptions,
        ) -> Result<bool, RuntimeError> {
            unreachable!()
        }
        fn reserve_pending_input_by_id(
            &self,
            _: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            unreachable!()
        }
        fn mark_pending_input_promoting(
            &self,
            _: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            unreachable!()
        }
        fn release_pending_input_reservation(
            &self,
            _: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            unreachable!()
        }
        fn edit_pending_input_by_id(
            &self,
            _: EditPendingInputByIdOptions,
        ) -> Result<bool, RuntimeError> {
            unreachable!()
        }
        fn reorder_pending_input(
            &self,
            _: ReorderPendingInputOptions,
        ) -> Result<bool, RuntimeError> {
            unreachable!()
        }
        fn clear_all_pending_inputs(&self, _: &TraceContext) -> Result<usize, RuntimeError> {
            unreachable!()
        }
        fn set_queue_auto_drain(&self, _: SetQueueAutoDrainOptions) -> Result<(), RuntimeError> {
            unreachable!()
        }
        fn complete_external_queue_drain(&self) {
            unreachable!()
        }
        fn set_followup_mode(&self, _: SetFollowupModeOptions) -> Result<(), RuntimeError> {
            unreachable!()
        }
    }

    /// An adapter that a host hands in; nothing asks it for a model.
    fn adapter() -> AiSdkModelAdapter {
        let env = EnvRecord::new();
        let facts = RuntimePlatformFacts {
            platform: "linux".into(),
            arch: "x64".into(),
            os_release: None,
        };
        let options = RuntimeExecutionConfigOptions {
            app_version: None,
            endpoint_routing_port: None,
            network: None,
            source_title: None,
            argv: Vec::new(),
            platform: facts,
            locale: None,
            time_zone: None,
        };
        create_model_adapter(CreateModelAdapterOptions {
            execution_config: create_runtime_ai_sdk_model_execution_config(&env, &options)
                .expect("the execution config builds"),
            env: Some(env),
            logger: None,
            model_io_dir: None,
            model_io_full_retention_enabled: None,
            stream_idle_timeout_ms: None,
            status_sink: None,
        })
    }

    /// The four parts of a row as the port has them: calls, deps, prompts and turns.
    fn play(row: &Value, place: &str) -> [(&'static str, Value); 4] {
        write_files(Path::new(place), &row["files"]);
        let told = Told::default();
        let logger: Arc<dyn Logger> = Arc::new(Labelled {
            label: "logger.child".into(),
            told: told.clone(),
        });
        let trace_context: TraceContext = serde_json::from_value(
            json!({ "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a" }),
        )
        .expect("a trace context");
        let mut base = trace_context_to_log_context(&trace_context);
        base.module = Some("bootstrap".into());
        base.extra.insert("startupKind".into(), json!("zcode_app"));
        // The clock of the probe: 5.5, then 9, and no third question.
        let times = Mutex::new(vec![9.0, 5.5]);
        let clock: StartupClock = Arc::new(move || {
            let time = times.lock().expect("the times").pop();
            time.expect("the clock is asked twice")
        });
        let text = |key: &str| row["options"][key].as_str().map(str::to_string);
        let env = row["env"].as_object().expect("an environment").iter();
        let options = ZCodeAppOptions {
            env: env
                .map(|(key, value)| (key.clone(), value.as_str().expect("a text").to_string()))
                .collect(),
            additional_directories: serde_json::from_value(
                row["options"]["additionalDirectories"].clone(),
            )
            .expect("directories"),
            project_config_path: text("projectConfigPath"),
            skip_user_config: row["options"]["skipUserConfig"].as_bool(),
            user_config_path: Some(format!("{place}/user/config.json")),
            model_adapter: (row["given"] == true).then(|| Arc::new(adapter())),
            ..options(false)
        };
        let nowhere = NodeToolArtifactStoreOptions {
            image_cache_root_dir: "/nowhere".into(),
            pdf_cache_root_dir: None,
            root_dir: "/nowhere".into(),
            video_cache_root_dir: "/nowhere".into(),
        };
        let artifact_store: Arc<dyn ToolArtifactStorePort> =
            Arc::new(create_node_tool_artifact_store(&nowhere));
        let history: Arc<dyn InputHistoryStorePort> = Arc::new(told.clone());
        let runtime: Arc<dyn InputFacadeRuntime> = Arc::new(told.clone());
        let boundary: PrepareUserExecutionBoundary = Arc::new(|_| Ok(()));
        let input = ZCodeAppInput {
            options,
            session_id: "sess_a".into(),
            startup_timer: Arc::new(StartupTimer::new(logger.clone(), base, clock, Some(0.0))),
            working_directory: format!("{place}/work"),
            logger_factory: Arc::new(Factory {
                cleanup: row["cleanup"] == true,
                told: told.clone(),
            }),
            logger: logger.clone(),
            artifact_store: artifact_store.clone(),
            input_history_store: Some(history.clone()),
            prepare_user_execution_boundary: boundary.clone(),
            runtime: runtime.clone(),
            trace_context,
            dynamic_workflow_enabled: row["dynamic"].as_bool(),
            plugins_host: Arc::new(plugins_host(place)),
        };
        input.started();
        let mut calls = told.take();
        calls.push(json!(["createInputFacade"]));

        let deps = input.facade_deps();
        let store = deps.artifact_store.as_ref();
        let kept = deps.input_history_store.as_ref();
        let mut named = Map::new();
        for (key, name, same) in [
            (
                "artifactStore",
                "options.artifactStore",
                store.is_some_and(|store| Arc::ptr_eq(store, &artifact_store)),
            ),
            (
                "cliDefaultSelection",
                "a selection",
                deps.cli_default_selection.is_some(),
            ),
            (
                "customCommandPromptResolver",
                "a function",
                deps.custom_command_prompt_resolver.is_some(),
            ),
            (
                "inputHistoryStore",
                "options.inputHistoryStore",
                kept.is_some_and(|kept| Arc::ptr_eq(kept, &history)),
            ),
            ("logger", "logger.child", Arc::ptr_eq(&deps.logger, &logger)),
            (
                "prepareUserExecutionBoundary",
                "a function",
                Arc::ptr_eq(&deps.prepare_user_execution_boundary, &boundary),
            ),
            (
                "runtime",
                "AgentRuntime",
                Arc::ptr_eq(&deps.runtime, &runtime),
            ),
        ] {
            if same {
                named.insert(key.into(), json!(name));
            }
        }
        named.insert("sessionId".into(), json!(deps.session_id));
        named.insert("traceContext".into(), json!(deps.trace_context));

        let texts = |part: &str| -> Vec<String> {
            let entries = row[part].as_array().expect("entries").iter();
            let texts = entries.map(|entry| entry[0].as_str().expect("a text").to_string());
            texts.collect()
        };
        let resolve = |text: &String| match &deps.custom_command_prompt_resolver {
            None => json!([text, "no resolver", null]),
            Some(resolver) => match resolver(text, None) {
                Ok(answer) => json!([text, answer, null]),
                Err(error) => json!([text, null, error.message()]),
            },
        };
        let prompts: Vec<Value> = texts("prompts").iter().map(resolve).collect();
        told.take();
        let facade = input.input_facade();
        let turn = |text: &String| {
            let answer = facade.submit_prompt(&PromptInput::Text(text.clone()), None);
            assert_eq!(answer.expect_err("no turn").message(), "no turn runs");
            json!([text, told.take()])
        };
        let turns: Vec<Value> = texts("turns").iter().map(turn).collect();
        [
            ("calls", json!(calls)),
            ("deps", Value::Object(named)),
            ("prompts", json!(prompts)),
            ("turns", json!(turns)),
        ]
    }

    #[test]
    fn the_startup_ends_and_the_facade_resolves_as_in_the_original() {
        let (mut rows, mut wrong) = (0, Vec::new());
        for line in ROWS.lines() {
            rows += 1;
            let given: Value = serde_json::from_str(line).expect("a row");
            let case = given["case"].as_str().expect("a name");
            let place = scratch(&format!("app-input-{case}"));
            let line = port_names(line)
                .replace("SCRATCH", &place)
                .replace("PROJECTDIR", PROJECT_DIR_NAME)
                .replace("DATAROOT", ZCODE_DATA_ROOT_DIR_NAME);
            let row: Value = serde_json::from_str(&line).expect("a row");
            for (part, ours) in play(&row, &place) {
                if ours == row[part] {
                    continue;
                }
                match part {
                    // Every text of its own, so that each is seen to fail by itself.
                    "prompts" | "turns" => {
                        let theirs = row[part].as_array().expect("entries");
                        let pairs = ours.as_array().expect("entries").iter().zip(theirs);
                        let other = pairs.filter(|(ours, theirs)| ours != theirs);
                        wrong.extend(other.map(|(ours, _)| format!("{case} {part} {}", ours[0])));
                    }
                    _ => wrong.push(format!("{case} {part}")),
                }
            }
        }
        assert_eq!(rows, 12);
        assert!(wrong.is_empty(), "{} differ: {wrong:#?}", wrong.len());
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
            workflow_port: None,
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

    /// lanes/t23/app_facades_probe.out: lines 835 to 894 of the original in 19 cases, under node 26
    /// (24.14.0 is not measured).
    ///
    /// Compared: the arguments of both builders by name and identity, the answers of
    /// `resolveUiLocale`, and the close: which resource is closed and how often, each warning, the
    /// store last, the answers after all.
    ///
    /// NOT PLAYED, counted by [`without_what_the_port_lacks`]:
    /// - `closeDynamicWorkflowRuns` and the two info lines behind it, in the 11 rows with an owned
    ///   store (app/dynamic_workflow_run_service.rs is a skeleton);
    /// - `loggerFactory`, which the original's session facade never reads;
    /// - what the original's runtime tells: `beginShutdown`, `drainMemoryExtractions`,
    ///   `closeBrowserSession`. The port's runtime is no double, and it has no
    ///   `close_browser_session`;
    /// - the order in which execution, MCP and broker begin and end: the port closes them on threads.
    ///
    /// The owned broker is planted, as in the probe. The refusals of the broker and of the store are
    /// the test's own, put behind their real close, as the probe put them.
    mod facades_tests {
        use std::sync::Condvar;

        use zc_contracts::interfaces::execution_port::{
            ExecutionRequest, ExecutionResult, ExecutionRunOptions,
        };
        use zc_contracts::interfaces::mcp_port::{
            McpCallToolOptions, McpCallToolRequest, McpConnectOptions, McpConnectionSnapshot,
            McpServerStatus, McpToolCallResult, McpToolDescriptor,
        };

        use super::*;
        use crate::app::session_facade::{CreateSessionFacadeDeps, create_session_facade};
        use crate::app::types::PrepareUserExecutionBoundary;
        use crate::app::workflow_facade::CreateWorkflowFacadeDeps;

        /// Tells of each close. One resource can refuse, one can be held until the test lets go.
        #[derive(Clone, Default)]
        struct Closes {
            events: Events,
            fails: Option<String>,
            hangs: Option<String>,
            released: Arc<(Mutex<bool>, Condvar)>,
        }

        impl Closes {
            fn close(
                &self,
                resource: &str,
                real: impl FnOnce() -> Result<(), String>,
            ) -> Result<(), String> {
                self.events.add(json!(["begins", resource]));
                if self.hangs.as_deref() == Some(resource) {
                    let (released, bell) = &*self.released;
                    let held = released.lock().expect("the latch");
                    drop(bell.wait_timeout_while(held, HOOKS_LIMIT, |released| !*released));
                    return Ok(());
                }
                real()?;
                self.events.add(json!(["ends", resource]));
                if self.fails.as_deref() == Some(resource) {
                    return Err(format!("{resource} refuses to close"));
                }
                Ok(())
            }

            fn release(&self) {
                *self.released.0.lock().expect("the latch") = true;
                self.released.1.notify_all();
            }
        }

        /// An execution port or an MCP port that only tells of its close, and closes the real one
        /// behind it.
        struct ToldPort {
            closes: Closes,
            real: Option<Arc<dyn ExecutionPort>>,
        }

        fn nothing<T>() -> Result<T, PortError> {
            Err(PortError::failed("the close asks for nothing else"))
        }

        impl ExecutionPort for ToldPort {
            fn run(
                &self,
                _: &ExecutionRequest,
                _: &ExecutionRunOptions,
                _: &CancelToken,
            ) -> Result<ExecutionResult, PortError> {
                nothing()
            }
            fn close(&self) -> Result<(), PortError> {
                let real = || match &self.real {
                    Some(real) => real.close().map_err(|error| error.message()),
                    None => Ok(()),
                };
                let closed = self.closes.close("execution", real);
                closed.map_err(PortError::failed)
            }
        }

        impl McpPort for ToldPort {
            fn connect_configured_servers(
                &self,
                _: &[(String, McpServerConfig)],
                _: &McpConnectOptions,
                _: &CancelToken,
            ) -> Result<McpConnectionSnapshot, PortError> {
                nothing()
            }
            fn connect_server(
                &self,
                _: &str,
                _: &McpServerConfig,
                _: &McpConnectOptions,
                _: &CancelToken,
            ) -> Result<McpServerStatus, PortError> {
                nothing()
            }
            fn disconnect_server(&self, _: &str) -> Result<Option<McpServerStatus>, PortError> {
                nothing()
            }
            // The runtime asks for both on a thread of its own as soon as it stands.
            fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
                Ok(JsRecord::default())
            }
            fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
                Ok(Vec::new())
            }
            fn call_tool(
                &self,
                _: &McpCallToolRequest,
                _: &McpCallToolOptions,
                _: &CancelToken,
            ) -> Result<McpToolCallResult, PortError> {
                nothing()
            }
            fn close(&self) -> Result<(), PortError> {
                let closed = self.closes.close("mcp", || Ok(()));
                closed.map_err(PortError::failed)
            }
        }

        /// What the steps before hand on, each made by its own step.
        struct Opened {
            opening: ZCodeAppOpening,
            storage: ZCodeAppStorage,
            session: ZCodeAppSession,
            ports: ZCodeAppPorts,
            broker: ZCodeAppBrowserBroker,
            resume: Arc<ZCodeAppResume>,
            script_workflows: Arc<crate::app::script_workflow_methods::ScriptWorkflowBridge>,
            runtime: Arc<AgentRuntime>,
            input: CreateAgentRuntimeInput,
            home: String,
            owned: Vec<String>,
        }

        impl Opened {
            /// The app of a case: `owned` names what it owns, `given` are the host's options.
            /// `sockets` is where a broker listens.
            fn new(
                name: &str,
                owned: Vec<String>,
                given: &Value,
                closes: &Closes,
                sockets: &str,
            ) -> Self {
                let _one_at_a_time = switches_lock();
                let owns = |resource: &str| owned.iter().any(|one| one == resource);
                let events = &closes.events;
                let place = scratch(name);
                let config = json!({ "storage": { "dir": format!("{place}/store") } });
                std::fs::create_dir_all(format!("{place}/user")).expect("the directory");
                let file = format!("{place}/user/config.json");
                std::fs::write(&file, config.to_string()).expect("the configuration");
                let mut asked = json!({
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "userConfigPath": file,
                    "runtimeConfig": { "workingDirectory": "/w/Project One" },
                });
                for (member, value) in given.as_object().into_iter().flatten() {
                    asked[member] = value.clone();
                }
                let mut options = opening_options(&json!({ "options": asked }), events);
                options.configured_default_model_selection =
                    read(&given["configuredDefaultModelSelection"]);
                hand_in_ports(
                    &mut options,
                    &json!([
                        "inputHistoryStore",
                        "artifactStore",
                        "imageProcessorPort",
                        "sessionMailboxPort",
                        "pdfDocumentPort",
                        "fileSystemPort",
                        "httpClientPort"
                    ]),
                    events,
                );
                let told = |real| {
                    let closes = closes.clone();
                    Arc::new(ToldPort { closes, real })
                };
                if owns("mcp") {
                    let port = told(None);
                    options.mcp_port_factory = Some(Arc::new(move |_| port.clone()));
                } else {
                    options.mcp_port = Some(told(None));
                }
                if !owns("execution") {
                    options.execution_port = Some(told(None));
                }
                if !owns("store") {
                    options.session_store = Some(Arc::new(GivenStore {
                        keeps_settings: false,
                        keeps_history: false,
                        answer: Value::Null,
                        events: events.clone(),
                    }));
                }
                let broker = CreateNodeReplBrowserBrokerInput {
                    browser_control_port: Arc::new(OneBrowser),
                    logger: Events::default().create_logger("the broker"),
                    platform: None,
                };
                let broker = Arc::new(create_node_repl_browser_broker_in(broker, sockets));
                if !owns("broker") {
                    options.node_repl_browser_broker = Some(broker.clone());
                }
                let host = plugins_host(&place);
                let process = ZCodeAppProcess {
                    env: &EnvRecord::new(),
                    home: &host.home,
                    intl_locale: Some("en-US"),
                    startup_clock: events.stepped_clock(),
                    cwd: "/work/process",
                    available_parallelism: 6,
                };
                let opening = open_zcode_app(&options, &process);
                let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
                let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
                let plugins = plugins.expect("the plugins");
                let session =
                    open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
                let session = session.expect("the session");
                // Planted, the given one too: without a server that asks for it, the step before
                // hands on none.
                let brokers = ZCodeAppBrowserBroker {
                    node_repl_browser_broker: Some(broker.clone()),
                    owned_node_repl_browser_broker: owns("broker").then_some(broker),
                };
                let mut ports =
                    build_zcode_app_ports(&options, &process, &opening, &storage, &session);
                if owns("execution") {
                    ports.execution_port = told(Some(ports.execution_port.clone()));
                }
                let input = CreateAgentRuntimeInput {
                    session_id: opening.session_id.clone(),
                    runtime_config: session.runtime_config.clone(),
                    options: options.clone(),
                    config_result: opening.config_result.clone(),
                    session_store: Some(session.session_store.clone()),
                    session_mailbox_port: ports.session_mailbox_port.clone(),
                    logger: Some(opening.logger.clone()),
                    execution_port: Some(ports.execution_port.clone()),
                    workspace_hook_admission: None,
                    workspace_hook_snapshot: None,
                    file_system_port: Some(ports.file_system_port.clone()),
                    http_client_port: Some(ports.http_client_port.clone()),
                    image_processor_port: Some(ports.image_processor_port.clone()),
                    pdf_document_port: Some(ports.pdf_document_port.clone()),
                    artifact_store: Some(ports.artifact_store.clone()),
                    mcp_port: ports.mcp_port.clone(),
                    model_factory: Arc::new(|_| Err(RuntimeError::new("no model"))),
                    model_io_dir: None,
                    permission_service: Some(ports.permission_service.clone()),
                    app_version: Some(opening.app_version.clone()),
                    trace_context: opening.trace_context.clone(),
                    home_directory: Some(host.home.clone()),
                    extra_resolved_skill_roots: Vec::new(),
                    disabled_skill_paths: Vec::new(),
                    workflow_port: None,
                };
                let runtime = create_agent_runtime(&input).expect("the runtime");
                // Its slot stays empty: a boundary that asks for the runtime is told so.
                let resume = Arc::new(ZCodeAppResume::new(
                    options,
                    ZCodeAppRuntimeSlot::default(),
                    session.session_store.clone(),
                    opening.session_id.clone(),
                    opening.logger.clone(),
                    opening.trace_context.clone(),
                ));
                let nobody = Arc::new(script_workflow_tests::NoProgram);
                let script_workflows = ZCodeAppScriptWorkflows {
                    options: &input.options,
                    process: &process,
                    opening: &opening,
                    storage: &storage,
                    plugins: &plugins,
                    session: &session,
                    ports: &ports,
                    resume: &resume,
                    model_factory: &input.model_factory,
                }
                .bridge(nobody.clone(), nobody, Arc::new(String::new));
                Self {
                    opening,
                    storage,
                    session,
                    ports,
                    broker: brokers,
                    resume,
                    script_workflows,
                    runtime,
                    input,
                    home: host.home.clone(),
                    owned,
                }
            }

            fn facades(&self) -> ZCodeAppFacades<'_> {
                ZCodeAppFacades {
                    opening: &self.opening,
                    storage: &self.storage,
                    session: &self.session,
                    ports: &self.ports,
                    browser_broker: &self.broker,
                    resume: &self.resume,
                    script_workflows: &self.script_workflows,
                    runtime: &self.runtime,
                    runtime_input: &self.input,
                    home: &self.home,
                    intl_locale: Some("en-US"),
                }
            }

            fn owns(&self, resource: &str) -> bool {
                self.owned.iter().any(|one| one == resource)
            }

            /// "the owned X" or "the given X" where the two are one object.
            fn origin(&self, resource: &str, same: bool) -> Value {
                match (same, self.owns(resource)) {
                    (false, _) => json!("another"),
                    (true, true) => json!(format!("the owned {resource}")),
                    (true, false) => json!(format!("the given {resource}")),
                }
            }

            fn socket(&self) -> &Path {
                let broker = self.broker.node_repl_browser_broker.as_ref();
                Path::new(&broker.expect("a broker").socket_path)
            }

            /// The arguments of `createWorkflowFacade` by the original's names.
            fn told_workflow(&self, deps: &CreateWorkflowFacadeDeps) -> Value {
                let parent = &deps.parent;
                let (ports, opening) = (&self.ports, &self.opening);
                let registry = &parent.options.provider_registry;
                let options = is_one(registry, &self.input.options.provider_registry);
                let config = told_runtime_config(&parent.runtime_config);
                json!({
                    "appOptions": the("appOptions", options),
                    "appVersion": parent.app_version,
                    "artifactStore": the("artifactStore", one(&parent.artifact_store, &ports.artifact_store)),
                    "cliStorageRoot": deps.cli_storage_root,
                    "configResult": the("configResult", is_one(&parent.config_result, &opening.config_result)),
                    "eventSink": parent.options.event_sink.as_ref().map_or("undefined", |_| "a sink"),
                    "imageProcessorPort": the("imageProcessorPort", one(&parent.image_processor_port, &ports.image_processor_port)),
                    "logger": the("logger", one(&parent.logger, &opening.logger)),
                    "mcpPort": self.origin("mcp", ports.mcp_port.as_ref().is_some_and(|port| one(&parent.mcp_port, port))),
                    "modelFactory": the("modelFactory", is_one(&parent.model_factory, &self.input.model_factory)),
                    "pdfDocumentPort": the("pdfDocumentPort", one(&parent.pdf_document_port, &ports.pdf_document_port)),
                    "permissionService": the("permissionService", one(&parent.permission_service, &ports.permission_service)),
                    "prepareUserExecutionBoundary": boundary(&deps.prepare_user_execution_boundary),
                    "runtime": the("runtime", is_one(&deps.runtime, &self.runtime)),
                    "runtimeConfig": the("runtimeConfig", config == told_runtime_config(&self.session.runtime_config)),
                    "sessionId": parent.session_id,
                    "sessionStore": self.origin("store", one(&parent.session_store, &self.session.session_store)),
                    "storageRoot": deps.storage_root,
                    "traceContext": parent.trace_context,
                    "workingDirectory": deps.working_directory,
                })
            }

            /// The arguments of `createSessionFacade` by the original's names.
            fn told_session(&self, deps: &CreateSessionFacadeDeps) -> Value {
                let (ports, session) = (&self.ports, &self.session);
                let settings = deps
                    .local_setting_store
                    .as_ref()
                    .map(|settings| self.origin("store", is_one(settings, &session.session_store)));
                let servers = json!(deps.configured_mcp_servers);
                let untrusted = &deps.untrusted_project_mcp_servers;
                let broker = deps.close_node_repl_browser_broker.is_some();
                let registry = &self.input.options.provider_registry;
                let mut told = json!({
                    "closeNodeReplBrowserBroker": the("closeNodeReplBrowserBroker", broker),
                    "configResult": the("configResult", is_one(&deps.config_result, &self.opening.config_result)),
                    "configuredMcpServers": the("configuredMcpServers", servers == json!(session.configured_mcp_servers)),
                    "executionPort": self.origin("execution", one(&deps.execution_port, &ports.execution_port)),
                    "localSettingStore": settings.unwrap_or_else(|| json!("undefined")),
                    "logger": the("logger", is_one(&deps.logger, &self.opening.logger)),
                    "mcpPort": self.origin("mcp", ports.mcp_port.as_ref().is_some_and(|port| one(&deps.mcp_port, port))),
                    "ownsExecutionPort": deps.owns_execution_port,
                    "ownsMcpPort": deps.owns_mcp_port,
                    "ownsSessionStore": deps.close_session_store.is_some(),
                    "prepareResume": boundary(&deps.prepare_resume),
                    "prepareUserExecutionBoundary": boundary(&deps.prepare_user_execution_boundary),
                    "projectID": deps.project_id,
                    "providerRegistry": the("providerRegistry", is_one(&deps.provider_registry, registry)),
                    "resolveUiLocale": "the resolveUiLocale",
                    "runtime": the("runtime", is_one(&deps.runtime, &self.runtime)),
                    "sessionId": deps.session_id,
                    "sessionStore": self.origin("store", is_one(&deps.session_store, &session.session_store)),
                    "traceContext": deps.trace_context,
                    "untrustedProjectMcpServers": the("untrustedProjectMcpServers", *untrusted == session.untrusted_project_mcp_servers),
                    "workingDirectory": deps.working_directory,
                });
                if let Some(selection) = &deps.configured_default_model_selection {
                    told["configuredDefaultModelSelection"] = json!(selection);
                }
                told
            }
        }

        fn the(name: &str, same: bool) -> Value {
            if same {
                json!(format!("the {name}"))
            } else {
                json!("another")
            }
        }

        fn one<A: ?Sized, B: ?Sized>(one: &Option<Arc<A>>, other: &Arc<B>) -> bool {
            one.as_ref().is_some_and(|one| is_one(one, other))
        }

        /// Which boundary of the resume this is: without a resume to make, only the one of a user's
        /// execution asks for the runtime, and its slot is empty.
        fn boundary(prepare: &PrepareUserExecutionBoundary) -> &'static str {
            match prepare(None) {
                Ok(()) => "the prepareResume",
                Err(error) if error.to_string().contains("is not initialized yet") => {
                    "the prepareUserExecutionBoundary"
                }
                Err(_) => "another",
            }
        }

        /// Takes out of a row what the port has not, and answers how much that was.
        fn without_what_the_port_lacks(row: &mut Value) -> usize {
            let session = row["session"].as_object_mut().expect("the arguments");
            let members = ["closeDynamicWorkflowRuns", "loggerFactory"];
            let gone = members
                .iter()
                .filter(|name| session.remove(**name).is_some());
            let gone = gone.count();
            let events = row["events"].as_array_mut().expect("the events");
            let before = events.len();
            events.retain(|event| {
                let kind = event[0].as_str().expect("a kind");
                let of_the_runtime = matches!(
                    kind,
                    "beginShutdown" | "drainMemoryExtractions" | "closeBrowserSession"
                );
                let service = event[2]["event"].as_str().unwrap_or_default();
                let of_the_service =
                    kind == "info" && service.starts_with("dynamic_workflow.service.clos");
                !of_the_runtime && !of_the_service
            });
            gone + before - events.len()
        }

        /// What can be compared of a close, in one order. The rest of its events is told whole.
        fn shape(events: &[Value]) -> Value {
            let kind = |event: &Value| event[0].as_str().unwrap_or_default().to_string();
            let is_close = |event: &Value| matches!(kind(event).as_str(), "begins" | "ends");
            let is_late = |event: &Value| {
                event[2]["event"] == "session.resource_close.timed_out"
                    || is_close(event) && event[1] != "store"
            };
            let sorted = |of: &dyn Fn(&Value) -> bool| {
                let mut found: Vec<Value> = events.iter().filter(|one| of(one)).cloned().collect();
                found.sort_by_key(Value::to_string);
                found
            };
            let store = events
                .iter()
                .position(|one| is_close(one) && one[1] == "store");
            let others = events.iter().rposition(is_late);
            let work = events
                .iter()
                .rposition(|one| is_close(one) || kind(one) == "warn");
            let answer = events.iter().position(|one| kind(one) == "answered");
            json!({
                "closes": sorted(&is_close),
                "answers": sorted(&|one| kind(one) == "answered"),
                "the rest": sorted(&|one| !is_close(one) && kind(one) != "answered"),
                "the store is last": store.map(|store| others.is_none_or(|other| other < store)),
                "the answers are after all": answer.is_some_and(|answer| work.is_none_or(|work| work < answer)),
            })
        }

        /// The events since `mark`, a line of a logger without the logger's number.
        fn since(events: &Events, mark: usize) -> Vec<Value> {
            let events = events.0.lock().expect("the events").0[mark..].to_vec();
            let events = events.into_iter().map(|event| match event[0].as_str() {
                Some("debug" | "info" | "warn" | "error") => json!([event[0], event[2], event[3]]),
                _ => event,
            });
            events.collect()
        }

        fn mark(events: &Events) -> usize {
            events.0.lock().expect("the events").0.len()
        }

        /// Plays the rows whose case `takes` names; answers how many they were and what was left out.
        fn play(sockets: &str, takes: impl Fn(&str) -> bool) -> (usize, usize) {
            let directory = File::open(scratch(sockets)).expect("the directory");
            // The address of a socket holds 107 bytes: the directory goes by a short name.
            let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
            let record = include_str!("../../../../lanes/t23/app_facades_probe.out");
            let (mut asked, mut left_out, mut wrong) = (0, 0, Vec::new());
            for line in record.lines() {
                let mut row: Value = serde_json::from_str(line).expect("a row");
                let case = row["case"].as_str().expect("a case").to_string();
                if !takes(&case) {
                    continue;
                }
                asked += 1;
                left_out += without_what_the_port_lacks(&mut row);
                let closes = Closes {
                    fails: read(&row["fails"]),
                    hangs: read(&row["hangs"]),
                    ..Closes::default()
                };
                let events = &closes.events;
                let name = format!("app-facades-{case}");
                let owned = read(&row["owned"]).expect("what the app owns");
                let app = Opened::new(&name, owned, &row["options"], &closes, &sockets);
                let facades = app.facades();
                let mut deps = facades.session_deps();
                let locales = row["locales"].as_array().expect("the locales").iter();
                let locales = locales.map(|pair| {
                    let locale = read(&pair[0]).expect("a locale");
                    json!([pair[0], (deps.resolve_ui_locale)(locale)])
                });
                let locales = Value::Array(locales.collect());
                let mut got = vec![
                    ("workflow", app.told_workflow(&facades.workflow_deps())),
                    ("session", app.told_session(&deps)),
                    ("locales", locales),
                ];
                if deps.close_dynamic_workflow_runs.is_some() {
                    wrong.push(format!("{case}: the port has closeDynamicWorkflowRuns now"));
                }
                // The broker and the store tell of their close here, each behind its real one.
                deps.close_session_store = deps.close_session_store.map(|real| {
                    let closes = closes.clone();
                    Arc::new(move || closes.close("store", || real())) as _
                });
                let (socket, told) = (app.socket().to_path_buf(), closes.clone());
                deps.close_node_repl_browser_broker =
                    deps.close_node_repl_browser_broker.map(|real| {
                        Arc::new(move || {
                            let was_open = socket.exists();
                            real()?;
                            if was_open && !socket.exists() {
                                return told.close("broker", || Ok(()));
                            }
                            Ok(())
                        }) as _
                    });
                let facade = Arc::new(create_session_facade(deps));
                let from = mark(events);
                let callers = row["callers"].as_u64().expect("the callers");
                let (sender, receiver) = mpsc::channel();
                for caller in 1..=callers {
                    let (facade, events, sender) = (facade.clone(), events.clone(), sender.clone());
                    std::thread::spawn(move || {
                        facade.close();
                        events.add(json!(["answered", caller, null]));
                        sender.send(())
                    });
                }
                for _ in 0..callers {
                    receiver.recv_timeout(HOOKS_LIMIT).expect("an answer");
                }
                within(move || facade.close());
                events.add(json!(["answered", "later", null]));
                got.push(("events", shape(&since(events, from))));
                closes.release();
                let events_of_the_row = shape(row["events"].as_array().expect("the events"));
                row["events"] = events_of_the_row;
                let place = scratch(&name);
                for (part, got) in got {
                    let got = got.to_string().replace(&place, "SCRATCH");
                    let got: Value = serde_json::from_str(&got).expect("JSON");
                    let members = row[part].as_object().into_iter().flatten();
                    let members = members.filter(|(member, want)| got[member.as_str()] != **want);
                    let members: Vec<&String> = members.map(|(member, _)| member).collect();
                    if got != row[part] {
                        wrong.push(format!("{case}: {part} {members:?}"));
                    }
                }
            }
            assert!(wrong.is_empty(), "{} in {asked}: {wrong:#?}", wrong.len());
            (asked, left_out)
        }

        #[test]
        fn the_facades_and_the_close_of_the_app_are_those_of_the_original() {
            let played = play("app-facades-sockets", |case| case != "mcp-never-ends");
            // 18 loggerFactory, 10 closeDynamicWorkflowRuns with 20 info lines, 90 of the runtime.
            assert_eq!(played, (18, 138));
        }

        /// The row that waits for the original's limit, 6,000 ms of real time: the facade takes no
        /// other limit and no clock.
        #[test]
        fn a_close_that_never_ends_is_left_behind_as_in_the_original() {
            let played = play("app-facades-late", |case| case == "mcp-never-ends");
            assert_eq!(played, (1, 1 + 1 + 2 + 5));
        }

        /// The closures as the facade gets them, nothing put before them.
        #[test]
        fn the_app_closes_what_it_owns_once_and_nothing_that_was_given() {
            let directory = File::open(scratch("app-facades-owned")).expect("the directory");
            let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
            let mut wrong = Vec::new();
            for all in [true, false] {
                let closes = Closes::default();
                let owned = ["execution", "mcp", "broker", "store"].map(String::from);
                let owned = if all { owned.to_vec() } else { Vec::new() };
                let name = format!("app-facades-all-{all}");
                let given = json!({ "resume": true });
                let mut app = Opened::new(&name, owned, &given, &closes, &sockets);
                app.input.options.on_workflow_event = Some(Arc::new(|_| {}));
                let facades = app.facades();
                let mut check = |what: &str, holds: bool| {
                    if !holds {
                        wrong.push(format!("owned {all}: {what}"));
                    }
                };
                let listener = facades.workflow_deps().on_workflow_event;
                check("onWorkflowEvent is handed on", listener.is_some());
                // The resume finds no runtime in its slot: the boundary has reached it.
                let resume = (facades.session_deps().prepare_resume)(None);
                check("prepareResume resumes", resume.is_err());
                let project = app.session.project_id.clone();
                let writes = || {
                    app.session.owned_session_store.as_ref().map(|store| {
                        let mode = read(&json!("plan")).expect("a mode");
                        store.save_project_permission_mode(mode, &project).is_ok()
                    })
                };
                check(
                    "the store is the app's own",
                    writes() == all.then_some(true),
                );
                check("the socket is there", app.socket().exists());
                let from = mark(&closes.events);
                let facade = Arc::new(facades.session_facade());
                for _ in 0..2 {
                    let facade = facade.clone();
                    within(move || facade.close());
                }
                let told = since(&closes.events, from);
                let begun = |resource: &str| {
                    let one = json!(["begins", resource]);
                    told.iter().filter(|event| **event == one).count()
                };
                check("execution", begun("execution") == usize::from(all));
                check("mcp", begun("mcp") == usize::from(all));
                check("the broker", app.socket().exists() != all);
                check("the store", writes() == all.then_some(false));
                let warned = told.iter().filter(|event| event[0] == "warn");
                let warned: Vec<&Value> = warned.collect();
                check(&format!("no warning, but {warned:?}"), warned.is_empty());
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        }

        /// The step that makes the bridge of the script workflows. No row of the original: its
        /// range hands locals on. No child is started: the doubles panic when they are asked.
        mod script_workflow_tests {
            use zc_contracts::skills::index::{SkillScope, SkillSource};
            use zc_core::runtime::types::MemoryRuntimeConfig;
            use zc_rt::RtResult;
            use zc_rt::child::ChildOutput;

            use super::*;
            use crate::app::script_workflow_meta::MetaEvaluator;
            use crate::app::script_workflow_methods::ScriptWorkflowBridge;
            use crate::app::script_workflow_process::{
                ScriptWorkflowChildStarter, StartedScriptWorkflowChild,
            };
            use crate::app::workflow_facade::create_workflow_child_runtime;

            pub(super) struct NoProgram;

            impl ScriptWorkflowChildStarter for NoProgram {
                fn start(&self, _: &str) -> RtResult<StartedScriptWorkflowChild> {
                    panic!("a child is started");
                }
            }

            impl MetaEvaluator for NoProgram {
                fn evaluate(&self, _: Vec<u8>, _: &CancelToken) -> RtResult<ChildOutput> {
                    panic!("a meta is evaluated");
                }
            }

            fn memory(identity: &str) -> Option<MemoryRuntimeConfig> {
                Some(MemoryRuntimeConfig {
                    storage_root: Some("/work/memory".to_string()),
                    workspace_identity: Some(identity.to_string()),
                    ..MemoryRuntimeConfig::default()
                })
            }

            /// An app that owns nothing, whose plugins hold one skill root. The file keeps the
            /// short path of the broker's socket.
            fn stage(name: &str) -> (Opened, ZCodeAppPlugins, File) {
                let directory = File::open(scratch(name)).expect("the directory");
                let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
                let (given, closes) = (json!({ "resume": true }), Closes::default());
                let mut app = Opened::new(name, Vec::new(), &given, &closes, &sockets);
                app.session.runtime_config.memory = memory("the factory's");
                app.input.runtime_config.memory = memory("as constructed");
                let _one_at_a_time = switches_lock();
                let host = plugins_host(&scratch(name));
                let options = &app.input.options;
                let plugins = load_zcode_app_plugins(options, &host, &app.opening, &app.storage);
                let mut plugins = plugins.expect("the plugins");
                plugins.plugin_outcome.skill_roots = vec![SkillRoot {
                    namespace: None,
                    path: "/work/skills".to_string(),
                    scope: SkillScope::System,
                    source: SkillSource::Zcode,
                    priority: 0,
                    plugin_id: None,
                }];
                (app, plugins, directory)
            }

            fn environment() -> EnvRecord {
                EnvRecord::from([("THE".to_string(), "PROCESS'S".to_string())])
            }

            fn process<'a>(app: &'a Opened, env: &'a EnvRecord) -> ZCodeAppProcess<'a> {
                ZCodeAppProcess {
                    env,
                    home: &app.home,
                    intl_locale: None,
                    startup_clock: Arc::new(|| 0.0),
                    cwd: "/work/process",
                    available_parallelism: 6,
                }
            }

            fn step<'a>(
                app: &'a Opened,
                plugins: &'a ZCodeAppPlugins,
                process: &'a ZCodeAppProcess<'a>,
                resume: &'a Arc<ZCodeAppResume>,
            ) -> ZCodeAppScriptWorkflows<'a> {
                ZCodeAppScriptWorkflows {
                    options: &app.input.options,
                    process,
                    opening: &app.opening,
                    storage: &app.storage,
                    plugins,
                    session: &app.session,
                    ports: &app.ports,
                    resume,
                    model_factory: &app.input.model_factory,
                }
            }

            /// The bridge and the runtime in the order of the factory: the bridge first, over the
            /// empty slot, then the runtime with the bridge's port, then the slot.
            struct Wired {
                bridge: Arc<ScriptWorkflowBridge>,
                resume: Arc<ZCodeAppResume>,
                input: CreateAgentRuntimeInput,
                runtime: Arc<AgentRuntime>,
            }

            fn wired(app: &Opened, plugins: &ZCodeAppPlugins) -> Wired {
                let slot = ZCodeAppRuntimeSlot::default();
                let resume = Arc::new(ZCodeAppResume::new(
                    app.input.options.clone(),
                    slot.clone(),
                    app.session.session_store.clone(),
                    app.opening.session_id.clone(),
                    app.opening.logger.clone(),
                    app.opening.trace_context.clone(),
                ));
                let env = environment();
                let process = process(app, &env);
                let bridge = step(app, plugins, &process, &resume).bridge(
                    Arc::new(NoProgram),
                    Arc::new(NoProgram),
                    Arc::new(String::new),
                );
                let input = CreateAgentRuntimeInput {
                    workflow_port: Some(bridge.workflow_port()),
                    ..app.input.clone()
                };
                let runtime = create_agent_runtime(&input).expect("the runtime");
                slot.set(Arc::downgrade(&runtime)).expect("an empty slot");
                Wired {
                    bridge,
                    resume,
                    input,
                    runtime,
                }
            }

            fn one<T: ?Sized>(given: &Option<Arc<T>>, wanted: &Arc<T>) -> bool {
                given.as_ref().is_some_and(|given| is_one(given, wanted))
            }

            #[test]
            fn the_locals_of_the_factory_reach_the_bridge() {
                let (app, plugins, _directory) = stage("app-script-deps");
                let env = environment();
                let process = process(&app, &env);
                let program = Arc::new(NoProgram);
                let deps = step(&app, &plugins, &process, &app.resume).deps(
                    program.clone(),
                    program.clone(),
                    Arc::new(|| "an id".to_string()),
                );
                let (ports, opening) = (&app.ports, &app.opening);
                let options = &app.input.options;
                // The slot is empty: the resume of the boundary and the getter tell of it.
                let told = |answer: Option<String>| {
                    answer.is_some_and(|text| text.contains("is not initialized yet"))
                };
                let boundary = (deps.prepare_user_execution_boundary)(None).err();
                let getter = (deps.get_runtime)().err();
                let mcp_port = ports.mcp_port.as_ref().expect("the given port");
                let places = [
                    ("agentTelemetry", deps.agent_telemetry.is_none()),
                    ("contextSourcePort", deps.context_source_port.is_none()),
                    (
                        "appOptions",
                        is_one(
                            &deps.app_options.provider_registry,
                            &options.provider_registry,
                        ),
                    ),
                    ("appVersion", deps.app_version == opening.app_version),
                    (
                        "artifactStore",
                        one(&deps.artifact_store, &ports.artifact_store),
                    ),
                    (
                        "configResult",
                        is_one(&deps.config_result, &opening.config_result),
                    ),
                    (
                        "fileSystemPort",
                        is_one(&deps.file_system_port, &ports.file_system_port),
                    ),
                    (
                        "httpClientPort",
                        one(&deps.http_client_port, &ports.http_client_port),
                    ),
                    (
                        "imageProcessorPort",
                        is_one(&deps.image_processor_port, &ports.image_processor_port),
                    ),
                    (
                        "pdfDocumentPort",
                        one(&deps.pdf_document_port, &ports.pdf_document_port),
                    ),
                    ("logger", is_one(&deps.logger, &opening.logger)),
                    ("mcpPort", one(&deps.mcp_port, mcp_port)),
                    (
                        "modelFactory",
                        is_one(&deps.model_factory, &app.input.model_factory),
                    ),
                    (
                        "permissionService",
                        is_one(&deps.permission_service, &ports.permission_service),
                    ),
                    (
                        "pluginSkillRoots",
                        deps.plugin_skill_roots
                            .iter()
                            .map(|root| &root.path)
                            .eq(["/work/skills"]),
                    ),
                    ("sessionId", deps.session_id == opening.session_id),
                    (
                        "sessionStore",
                        is_one(&deps.session_store, &app.session.session_store),
                    ),
                    ("storageRoot", deps.storage_root == app.storage.storage_root),
                    (
                        "workingDirectory",
                        deps.working_directory == opening.working_directory,
                    ),
                    ("traceContext", deps.trace_context.trace_id == "trace_a"),
                    (
                        "prepareUserExecutionBoundary",
                        told(boundary.map(|error| error.to_string())),
                    ),
                    ("getRuntime", told(getter.map(|error| error.to_string()))),
                    (
                        "the starter and the evaluator",
                        Arc::strong_count(&program) == 3,
                    ),
                    ("the source of ids", (deps.random_uuid)() == "an id"),
                    ("the number of processors", deps.available_parallelism == 6),
                    (
                        "the directory of the process",
                        deps.process_cwd == "/work/process",
                    ),
                    ("the environment of the process", deps.process_env == env),
                    ("the home directory", deps.home_directory == app.home),
                ];
                let wrong: Vec<&str> = places
                    .iter()
                    .filter(|(_, holds)| !holds)
                    .map(|(name, _)| *name)
                    .collect();
                assert!(
                    wrong.is_empty(),
                    "{} of {}: {wrong:?}",
                    wrong.len(),
                    places.len()
                );
            }

            #[test]
            fn the_port_of_the_bridge_is_the_one_of_the_runtime() {
                let (app, plugins, _directory) = stage("app-script-port");
                let wired = wired(&app, &plugins);
                let port = assemble_agent_runtime_deps(&wired.input).workflow_port;
                assert!(one(&port, &wired.bridge.workflow_port()));
            }

            /// The original hands the port to the agent's own runtime alone (line 785).
            #[test]
            fn the_agent_of_a_command_workflow_does_not_get_the_port() {
                let (mut app, plugins, _directory) = stage("app-script-child");
                let wired = wired(&app, &plugins);
                let port = wired.bridge.workflow_port();
                let holders = Arc::strong_count(&port);
                let own = create_agent_runtime(&wired.input).expect("the runtime");
                assert!(
                    Arc::strong_count(&port) > holders,
                    "a runtime holds its port"
                );
                drop(own);
                app.input = wired.input.clone();
                let deps = app.facades().workflow_deps();
                let holders = Arc::strong_count(&port);
                let child = create_workflow_child_runtime(
                    &deps,
                    &"sess_child".to_string(),
                    &app.opening.trace_context,
                    "expert",
                );
                let _child = child.expect("the child's runtime");
                assert_eq!(
                    Arc::strong_count(&port),
                    holders,
                    "the child holds the port"
                );
            }

            #[test]
            fn the_close_of_the_session_closes_the_bridge() {
                let (app, _plugins, _directory) = stage("app-script-close");
                let port = app.script_workflows.workflow_port();
                let request = json!({
                    "input": { "name": "nowhere" },
                    "name": "nowhere",
                    "parentToolCallId": "call_1",
                    "sessionId": "sess_a",
                    "trace": { "traceId": "trace_a" },
                    "workingDirectory": "/work/project",
                    "workspaceRoot": "/work/project",
                });
                let request = read(&request).expect("a request");
                // A name that is nowhere starts nothing, before the close and behind it.
                let refused = || {
                    let answer = port.start(&request, &CancelToken::new());
                    let error = answer.expect_err("a refusal");
                    error.to_string().contains("the session is closed")
                };
                let before = refused();
                let facade = app.facades().session_facade();
                within(move || facade.close());
                assert_eq!((before, refused()), (false, true));
            }

            /// What the step wires, let go after a first use, keeps the agent's runtime no longer.
            #[test]
            fn the_runtime_dies_with_the_bridge_after_a_first_use() {
                let (app, plugins, _directory) = stage("app-script-ring");
                let wired = wired(&app, &plugins);
                let runtime = Arc::downgrade(&wired.runtime);
                let before = runtime.strong_count();
                let _ = wired.bridge.list_script_workflows(None);
                let used = runtime.strong_count();
                // One port outlives the bridge, as the runtime's own does.
                let port = wired.bridge.workflow_port();
                drop(wired);
                let left = runtime.strong_count();
                assert!(used > before, "the first use took the runtime");
                assert_eq!(left, 0, "the runtime is kept");
                drop(port);
            }

            #[test]
            fn an_agent_gets_the_workspace_identity_of_the_moment() {
                let (mut app, plugins, _directory) = stage("app-script-identity");
                let env = environment();
                let mut wrong = Vec::new();
                for keeps_memory in [true, false] {
                    if !keeps_memory {
                        app.session.runtime_config.memory = None;
                    }
                    let wired = wired(&app, &plugins);
                    let process = process(&app, &env);
                    let nobody = Arc::new(NoProgram);
                    let deps = step(&app, &plugins, &process, &wired.resume).deps(
                        nobody.clone(),
                        nobody,
                        Arc::new(String::new),
                    );
                    let mut check = |moment: &str, wanted: Option<MemoryRuntimeConfig>| {
                        let config = (deps.runtime_config)();
                        let factory = &app.session.runtime_config.working_directory;
                        if config.memory != wanted.filter(|_| keeps_memory)
                            || config.working_directory != *factory
                        {
                            wrong.push(format!("memory {keeps_memory}: {moment}"));
                        }
                    };
                    check("before a resume", memory("as constructed"));
                    if let Some(memory) = &mut wired.runtime.lock().config.memory {
                        memory.workspace_identity = Some("resumed".to_string());
                    }
                    check("after a resume", memory("resumed"));
                    drop(wired);
                    check("without a runtime", memory("the factory's"));
                }
                assert!(wrong.is_empty(), "{wrong:?}");
            }
        }

        /// The maker over its real steps, a store and four skill files below the test's own
        /// directory. The MCP port comes from a factory, so the app owns it; the execution port is
        /// the host's. Nothing asks a model, a child or the network.
        mod maker_tests {
            use zc_core::runtime::internal_methods::AgentRuntimeCoreMethods;

            use super::*;
            use crate::app::create_app::host_tests::host;
            use crate::app::types::ZCodeApp;

            /// The options of the app: what it owns is its store and the port of the factory.
            fn given(place: &str, closes: &Closes) -> ZCodeAppOptions {
                let off = format!("{place}/pack/packages/bundled-skills/skills/off/SKILL.md");
                let config = json!({
                    "storage": { "dir": format!("{place}/store") },
                    "features": { "skill": true },
                    "skills": { "enabled": true, off: { "enable": false } },
                });
                write_files(
                    Path::new(place),
                    &json!({
                        "work/kept": "",
                        "user/config.json": config.to_string(),
                    }),
                );
                let asked = json!({
                    "sessionId": "sess_made",
                    "traceContext": {
                        "traceId": "trace_made", "spanId": "span_a", "sessionId": "sess_made",
                    },
                    "env": {},
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": { "workingDirectory": format!("{place}/work") },
                });
                let mut options = opening_options(&json!({ "options": asked }), &closes.events);
                options.additional_directories = Some(vec!["/w/more".to_string()]);
                hand_in_ports(
                    &mut options,
                    &json!(["inputHistoryStore", "artifactStore", "httpClientPort"]),
                    &closes.events,
                );
                let told = || {
                    let closes = closes.clone();
                    Arc::new(ToldPort { closes, real: None })
                };
                let port = told();
                options.mcp_port_factory = Some(Arc::new(move |_| port.clone()));
                options.execution_port = Some(told());
                options
            }

            #[test]
            fn the_maker_gives_one_app_of_its_options_and_its_host() {
                let _one_at_a_time = switches_lock();
                let place = scratch("app-maker");
                let skill = |name: &str| format!("---\nname: {name}\ndescription: A skill.\n---\n");
                let pack = "pack/packages/bundled-skills/skills";
                write_files(
                    Path::new(&place),
                    &json!({
                        format!("{pack}/dynamic-workflows/SKILL.md"): skill("dynamic-workflows"),
                        format!("{pack}/dynamic-workflows/patterns.md"): "Text.",
                        format!("{pack}/dynamic-workflows/examples.md"): "Text.",
                        format!("{pack}/off/SKILL.md"): skill("off"),
                    }),
                );
                let mut plugins = plugins_host(&place);
                plugins.bundled.base_dirs = vec![format!("{place}/pack")];
                let mut host = host(&place);
                host.plugins_host = Arc::new(plugins);
                let closes = Closes::default();
                let object = match create_zcode_app(&given(&place, &closes), &host) {
                    Ok(object) => object,
                    Err(error) => panic!("no app: {error}"),
                };

                let app: &dyn ZCodeApp = &object;
                let slot = object.workspace_hooks.runtime.get().and_then(Weak::upgrade);
                let skills = app.get_skill_catalog().map(|found| {
                    let has = |name: &str| found.skills.iter().any(|skill| skill.name == name);
                    (has("dynamic-workflows"), has("off"))
                });
                let mode_is_set = app.set_mode(CollaborationMode::Edit).is_ok();
                let head_mode = AgentRuntimeCoreMethods::get_mode(&**app.runtime());
                let store = object.work.attachments.session_store.clone();
                let read_store = || store.get_session(&"sess_made".to_string()).is_ok();
                let open = read_store();
                app.close();
                app.close();
                let ends: Vec<Value> = {
                    let events = closes.events.0.lock().expect("the events");
                    let ends = events.0.iter().filter(|event| event[0] == "ends");
                    ends.cloned().collect()
                };

                let checks = [
                    ("the session id", app.session_id() == "sess_made"),
                    (
                        "the directories",
                        app.additional_directories() == Some(&["/w/more".to_string()][..]),
                    ),
                    ("the trace", app.trace_id() == "trace_made"),
                    (
                        "the runtime of the slot",
                        slot.is_some_and(|runtime| Arc::ptr_eq(&runtime, app.runtime())),
                    ),
                    (
                        "the runtime of the facade",
                        mode_is_set && head_mode == CollaborationMode::Edit,
                    ),
                    ("the user's boundary", skills.is_ok()),
                    ("the skill paths", matches!(skills, Ok((true, false)))),
                    ("the ends of the ports", ends == [json!(["ends", "mcp"])]),
                    ("the end of the store", open && !read_store()),
                ];
                let wrong = checks.iter().filter(|(_, right)| !right);
                let wrong: Vec<&str> = wrong.map(|(name, _)| *name).collect();
                assert!(wrong.is_empty(), "{} of 9: {wrong:?}", wrong.len());
            }

            /// The way out of a failure: on the function alone over the ports of the ports' step,
            /// and through the maker where an option makes a step fail.
            mod failure_tests {
                use super::*;
                use crate::app::session_facade::CloseHook;
                use crate::app::session_store::close_session_store;

                const STEP: &str = "the step's own error";

                /// The events since `from`, a line of a logger as it came.
                fn raw(events: &Events, from: usize) -> Vec<Value> {
                    events.0.lock().expect("the events").0[from..].to_vec()
                }

                /// The resources whose close began, in their order.
                fn begun(events: &[Value]) -> Vec<String> {
                    let begins = events.iter().filter(|event| event[0] == "begins");
                    begins
                        .map(|event| event[1].as_str().expect("a name").to_string())
                        .collect()
                }

                /// The texts of the errors in the lines of a failed start.
                fn failed_starts(events: &[Value]) -> Vec<Value> {
                    let is_line = |event: &&Value| {
                        event[0] == "error" && event[2] == "ZCode app startup failed"
                    };
                    let lines = events.iter().filter(is_line);
                    lines.map(|line| line[4].clone()).collect()
                }

                /// The lines that tell of a close that failed.
                fn failed_closes(events: &[Value]) -> Vec<String> {
                    let lines = events.iter().filter(|event| event[0] == "warn");
                    let lines = lines.map(Value::to_string);
                    lines
                        .filter(|line| line.contains("session.resource_close"))
                        .collect()
                }

                fn refusal(model: &ZCodeAppModel) -> String {
                    let unknown = json!({ "providerId": "nobody", "modelId": "none" });
                    let answer = model.model_factory()(RuntimeModelFactoryInput {
                        selection: read(&unknown).expect("a selection"),
                        request_dependencies: None,
                    });
                    let error = answer.err().expect("the factory makes no model");
                    error.message().to_string()
                }

                /// The checks that do not hold for an app that owns `owned`, whose resource
                /// `fails` refuses to close; `stands` is false for a failure before any part.
                fn wrong(
                    name: &str,
                    owned: &[&str],
                    fails: Option<&str>,
                    stands: bool,
                    sockets: &str,
                ) -> Vec<&'static str> {
                    let closes = Closes {
                        fails: fails.map(str::to_string),
                        ..Closes::default()
                    };
                    let names = owned.iter().map(|one| (*one).to_string()).collect();
                    let place = format!("app-failure-{name}");
                    let app = Opened::new(&place, names, &Value::Null, &closes, sockets);
                    let model = ZCodeAppModel::new(&app.input.options, &app.opening, &app.storage);
                    let model = model.expect("the model");
                    let before = refusal(&model);
                    let life = CancelToken::new();
                    let store = app.session.owned_session_store.clone().map(|store| {
                        let closes = closes.clone();
                        Arc::new(move || closes.close("store", || close_session_store(&store)))
                            as CloseHook
                    });
                    let standing = if stands {
                        ZCodeAppStanding {
                            broker: Some(&app.broker),
                            model: Some(&model),
                            life: Some(&life),
                            ports: Some(&app.ports),
                            close_session_store: store,
                        }
                    } else {
                        ZCodeAppStanding::default()
                    };
                    let was_open = app.socket().exists();
                    let from = mark(&closes.events);
                    let answer = end_zcode_app_startup(&app.opening, &standing, STEP.into());
                    let events = raw(&closes.events, from);

                    let order = begun(&events);
                    let mut each_once = order.clone();
                    each_once.sort_unstable();
                    let owns = |resource: &str| owned.contains(&resource) && stands;
                    let mut expected = vec!["execution", "mcp", "store"];
                    expected.retain(|resource| owns(resource));
                    let lines = failed_closes(&events);
                    // The app's own close calls its store so.
                    let part = fails.map(|part| match part {
                        "store" => json!("session_store").to_string(),
                        part => json!(part).to_string(),
                    });
                    let checks = [
                        ("the answer", answer.to_string() == STEP),
                        (
                            "the line of the start",
                            failed_starts(&events) == [json!(STEP)],
                        ),
                        ("each owned part once, no given one", each_once == expected),
                        (
                            "the store last",
                            !owns("store") || order.last().is_some_and(|last| last == "store"),
                        ),
                        (
                            "the broker",
                            was_open && app.socket().exists() != owns("broker"),
                        ),
                        ("the model", (refusal(&model) != before) == stands),
                        (
                            "the life",
                            life.is_cancelled() == stands
                                && (!stands
                                    || matches!(life.reason(), Some(CancelReason::Shutdown))),
                        ),
                        (
                            "one line for a failed close",
                            lines.len() == usize::from(part.is_some())
                                && part.is_none_or(|part| lines[0].contains(&part)),
                        ),
                        (
                            "nothing of the close's own error",
                            !lines.iter().any(|line| line.contains("refuses to close")),
                        ),
                    ];
                    let wrong = checks.iter().filter(|(_, right)| !right);
                    wrong.map(|(name, _)| *name).collect()
                }

                #[test]
                fn a_failed_start_ends_once_what_the_app_owns_and_nothing_else() {
                    let directory = File::open(scratch("app-failure-s")).expect("the directory");
                    let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
                    let all = ["execution", "mcp", "store", "broker"];
                    let cases = [
                        ("all-owned", &all[..], None, true),
                        ("execution-refuses", &all[..], Some("execution"), true),
                        ("mcp-refuses", &all[..], Some("mcp"), true),
                        ("store-refuses", &all[..], Some("store"), true),
                        ("all-given", &[][..], None, true),
                        ("nothing-stands", &all[..], None, false),
                    ];
                    let mut found = Vec::new();
                    for (name, owned, fails, stands) in cases {
                        let wrong = wrong(name, owned, fails, stands, &sockets);
                        if !wrong.is_empty() {
                            found.push((name, wrong));
                        }
                    }
                    assert!(found.is_empty(), "{} of 6: {found:#?}", found.len());
                }

                /// The checks that do not hold for the maker over options that `change` has made
                /// one step refuse: a step before the ports, so none was made.
                fn wrong_of_the_maker(
                    place: &str,
                    change: impl FnOnce(&mut ZCodeAppOptions),
                    is_the_steps: impl FnOnce(&ZCodeAppError) -> bool,
                ) -> Vec<&'static str> {
                    let closes = Closes::default();
                    let mut options = given(place, &closes);
                    let port = Arc::new(ToldPort {
                        closes: closes.clone(),
                        real: None,
                    });
                    let events = closes.events.clone();
                    options.mcp_port_factory = Some(Arc::new(move |_| {
                        events.add(json!(["the factory is asked"]));
                        port.clone()
                    }));
                    change(&mut options);
                    let Err(error) = create_zcode_app(&options, &host(place)) else {
                        return vec!["the failure"];
                    };
                    let events = raw(&closes.events, 0);
                    let checks = [
                        ("the step's own error", is_the_steps(&error)),
                        (
                            "the line of the start",
                            failed_starts(&events) == [json!(error.to_string())],
                        ),
                        (
                            "no port was made",
                            !events.contains(&json!(["the factory is asked"])),
                        ),
                        ("nothing given was ended", begun(&events).is_empty()),
                    ];
                    let wrong = checks.iter().filter(|(_, right)| !right);
                    wrong.map(|(name, _)| *name).collect()
                }

                /// Early: the store cannot be opened, its directory lies below a file.
                #[test]
                fn a_session_that_fails_leaves_by_the_way_out() {
                    let _one_at_a_time = switches_lock();
                    let place = scratch("app-maker-session");
                    let file = format!("{place}/user/config.json");
                    let below = json!({ "storage": { "dir": format!("{place}/work/kept/store") } });
                    let wrong = wrong_of_the_maker(
                        &place,
                        |_| std::fs::write(&file, below.to_string()).expect("the configuration"),
                        |error| error.downcast_ref::<RuntimeError>().is_none(),
                    );
                    assert!(wrong.is_empty(), "{} of 4: {wrong:?}", wrong.len());
                }

                /// Late, as far as an option reaches: the hooks refuse a policy without a
                /// revision. The app's own store stands then; dropping it closes it too, so its
                /// end is shown on the function alone.
                #[test]
                fn hooks_that_fail_leave_by_the_way_out() {
                    let _one_at_a_time = switches_lock();
                    let place = scratch("app-maker-hooks");
                    // Without a hook in the workspace the step asks for no policy. Nothing runs it.
                    let hook = json!({ "type": "command", "command": "/nowhere/hook" });
                    let project = json!({ "hooks": {
                        "enabled": true, "events": { "SessionStart": [{ "hooks": [hook] }] },
                    } });
                    let files = json!({ "work/project.json": project.to_string() });
                    let policy = json!({ "mode": "user_decides", "policyRevision": " " });
                    let wrong = wrong_of_the_maker(
                        &place,
                        |options| {
                            write_files(Path::new(&place), &files);
                            options.project_config_path =
                                Some(format!("{place}/work/project.json"));
                            options.workspace_hook_trust_enabled = Some(true);
                            options.workspace_hook_policy = read(&policy);
                        },
                        |error| error.downcast_ref::<RuntimeError>().is_some(),
                    );
                    assert!(wrong.is_empty(), "{} of 4: {wrong:?}", wrong.len());
                }
            }
        }

        /// The first piece of the app object, over the steps' own doubles.
        mod app_object_tests {
            use std::panic::{AssertUnwindSafe, catch_unwind};

            use serde::{Serialize, Serializer, ser};
            use zc_rt::{CancelReason, CancelToken};

            use zc_core::runtime::types::ResumeSessionResult;

            use super::*;
            use crate::app::create_app::app_object::{ZCodeAppHead, ZCodeAppWork, request_value};
            use crate::app::input_facade::{CreateInputFacadeDeps, create_input_facade};
            use crate::app::plugin_facade::{PluginFacade, PluginFacadeOptions};
            use crate::app::types::{
                RespondWorkspaceHookReviewInput, RevokeWorkspaceHookTrustInput,
                ToggleWorkspaceHookReviewItemInput, ZCodeApp,
            };

            /// Where the close stands, whether the model is disposed, whether the life has ended.
            type Moments = Arc<Mutex<Vec<(&'static str, bool, bool)>>>;

            /// An app that owns nothing. The file keeps the short path of the broker's socket.
            fn stage(name: &str) -> (Opened, File) {
                let directory = File::open(scratch(name)).expect("the directory");
                let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
                let closes = Closes::default();
                let app = Opened::new(name, Vec::new(), &json!({}), &closes, &sockets);
                (app, directory)
            }

            fn model(app: &Opened) -> ZCodeAppModel {
                ZCodeAppModel::new(&app.input.options, &app.opening, &app.storage)
                    .expect("the model")
            }

            /// The text of a factory for a model that the registry does not know: another one
            /// before and behind the disposal.
            fn refusal(factory: &RuntimeModelFactory) -> String {
                let unknown = json!({ "providerId": "nobody", "modelId": "none" });
                let answer = factory(RuntimeModelFactoryInput {
                    selection: read(&unknown).expect("a selection"),
                    request_dependencies: None,
                });
                let error = answer.err().expect("the factory makes no model");
                error.message().to_string()
            }

            /// The object of `app`. Its session tells of its close, and panics there on request.
            fn object(
                app: &Opened,
                moments: &Moments,
                stopped: &str,
                panics: bool,
            ) -> ZCodeAppObject {
                let (model, life) = (model(app), CancelToken::new());
                let mut deps = app.facades().session_deps();
                let (factory, token) = (model.model_factory(), life.clone());
                let (told, stopped) = (moments.clone(), stopped.to_string());
                deps.close_dynamic_workflow_runs = Some(Arc::new(move || {
                    let moment = ("close", refusal(&factory) == stopped, token.is_cancelled());
                    told.lock().expect("the moments").push(moment);
                    assert!(!panics, "the close");
                    Ok(())
                }));
                let slot = ZCodeAppRuntimeSlot::default();
                assert!(slot.set(Arc::downgrade(&app.runtime)).is_ok());
                let resume = ZCodeAppResume::new(
                    app.input.options.clone(),
                    slot.clone(),
                    app.session.session_store.clone(),
                    app.opening.session_id.clone(),
                    app.opening.logger.clone(),
                    app.opening.trace_context.clone(),
                );
                let hooks = ZCodeAppWorkspaceHooks {
                    runtime: slot,
                    workspace_hook_runtime_security: None,
                };
                let head = ZCodeAppHead {
                    session_id: app.opening.session_id.clone(),
                    additional_directories: Some(vec!["/w/more".to_string()]),
                    runtime: app.runtime.clone(),
                    plugin_reference_catalog: PluginReferenceCatalog::default(),
                    plugins: plugins(app),
                };
                let trace_context = app.opening.trace_context.clone();
                let facade = create_session_facade(deps);
                let resume = Arc::new(resume);
                let gate = resume.clone();
                let input = create_input_facade(CreateInputFacadeDeps {
                    cli_default_selection: None,
                    artifact_store: None,
                    custom_command_prompt_resolver: None,
                    input_history_store: None,
                    logger: app.opening.logger.clone(),
                    prepare_user_execution_boundary: Arc::new(move |options| {
                        gate.prepare_user_execution_boundary(options)
                    }),
                    runtime: app.runtime.clone(),
                    session_id: app.opening.session_id.clone(),
                    trace_context: app.opening.trace_context.clone(),
                });
                let work = ZCodeAppWork::new(
                    attachments(app, 1),
                    app.script_workflows.clone(),
                    input,
                    app.facades().workflow_facade(),
                );
                let parts = (head, work);
                ZCodeAppObject::from_parts(facade, model, hooks, life, resume, trace_context, parts)
            }

            /// The attachments of `app` over a real store and a real file system in its home.
            /// Two of them with different clocks write different artifacts.
            fn attachments(app: &Opened, now: i64) -> ZCodeAppAttachments {
                let place = |name: &str| format!("{}/attachments/{name}", app.home);
                let store = create_node_tool_artifact_store(&NodeToolArtifactStoreOptions {
                    image_cache_root_dir: place("images"),
                    pdf_cache_root_dir: None,
                    root_dir: place("artifacts"),
                    video_cache_root_dir: place("videos"),
                });
                let files =
                    create_node_file_system_adapter(NodeFileSystemAdapterOptions::default());
                ZCodeAppAttachments {
                    session_store: app.session.session_store.clone(),
                    session_id: app.opening.session_id.clone(),
                    artifact_store: Arc::new(store),
                    file_system_port: Arc::new(files),
                    trace_context: app.opening.trace_context.clone(),
                    clock: Arc::new(zc_rt::FakeClock::new(now)),
                    random: Arc::new(|| 55),
                    threads: Registry::new(),
                }
            }

            /// The members of the input through the facade itself. A recorder stands in the place of
            /// the user's boundary, the runtime and the history store. It keeps names, kinds, ids
            /// and lengths, never the text of an input, and its answers name the call they answer.
            mod input_members {
                use zc_contracts::interfaces::input_history_port::{
                    InputHistoryEntry, InputHistoryEntryTime, InputHistoryKind,
                    InputHistoryStorePort, RecallPreviousInputHistoryInput,
                    RecordInputHistoryInput,
                };
                use zc_contracts::interfaces::session_port::{
                    PortError, SessionEventSink, TurnSteerResult,
                };
                use zc_contracts::interfaces::shared::ProjectId;
                use zc_contracts::tracing::tracer::TraceContext;
                use zc_core::agent::turn_state::TurnAttachment;
                use zc_core::runtime::internal_methods::{
                    EditPendingInputByIdOptions, FollowupMode, PendingInputReservationOptions,
                    RemovePendingInputByIdOptions, ReorderPendingInputOptions,
                    SetFollowupModeOptions, SetQueueAutoDrainOptions, SteerInputArg, Unsubscribe,
                };
                use zc_core::runtime::types::{
                    ContinueActiveTargetLoopOptions, ExecuteTurnOptions, PromptAdmissionOptions,
                    PromptAdmissionReceipt, RuntimeError, TurnResult,
                };

                use super::*;
                use crate::app::input_facade::InputFacadeRuntime;
                use crate::app::types::{
                    PromptBoundaryOptions, PromptInput, SendInputOptions, SendInputResult,
                    SteerTurnOptions, SubmitPromptOptions,
                };

                #[derive(Clone, Default)]
                struct Recorder(Arc<Mutex<Vec<String>>>);

                impl Recorder {
                    fn tell(&self, call: &str, facts: &str, trace: Option<&TraceContext>) {
                        let trace = trace.map_or("none", |trace| trace.trace_id.as_str());
                        let line = format!("{call} {facts} {trace}");
                        self.0.lock().expect("the calls").push(line);
                    }
                    fn take(&self) -> Vec<String> {
                        std::mem::take(&mut *self.0.lock().expect("the calls"))
                    }
                    fn steer(&self, call: &str, input: SteerInputArg) -> TurnSteerResult {
                        let SteerInputArg::Input(input) = input else {
                            panic!("the facade hands a structured input over")
                        };
                        let id = input.input_id.as_deref().unwrap_or("none");
                        let facts = format!("{id} {}", input.input.len());
                        self.tell(call, &facts, input.trace_context.as_ref());
                        queued(call)
                    }
                    fn reservation(&self, call: &str, options: &PendingInputReservationOptions) {
                        let (id, reservation) =
                            (&options.pending_input_id, &options.reservation_id);
                        let facts = format!("{id} {reservation}");
                        self.tell(call, &facts, Some(&options.trace_context));
                    }
                }

                fn queued(call: &str) -> TurnSteerResult {
                    TurnSteerResult::Queued {
                        pending_input_id: format!("pending_{call}"),
                        queue_length: 1,
                        turn_id: "turn_a".to_string(),
                    }
                }

                fn entry(id: String, kind: InputHistoryKind) -> InputHistoryEntry {
                    InputHistoryEntry {
                        id,
                        project_id: "project_a".to_string(),
                        session_id: None,
                        text: "an entry".to_string(),
                        attachments: None,
                        kind,
                        time: InputHistoryEntryTime { created: 1 },
                    }
                }

                impl InputHistoryStorePort for Recorder {
                    fn record_input_history(
                        &self,
                        input: RecordInputHistoryInput,
                    ) -> Result<Option<InputHistoryEntry>, PortError> {
                        let kind = json!(input.kind);
                        let kind = kind.as_str().expect("a kind");
                        self.tell("record", &format!("{kind} {}", input.text.len()), None);
                        Ok(Some(entry(format!("history_{kind}"), input.kind)))
                    }
                    fn recall_previous_input_history(
                        &self,
                        input: RecallPreviousInputHistoryInput,
                    ) -> Result<Option<InputHistoryEntry>, PortError> {
                        let skip = input.skip.unwrap_or(-1);
                        self.tell("recall", &format!("{} {skip}", input.project_id), None);
                        let id = format!("history_{skip}");
                        Ok(Some(entry(id, InputHistoryKind::Prompt)))
                    }
                }

                impl InputFacadeRuntime for Recorder {
                    fn get_project_id(&self) -> ProjectId {
                        "project_a".to_string()
                    }
                    fn subscribe_events(&self, _: Arc<dyn SessionEventSink>) -> Unsubscribe {
                        unreachable!("no check listens")
                    }
                    fn execute_turn(
                        &self,
                        input: &str,
                        _: Option<Vec<TurnAttachment>>,
                        options: Option<ExecuteTurnOptions>,
                    ) -> Result<TurnResult, RuntimeError> {
                        let options = options.unwrap_or_default();
                        let id = options.input_id.as_deref().unwrap_or("none");
                        let facts = format!("{id} {}", input.len());
                        self.tell("executeTurn", &facts, options.trace_context.as_ref());
                        Err(RuntimeError::new("executeTurn refuses"))
                    }
                    fn admit_prompt(
                        &self,
                        input: &str,
                        _: Option<Vec<TurnAttachment>>,
                        options: Option<PromptAdmissionOptions>,
                    ) -> Result<PromptAdmissionReceipt, RuntimeError> {
                        let options = options.unwrap_or_default();
                        let id = options.input_id.as_deref().unwrap_or("none");
                        let facts = format!("{id} {}", input.len());
                        self.tell("admitPrompt", &facts, options.trace_context.as_ref());
                        Ok(PromptAdmissionReceipt::Steer(queued("admitPrompt")))
                    }
                    fn enqueue_deferred_input(
                        &self,
                        input: SteerInputArg,
                    ) -> Result<TurnSteerResult, RuntimeError> {
                        Ok(self.steer("enqueueDeferredInput", input))
                    }
                    fn steer_turn(
                        &self,
                        input: SteerInputArg,
                    ) -> Result<TurnSteerResult, RuntimeError> {
                        Ok(self.steer("steerTurn", input))
                    }
                    fn continue_active_target_loop(
                        &self,
                        options: ContinueActiveTargetLoopOptions,
                    ) -> Result<Option<TurnResult>, RuntimeError> {
                        let id = options.input_id.as_deref().unwrap_or("none");
                        self.tell("continue", id, options.trace_context.as_ref());
                        Ok(None)
                    }
                    fn remove_pending_input_by_id(
                        &self,
                        options: RemovePendingInputByIdOptions,
                    ) -> Result<bool, RuntimeError> {
                        let reservation = options.reservation_id.as_deref().unwrap_or("none");
                        let facts = format!("{} {reservation}", options.pending_input_id);
                        self.tell("remove", &facts, Some(&options.trace_context));
                        Ok(true)
                    }
                    fn reserve_pending_input_by_id(
                        &self,
                        options: PendingInputReservationOptions,
                    ) -> Result<bool, RuntimeError> {
                        self.reservation("reserve", &options);
                        Ok(true)
                    }
                    fn mark_pending_input_promoting(
                        &self,
                        options: PendingInputReservationOptions,
                    ) -> Result<bool, RuntimeError> {
                        self.reservation("promote", &options);
                        Ok(true)
                    }
                    fn release_pending_input_reservation(
                        &self,
                        options: PendingInputReservationOptions,
                    ) -> Result<bool, RuntimeError> {
                        self.reservation("release", &options);
                        Ok(true)
                    }
                    fn edit_pending_input_by_id(
                        &self,
                        options: EditPendingInputByIdOptions,
                    ) -> Result<bool, RuntimeError> {
                        let facts =
                            format!("{} {}", options.pending_input_id, options.new_text.len());
                        self.tell("edit", &facts, Some(&options.trace_context));
                        Ok(true)
                    }
                    fn reorder_pending_input(
                        &self,
                        options: ReorderPendingInputOptions,
                    ) -> Result<bool, RuntimeError> {
                        let before = options.before_pending_input_id.as_deref();
                        let before = before.unwrap_or("none");
                        let facts = format!("{} {before}", options.pending_input_id);
                        self.tell("reorder", &facts, Some(&options.trace_context));
                        Ok(true)
                    }
                    fn clear_all_pending_inputs(
                        &self,
                        trace_context: &TraceContext,
                    ) -> Result<usize, RuntimeError> {
                        self.tell("clear", "all", Some(trace_context));
                        Ok(3)
                    }
                    fn set_queue_auto_drain(
                        &self,
                        options: SetQueueAutoDrainOptions,
                    ) -> Result<(), RuntimeError> {
                        let facts = options.auto_drain.to_string();
                        self.tell("autoDrain", &facts, Some(&options.trace_context));
                        Ok(())
                    }
                    fn complete_external_queue_drain(&self) {
                        self.tell("drained", "all", None);
                    }
                    fn set_followup_mode(
                        &self,
                        options: SetFollowupModeOptions,
                    ) -> Result<(), RuntimeError> {
                        let mode = format!("{:?}", options.mode);
                        self.tell("followup", &mode, Some(&options.trace_context));
                        Ok(())
                    }
                }

                /// The object of `app` with the recorder behind its input.
                fn recorded(app: &Opened, recorder: &Recorder) -> ZCodeAppObject {
                    let mut object = object(app, &Moments::default(), "", false);
                    let gate = recorder.clone();
                    object.work.input = create_input_facade(CreateInputFacadeDeps {
                        cli_default_selection: None,
                        artifact_store: None,
                        custom_command_prompt_resolver: None,
                        input_history_store: Some(Arc::new(recorder.clone())),
                        logger: app.opening.logger.clone(),
                        prepare_user_execution_boundary: Arc::new(
                            move |options: Option<&PromptBoundaryOptions>| {
                                let trace =
                                    options.and_then(|options| options.trace_context.as_ref());
                                gate.tell("boundary", "user", trace);
                                Ok(())
                            },
                        ),
                        runtime: Arc::new(recorder.clone()),
                        session_id: app.opening.session_id.clone(),
                        trace_context: app.opening.trace_context.clone(),
                    });
                    object
                }

                /// One member: its answer and the whole list of the calls it caused. The text of a
                /// failure holds what the recorder keeps, and that is no text of an input.
                fn check(
                    wrong: &mut Vec<String>,
                    recorder: &Recorder,
                    what: &str,
                    calls: &[&str],
                    answers: &dyn Fn() -> bool,
                ) {
                    let answered = catch_unwind(AssertUnwindSafe(answers)).unwrap_or(false);
                    let told = recorder.take();
                    if !answered || told != calls {
                        wrong.push(format!("{what}: answered {answered}, told {told:?}"));
                    }
                }

                /// `submit_prompt`, `send_input` and `continue_active_target` pass the user's
                /// boundary before the runtime. The lengths 11 to 15 tell the texts apart.
                #[test]
                fn the_input_answers_through_the_trait() {
                    let (app, _directory) = stage("app-object-input");
                    let recorder = Recorder::default();
                    let object = recorded(&app, &recorder);
                    let member: &dyn ZCodeApp = &object;
                    let trace = |id: &str| Some(TraceContext::new(id));
                    let text = |length: usize| PromptInput::Text("x".repeat(length));
                    let submit = |id: &str| SubmitPromptOptions {
                        input_id: Some(format!("in_{id}")),
                        trace_context: trace(id),
                        ..Default::default()
                    };
                    let steer = |id: &str| SteerTurnOptions {
                        input_id: Some(format!("in_{id}")),
                        trace_context: trace(id),
                        ..Default::default()
                    };
                    let mut wrong = Vec::new();
                    let mut check = |what: &str, calls: &[&str], answers: &dyn Fn() -> bool| {
                        check(&mut wrong, &recorder, what, calls, answers);
                    };
                    check(
                        "continue_active_target",
                        &["boundary user go", "continue in_go go"],
                        &|| matches!(member.continue_active_target(Some(submit("go"))), Ok(None)),
                    );
                    check("record_input_history", &["record prompt 11 none"], &|| {
                        let kind = Some(InputHistoryKind::Prompt);
                        let entry = member.record_input_history(&text(11), kind);
                        entry.is_some_and(|entry| entry.id == "history_prompt")
                    });
                    check(
                        "recall_previous_input_history",
                        &["recall project_a 7 none"],
                        &|| {
                            let entry = member.recall_previous_input_history(Some(7));
                            matches!(entry, Ok(Some(entry)) if entry.id == "history_7")
                        },
                    );
                    check(
                        "send_input",
                        &[
                            "boundary user send",
                            "admitPrompt in_send 12 send",
                            "record steered_input 12 none",
                        ],
                        &|| {
                            let options = SendInputOptions {
                                base: submit("send"),
                                ..Default::default()
                            };
                            let answer = member.send_input(&text(12), Some(options));
                            matches!(answer, Ok(SendInputResult::Steer(steer))
                                if steer == queued("admitPrompt"))
                        },
                    );
                    check(
                        "enqueue_deferred_input",
                        &[
                            "enqueueDeferredInput in_later 13 later",
                            "record steered_input 13 none",
                        ],
                        &|| {
                            let input = "x".repeat(13);
                            let answer =
                                member.enqueue_deferred_input(&input, Some(steer("later")));
                            matches!(answer, Ok(answer) if answer == queued("enqueueDeferredInput"))
                        },
                    );
                    check(
                        "steer_turn",
                        &[
                            "steerTurn in_steer 14 steer",
                            "record steered_input 14 none",
                        ],
                        &|| {
                            let answer = member.steer_turn(&"x".repeat(14), Some(steer("steer")));
                            matches!(answer, Ok(answer) if answer == queued("steerTurn"))
                        },
                    );
                    check(
                        "submit_prompt",
                        &[
                            "boundary user submit",
                            "record prompt 15 none",
                            "executeTurn in_submit 15 submit",
                        ],
                        &|| {
                            let answer = member.submit_prompt(&text(15), Some(submit("submit")));
                            answer.is_err_and(|error| error.to_string() == "executeTurn refuses")
                        },
                    );
                    check("set_followup_mode", &["followup Guide mode"], &|| {
                        let trace = trace("mode");
                        let answer = member.set_followup_mode(FollowupMode::Guide, trace.as_ref());
                        answer.is_ok()
                    });
                    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
                }

                /// Six members answer true alike: there the list of the calls alone tells them
                /// apart.
                #[test]
                fn the_queue_answers_through_the_trait() {
                    use crate::app::input_facade::RemoveQueueItemOptions;

                    let (app, _directory) = stage("app-object-queue");
                    let recorder = Recorder::default();
                    let object = recorded(&app, &recorder);
                    let member: &dyn ZCodeApp = &object;
                    let trace = |id: &str| TraceContext::new(id);
                    let mut wrong = Vec::new();
                    let mut check = |what: &str, calls: &[&str], answers: &dyn Fn() -> bool| {
                        check(&mut wrong, &recorder, what, calls, answers);
                    };
                    check("remove_queue_item", &["remove item_1 held_1 out"], &|| {
                        let options = RemoveQueueItemOptions {
                            reservation_id: Some("held_1".to_string()),
                            trace_context: Some(trace("out")),
                            ..Default::default()
                        };
                        matches!(member.remove_queue_item("item_1", Some(options)), Ok(true))
                    });
                    check(
                        "reserve_queue_item",
                        &["reserve item_2 held_2 hold"],
                        &|| {
                            let trace = trace("hold");
                            let answer =
                                member.reserve_queue_item("item_2", "held_2", Some(&trace));
                            matches!(answer, Ok(true))
                        },
                    );
                    check(
                        "mark_queue_item_promoting",
                        &["promote item_3 held_3 mark"],
                        &|| {
                            let (item, held, trace) = ("item_3", "held_3", trace("mark"));
                            let answer = member.mark_queue_item_promoting(item, held, Some(&trace));
                            matches!(answer, Ok(true))
                        },
                    );
                    check(
                        "release_queue_item_reservation",
                        &["release item_4 held_4 free"],
                        &|| {
                            let (item, held, trace) = ("item_4", "held_4", trace("free"));
                            let answer =
                                member.release_queue_item_reservation(item, held, Some(&trace));
                            matches!(answer, Ok(true))
                        },
                    );
                    check("edit_queue_item", &["edit item_5 16 change"], &|| {
                        let (text, trace) = ("x".repeat(16), trace("change"));
                        let answer = member.edit_queue_item("item_5", &text, Some(&trace));
                        matches!(answer, Ok(true))
                    });
                    check(
                        "reorder_queue_item",
                        &["reorder item_6 item_7 move"],
                        &|| {
                            let trace = trace("move");
                            let before = Some("item_7");
                            let answer = member.reorder_queue_item("item_6", before, Some(&trace));
                            matches!(answer, Ok(true))
                        },
                    );
                    check("clear_queue_items", &["clear all empty"], &|| {
                        let trace = trace("empty");
                        matches!(member.clear_queue_items(Some(&trace)), Ok(3))
                    });
                    check("set_queue_auto_drain", &["autoDrain true auto"], &|| {
                        let trace = trace("auto");
                        member.set_queue_auto_drain(true, Some(&trace)).is_ok()
                    });
                    check(
                        "complete_external_queue_drain",
                        &["drained all none"],
                        &|| {
                            member.complete_external_queue_drain();
                            true
                        },
                    );
                    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
                }
            }

            /// The members of the command workflows through the facade itself. A recorder stands
            /// behind it and keeps names, ids, kinds and lengths, never the text of a task. The
            /// runs are real ones over a store in the test's own home. Their agent refuses, so no
            /// program starts and no model is asked.
            /// The members of the session through the facade itself, over a real store in the test's
            /// home. A recorder stands in the place of the user's boundary; it keeps the id of a
            /// trace and the state of the goal at that moment, never a text of the session.
            mod session_members {
                use zc_contracts::config::index::{SupportedLocale, UiLocale, UiThemePreference};
                use zc_contracts::interfaces::session_port::CollaborationMode;
                use zc_contracts::interfaces::shared::SessionId;
                use zc_contracts::model::model::ModelSelection;
                use zc_contracts::tools::target::GoalStatus;
                use zc_contracts::tracing::tracer::TraceContext;

                use super::*;
                use crate::app::cli_default_selection::CliDefaultSelection;
                use crate::app::session_facade::SetTargetOptions;

                /// The trace of a call of the boundary and the goal's state before the call.
                type Crossings = Arc<Mutex<Vec<(String, Option<GoalStatus>)>>>;

                /// An app of its own for one check, or for checks that only read.
                struct Subject {
                    object: ZCodeAppObject,
                    crossings: Crossings,
                    app: Opened,
                    _directory: File,
                }

                impl Subject {
                    /// The app `name` whose user chose `level` of the model `m1` of `provider`. The
                    /// registry knows the provider `personal:a` alone.
                    fn new(name: &str, provider: &str, level: &str) -> Self {
                        let chosen = selection(provider, Some(level));
                        let clock = Arc::new(zc_rt::FakeClock::new(1));
                        let chosen = CliDefaultSelection::new(Some(chosen), clock);
                        Self::over(name, "edit", |deps| {
                            deps.cli_default_selection = Some(Arc::new(chosen));
                        })
                    }

                    /// The app `name` in `mode`, whose facade gets the deps that `change` leaves.
                    fn over(
                        name: &str,
                        mode: &str,
                        change: impl FnOnce(&mut CreateSessionFacadeDeps),
                    ) -> Self {
                        let directory = File::open(scratch(name)).expect("the directory");
                        let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
                        let given = json!({
                            "runtimeConfig": {
                                "workingDirectory": "/w/Project One", "mode": mode,
                            },
                        });
                        let owned = vec!["store".to_string()];
                        let app = Opened::new(name, owned, &given, &Closes::default(), &sockets);
                        let mut object = object(&app, &Moments::default(), "", false);
                        let mut deps = app.facades().session_deps();
                        change(&mut deps);
                        deps.provider_registry = options(true).provider_registry;
                        let mut config = deps.config_result.config.clone();
                        config.ui.locale = UiLocale::FaIr;
                        config.ui.theme = UiThemePreference::Light;
                        deps.config_result = Arc::new(ConfigResult {
                            config_port: deps.config_result.config_port.clone(),
                            config,
                            config_json: deps.config_result.config_json.clone(),
                            sources: deps.config_result.sources.clone(),
                        });
                        let crossings = Crossings::default();
                        let (told, store) = (crossings.clone(), app.session.session_store.clone());
                        let id = app.opening.session_id.clone();
                        deps.prepare_user_execution_boundary = Arc::new(move |options| {
                            let trace = options.and_then(|options| options.trace_context.as_ref());
                            let trace = trace.map(|trace| trace.trace_id.clone());
                            let goal = store.read_target(&id)?.map(|goal| goal.status);
                            let crossing = (trace.unwrap_or_default(), goal);
                            told.lock().expect("the crossings").push(crossing);
                            Ok(())
                        });
                        object.session_facade = create_session_facade(deps);
                        Self {
                            object,
                            crossings,
                            app,
                            _directory: directory,
                        }
                    }

                    /// The same app with a goal that stands. The crossing of that call is dropped.
                    fn with_goal(self) -> Self {
                        let goal = self.object.session_facade.set_target(goal("the seed"));
                        assert!(goal.is_ok(), "the seed of a goal");
                        self.crossings.lock().expect("the crossings").clear();
                        self
                    }

                    fn member(&self) -> &dyn ZCodeApp {
                        &self.object
                    }

                    /// One crossing, with the app's own trace, while the goal stood as `before`.
                    fn crossed(&self, before: Option<GoalStatus>) -> bool {
                        let trace = self.app.opening.trace_context.trace_id.clone();
                        *self.crossings.lock().expect("the crossings") == [(trace, before)]
                    }

                    fn goal_state(&self) -> Option<GoalStatus> {
                        let id = &self.app.opening.session_id;
                        let goal = self.app.session.session_store.read_target(id);
                        goal.expect("the store").map(|goal| goal.status)
                    }

                    /// Lays the session `id` with one message of the user into the store.
                    fn save_session(&self, id: &str, parent: Option<&str>, text: &str) {
                        let store = &self.app.session.session_store;
                        let mut session = json!({
                            "id": id, "projectID": "proj_1", "slug": "s", "directory": "/work",
                            "title": "T", "version": "0.1.0", "time": { "created": 5 },
                        });
                        if let Some(parent) = parent {
                            session["parentID"] = json!(parent);
                            session["taskType"] = json!("subagent_child");
                        }
                        let session = read(&session).expect("a session");
                        store.create_session(&session).expect("the session");
                        let message = format!("msg_{id}");
                        let info = read(&json!({
                            "id": message, "sessionID": id, "role": "user",
                            "time": { "created": 6 }, "agent": "build",
                        }));
                        let info = info.expect("a message");
                        store.save_message(&info, None).expect("the message");
                        self.save_part(id, &message, "0", json!({ "type": "text", "text": text }));
                    }

                    fn save_part(&self, session: &str, message: &str, at: &str, mut part: Value) {
                        part["id"] = json!(format!("prt_{at}_{message}"));
                        part["sessionID"] = json!(session);
                        part["messageID"] = json!(message);
                        let part = read(&part).expect("a part");
                        let store = &self.app.session.session_store;
                        store.save_part(&part, None).expect("the part");
                    }
                }

                fn selection(provider: &str, level: Option<&str>) -> ModelSelection {
                    let mut selection = json!({ "providerId": provider, "modelId": "m1" });
                    if let Some(level) = level {
                        selection["options"] = json!({ "reasoningLevel": level });
                    }
                    read(&selection).expect("a selection")
                }

                fn goal(objective: &str) -> SetTargetOptions {
                    SetTargetOptions {
                        objective: objective.to_string(),
                        ..SetTargetOptions::default()
                    }
                }

                /// The names of the checks that fell. A check that panics falls too, and the next
                /// one runs.
                #[derive(Default)]
                struct Fallen(Vec<&'static str>);

                impl Fallen {
                    fn check(&mut self, what: &'static str, holds: impl FnOnce() -> bool) {
                        if !catch_unwind(AssertUnwindSafe(holds)).unwrap_or(false) {
                            self.0.push(what);
                        }
                    }
                }

                /// The readers share one app, for none of them writes, and each compares a value
                /// that no other one answers. Each member that writes has an app of its own.
                ///
                /// NOT SHOWN through the object: a goal whose run the last exit left open.
                #[test]
                fn the_session_answers_through_the_trait() {
                    let mut fallen = Fallen::default();

                    let own = Subject::new("app-object-session-own", "personal:a", "low");
                    let strange = Subject::new("app-object-session-strange", "nobody", "far");
                    let (one, two) = ("sess_child_1", "sess_child_2");
                    let agent = |child: &str| {
                        json!({
                            "type": "tool", "callID": format!("call_{child}"), "tool": "Agent",
                            "state": {
                                "status": "completed", "input": { "description": "d" },
                                "output": json!({ "childSessionId": child }).to_string(),
                                "title": "t", "metadata": {}, "time": { "start": 7, "end": 8 },
                            },
                        })
                    };
                    own.save_session("sess_a", None, "the parent's");
                    own.save_session(one, Some("sess_a"), "the first child's");
                    own.save_session(two, Some("sess_a"), "the second child's");
                    own.save_part("sess_a", "msg_sess_a", "1", agent(one));
                    own.save_part("sess_a", "msg_sess_a", "2", agent(two));
                    let todos = json!([
                        { "content": "one", "status": "pending", "priority": "low" },
                    ]);
                    let todos: Vec<TodoItem> = read(&todos).expect("the todos");
                    let id: &SessionId = &own.app.opening.session_id;
                    let store = &own.app.session.session_store;
                    store.update_todos(id, &todos).expect("the todos");

                    let member = own.member();
                    // Not `plan`: the runtime lays that one apart into a mode and a switch.
                    fallen.check("get_mode", || member.get_mode() == CollaborationMode::Edit);
                    fallen.check("get_model", || member.get_model() == "personal:a/m1");
                    fallen.check("get_current_model_option", || {
                        let option = member.get_current_model_option();
                        option.is_some_and(|option| option.ref_.provider_id == "personal:a")
                            && strange.member().get_current_model_option().is_none()
                    });
                    // Asked where the current model is another one, which has no option.
                    fallen.check("get_model_option", || {
                        let asked = selection("personal:a", None);
                        let option = strange.member().get_model_option(&asked);
                        option.is_some_and(|option| option.ref_.provider_id == "personal:a")
                    });
                    fallen.check("get_locale", || {
                        member.get_locale() == SupportedLocale::FaIr
                    });
                    fallen.check("get_theme", || {
                        member.get_theme() == UiThemePreference::Light
                    });
                    // The registry gives no level for a model that it owns; for another one the
                    // level of the session is the answer.
                    fallen.check("get_default_thought_level", || {
                        member.get_default_thought_level().is_none()
                            && strange.member().get_default_thought_level().as_deref()
                                == Some("far")
                    });
                    fallen.check("get_thought_level", || {
                        member.get_thought_level().as_deref() == Some("low")
                    });
                    fallen.check("load_session_transcript", || {
                        let messages = member.load_session_transcript().expect("the messages");
                        messages.len() == 1 && messages[0].content.contains("the parent's")
                    });
                    fallen.check("read_subagents", || {
                        let page = member.read_subagents(None, Some(1)).expect("the subagents");
                        page.child_session_ids == [one, two]
                            && (page.ended.total, page.ended.items.len()) == (2, 1)
                    });
                    // A child that no message of the parent names: this check alone knows it.
                    let third = "sess_child_3";
                    own.save_session(third, Some("sess_a"), "the third child's");
                    fallen.check("read_subagent_transcript", || {
                        let child = member.read_subagent_transcript(third).expect("the child");
                        child.session_id == third
                            && child.messages.len() == 1
                            && child.messages[0].message.content == "the third child's"
                    });
                    fallen.check("read_todos", || {
                        member.read_todos().expect("the todos") == todos
                    });

                    let read_goal =
                        Subject::new("app-object-goal-read", "personal:a", "low").with_goal();
                    fallen.check("read_target", || {
                        let goal = read_goal.member().read_target().expect("the store");
                        goal.is_some_and(|goal| goal.objective == "the seed")
                            && read_goal
                                .crossings
                                .lock()
                                .expect("the crossings")
                                .is_empty()
                    });
                    let set = Subject::new("app-object-goal-set", "personal:a", "low");
                    fallen.check("set_target", || {
                        let answer = set.member().set_target(goal("the new one"));
                        answer.expect("the goal").objective == "the new one"
                            && set.crossed(None)
                            && set.goal_state() == Some(GoalStatus::Active)
                    });
                    let paused =
                        Subject::new("app-object-goal-status", "personal:a", "low").with_goal();
                    fallen.check("update_target_status", || {
                        let answer = paused.member().update_target_status(GoalStatus::Paused);
                        let goal = answer.expect("the store").expect("the goal");
                        goal.status == GoalStatus::Paused
                            && paused.crossed(Some(GoalStatus::Active))
                            && paused.goal_state() == Some(GoalStatus::Paused)
                    });
                    let cleared =
                        Subject::new("app-object-goal-clear", "personal:a", "low").with_goal();
                    fallen.check("clear_target", || {
                        cleared.member().clear_target().expect("the store")
                            && cleared.crossed(Some(GoalStatus::Active))
                            && cleared.goal_state().is_none()
                    });
                    let titled = Subject::new("app-object-title", "personal:a", "low");
                    titled.save_session("sess_a", None, "a text");
                    fallen.check("set_custom_session_title", || {
                        let trace = Some(TraceContext::new("trace_title"));
                        let title = "By hand".to_string();
                        let answer = titled.member().set_custom_session_title(title, trace);
                        let id = &titled.app.opening.session_id;
                        let session = titled.app.session.session_store.get_session(id);
                        let session = session.expect("the store").expect("the session");
                        answer.is_ok() && session.title == "By hand"
                    });

                    let count = fallen.0.len();
                    assert!(fallen.0.is_empty(), "{count}: {:?}", fallen.0);
                }

                /// The catalogs, the background tasks, the checkpoints, the calls of a model and the
                /// settings. No model is asked, no network is reached and no program runs: a double
                /// of the model and one of the execution port stand behind the facade's runtime.
                mod calls_and_settings {
                    use zc_contracts::interfaces::execution_port::{
                        BackgroundExecutionSnapshot, ExecutionOptionalMethod,
                    };
                    use zc_contracts::model::index::{
                        ModelId, ModelInputMessage, ModelMessageContent, ModelMessageContentBlock,
                        ModelProtocolError, ModelProviderId,
                    };
                    use zc_contracts::model::invocation_context::ModelInvocationContext;
                    use zc_contracts::model::model::{
                        Model, ModelEvent, ModelEventStream, ModelOptionSpecs, ModelOptions,
                        ModelProperties, ModelRequest, ModelResult,
                    };
                    use zc_core::runtime::internal_methods::AgentRuntimeCoreMethods;
                    use zc_core::runtime::methods::sample_model::{
                        SampleModelInput, SampleModelOptions, SampleModelSource,
                    };
                    use zc_core::runtime::methods::workspace_generate_text::{
                        ModelConnectivityTestInput, WorkspaceGenerateTextInput,
                        WorkspaceModelCallOptions,
                    };
                    use zc_core::runtime_task::registry::{RuntimeTaskSnapshot, RuntimeTaskType};
                    use zc_shared::background_bash_output::BackgroundBashOutputResult;

                    use super::*;
                    use crate::app::session_facade::ModelRequest as AskedModel;

                    /// What the double of the model answers, its own text.
                    const ANSWER: &str = "the double's own answer";
                    /// What the double of the execution port answers as the output of a task.
                    const OUTPUT: &str = "the task's own output";

                    fn typed<T: serde::de::DeserializeOwned>(value: Value) -> T {
                        read(&value).expect("the type")
                    }

                    /// The calls of the doubles: a method, names, ids, counts and lengths, never a
                    /// text.
                    #[derive(Clone, Default)]
                    struct Calls(Arc<Mutex<Vec<String>>>);

                    impl Calls {
                        fn tell(&self, call: String) {
                            self.0.lock().expect("the calls").push(call);
                        }

                        fn are(&self, expected: &[&str]) -> bool {
                            *self.0.lock().expect("the calls") == expected
                        }
                    }

                    /// The double of a model.
                    struct Speaker {
                        calls: Calls,
                        provider: ModelProviderId,
                        name: ModelId,
                        properties: ModelProperties,
                        specs: ModelOptionSpecs,
                        options: ModelOptions,
                    }

                    impl Speaker {
                        fn new(calls: Calls, selection: &ModelSelection) -> Self {
                            Self {
                                calls,
                                provider: selection.provider_id.clone(),
                                name: selection.model_id.clone(),
                                properties: typed(json!({
                                    "requiresMfjsToolSchema": false, "contextWindow": 200000,
                                    "inputFormat": {
                                        "supportsText": true, "supportsImage": false,
                                        "supportsVideo": false, "supportsAudio": false,
                                        "supportsPdf": false,
                                    },
                                    "outputFormat": { "supportsText": true },
                                    "supportsToolCall": true, "supportsJsonSchemaOutput": true,
                                    "supportsNativeWebSearch": false,
                                    "supportsMidConversationSystem": false,
                                })),
                                specs: typed(json!({
                                    "reasoningLevel": { "values": ["low", "high"], "map": "" },
                                    "maxOutputTokens": { "max": 32000, "map": "" },
                                })),
                                options: ModelOptions::default(),
                            }
                        }

                        fn tell(&self, method: &str, request: &ModelRequest) {
                            let asked = request.options.as_ref();
                            let limit = asked.and_then(|options| options.max_output_tokens);
                            let limit = limit.or(self.options.max_output_tokens);
                            let limit = limit.map_or("none".to_string(), |limit| limit.to_string());
                            let length: usize = request.messages.iter().map(length).sum();
                            let count = request.messages.len();
                            let model = format!("{}/{}", self.provider, self.name);
                            self.calls.tell(format!(
                                "{method} {model} limit {limit} messages {count} length {length}"
                            ));
                        }
                    }

                    fn length(message: &ModelInputMessage) -> usize {
                        match &message.content {
                            ModelMessageContent::Text(text) => text.len(),
                            ModelMessageContent::Blocks(blocks) => blocks
                                .iter()
                                .map(|block| match block {
                                    ModelMessageContentBlock::Text(block) => block.text.len(),
                                    _ => 0,
                                })
                                .sum(),
                        }
                    }

                    impl Model for Speaker {
                        fn provider_id(&self) -> &ModelProviderId {
                            &self.provider
                        }

                        fn model_id(&self) -> &ModelId {
                            &self.name
                        }

                        fn properties(&self) -> &ModelProperties {
                            &self.properties
                        }

                        fn option_specs(&self) -> &ModelOptionSpecs {
                            &self.specs
                        }

                        fn options(&self) -> &ModelOptions {
                            &self.options
                        }

                        fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
                            Box::new(Self {
                                calls: self.calls.clone(),
                                provider: self.provider.clone(),
                                name: self.name.clone(),
                                properties: self.properties,
                                specs: self.specs.clone(),
                                options: options.unwrap_or_else(|| self.options.clone()),
                            })
                        }

                        fn generate_text(
                            &self,
                            request: &ModelRequest,
                            _invocation: &ModelInvocationContext,
                        ) -> Result<ModelResult, ModelProtocolError> {
                            self.tell("generate", request);
                            Ok(typed(json!({
                                "text": ANSWER, "finishReason": "stop",
                                "usage": { "inputTokens": 1 },
                            })))
                        }

                        fn stream_text(
                            &self,
                            request: &ModelRequest,
                            _invocation: &ModelInvocationContext,
                        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError>
                        {
                            self.tell("stream", request);
                            Ok(Box::new(OneEvent(Some(typed(json!({
                                "type": "finish", "finishReason": "stop",
                                "usage": { "inputTokens": 1 },
                            }))))))
                        }
                    }

                    struct OneEvent(Option<ModelEvent>);

                    impl ModelEventStream for OneEvent {
                        fn next(
                            &mut self,
                            _cancel: &CancelToken,
                        ) -> Result<Option<ModelEvent>, ModelProtocolError>
                        {
                            Ok(self.0.take())
                        }
                    }

                    /// The double of the execution port. It starts nothing.
                    struct Tasks(Calls);

                    impl ExecutionPort for Tasks {
                        fn implements(&self, method: ExecutionOptionalMethod) -> bool {
                            matches!(
                                method,
                                ExecutionOptionalMethod::ReadBackgroundBashOutput
                                    | ExecutionOptionalMethod::CancelBackgroundTask
                            )
                        }

                        fn run(
                            &self,
                            _request: &ExecutionRequest,
                            _options: &ExecutionRunOptions,
                            _cancel: &CancelToken,
                        ) -> Result<ExecutionResult, PortError> {
                            self.0.tell("run".to_string());
                            Err(PortError::Unsupported { method: "run" })
                        }

                        fn read_background_bash_output(
                            &self,
                            task_id: &str,
                            session_id: &str,
                        ) -> Result<BackgroundBashOutputResult, PortError> {
                            self.0.tell(format!("read {task_id} of {session_id}"));
                            Ok(typed(json!({
                                "kind": "output", "workId": task_id, "status": "running",
                                "output": OUTPUT, "truncated": false, "outputPath": "out",
                            })))
                        }

                        fn cancel_background_task(
                            &self,
                            task_id: &str,
                        ) -> Result<Option<BackgroundExecutionSnapshot>, PortError>
                        {
                            self.0.tell(format!("cancel {task_id}"));
                            Ok(Some(typed(json!({
                                "taskId": task_id, "status": "cancelled",
                                "startedAt": "2026-01-01T00:00:00.000Z",
                                "completedAt": "2026-01-01T00:00:01.000Z",
                            }))))
                        }
                    }

                    /// The app `name` whose user chose `level` of the model `m1` of `provider`, over
                    /// both doubles. The session's own model is `session/m1`. The double of
                    /// `prepare_resume` lays the message `msg_late` and its checkpoint down as it
                    /// is called: whoever comes before it finds neither.
                    fn asked(name: &str, provider: &str, level: &str) -> (Subject, Calls) {
                        let calls = Calls::default();
                        let clock = Arc::new(zc_rt::FakeClock::new(1));
                        let chosen = selection(provider, Some(level));
                        let chosen = CliDefaultSelection::new(Some(chosen), clock);
                        let subject = Subject::over(name, "edit", |deps| {
                            deps.cli_default_selection = Some(Arc::new(chosen));
                            let own = Some(selection("session", None));
                            AgentRuntimeCoreMethods::set_session_model_selection(
                                &*deps.runtime,
                                own,
                            );
                            let told = calls.clone();
                            let mut inside = deps.runtime.lock();
                            inside.execution_port = Some(Arc::new(Tasks(calls.clone())));
                            inside.model_factory = Arc::new(move |input| {
                                Ok(Arc::new(Speaker::new(told.clone(), &input.selection)))
                            });
                            let events = inside.event_store.clone();
                            drop(inside);
                            let (told, store) = (calls.clone(), deps.session_store.clone());
                            let id = deps.session_id.clone();
                            deps.prepare_resume = Arc::new(move |options| {
                                let trace = options.and_then(|given| given.trace_context.as_ref());
                                let trace = trace.map_or("no trace", |trace| &trace.trace_id);
                                told.tell(format!("resume with {trace}"));
                                let message = typed(json!({
                                    "id": "msg_late", "sessionID": id, "role": "user",
                                    "time": { "created": 9 }, "agent": "build",
                                }));
                                store.save_message(&message, None)?;
                                events.append(typed(json!({
                                    "id": "evt_1", "sessionId": id, "type": "checkpoint_created",
                                    "timestamp": "2026-01-01T00:00:00.000Z",
                                    "traceId": "trace_seed", "sequenceNumber": 1,
                                    "payload": {
                                        "checkpointId": "checkpoint_1", "messageId": "msg_late",
                                        "scope": "workspace", "snapshotRef": "snapshot_1",
                                    },
                                })))?;
                                Ok(())
                            });
                        });
                        (subject, calls)
                    }

                    fn own(name: &str) -> (Subject, Calls) {
                        asked(name, "personal:a", "low")
                    }

                    fn to_write(provider: &str, prompt: &str) -> WorkspaceGenerateTextInput {
                        WorkspaceGenerateTextInput {
                            selection: selection(provider, None),
                            prompt: Some(prompt.to_string()),
                            messages: None,
                            tools: None,
                            query_source: "a_test".to_string(),
                            max_output_tokens: Some(50),
                        }
                    }

                    /// Each check has an app of its own, and what it writes or asks for is asked for
                    /// by no other check. The texts are compared by value or by length, and a check
                    /// that falls names the member alone.
                    #[test]
                    fn the_calls_and_the_settings_answer_through_the_trait() {
                        let mut fallen = Fallen::default();

                        // Both doubles took hold: the facade itself reaches them.
                        let (proof, calls) = own("app-object-doubles");
                        let facade = &proof.object.session_facade;
                        let output = facade.read_background_bash_output("task_proof", None);
                        assert!(output.is_ok(), "the double of the execution port");
                        let options = WorkspaceModelCallOptions::default();
                        let text = facade.generate_workspace_text(to_write("proof", "ab"), options);
                        assert!(text.is_ok(), "the double of the model");
                        assert!(
                            calls.are(&[
                                "read task_proof of sess_a",
                                "generate proof/m1 limit 50 messages 1 length 2",
                            ]),
                            "the doubles did not take hold"
                        );

                        let (subject, _) = own("app-object-list-models");
                        fallen.check("list_models", || {
                            let models = subject.member().list_models();
                            models.len() == 1 && models[0].ref_.provider_id == "personal:a"
                        });
                        let (subject, _) = own("app-object-list-levels");
                        let (strange, _) = asked("app-object-list-levels-none", "nobody", "far");
                        fallen.check("list_thought_levels", || {
                            subject.member().list_thought_levels() == ["low", "high"]
                                && strange.member().list_thought_levels().is_empty()
                        });

                        let (subject, calls) = own("app-object-read-output");
                        fallen.check("read_background_bash_output", || {
                            let other: SessionId = typed(json!("sess_other"));
                            let member = subject.member();
                            let answer = member.read_background_bash_output("task_r", Some(&other));
                            let Ok(BackgroundBashOutputResult::Output(answer)) = answer else {
                                return false;
                            };
                            answer.work_id == "task_r"
                                && answer.output.len() == OUTPUT.len()
                                && calls.are(&["read task_r of sess_other"])
                        });
                        // The task is the test's own; no process stands behind it.
                        let (subject, calls) = own("app-object-cancel-task");
                        let runtime = &subject.app.runtime;
                        let registry = runtime.lock().runtime_task_registry.clone();
                        let task = RuntimeTaskType::LocalBash;
                        registry.register(RuntimeTaskSnapshot::new("task_c", task, 0));
                        fallen.check("cancel_background_task", || {
                            let trace = Some(TraceContext::new("trace_cancel"));
                            let answer = subject.member().cancel_background_task("task_c", trace);
                            let answer = answer.expect("the answer");
                            let events = runtime.lock().event_store.clone();
                            let events = events.get_events(&subject.app.opening.session_id);
                            let events = events.expect("the events");
                            answer.cancelled
                                && answer.task_id == "task_c"
                                && calls.are(&["cancel task_c"])
                                && events.iter().any(|event| event.trace_id == "trace_cancel")
                        });

                        let (subject, calls) = own("app-object-list-checkpoints");
                        subject.save_session("sess_a", None, "the first");
                        fallen.check("list_checkpoints", || {
                            let answer = subject.member().list_checkpoints(None);
                            let answer = answer.expect("the checkpoints");
                            answer.len() == 1
                                && answer[0].checkpoint_id == "checkpoint_1"
                                && calls.are(&["resume with no trace"])
                                && subject.crossings.lock().expect("the crossings").is_empty()
                        });
                        let (subject, calls) = own("app-object-fork");
                        subject.save_session("sess_a", None, "the first");
                        fallen.check("fork_from_checkpoint", || {
                            let trace = Some(TraceContext::new("trace_fork"));
                            let target: MessageId = typed(json!("msg_late"));
                            let member = subject.member();
                            let fork = member.fork_from_checkpoint(None, Some(target), trace);
                            let fork = fork.expect("the fork");
                            let store = &subject.app.session.session_store;
                            let copy = store.get_session(&fork.forked_session_id);
                            fork.parent_session_id == "sess_a"
                                && fork.target_message_id == "msg_late"
                                && fork.copied_message_count == 2
                                && copy.expect("the store").is_some()
                                && calls.are(&["resume with trace_fork"])
                                && subject.crossings.lock().expect("the crossings").is_empty()
                        });

                        let (subject, calls) = own("app-object-sample");
                        fallen.check("sample_model", || {
                            let input = SampleModelInput {
                                request: json!({
                                    "messages": [{
                                        "role": "user",
                                        "content": { "type": "text", "text": "to sample" },
                                    }],
                                    "maxTokens": 40,
                                }),
                                source: SampleModelSource {
                                    plugin_id: "plugin".to_string(),
                                    server_name: "server".to_string(),
                                    app_identity: "app".to_string(),
                                },
                            };
                            let options = SampleModelOptions {
                                abort_signal: CancelToken::new(),
                                trace_context: None,
                            };
                            let answer = subject.member().sample_model(input, options);
                            answer.is_ok_and(|answer| answer.content.text.len() == ANSWER.len())
                                && calls.are(&["generate session/m1 limit 40 messages 1 length 9"])
                        });
                        let (subject, calls) = own("app-object-generate");
                        fallen.check("generate_workspace_text", || {
                            let options = WorkspaceModelCallOptions::default();
                            let input = to_write("writer", "to write down");
                            let answer = subject.member().generate_workspace_text(input, options);
                            answer.is_ok_and(|answer| answer.text.len() == ANSWER.len())
                                && calls.are(&["generate writer/m1 limit 50 messages 1 length 13"])
                        });
                        let (subject, calls) = own("app-object-connectivity");
                        fallen.check("test_model_connectivity", || {
                            let options = WorkspaceModelCallOptions::default();
                            let selection = selection("probed", None);
                            let input = ModelConnectivityTestInput { selection };
                            let answer = subject.member().test_model_connectivity(input, options);
                            answer.is_ok()
                                && calls.are(&["stream probed/m1 limit 1 messages 2 length 35"])
                        });

                        let (subject, _) = own("app-object-set-mode");
                        fallen.check("set_mode", || {
                            let answer = subject.member().set_mode(CollaborationMode::Yolo);
                            let answer = answer.expect("the mode");
                            answer.mode == CollaborationMode::Yolo
                                && answer.previous_mode == CollaborationMode::Edit
                                && subject.member().get_mode() == CollaborationMode::Yolo
                        });
                        let (subject, _) = asked("app-object-set-model", "nobody", "far");
                        fallen.check("set_model", || {
                            let asked = AskedModel::Selection(selection("personal:a", Some("low")));
                            let answer = subject.member().set_model(&asked, false);
                            let answer = answer.expect("the model");
                            answer.model == "personal:a/m1"
                                && answer.previous_model == "nobody/m1"
                                && subject.member().get_model() == "personal:a/m1"
                        });
                        let (subject, _) = own("app-object-set-level");
                        fallen.check("set_thought_level", || {
                            let answer = subject.member().set_thought_level("high");
                            let answer = answer.expect("the level");
                            answer.thought_level == "high"
                                && answer.previous_thought_level.as_deref() == Some("low")
                                && subject.member().get_thought_level().as_deref() == Some("high")
                        });
                        let (subject, _) = own("app-object-set-locale");
                        let file = &subject.app.opening.config_result.sources.user.path;
                        // The member writes a file: before it is asked, that file is the test's own.
                        let home = scratch("app-object-set-locale");
                        assert!(
                            file.starts_with(&format!("{home}/")),
                            "the file of the locale is not the test's own"
                        );
                        fallen.check("set_locale", || {
                            let answer = subject.member().set_locale(UiLocale::ZhCn);
                            let answer = answer.expect("the locale");
                            let written = std::fs::read_to_string(file).expect("the file");
                            answer.config_path == *file
                                && answer.locale == SupportedLocale::ZhCn
                                && answer.previous_locale == SupportedLocale::FaIr
                                && written.contains("zh-CN")
                                && subject.member().get_locale() == SupportedLocale::ZhCn
                        });

                        let count = fallen.0.len();
                        assert!(fallen.0.is_empty(), "{count}: {:?}", fallen.0);
                    }
                }

                /// The members of the MCP servers. No server is started: a double stands behind the
                /// port of the facade.
                mod servers {
                    use std::sync::atomic::{AtomicBool, Ordering};

                    use zc_contracts::interfaces::mcp_port::{
                        McpAppConnection, McpAppConnectionListener, McpListResourceTemplatesResult,
                        McpListResourcesRequest, McpListResourcesResult, McpOptionalMethod,
                        McpReadResourceRequest, McpReadResourceResult,
                        McpResourceSubscriptionRequest, McpServerStatusKind, McpUnsubscribe,
                    };
                    use zc_core::mcp::app_tools::McpAppProvidedToolDefinition;
                    use zc_core::runtime::internal_methods::AgentRuntimeCoreMethods;
                    use zc_shared::mcp_apps::contract::McpAppsToolVisibility;

                    use super::*;

                    fn typed<T: serde::de::DeserializeOwned>(value: Value) -> T {
                        read(&value).expect("the type")
                    }

                    fn state(status: &str, tools: i64) -> McpServerStatus {
                        typed(json!({
                            "status": status, "transport": "stdio", "toolCount": tools,
                            "updatedAt": "then",
                        }))
                    }

                    /// The double. It keeps the kind of a call, the name of its server, the address
                    /// of a resource or the key of a subscriber, the number of arguments and
                    /// whether the token had ended, and nothing of a configuration.
                    #[derive(Clone, Default)]
                    struct Servers(Arc<Mutex<Vec<String>>>);

                    impl Servers {
                        fn tell(&self, call: String) {
                            self.0.lock().expect("the calls").push(call);
                        }

                        fn tell_with(&self, call: String, cancel: &CancelToken) {
                            let life = if cancel.is_cancelled() {
                                "ended"
                            } else {
                                "alive"
                            };
                            self.tell(format!("{call} {life}"));
                        }

                        /// The calls that the double answered. One that it refused stays until the
                        /// end of the test.
                        fn take(&self) -> Vec<String> {
                            let mut calls = self.0.lock().expect("the calls");
                            let all = std::mem::take(&mut *calls);
                            let (refused, answered) = all
                                .into_iter()
                                .partition(|call| call.starts_with("refused"));
                            *calls = refused;
                            answered
                        }
                    }

                    impl McpPort for Servers {
                        fn implements(&self, _: McpOptionalMethod) -> bool {
                            true
                        }
                        fn on_app_connection_invalidated(
                            &self,
                            server_name: &str,
                            listener: McpAppConnectionListener,
                        ) -> Result<McpUnsubscribe, PortError> {
                            self.tell(format!("listen {server_name}"));
                            listener();
                            let (told, name) = (self.clone(), server_name.to_string());
                            Ok(Box::new(move || told.tell(format!("undo {name}"))))
                        }
                        fn app_connection_snapshot(
                            &self,
                            server_name: &str,
                        ) -> Result<Option<McpAppConnection>, PortError> {
                            self.tell(format!("snapshot {server_name}"));
                            Ok(Some(McpAppConnection {
                                identity: format!("snapshot of {server_name}"),
                                generation: 1,
                            }))
                        }
                        fn wait_for_app_connection(
                            &self,
                            server_name: &str,
                            cancel: &CancelToken,
                        ) -> Result<Option<McpAppConnection>, PortError> {
                            self.tell_with(format!("wait {server_name}"), cancel);
                            Ok(Some(McpAppConnection {
                                identity: format!("wait of {server_name}"),
                                generation: 2,
                            }))
                        }
                        fn connect_configured_servers(
                            &self,
                            _: &[(String, McpServerConfig)],
                            _: &McpConnectOptions,
                            _: &CancelToken,
                        ) -> Result<McpConnectionSnapshot, PortError> {
                            self.tell("refused: connect all".to_string());
                            nothing()
                        }
                        fn connect_server(
                            &self,
                            name: &str,
                            _: &McpServerConfig,
                            _: &McpConnectOptions,
                            cancel: &CancelToken,
                        ) -> Result<McpServerStatus, PortError> {
                            self.tell_with(format!("connect {name}"), cancel);
                            Ok(state("connected", 3))
                        }
                        fn disconnect_server(
                            &self,
                            name: &str,
                        ) -> Result<Option<McpServerStatus>, PortError> {
                            self.tell(format!("disconnect {name}"));
                            Ok(Some(state("disconnected", 4)))
                        }
                        fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
                            self.tell("status".to_string());
                            Ok(typed(json!({ "running": state("connected", 7) })))
                        }
                        fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
                            self.tell("tools".to_string());
                            let tool = |server: &str, tool: &str, open_to: &str| {
                                typed(json!({
                                    "serverName": server, "toolName": tool,
                                    "inputSchema": { "type": "object" }, "visibility": [open_to],
                                }))
                            };
                            Ok(vec![
                                tool("shown", "seen", "model"),
                                tool("called", "act", "app"),
                            ])
                        }
                        fn call_tool(
                            &self,
                            request: &McpCallToolRequest,
                            _: &McpCallToolOptions,
                            cancel: &CancelToken,
                        ) -> Result<McpToolCallResult, PortError> {
                            let (server, tool) = (&request.server_name, &request.tool_name);
                            let count = request.arguments.as_ref().map_or(0, |all| all.len());
                            self.tell_with(format!("call {server} {tool} {count}"), cancel);
                            Ok(typed(
                                json!({ "content": [{ "type": "text", "text": "done" }] }),
                            ))
                        }
                        fn read_resource(
                            &self,
                            request: &McpReadResourceRequest,
                            _: &McpCallToolOptions,
                            cancel: &CancelToken,
                        ) -> Result<McpReadResourceResult, PortError> {
                            let (server, uri) = (&request.server_name, &request.uri);
                            self.tell_with(format!("read {server} {uri}"), cancel);
                            Ok(typed(json!({ "contents": [{ "uri": uri }] })))
                        }
                        fn list_resources(
                            &self,
                            request: &McpListResourcesRequest,
                            _: &McpCallToolOptions,
                            cancel: &CancelToken,
                        ) -> Result<McpListResourcesResult, PortError> {
                            let (server, cursor) = (&request.server_name, &request.cursor);
                            let cursor = cursor.as_deref().unwrap_or("none");
                            self.tell_with(format!("resources {server} {cursor}"), cancel);
                            Ok(typed(json!({ "resources": [{ "uri": "ui://listed" }] })))
                        }
                        fn list_resource_templates(
                            &self,
                            request: &McpListResourcesRequest,
                            _: &McpCallToolOptions,
                            cancel: &CancelToken,
                        ) -> Result<McpListResourceTemplatesResult, PortError>
                        {
                            let (server, cursor) = (&request.server_name, &request.cursor);
                            let cursor = cursor.as_deref().unwrap_or("none");
                            self.tell_with(format!("templates {server} {cursor}"), cancel);
                            Ok(typed(json!({
                                "resourceTemplates": [{ "uriTemplate": "ui://{one}" }],
                            })))
                        }
                        fn subscribe_resource(
                            &self,
                            request: &McpResourceSubscriptionRequest,
                            _: &McpCallToolOptions,
                            cancel: &CancelToken,
                        ) -> Result<(), PortError> {
                            let (server, uri) = (&request.server_name, &request.uri);
                            let key = &request.subscriber_key;
                            self.tell_with(format!("subscribe {server} {uri} {key}"), cancel);
                            Ok(())
                        }
                        fn unsubscribe_resource(
                            &self,
                            request: &McpResourceSubscriptionRequest,
                            _: &McpCallToolOptions,
                            cancel: &CancelToken,
                        ) -> Result<(), PortError> {
                            let (server, uri) = (&request.server_name, &request.uri);
                            let key = &request.subscriber_key;
                            self.tell_with(format!("unsubscribe {server} {uri} {key}"), cancel);
                            Ok(())
                        }
                        fn unsubscribe_resources_by_subscriber(
                            &self,
                            subscriber_key_prefix: &str,
                        ) -> Result<i64, PortError> {
                            self.tell(format!("unsubscribe all {subscriber_key_prefix}"));
                            Ok(5)
                        }
                        fn close(&self) -> Result<(), PortError> {
                            Ok(())
                        }
                    }

                    /// Each check has a server that no other one names, and compares the whole list
                    /// of the calls and the answer. The token has ended wherever a member takes one
                    /// but for the call of a tool, so that a token of the member's own is seen.
                    ///
                    /// NO CHECK CAN TELL `read_mcp_resource_for_ui` FROM `read_mcp_resource`: they
                    /// are one function of the facade.
                    #[test]
                    fn the_servers_answer_through_the_trait() {
                        let servers = Servers::default();
                        let port = servers.clone();
                        // The one configured server can start nothing: its command is no file.
                        let command = format!("{}/no-such-server", scratch("app-object-servers"));
                        assert!(!Path::new(&command).exists(), "the command is no file");
                        let wired = json!({ "type": "stdio", "command": command });
                        // The mode that asks nobody: a call of a tool passes the permissions.
                        let subject = Subject::over("app-object-servers", "yolo", |deps| {
                            deps.mcp_port = Some(Arc::new(port));
                            deps.configured_mcp_servers = typed(json!({ "wired": wired }));
                        });
                        servers.take();
                        let known = subject.object.session_facade.list_mcp_servers();
                        assert!(known.is_ok(), "the double answers");
                        assert_eq!(servers.take(), ["status"], "the double has taken hold");

                        let member = subject.member();
                        let ended = CancelToken::new();
                        ended.cancel(CancelReason::Shutdown);
                        let mut fallen = Fallen::default();
                        let mut check =
                            |what: &'static str, calls: &[&str], answers: &dyn Fn() -> bool| {
                                servers.take();
                                fallen.check(what, || answers() && servers.take() == calls);
                            };

                        check("list_mcp_servers", &["status"], &|| {
                            let all = member.list_mcp_servers().expect("the servers");
                            let tools = |name| all.get(name).map(|server| server.tool_count);
                            (tools("wired"), tools("running")) == (Some(0), Some(7))
                        });
                        check("connect_mcp_server", &["connect wired ended"], &|| {
                            let answer = member.connect_mcp_server("wired", &ended);
                            answer.expect("the status").tool_count == 3
                        });
                        check("disconnect_mcp_server", &["disconnect left"], &|| {
                            let answer = member.disconnect_mcp_server("left").expect("the port");
                            answer.is_some_and(|server| {
                                server.status == McpServerStatusKind::Disconnected
                            })
                        });
                        check("read_mcp_resource", &["read book ui://a ended"], &|| {
                            let answer = member.read_mcp_resource("book", "ui://a", &ended);
                            answer.expect("the resource").contents[0].uri == "ui://a"
                        });
                        check(
                            "read_mcp_resource_for_ui",
                            &["read page ui://b ended"],
                            &|| {
                                let answer =
                                    member.read_mcp_resource_for_ui("page", "ui://b", &ended);
                                answer.expect("the resource").contents[0].uri == "ui://b"
                            },
                        );
                        check(
                            "on_mcp_app_connection_invalidated",
                            &["listen watched", "undo watched"],
                            &|| {
                                let heard = Arc::new(AtomicBool::new(false));
                                let hears = heard.clone();
                                let listener: McpAppConnectionListener =
                                    Box::new(move || hears.store(true, Ordering::SeqCst));
                                let undo =
                                    member.on_mcp_app_connection_invalidated("watched", listener);
                                undo.expect("the port").expect("an undo")();
                                heard.load(Ordering::SeqCst)
                            },
                        );
                        check(
                            "get_mcp_app_connection_snapshot",
                            &["snapshot pinned"],
                            &|| {
                                let answer = member.get_mcp_app_connection_snapshot("pinned");
                                let answer = answer.expect("the port").expect("a connection");
                                answer.identity == "snapshot of pinned"
                            },
                        );
                        check("wait_for_mcp_app_connection", &["wait slow ended"], &|| {
                            let answer = member.wait_for_mcp_app_connection("slow", &ended);
                            let answer = answer.expect("the port").expect("a connection");
                            answer.identity == "wait of slow"
                        });
                        check(
                            "call_mcp_tool_for_ui",
                            &[
                                "snapshot called",
                                "tools",
                                "snapshot called",
                                "call called act 1 alive",
                            ],
                            &|| {
                                let arguments = json!({ "a": 1 }).as_object().cloned();
                                let alive = CancelToken::new();
                                let answer =
                                    member.call_mcp_tool_for_ui("called", "act", arguments, &alive);
                                answer.expect("the result").content.len() == 1
                            },
                        );
                        check("get_mcp_tool_visibility", &["tools"], &|| {
                            let answer = member.get_mcp_tool_visibility("shown", "seen");
                            answer.expect("the port") == Some(vec![McpAppsToolVisibility::Model])
                        });
                        // It asks no server: the tools of the runtime tell what it did.
                        check("replace_mcp_app_provided_tools", &[], &|| {
                            let name = "app__own__press".to_string();
                            let definition = McpAppProvidedToolDefinition {
                                retain_execution: None,
                                model_name: name.clone(),
                                server_name: "own".to_string(),
                                plugin_id: "own".to_string(),
                                scope_id: "scope".to_string(),
                                generation: 1,
                                tool_name: "press".to_string(),
                                title: None,
                                description: None,
                                input_schema: typed(json!({ "type": "object" })),
                                output_schema: None,
                                read_only_hint: None,
                                destructive_hint: None,
                                idempotent_hint: None,
                            };
                            let runtime = &*subject.app.runtime;
                            let tools = AgentRuntimeCoreMethods::get_tool_registry(runtime);
                            let replace = |definitions| {
                                member.replace_mcp_app_provided_tools(
                                    definitions,
                                    Arc::new(|_, _| unreachable!("no page is asked")),
                                )
                            };
                            let before = tools.has(&name);
                            let names = replace(vec![definition]);
                            let (now, none) = (tools.has(&name), replace(Vec::new()));
                            (before, now, tools.has(&name)) == (false, true, false)
                                && names == [name.as_str()]
                                && none.is_empty()
                        });
                        check(
                            "list_mcp_resources_for_ui",
                            &["resources shelf next ended"],
                            &|| {
                                let answer =
                                    member.list_mcp_resources_for_ui("shelf", Some("next"), &ended);
                                answer.expect("the page").resources[0].uri == "ui://listed"
                            },
                        );
                        check(
                            "list_mcp_resource_templates_for_ui",
                            &["templates forms last ended"],
                            &|| {
                                let cursor = Some("last");
                                let answer = member
                                    .list_mcp_resource_templates_for_ui("forms", cursor, &ended);
                                let page = answer.expect("the page");
                                page.resource_templates[0].uri_template == "ui://{one}"
                            },
                        );
                        check(
                            "subscribe_mcp_resource_for_ui",
                            &["subscribe news ui://c key_c ended"],
                            &|| {
                                let answer = member.subscribe_mcp_resource_for_ui(
                                    "news", "ui://c", "key_c", &ended,
                                );
                                answer.is_ok()
                            },
                        );
                        check(
                            "unsubscribe_mcp_resource_for_ui",
                            &["unsubscribe old ui://d key_d ended"],
                            &|| {
                                let answer = member.unsubscribe_mcp_resource_for_ui(
                                    "old", "ui://d", "key_d", &ended,
                                );
                                answer.is_ok()
                            },
                        );
                        check(
                            "unsubscribe_mcp_resources_for_ui",
                            &["unsubscribe all key_"],
                            &|| {
                                let answer = member.unsubscribe_mcp_resources_for_ui("key_");
                                answer.expect("the port") == 5
                            },
                        );

                        let count = fallen.0.len();
                        assert!(fallen.0.is_empty(), "{count}: {:?}", fallen.0);
                        servers.take();
                        let refused = servers.0.lock().expect("the calls").len();
                        assert_eq!(refused, 0, "calls that the double did not answer");
                    }
                }
            }

            mod workflow_members {
                use zc_adapters::workflow::index::{
                    NodeWorkflowStoreOptions, create_node_workflow_store,
                };
                use zc_contracts::interfaces::shared::SessionId;
                use zc_contracts::tracing::tracer::TraceContext;
                use zc_contracts::workflow::index::{
                    WorkflowDefinition, WorkflowRunListItem, WorkflowRunStatus, WorkflowStorePort,
                };
                use zc_core::runtime::types::RuntimeError;
                use zc_core::workflow::definition::create_expert_workflow_definition;
                use zc_core::workflow::expert::runtime::ExpertWorkflowRuntime;
                use zc_core::workflow::expert::types::{
                    ExpertWorkflowAgentRunInput, ExpertWorkflowAgentRunResult,
                    ExpertWorkflowAgentRunner, ExpertWorkflowRuntimeDeps,
                };

                use super::*;
                use crate::app::types::{PromptBoundaryOptions, WorkflowCommandOutcome};
                use crate::app::workflow_methods::{
                    WorkflowMethodsDeps, WorkflowOptions, WorkflowRetryOptions, WorkflowStartInput,
                    create_workflow_methods,
                };

                struct Refuses;

                impl ExpertWorkflowAgentRunner for Refuses {
                    fn run(
                        &self,
                        _: ExpertWorkflowAgentRunInput,
                    ) -> Result<ExpertWorkflowAgentRunResult, RuntimeError> {
                        Err(RuntimeError::new("the agent refuses"))
                    }
                }

                struct Recorder {
                    calls: Mutex<Vec<String>>,
                    built_in: WorkflowDefinition,
                    runtime: Arc<ExpertWorkflowRuntime>,
                    session_id: SessionId,
                    trace_context: TraceContext,
                    directory: String,
                }

                impl Recorder {
                    fn tell(&self, call: String) {
                        self.calls.lock().expect("the calls").push(call);
                    }
                    fn take(&self) -> Vec<String> {
                        std::mem::take(&mut *self.calls.lock().expect("the calls"))
                    }
                    /// `built-in` for the kind of the built-in definition.
                    fn kind<'a>(&self, kind: Option<&'a str>) -> &'a str {
                        match kind {
                            Some(kind) if kind == self.built_in.kind => "built-in",
                            Some(kind) => kind,
                            None => "none",
                        }
                    }
                    fn run(&self, options: &WorkflowOptions) -> String {
                        let run = options.run_id.as_deref().unwrap_or("none");
                        format!("{run} {}", self.kind(options.workflow_kind.as_deref()))
                    }
                }

                impl WorkflowMethodsDeps for Recorder {
                    fn built_in_expert_workflow_definition(&self) -> &WorkflowDefinition {
                        &self.built_in
                    }
                    fn create_start_input(
                        &self,
                        input: &WorkflowStartInput,
                        default_kind: Option<&str>,
                    ) -> Result<(WorkflowDefinition, Arc<ExpertWorkflowRuntime>), RuntimeError>
                    {
                        let kind = self.kind(default_kind);
                        self.tell(format!("start {kind} {}", input.task.len()));
                        Ok((self.built_in.clone(), self.runtime.clone()))
                    }
                    fn list_workflow_runs(
                        &self,
                        options: &WorkflowOptions,
                    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError> {
                        self.tell(format!("list {}", self.run(options)));
                        Ok(Vec::new())
                    }
                    fn prepare_user_execution_boundary(
                        &self,
                        options: &PromptBoundaryOptions,
                    ) -> Result<(), RuntimeError> {
                        let trace = options.trace_context.as_ref();
                        let trace = trace.map_or("none", |trace| trace.trace_id.as_str());
                        self.tell(format!("boundary {trace}"));
                        Ok(())
                    }
                    fn persist_workflow_activity(
                        &self,
                        _: &WorkflowDefinition,
                        task: &str,
                        trace_context: &TraceContext,
                    ) -> Result<(), RuntimeError> {
                        self.tell(format!("persist {} {}", task.len(), trace_context.trace_id));
                        Ok(())
                    }
                    fn session_id(&self) -> &SessionId {
                        &self.session_id
                    }
                    fn switch_workflow_to_yolo(&self) -> Result<(), RuntimeError> {
                        self.tell("mode".to_string());
                        Ok(())
                    }
                    fn trace_context(&self) -> &TraceContext {
                        &self.trace_context
                    }
                    fn workflow_runtime_for_lookup(
                        &self,
                        options: &WorkflowOptions,
                    ) -> Result<Arc<ExpertWorkflowRuntime>, RuntimeError> {
                        self.tell(format!("lookup {}", self.run(options)));
                        Ok(self.runtime.clone())
                    }
                    fn working_directory(&self) -> &str {
                        &self.directory
                    }
                }

                /// The run and its state in an answer.
                fn answered(answer: WorkflowCommandOutcome) -> Option<(String, WorkflowRunStatus)> {
                    let answer = answer.ok()?;
                    Some((answer.run_id?, answer.status?))
                }

                /// The list alone tells most members apart. Where it is the same for two, the
                /// answer differs: a status leaves a run as it stands and a stop ends it; a run
                /// comes back paused, for its agent refuses, and one in the background comes back
                /// running.
                ///
                /// NO CHECK CAN TELL `read_expert_workflow_events` FROM `read_workflow_events`:
                /// they are one function in the original too.
                #[test]
                fn the_workflows_answer_through_the_trait() {
                    let (app, _directory) = stage("app-object-workflows");
                    let store: Arc<dyn WorkflowStorePort> =
                        Arc::new(create_node_workflow_store(NodeWorkflowStoreOptions {
                            root_dir: Some(format!("{}/workflow-runs", app.home)),
                        }));
                    let next = Arc::new(Mutex::new(String::new()));
                    let id = next.clone();
                    let built_in = create_expert_workflow_definition();
                    let runtime = ExpertWorkflowRuntime::new(ExpertWorkflowRuntimeDeps {
                        agent_runner: Arc::new(Refuses),
                        create_activity_id: None,
                        create_run_id: Some(Arc::new(move || id.lock().expect("the id").clone())),
                        definition: Some(built_in.clone()),
                        now: None,
                        on_workflow_event: None,
                        store: store.clone(),
                    });
                    let recorder = Arc::new(Recorder {
                        calls: Mutex::default(),
                        built_in,
                        runtime: Arc::new(runtime.expect("the runtime of the runs")),
                        session_id: app.opening.session_id.clone(),
                        trace_context: app.opening.trace_context.clone(),
                        directory: app.home.to_string(),
                    });
                    let mut object = object(&app, &Moments::default(), "", false);
                    object.work.workflows = create_workflow_methods(recorder.clone());
                    let member: &dyn ZCodeApp = &object;

                    let name = |id: &str| *next.lock().expect("the id") = id.to_string();
                    let task = |length: usize| WorkflowStartInput {
                        task: "x".repeat(length),
                        ..Default::default()
                    };
                    let run = |id: &str, trace: &str| WorkflowOptions {
                        run_id: Some(id.to_string()),
                        trace_context: Some(TraceContext::new(trace)),
                        ..Default::default()
                    };
                    let traced = |trace: &str| WorkflowOptions {
                        trace_context: Some(TraceContext::new(trace)),
                        ..Default::default()
                    };
                    let is = |answer, id: &str, status| {
                        answered(answer) == Some((id.to_string(), status))
                    };
                    // A failure of a phase pauses its run.
                    let (running, failed, cancelled) = (
                        WorkflowRunStatus::Running,
                        WorkflowRunStatus::Paused,
                        WorkflowRunStatus::Cancelled,
                    );
                    // A run that still stands: a real one, put back to running. Each status
                    // has a run of its own, so that a wrong one cannot end the other's.
                    for id in ["seen", "seen_2", "again", "on_1", "on_2", "end_1", "end_2"] {
                        name(id);
                        let made = object
                            .work
                            .workflows
                            .run_workflow(&task(1), &traced("seed"));
                        assert!(is(made, id, failed), "the run {id} is made");
                        let never = CancelToken::new();
                        let read = store.read_run(id, &never).expect("the store");
                        let mut snapshot = read.expect("the run");
                        snapshot.status = running;
                        store.write_snapshot(&snapshot, &never).expect("the store");
                    }
                    recorder.take();

                    let mut wrong = Vec::new();
                    let mut check = |what: &str, calls: &[&str], answers: &dyn Fn() -> bool| {
                        let answered = catch_unwind(AssertUnwindSafe(answers)).unwrap_or(false);
                        let told = recorder.take();
                        if !answered || told != calls {
                            wrong.push(format!("{what}: answered {answered}, told {told:?}"));
                        }
                    };
                    check("workflow_status", &["lookup seen none"], &|| {
                        is(member.workflow_status(&run("seen", "a")), "seen", running)
                    });
                    check(
                        "expert_workflow_status",
                        &["lookup seen_2 built-in"],
                        &|| {
                            let answer = member.expert_workflow_status(&run("seen_2", "b"));
                            is(answer, "seen_2", running)
                        },
                    );
                    check(
                        "retry_workflow",
                        &["boundary c", "lookup again none"],
                        &|| {
                            let answer = member.retry_workflow(&WorkflowRetryOptions {
                                run: run("again", "c"),
                                ..Default::default()
                            });
                            answered(answer).is_some_and(|(id, _)| id == "again")
                        },
                    );
                    check("list_workflows", &["list listed none"], &|| {
                        member.list_workflows(&run("listed", "d")).is_ok()
                    });
                    check("list_expert_workflows", &["list listed built-in"], &|| {
                        member.list_expert_workflows(&run("listed", "e")).is_ok()
                    });
                    check("read_workflow_events", &["lookup seen none"], &|| {
                        let events = member.read_workflow_events("seen", Some(1), None);
                        events.is_ok_and(|events| events.len() == 1)
                    });
                    check(
                        "read_expert_workflow_events",
                        &["lookup seen none"],
                        &|| {
                            let events = member.read_expert_workflow_events("seen", Some(1), None);
                            events.is_ok_and(|events| events.len() == 1)
                        },
                    );
                    check(
                        "resume_workflow",
                        &["boundary f", "mode", "lookup on_1 none"],
                        &|| {
                            let answer = member.resume_workflow(&run("on_1", "f"));
                            answered(answer).is_some_and(|(id, _)| id == "on_1")
                        },
                    );
                    check(
                        "resume_expert_workflow",
                        &["boundary g", "mode", "lookup on_2 built-in"],
                        &|| {
                            let answer = member.resume_expert_workflow(&run("on_2", "g"));
                            answered(answer).is_some_and(|(id, _)| id == "on_2")
                        },
                    );
                    check("stop_workflow", &["lookup end_1 none"], &|| {
                        is(member.stop_workflow(&run("end_1", "h")), "end_1", cancelled)
                    });
                    check("stop_expert_workflow", &["lookup end_2 built-in"], &|| {
                        let answer = member.stop_expert_workflow(&run("end_2", "i"));
                        is(answer, "end_2", cancelled)
                    });
                    check(
                        "run_workflow",
                        &["boundary j", "mode", "start none 11", "persist 11 j"],
                        &|| {
                            name("run_1");
                            is(
                                member.run_workflow(&task(11), &traced("j")),
                                "run_1",
                                failed,
                            )
                        },
                    );
                    check(
                        "run_expert_workflow",
                        &["boundary k", "mode", "start built-in 12", "persist 12 k"],
                        &|| {
                            name("run_2");
                            let answer = member.run_expert_workflow(&task(12), &traced("k"));
                            is(answer, "run_2", failed)
                        },
                    );
                    check(
                        "run_workflow_background",
                        &["boundary l", "mode", "start none 13", "persist 13 l"],
                        &|| {
                            name("run_3");
                            let answer = member.run_workflow_background(&task(13), &traced("l"));
                            is(answer, "run_3", running)
                        },
                    );
                    check(
                        "run_expert_workflow_background",
                        &["boundary m", "mode", "start built-in 14", "persist 14 m"],
                        &|| {
                            name("run_4");
                            let options = traced("m");
                            let answer = member.run_expert_workflow_background(&task(14), &options);
                            is(answer, "run_4", running)
                        },
                    );
                    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
                }
            }

            /// The name of the file is itself a media type: a member that takes it for the type
            /// of the content answers a wrong data URL.
            /// READ, NOT TESTED through the object: a message of the conversation that names the
            /// attachment, which the rows of the step play.
            #[test]
            fn the_attachments_answer_through_the_trait() {
                let (app, _directory) = stage("app-object-attachments");
                let object = object(&app, &Moments::default(), "", false);
                let member: &dyn ZCodeApp = &object;
                let step = attachments(&app, 2);
                let pdf = "application/pdf";
                let uri = step.write_prompt_attachment(pdf, b"hello");
                let uri = uri.expect("an artifact");
                let content = "data:application/pdf;base64,aGVsbG8=";
                let file = format!("{}/attachments/note.txt", app.home);
                std::fs::write(&file, "a note").expect("the file");
                let input = |ref_: &str, mime: &str| PromptAttachmentInput {
                    ref_: ref_.to_string(),
                    mime: mime.to_string(),
                    message_id: None,
                    attachment_index: None,
                };
                let mut wrong: Vec<&str> = Vec::new();
                let mut check = |what: &'static str, holds: &dyn Fn() -> bool| {
                    if !matches!(catch_unwind(AssertUnwindSafe(holds)), Ok(true)) {
                        wrong.push(what);
                    }
                };

                check("read_tool_result_artifact", &|| {
                    let answer = member.read_tool_result_artifact(&uri);
                    answer.is_ok_and(|read| read.content == content)
                });
                check("write_prompt_attachment", &|| {
                    let answer = member.write_prompt_attachment("image/png", pdf, b"hello");
                    let written = answer.ok().filter(|written| *written != uri);
                    let read = written.and_then(|it| step.read_tool_result_artifact(&it).ok());
                    read.is_some_and(|read| read.content == content)
                });
                check("read_prompt_attachment", &|| {
                    let read = member.read_prompt_attachment(&input(&uri, "image/png"), 5);
                    read.is_ok_and(|it| it.bytes == b"hello" && it.media_type == pdf)
                });
                check("read_prompt_attachment, its bound", &|| {
                    let read = member.read_prompt_attachment(&input(&uri, "image/png"), 4);
                    let error = read.err();
                    error.is_some_and(|it| it.message() == "fault.attachment.previewTooLarge")
                });
                check("stat_prompt_attachment", &|| {
                    let answer = member.stat_prompt_attachment(&input(&file, "video/mp4"));
                    answer.is_ok_and(|it| it.total_bytes == 6 && it.media_type == "video/mp4")
                });
                check("resolve_prompt_attachment_preview_source", &|| {
                    let asked = input(&file, "video/mp4");
                    let answer = member.resolve_prompt_attachment_preview_source(&asked);
                    answer.is_ok_and(|source| {
                        source
                            == PromptAttachmentPreviewSource::LocalPath {
                                path: file.clone(),
                                media_type: "video/mp4".to_string(),
                            }
                    })
                });
                assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
            }

            /// The bridge over the runtime that `resume` gives. That of [`Opened`] has none, and
            /// each of its members answers the same error.
            fn bridge(
                app: &Opened,
                resume: &Arc<ZCodeAppResume>,
            ) -> Arc<crate::app::script_workflow_methods::ScriptWorkflowBridge> {
                let _one_at_a_time = switches_lock();
                let (options, env) = (&app.input.options, EnvRecord::default());
                let host = plugins_host(&app.home);
                let plugins = load_zcode_app_plugins(options, &host, &app.opening, &app.storage);
                let process = ZCodeAppProcess {
                    env: &env,
                    home: &app.home,
                    intl_locale: None,
                    startup_clock: Arc::new(|| 0.0),
                    cwd: "/work/process",
                    available_parallelism: 6,
                };
                let nobody = Arc::new(script_workflow_tests::NoProgram);
                ZCodeAppScriptWorkflows {
                    options,
                    process: &process,
                    opening: &app.opening,
                    storage: &app.storage,
                    plugins: &plugins.expect("the plugins"),
                    session: &app.session,
                    ports: &app.ports,
                    resume,
                    model_factory: &app.input.model_factory,
                }
                .bridge(nobody.clone(), nobody, Arc::new(String::new))
            }

            /// The app owns its store, so that the runs can be asked for; there is none. No child
            /// starts: `NoProgram` panics where one would.
            /// READ, NOT TESTED through the object: a script that runs, a run that is resumed, the
            /// limit of the list.
            #[test]
            fn the_script_workflows_answer_through_the_trait() {
                use crate::app::types::{
                    RunWorkflowScriptInput, SubmitPromptOptions, WorkflowCommandOutcome,
                };

                let name = "app-object-scripts";
                let directory = File::open(scratch(name)).expect("the directory");
                let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
                let owned = vec!["store".to_string()];
                let app = Opened::new(name, owned, &json!({}), &Closes::default(), &sockets);
                let mut object = object(&app, &Moments::default(), "", false);
                let bridge = bridge(&app, &object.resume);
                object.work.script_workflows = bridge.clone();
                let member: &dyn ZCodeApp = &object;
                let told = |outcome: WorkflowCommandOutcome| match outcome {
                    Ok(answer) => (true, answer.response),
                    Err(error) => (false, error.message().to_string()),
                };
                let nowhere = format!("{}/nowhere.workflow.js", app.home);
                let ended = CancelToken::new();
                ended.cancel(CancelReason::Shutdown);
                let input = RunWorkflowScriptInput {
                    script_path: format!("{}/another.workflow.js", app.home),
                    ..RunWorkflowScriptInput::default()
                };
                let stopped = SubmitPromptOptions {
                    abort_signal: Some(ended.clone()),
                    ..SubmitPromptOptions::default()
                };
                let mut wrong: Vec<&str> = Vec::new();
                let mut check = |what: &'static str, holds: &dyn Fn() -> bool| {
                    if !matches!(catch_unwind(AssertUnwindSafe(holds)), Ok(true)) {
                        wrong.push(what);
                    }
                };

                let no_run = (true, "No workflow run found.".to_string());
                check("script_workflow_status", &|| {
                    told(member.script_workflow_status(Some("nobody"))) == no_run
                });
                check("list_script_workflows", &|| {
                    let answer = told(member.list_script_workflows(Some(3)));
                    let wanted = told(bridge.list_script_workflows(Some(3)));
                    answer.0 && answer != no_run && answer == wanted
                });
                check("resume_workflow_script", &|| {
                    let answer = told(member.resume_workflow_script("nobody", None));
                    answer == (false, "Workflow run not found: nobody".to_string())
                });
                check("validate_workflow_script", &|| {
                    let token = CancelToken::new();
                    let answer = told(member.validate_workflow_script(&nowhere, &token));
                    let wanted = told(bridge.validate_workflow_script(&nowhere, &token));
                    !answer.0 && answer.1.contains("/nowhere.workflow.js") && answer == wanted
                });
                check("validate_workflow_script, its token", &|| {
                    let live = told(member.validate_workflow_script(&nowhere, &CancelToken::new()));
                    let answer = told(member.validate_workflow_script(&nowhere, &ended));
                    let wanted = told(bridge.validate_workflow_script(&nowhere, &ended));
                    answer != live && answer == wanted
                });
                check("run_workflow_script", &|| {
                    let answer = told(member.run_workflow_script(&input, None));
                    let wanted = told(bridge.run_workflow_script(&input, None));
                    !answer.0 && answer.1.contains("/another.workflow.js") && answer == wanted
                });
                check("run_workflow_script, its options", &|| {
                    let live = told(member.run_workflow_script(&input, None));
                    let answer = told(member.run_workflow_script(&input, Some(&stopped)));
                    let wanted = told(bridge.run_workflow_script(&input, Some(&stopped)));
                    answer != live && answer == wanted
                });
                assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
            }

            /// The plugins of `app`, in a home and a storage of its own.
            fn plugins(app: &Opened) -> PluginFacade {
                let options = PluginFacadeOptions {
                    config_result: app.opening.config_result.clone(),
                    env: Some(EnvRecord::default()),
                    official_plugin_roots: Vec::new(),
                    plugin_storage_root: Some(format!("{}/plugins", app.home)),
                    working_directory: app.opening.working_directory.clone(),
                };
                PluginFacade::new(options, plugins_host(&app.home))
            }

            /// The inputs of the review are the original's own, of its record; the app has no
            /// host that can trust, so each command answers what the step answers then.
            /// READ, NOT TESTED: a review through the object with a security; that the options of a
            /// resume reach it; which catalog of the plugins is answered (the object holds one).
            #[test]
            fn the_small_members_answer_through_the_trait() {
                let (app, _directory) = stage("app-object-small");
                let object = object(&app, &Moments::default(), "", false);
                let member: &dyn ZCodeApp = &object;
                let mut wrong: Vec<&str> = Vec::new();
                let mut check = |what: &'static str, holds: &dyn Fn() -> bool| {
                    if !matches!(catch_unwind(AssertUnwindSafe(holds)), Ok(true)) {
                        wrong.push(what);
                    }
                };

                check("session_id", &|| {
                    *member.session_id() == app.opening.session_id
                });
                check("additional_directories", &|| {
                    member.additional_directories() == Some(&["/w/more".to_string()][..])
                });
                check("trace_id", &|| member.trace_id() == "trace_a");
                check("runtime", &|| Arc::ptr_eq(member.runtime(), &app.runtime));

                let record = include_str!("../../../../lanes/t23/app_hook_review_probe.out");
                let input = |call: &str, key: &str| {
                    record
                        .lines()
                        .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
                        .find(|row| row["call"] == call && row["input"].get(key).is_some())
                        .expect("a row of the call")["input"]
                        .take()
                };
                fn typed<T: serde::de::DeserializeOwned>(value: &Value) -> T {
                    serde_json::from_value(value.clone()).expect("an input")
                }
                let step = ZCodeAppHookReview::new(None, &object.life);
                let refused = step.request_workspace_hook_review("w", "d").expect("it");
                let respond = input("respondWorkspaceHookReview", "decision");
                check("respond_workspace_hook_review", &|| {
                    let input = RespondWorkspaceHookReviewInput {
                        target: typed(&respond),
                        decision: typed(&respond["decision"]),
                    };
                    member.respond_workspace_hook_review(&input).ok().as_ref() == Some(&refused)
                });
                let toggle = input("toggleWorkspaceHookReviewItem", "reviewItemId");
                check("toggle_workspace_hook_review_item", &|| {
                    let input = ToggleWorkspaceHookReviewItemInput {
                        target: typed(&toggle),
                        review_item_id: typed(&toggle["reviewItemId"]),
                        enabled: true,
                    };
                    let answer = member.toggle_workspace_hook_review_item(&input);
                    answer.is_ok_and(|told| told.result == refused && told.request.is_none())
                });
                let current = input("revokeWorkspaceHookTrust", "hookDeclarationDigests");
                check("revoke_workspace_hook_trust", &|| {
                    let input = RevokeWorkspaceHookTrustInput::Current(typed(&current));
                    member.revoke_workspace_hook_trust(&input).ok().as_ref() == Some(&refused)
                });
                check("request_workspace_hook_review", &|| {
                    let answer = member.request_workspace_hook_review("w", "d");
                    answer.ok().as_ref() == Some(&refused)
                });
                check("reload_workspace_hook_trust", &|| {
                    member.reload_workspace_hook_trust().is_ok()
                });

                let adapter = &object.model.model_adapter;
                check("set_model_io_full_retention_enabled", &|| {
                    let before = adapter.model_io_full_retention_enabled();
                    member.set_model_io_full_retention_enabled(!before);
                    adapter.model_io_full_retention_enabled() != before
                });

                check("get_plugin_reference_catalog", &|| {
                    *member.get_plugin_reference_catalog() == PluginReferenceCatalog::default()
                });
                check("get_skill_catalog", &|| {
                    let answered = member.get_skill_catalog().is_ok();
                    answered && app.runtime.lock().skill_load_outcome.is_some()
                });
                let told = |answer: Result<ResumeSessionResult, RuntimeError>| match answer {
                    Ok(result) => (true, result.directory),
                    Err(error) => (false, error.message().to_string()),
                };
                check("resume", &|| {
                    told(member.resume(None)) == told(object.resume.resume_from_store(None))
                });

                let direct = plugins(&app);
                check("list_plugins", &|| {
                    let ids = |facade: Result<PluginLoadOutcome, _>| {
                        let outcome: Option<PluginLoadOutcome> = facade.ok();
                        outcome.map(|outcome| outcome.plugins.len())
                    };
                    let answer = ids(member.list_plugins());
                    answer.is_some() && answer == ids(direct.list_plugins())
                });
                check("set_plugin_enabled", &|| {
                    let answer = member.set_plugin_enabled("nobody@nowhere", true).err();
                    let wanted = direct.set_plugin_enabled("nobody@nowhere", true).err();
                    let text = answer.map(|error| error.to_string());
                    text.is_some() && text == wanted.map(|error| error.to_string())
                });
                check("uninstall_plugin", &|| {
                    let answer = member.uninstall_plugin("nobody@nowhere");
                    answer.is_ok_and(|told| told.removed.is_none())
                });

                check("close", &|| {
                    member.close();
                    object.life.reason() == Some(CancelReason::Shutdown)
                });
                assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
            }

            /// How a close ends: the text of its panic, or that it returns.
            fn end_of(object: &ZCodeAppObject) -> String {
                match catch_unwind(AssertUnwindSafe(|| object.close())) {
                    Ok(()) => "returns".to_string(),
                    Err(panic) => panic
                        .downcast_ref::<&str>()
                        .map_or("another panic", |text| text)
                        .to_string(),
                }
            }

            /// READ, NOT TESTED: a close that meets a second one at the same time.
            #[test]
            fn the_close_disposes_the_model_and_ends_the_life_whatever_the_session_does() {
                let (app, _directory) = stage("app-object-close");
                let gone = model(&app);
                let started = refusal(&gone.model_factory());
                gone.dispose();
                let stopped = refusal(&gone.model_factory());
                assert_ne!(started, stopped, "a disposal is seen");

                let cases = [
                    ("a close", false, false, "returns"),
                    ("a panic of the session", true, false, "the close"),
                    ("a panic of the life", false, true, "the life"),
                    ("a panic of both", true, true, "the close"),
                ];
                let mut wrong: Vec<String> = Vec::new();
                for (case, session_panics, life_panics, end) in cases {
                    let moments = Moments::default();
                    let object = object(&app, &moments, &stopped, session_panics);
                    let factory = object.model.model_factory();
                    let _handler = object.life.on_cancel({
                        let (told, factory) = (moments.clone(), factory.clone());
                        let stopped = stopped.clone();
                        move |_| {
                            let moment = ("life", refusal(&factory) == stopped, true);
                            told.lock().expect("the moments").push(moment);
                            assert!(!life_panics, "the life");
                        }
                    });
                    let mut check = |what: &str, holds: bool| {
                        if !holds {
                            wrong.push(format!("{case}: {what}"));
                        }
                    };
                    let whole = [("close", false, false), ("life", true, true)];
                    check("the end", end_of(&object) == end);
                    check("the disposal", refusal(&factory) == stopped);
                    let reason = object.life.reason();
                    check("the life", reason == Some(CancelReason::Shutdown));
                    check("the order", *moments.lock().unwrap() == whole);
                    let again = end_of(&object) != "returns";
                    check("the end of a second close", again == session_panics);
                    let count = moments.lock().unwrap().len();
                    check("nothing twice", count == whole.len());
                }
                assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
            }

            /// READ, NOT TESTED: that the boundary gets the app's own trace, which it would take
            /// without one too.
            #[test]
            fn the_catalog_of_the_skills_stands_behind_the_boundary() {
                let (mut app, _directory) = stage("app-object-catalog");
                let mut wrong: Vec<String> = Vec::new();
                for (case, refuses) in [("a refused boundary", true), ("a boundary", false)] {
                    let asked: Arc<Mutex<Vec<bool>>> = Arc::default();
                    let (told, runtime) = (asked.clone(), Arc::downgrade(&app.runtime));
                    app.input.options.resolve_initial_bash_shell_selection =
                        Some(Arc::new(move || {
                            let runtime = runtime.upgrade().expect("the runtime");
                            let known = runtime.lock().skill_load_outcome.is_some();
                            told.lock().expect("the questions").push(known);
                            match refuses {
                                true => Err(RuntimeError::new("no shell")),
                                false => Ok(None),
                            }
                        }));
                    let object = object(&app, &Moments::default(), "", false);
                    let answer = object.get_skill_catalog();
                    let known = app.runtime.lock().skill_load_outcome.is_some();
                    let mut check = |what: &str, holds: bool| {
                        if !holds {
                            wrong.push(format!("{case}: {what}"));
                        }
                    };
                    let error = answer.as_ref().err().map(|error| error.message());
                    let wanted = refuses.then(|| "no shell".to_string());
                    check("the answer", error == wanted);
                    check("the boundary first", *asked.lock().unwrap() == [false]);
                    check("the catalog", known != refuses);
                }
                assert!(wrong.is_empty(), "{wrong:#?}");
            }

            /// The row is one of the original's own answers. A failure names the case alone.
            #[test]
            fn the_request_of_a_toggle_becomes_a_value_or_a_fixed_error() {
                struct Refusing;
                impl Serialize for Refusing {
                    fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                        Err(ser::Error::custom("an invented value"))
                    }
                }
                let record = include_str!("../../../../lanes/t23/app_hook_review_probe.out");
                let row = record
                    .lines()
                    .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
                    .find_map(|mut row| Some(row.pointer_mut("/out/value/request")?.take()))
                    .expect("a row with a request");
                let typed: WorkspaceHookReviewRequestPayload =
                    serde_json::from_value(row.clone()).expect("a request");
                let value = request_value(&typed).expect("a value");
                let mut wrong: Vec<&str> = ["kind", "reviewFlowId", "interactionId"]
                    .into_iter()
                    .filter(|member| !row[*member].is_string() || value[*member] != row[*member])
                    .collect();
                let error = request_value(&Refusing).err();
                let fixed = "The request of the workspace hook review could not be converted.";
                if error.is_none_or(|error| error.message() != fixed) {
                    wrong.push("the error");
                }
                assert!(wrong.is_empty(), "{wrong:?}");
            }
        }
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
                cwd: "/work/process",
                available_parallelism: 6,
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
                cwd: "/work/process",
                available_parallelism: 6,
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
                    cwd: "/work/process",
                    available_parallelism: 6,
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
            cwd: "/work/process",
            available_parallelism: 6,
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
                cwd: "/work/process",
                available_parallelism: 6,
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
                cwd: "/work/process",
                available_parallelism: 6,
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
                        "ownsSessionStore": made.owned_session_store.is_some_and(|owned| {
                            is_one(&owned, &made.session_store)
                        }),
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
                cwd: "/work/process",
                available_parallelism: 6,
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
                cwd: "/work/process",
                available_parallelism: 6,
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

    /// The arguments of the builders in the names and the order of the original, but for the two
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
                "network": arguments.mcp.network.as_ref().map(|network| json!({
                    "httpProxy": known(&network.http_proxy),
                    "noProxy": known(&network.no_proxy),
                    "caCertFile": known(&network.ca_cert_file),
                })),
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
                cwd: "/work/process",
                available_parallelism: 6,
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
                    "createMcpAdapter" => &["logger"],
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
                cwd: "/work/process",
                available_parallelism: 6,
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
                workflow_port: None,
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
    /// Each case tells the two lists, then the skills that the real adapter finds through the
    /// input of the runtime, in folders of this test. The order of the lists is that of the
    /// original's lines 764 to 772, read and not rowed; the rows of the two functions that it
    /// calls stand with them.
    #[test]
    fn the_paths_of_the_skills_reach_the_adapter_of_the_runtime() {
        let place = scratch("create-app-skill-paths");
        let file = |root: &str, name: &str| format!("{place}/{root}/{name}/SKILL.md");
        let written = [
            ("plugin", "kept"),
            ("plugin", "switched-off"),
            ("bundled", "dynamic-workflows"),
            ("bundled", "other"),
        ];
        for (root, name) in written {
            std::fs::create_dir_all(format!("{place}/{root}/{name}")).expect("a folder");
            let text = format!("---\nname: {name}\ndescription: A skill.\n---\nText.\n");
            std::fs::write(file(root, name), text).expect("a skill");
        }
        let root = |name: &str, priority: i64| -> Vec<SkillRoot> {
            serde_json::from_value(json!([{
                "path": format!("{place}/{name}"), "scope": "system", "source": "bundled",
                "priority": priority,
            }]))
            .expect("a root")
        };
        let (plugin, bundled) = (root("plugin", 2), root("bundled", 1));
        let mut config_result = create_config(&ConfigFactoryOptions {
            skip_user_config: true,
            working_directory: Some(place.clone()),
            home: place.clone(),
            ..ConfigFactoryOptions::default()
        });
        config_result.config.features.skill = true;
        config_result.config.skills.enabled = true;
        config_result.config.skill_overrides = serde_json::from_value(json!({
            file("plugin", "switched-off"): { "enable": false },
            file("plugin", "kept"): { "enable": true },
        }))
        .expect("the overrides");
        let config_result = Arc::new(config_result);

        let off = file("plugin", "switched-off");
        let workflows = file("bundled", "dynamic-workflows");
        let all = vec!["dynamic-workflows", "kept", "other"];
        let cases = [
            ("absent", None, vec![off.clone()], all.clone()),
            ("on", Some(true), vec![off.clone()], all),
            (
                "off",
                Some(false),
                vec![off, workflows],
                vec!["kept", "other"],
            ),
        ];
        let mut wrong = Vec::new();
        for (what, enabled, disabled, seen) in cases {
            let paths = zcode_app_skill_paths(&config_result.config, &plugin, &bundled, enabled);
            if paths.extra_resolved_roots != [plugin.clone(), bundled.clone()].concat() {
                wrong.push(format!("{what}: the roots"));
            }
            if paths.disabled_paths != disabled {
                wrong.push(format!("{what}: the disabled paths"));
            }
            let input = CreateAgentRuntimeInput {
                session_id: "sess_a".to_string(),
                runtime_config: AgentRuntimeConfig::default(),
                options: options(false),
                config_result: config_result.clone(),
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
                model_factory: Arc::new(|_| Err(RuntimeError::new("no model"))),
                model_io_dir: None,
                permission_service: None,
                app_version: None,
                trace_context: TraceContext::new("trace_a"),
                home_directory: Some(place.clone()),
                extra_resolved_skill_roots: paths.extra_resolved_roots,
                disabled_skill_paths: paths.disabled_paths,
                workflow_port: None,
            };
            let request = serde_json::from_value(json!({ "workingDirectory": place }));
            let found = resolve_skill_port(&input)
                .expect("the adapter")
                .discover_skills(
                    &request.expect("a request"),
                    &Default::default(),
                    &CancelToken::new(),
                );
            let found = found.unwrap_or_else(|_| panic!("{what}: the skills are found"));
            // The folders above the test's own may hold skills too: only the test's own count.
            let mut names: Vec<&str> = written
                .iter()
                .map(|(_, name)| *name)
                .filter(|name| found.skills.iter().any(|skill| skill.name == *name))
                .collect();
            names.sort_unstable();
            if names != seen {
                wrong.push(format!("{what}: the adapter finds {names:?}"));
            }
        }
        assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
    }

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
            workflow_port: None,
        });
        assert!(runtime.is_ok(), "the runtime constructs");
        model_runtime.dispose();
    }
}
