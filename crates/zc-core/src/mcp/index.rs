//! Port of `apps/zcode-cli/packages/core/src/mcp/index.ts`: the bridge that turns MCP tool
//! descriptors into tool entries, and the text the model reads of an MCP result.
//!
//! Stage 1 of MCP on the chat screen (lanes/t2/BRIEF-13.md). Differences from the TypeScript:
//! - `registerMcpTools(registry, ...)` is [`mcp_tool_entries`]: the core has no `ToolRegistry`
//!   (tool/registry.rs), so the entries are returned and the screen registers them
//!   (`ChatTools::register`, after its built-in and memory tools: decision O5).
//! - The official CUA projection (`officialCuaServerNames`, the `computer-use` names and
//!   aliases, `permissionCapabilityGroup`, `modelContentProtection`, the `title` field of
//!   `get_app_state`), the host node_repl budget and scope, plugin UI presentation
//!   (`pluginId`, `ui`) and provider visibility of app-only tools are not ported: stage 1 has
//!   only stdio servers the user declared, no plugins and no MCP Apps. A descriptor whose
//!   visibility lacks `model` is skipped by [`mcp_tool_entries`] instead of being registered
//!   hidden.
//! - The executor's timeout race (tool/executor/timeout.ts, not ported) runs inside the
//!   handler: the call's token is cancelled after the entry's timeout with the reason
//!   `Error: Tool execution timed out after <ms>ms` (what the server receives in
//!   `notifications/cancelled`), and the call fails with `Tool execution timed out after
//!   <ms>ms`, the text the original's model reads. The timer is armed on the entry's clock
//!   before the port is called; with a `SystemClock` it sits on zc-rt's process-wide timer
//!   queue, the queue the adapter's request timeout of the same length is armed on later, so
//!   the executor's timer always runs first (zc-adapters mcp/timeout.rs).
//! - The result budget (result-serialization.ts, not ported) is applied by
//!   [`serialize_mcp_tool_result`], which the entry's model formatter uses: the entry's
//!   `truncate` budget of 50,000 model bytes, head kept, the original's suffix.
//! - An image block becomes its stored text `[Attached <mime>: MCP image]` in the model text
//!   (decision O4): the screen sends no media.
//! - `metadata.mcpPresentation` has no field in the ported `ToolMetadata`;
//!   [`mcp_tool_presentation`] gives the row's `display` object instead.
//!
//! The runtime's entry point (lane t6, 2026-12-08): [`register_mcp_tools`] with the registry
//! and the original's four options (`on_registry::RegisterMcpToolsOptions`). It shares the
//! filter loop with [`mcp_tool_entries`] (`filter_mcp_descriptors`: the official CUA name
//! projection, either name for allow and deny) and builds on the screen's entry
//! (`on_registry::create_mcp_tool_entry`): it registers app-only tools with
//! `providerVisible: false`, fills `mcpPresentation`, and for a verified official CUA server
//! adds the provider spelling alias, the `official_cua` permission group and the frame
//! protection. Still not carried on that path: the CUA `title` input field, the CUA and host
//! node_repl result budgets, the node_repl `system` scope.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, create_core_error};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::mcp_port::{
    McpCallToolOptions, McpCallToolRequest, McpPort, McpRuntimeScope, McpToolCallProgress,
    McpToolDescriptor, ZCODE_MCP_ERROR_PRESENTATION_MESSAGE_ONLY,
    ZCODE_MCP_ERROR_PRESENTATION_META_KEY, resolve_mcp_tool_visibility,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, model_message_content_to_text,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{CancelReason, Clock};
use zc_shared::mcp_apps::contract::McpAppsToolVisibility;

use super::image_normalization::{as_data_url, base64_payload_from_mcp_image_data};
use super::name::to_mcp_tool_name;
use crate::tool::tool_visibility::create_tool_rule_name_set;
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolRuntimeScope};

const MCP_TOOL_TIMEOUT_MS: i64 = 30_000;
/// The model-byte budget of an MCP result (`resultBudget.maxModelBytes`).
pub const MCP_RESULT_MAX_MODEL_BYTES: usize = 50_000;
const MCP_RESULT_MAX_INLINE_BYTES: usize = 100_000;
/// `clientMode` and `deliveryKind` when the context names none (the TypeScript defaults).
const DEFAULT_CLIENT_MODE: &str = "desktop-continuous";

/// `RegisterMcpToolsOptions` (the official CUA and plugin fields are not ported).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegisterMcpToolsOptions {
    /// Only these names (registered or descriptor name) are kept.
    pub allowed_tools: Option<Vec<String>>,
    /// These names are dropped (tool-rule names, `createToolRuleNameSet`).
    pub disallowed_tools: Option<Vec<String>>,
}

/// `registerMcpTools` without the registry: the entries of the descriptors, in their order,
/// filtered by the allow and deny lists.
pub fn mcp_tool_entries(
    mcp_port: Arc<dyn McpPort>,
    clock: Arc<dyn Clock>,
    descriptors: &[McpToolDescriptor],
    options: &RegisterMcpToolsOptions,
) -> Vec<ToolEntry> {
    let mut entries = Vec::new();
    for (name, descriptor, _) in filter_mcp_descriptors(
        descriptors,
        options.allowed_tools.as_deref(),
        options.disallowed_tools.as_deref(),
        None,
    ) {
        let visibility =
            resolve_mcp_tool_visibility(descriptor.visibility.as_deref(), descriptor.ui.as_ref());
        if !visibility.contains(&McpAppsToolVisibility::Model) {
            continue;
        }
        entries.push(create_mcp_tool_entry(
            &name,
            descriptor,
            mcp_port.clone(),
            clock.clone(),
        ));
    }
    entries
}

/// The loop of `registerMcpTools` both entry points share: each descriptor with its registered
/// name and whether the official CUA authority gate holds for its server, kept when the allow
/// list names the registered or the descriptor name and the deny list names neither.
fn filter_mcp_descriptors<'a>(
    descriptors: &'a [McpToolDescriptor],
    allowed_tools: Option<&[String]>,
    disallowed_tools: Option<&[String]>,
    official_cua_server_names: Option<&std::collections::BTreeSet<String>>,
) -> Vec<(String, &'a McpToolDescriptor, bool)> {
    let disallowed = create_tool_rule_name_set(disallowed_tools);
    let mut kept = Vec::new();
    for descriptor in descriptors {
        let official_cua_authority_verified =
            official_cua_server_names.is_some_and(|names| names.contains(&descriptor.server_name));
        let descriptor_name = to_mcp_tool_name(descriptor);
        let name =
            on_registry::to_registered_mcp_tool_name(descriptor, official_cua_authority_verified);
        // Once the official CUA model name is projected, a rule saved under the namespaced name
        // before the upgrade must still apply: either name hitting deny rejects, either name
        // hitting allow accepts.
        if let Some(allowed) = allowed_tools
            && !allowed.contains(&name)
            && !allowed.contains(&descriptor_name)
        {
            continue;
        }
        if disallowed
            .as_ref()
            .is_some_and(|set| set.contains(&name) || set.contains(&descriptor_name))
        {
            continue;
        }
        kept.push((name, descriptor, official_cua_authority_verified));
    }
    kept
}

/// `registerMcpTools(registry, mcpPort, descriptors, options)`: registers the entries of the
/// descriptors that pass the allow and deny lists and returns their registered names. Unlike
/// the screen's [`mcp_tool_entries`], a tool whose visibility lacks `model` is registered with
/// `providerVisible: false` (UI callbacks reuse its metadata). The entries' timeouts run on a
/// [`zc_rt::SystemClock`].
pub fn register_mcp_tools(
    registry: &dyn crate::tool::registry::ToolRegistry,
    mcp_port: &Arc<dyn McpPort>,
    descriptors: &[McpToolDescriptor],
    options: on_registry::RegisterMcpToolsOptions,
) -> Vec<String> {
    let clock: Arc<dyn Clock> = Arc::new(zc_rt::SystemClock::new());
    let mut registered = Vec::new();
    for (name, descriptor, official_cua_authority_verified) in filter_mcp_descriptors(
        descriptors,
        options.allowed_tools.as_deref(),
        options.disallowed_tools.as_deref(),
        options.official_cua_server_names.as_ref(),
    ) {
        let plugin_id = options
            .plugin_id_by_server_name
            .as_ref()
            .and_then(|map| map.get(&descriptor.server_name))
            .cloned();
        registry.register(
            on_registry::create_mcp_tool_entry(
                &name,
                descriptor,
                Arc::clone(mcp_port),
                Arc::clone(&clock),
                official_cua_authority_verified,
                plugin_id,
            ),
            crate::tool::registry::ToolRegistryRegisterOptions::default(),
        );
        registered.push(name);
    }
    registered
}

/// The registry forms of the original's items whose names the screen's code above already
/// holds with a narrower shape (named `on_registry`: the crate barrel re-exports this file and
/// `subagent/index.rs` together, which already holds an `on_runtime`).
pub mod on_registry {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    use zc_contracts::interfaces::mcp_port::{
        McpPort, McpToolDescriptor, resolve_mcp_tool_visibility,
    };
    use zc_contracts::interfaces::permission_port::PermissionCapabilityGroup;
    use zc_cua::frame_contract::OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION;
    use zc_rt::Clock;
    use zc_shared::mcp::ZCODE_CUA_OFFICIAL_MCP_NAMESPACE_NAME as ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME;
    use zc_shared::mcp_apps::contract::McpAppsToolVisibility;

    use super::super::name::{to_mcp_tool_name, to_model_visible_mcp_name_part};
    use crate::tool::types::{ToolEntry, ToolMetadataMcpPresentation};

    const ZCODE_CUA_CANONICAL_MODEL_PREFIX: &str = "mcp__computer-use__";
    const ZCODE_CUA_PROVIDER_SPELLING_ALIAS_PREFIX: &str = "mcp__computer_use__";

    /// `RegisterMcpToolsOptions` with every field of the original.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct RegisterMcpToolsOptions {
        /// `allowedTools?`.
        pub allowed_tools: Option<Vec<String>>,
        /// `disallowedTools?`.
        pub disallowed_tools: Option<Vec<String>>,
        /// `officialCuaServerNames?`: the official CUA servers the runtime verified with the
        /// unforgeable product authority. A name alone is no trust; absent fails closed.
        pub official_cua_server_names: Option<BTreeSet<String>>,
        /// `pluginIdByServerName?`: namespaced server name to the plugin's stable id, from the
        /// session-frozen plugin reference catalog; only for the `display.ui` ownership.
        pub plugin_id_by_server_name: Option<BTreeMap<String, String>>,
    }

    /// `toRegisteredMcpToolName`.
    pub fn to_registered_mcp_tool_name(
        descriptor: &McpToolDescriptor,
        official_cua_authority_verified: bool,
    ) -> String {
        if official_cua_authority_verified
            && descriptor.server_name == ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME
        {
            // The adapter namespaces the official plugin's server name; once the trust gate
            // holds only the model-visible name is projected, the handler keeps the route.
            return format!(
                "{ZCODE_CUA_CANONICAL_MODEL_PREFIX}{}",
                to_model_visible_mcp_name_part(&descriptor.tool_name)
            );
        }
        to_mcp_tool_name(descriptor)
    }

    /// `createMcpToolEntry(name, descriptor, mcpPort, officialCuaAuthorityVerified,
    /// { pluginId })`: the screen's entry (`super::create_mcp_tool_entry`) with the original's
    /// runtime fields: provider visibility, `mcpPresentation`, and for a verified official CUA
    /// server the provider spelling alias, the permission capability group and the frame
    /// protection. Not carried: the CUA `title` input field and its strip, the CUA and host
    /// node_repl result budgets and the node_repl `system` scope (`super` module text).
    pub fn create_mcp_tool_entry(
        name: &str,
        descriptor: &McpToolDescriptor,
        mcp_port: Arc<dyn McpPort>,
        clock: Arc<dyn Clock>,
        official_cua_authority_verified: bool,
        plugin_id: Option<String>,
    ) -> ToolEntry {
        let mut entry = super::create_mcp_tool_entry(name, descriptor, mcp_port, clock);
        let provider_visible =
            resolve_mcp_tool_visibility(descriptor.visibility.as_deref(), descriptor.ui.as_ref())
                .contains(&McpAppsToolVisibility::Model);
        if !provider_visible {
            entry.metadata.provider_visible = Some(false);
        }
        entry.metadata.mcp_presentation = Some(ToolMetadataMcpPresentation {
            server_name: descriptor.server_name.clone(),
            tool_name: descriptor.tool_name.clone(),
            description: descriptor
                .description
                .clone()
                .filter(|description| !description.is_empty()),
            official: (descriptor.official == Some(true)).then_some(true),
            plugin_id: plugin_id.filter(|plugin_id| !plugin_id.is_empty()),
            ui: descriptor.ui.clone(),
        });
        if let Some(aliases) = official_cua_provider_spelling_aliases(
            name,
            descriptor,
            official_cua_authority_verified,
        ) {
            entry.aliases = aliases;
        }
        if official_cua_authority_verified {
            entry.permission_capability_group = Some(PermissionCapabilityGroup::OfficialCua);
            entry.model_content_protection =
                Some(OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION.to_string());
        }
        entry
    }

    /// `officialCuaProviderSpellingAliases`.
    pub fn official_cua_provider_spelling_aliases(
        name: &str,
        descriptor: &McpToolDescriptor,
        official_cua_authority_verified: bool,
    ) -> Option<Vec<String>> {
        if !official_cua_authority_verified
            || descriptor.server_name != ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME
        {
            return None;
        }
        let tool_name = name.strip_prefix(ZCODE_CUA_CANONICAL_MODEL_PREFIX)?;
        (!tool_name.is_empty()).then(|| {
            vec![format!(
                "{ZCODE_CUA_PROVIDER_SPELLING_ALIAS_PREFIX}{tool_name}"
            )]
        })
    }
}

/// The risk of a descriptor: destructive high, read-only low, else medium.
fn risk_level(descriptor: &McpToolDescriptor) -> &'static str {
    let annotations = descriptor.annotations.unwrap_or_default();
    if annotations.destructive_hint == Some(true) {
        "high"
    } else if annotations.read_only_hint == Some(true) {
        "low"
    } else {
        "medium"
    }
}

/// `createMcpToolEntry` for an ordinary server (see the module text for what is not ported).
pub fn create_mcp_tool_entry(
    name: &str,
    descriptor: &McpToolDescriptor,
    mcp_port: Arc<dyn McpPort>,
    clock: Arc<dyn Clock>,
) -> ToolEntry {
    let annotations = descriptor.annotations.unwrap_or_default();
    let read_only = annotations.read_only_hint == Some(true);
    let destructive = annotations.destructive_hint == Some(true);
    let risk = risk_level(descriptor);
    let timeout_ms = descriptor.timeout_ms.unwrap_or(MCP_TOOL_TIMEOUT_MS);
    let cancelled = format!("MCP tool {name} was cancelled");
    let mut metadata = Map::new();
    metadata.insert("shouldDefer".into(), Value::Bool(true));
    if let Some(always_load) = descriptor.always_load {
        metadata.insert("alwaysLoad".into(), Value::Bool(always_load));
    }
    if let Some(hint) = &descriptor.search_hint {
        metadata.insert("searchHint".into(), Value::from(hint.clone()));
    }
    metadata.insert(
        "concurrentSafe".into(),
        Value::Bool(read_only || annotations.idempotent_hint == Some(true)),
    );
    metadata.insert("destructive".into(), Value::Bool(destructive));
    if let Some(description) = &descriptor.description {
        metadata.insert("description".into(), Value::from(description.clone()));
    }
    metadata.insert("name".into(), Value::from(name));
    metadata.insert("needsApproval".into(), Value::Bool(true));
    metadata.insert("readOnly".into(), Value::Bool(read_only));
    metadata.insert("riskLevel".into(), Value::from(risk));
    metadata.insert("sideEffectScope".into(), Value::from("network"));
    metadata.insert("timeoutMs".into(), Value::from(timeout_ms));
    let declaration = json!({
        "capability": format!(
            "MCP tool exposed by {}: {}",
            descriptor.server_name, descriptor.tool_name
        ),
        "inputSchema": normalize_input_schema(&descriptor.input_schema),
        "outputSchema": mcp_tool_output_json_schema(),
        "permission": {
            "permission": "mcp",
            "reason": format!(
                "MCP tool {}/{} executes through an external server",
                descriptor.server_name, descriptor.tool_name
            ),
            "riskLevel": risk,
            "sideEffectScope": "network",
            "needsApproval": true,
            "patternSources": ["toolName", "input", "network"],
            "denyPriority": "beforeAsk",
        },
        "resultBudget": {
            "maxInlineBytes": MCP_RESULT_MAX_INLINE_BYTES,
            "maxModelBytes": MCP_RESULT_MAX_MODEL_BYTES,
            "strategy": "truncate",
            "preview": {"direction": "head"},
        },
        "timeout": {"defaultMs": timeout_ms, "allowCallOverride": false},
        "cancellation": {
            "supported": true,
            "cleanup": "bestEffort",
            "userVisibleMessage": cancelled,
        },
        "trace": {
            "required": true,
            "propagateToAdapters": true,
            "recordInput": "summary",
            "recordOutput": "summary",
        },
    });
    let server_name = descriptor.server_name.clone();
    let tool_name = descriptor.tool_name.clone();
    let registered = name.to_string();
    let handler = move |input: &Value, context: &ToolExecutionContext| {
        call_mcp_tool(
            &McpCall {
                port: mcp_port.as_ref(),
                clock: clock.as_ref(),
                server_name: &server_name,
                tool_name: &tool_name,
                registered: &registered,
                timeout_ms,
                cancelled: &cancelled,
            },
            input,
            context,
        )
    };
    ToolEntry {
        declaration: serde_json::from_value(declaration)
            .expect("the MCP declaration matches ToolContractDeclaration"),
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: serde_json::from_value(Value::Object(metadata))
            .expect("the MCP metadata matches ToolMetadata"),
        handler: Arc::new(handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(serialize_mcp_tool_result(output).content)
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: None,
        runtime_output_schema: None,
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

/// `metadata.mcpPresentation` as the row's `display` object (`kind: "mcp_tool"`, the raw server
/// and tool names, the description when there is one).
pub fn mcp_tool_presentation(descriptor: &McpToolDescriptor) -> Value {
    let mut display = Map::new();
    display.insert("kind".into(), Value::from("mcp_tool"));
    display.insert(
        "serverName".into(),
        Value::from(descriptor.server_name.clone()),
    );
    display.insert("toolName".into(), Value::from(descriptor.tool_name.clone()));
    if let Some(description) = descriptor.description.as_deref().filter(|d| !d.is_empty()) {
        display.insert("description".into(), Value::from(description));
    }
    Value::Object(display)
}

/// What one call of an entry needs besides the input and context.
struct McpCall<'a> {
    port: &'a dyn McpPort,
    clock: &'a dyn Clock,
    server_name: &'a str,
    tool_name: &'a str,
    registered: &'a str,
    timeout_ms: i64,
    cancelled: &'a str,
}

/// The entry's handler: the call through the port under the entry's timeout; progress
/// notifications become `tool_call_progress` events.
fn call_mcp_tool(
    call: &McpCall<'_>,
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let started = Instant::now();
    let workspace = context.working_directory.clone();
    let request = McpCallToolRequest {
        server_name: call.server_name.to_string(),
        tool_name: call.tool_name.to_string(),
        arguments: Some(to_record_input(input)),
        trace: Some(trace_of(context)),
        runtime_scope: Some(match context.runtime_scope {
            Some(ToolRuntimeScope::Subagent) => McpRuntimeScope::Subagent,
            _ => McpRuntimeScope::Main,
        }),
        workspace_path: Some(workspace.clone()),
        workspace_identity: None,
        workspace_key: Some(workspace),
        remote_session_id: None,
        client_mode: Some(DEFAULT_CLIENT_MODE.to_string()),
        delivery_kind: Some(DEFAULT_CLIENT_MODE.to_string()),
        turn_id: context.turn_id.clone(),
    };
    let on_progress = context.emit_event.clone().map(|emit| {
        let context = context.clone();
        let tool = call.registered.to_string();
        Arc::new(move |progress: &McpToolCallProgress| {
            emit(progress_event(&context, &tool, started, progress));
        }) as Arc<dyn Fn(&McpToolCallProgress) + Send + Sync>
    });
    let options = McpCallToolOptions {
        app_connection: None,
        timeout_ms: Some(call.timeout_ms),
        on_progress,
    };
    let call_cancel = context.cancel.child();
    let target = call_cancel.clone();
    let reason = format!(
        "Error: Tool execution timed out after {}ms",
        call.timeout_ms
    );
    let _timer = call.clock.schedule(
        Duration::from_millis(u64::try_from(call.timeout_ms).unwrap_or(0)),
        Box::new(move || {
            target.cancel(CancelReason::Other(reason));
        }),
    );
    match call.port.call_tool(&request, &options, &call_cancel) {
        Ok(result) => serde_json::to_value(result).map_err(|error| {
            Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                &error.to_string(),
                None,
            ))
        }),
        Err(PortError::Cancelled(_)) if context.cancel.is_cancelled() => Err(Box::new(
            create_core_error(CoreErrorType::ToolCancelled, call.cancelled, None),
        )),
        Err(PortError::Cancelled(_)) => Err(Box::new(create_core_error(
            CoreErrorType::ToolTimeout,
            &format!("Tool execution timed out after {}ms", call.timeout_ms),
            None,
        ))),
        Err(error) => Err(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &error.message(),
            None,
        ))),
    }
}

/// The trace the request carries (`traceId`, `spanId`, `parentSpanId`, `sessionId`, `turnId`).
fn trace_of(context: &ToolExecutionContext) -> TraceContext {
    let mut trace = Map::new();
    trace.insert("traceId".into(), Value::from(context.trace_id.clone()));
    if let Some(span) = &context.span_id {
        trace.insert("spanId".into(), Value::from(span.clone()));
    }
    if let Some(parent) = &context.parent_span_id {
        trace.insert("parentSpanId".into(), Value::from(parent.clone()));
    }
    trace.insert("sessionId".into(), Value::from(context.session_id.clone()));
    if let Some(turn) = &context.turn_id {
        trace.insert("turnId".into(), Value::from(turn.clone()));
    }
    serde_json::from_value(Value::Object(trace)).expect("the trace matches TraceContext")
}

/// `createMcpProgressEvent`.
fn progress_event(
    context: &ToolExecutionContext,
    tool_name: &str,
    started: Instant,
    progress: &McpToolCallProgress,
) -> SessionEvent {
    let number = |n: f64| zc_json::number::canonical(n).map_or(Value::Null, Value::Number);
    let mut payload = Map::new();
    payload.insert(
        "toolCallId".into(),
        Value::from(context.tool_call_id.clone()),
    );
    payload.insert("toolName".into(), Value::from(tool_name));
    payload.insert(
        "elapsedMs".into(),
        Value::from(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)),
    );
    payload.insert("progress".into(), number(progress.progress));
    if let Some(total) = progress.total {
        payload.insert("total".into(), number(total));
    }
    if let Some(message) = &progress.message {
        payload.insert("message".into(), Value::from(message.clone()));
    }
    SessionEvent {
        id: zc_libs::ids::uuid_v4(),
        session_id: context.session_id.clone(),
        turn_id: context.turn_id.clone(),
        type_: SessionEventType::ToolCallProgress,
        timestamp: zc_rt::SystemClock::new().wall_ms(),
        trace_id: context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    }
}

/// `McpToolOutputJsonSchema`.
pub fn mcp_tool_output_json_schema() -> Value {
    json!({
        "type": "object",
        "required": ["content"],
        "properties": {
            "content": {
                "type": "array",
                "items": {"type": "object", "additionalProperties": true},
            },
            "structuredContent": {},
            "isError": {"type": "boolean"},
            "_meta": {"type": "object", "additionalProperties": true},
        },
        "additionalProperties": false,
    })
}

/// `normalizeInputSchema`: `type: "object"` forced, `properties` replaced by `{}` unless it is
/// an object; a missing schema accepts any object.
fn normalize_input_schema(schema: &Map<String, Value>) -> Value {
    let mut normalized = schema.clone();
    normalized.insert("type".into(), Value::from("object"));
    if !matches!(normalized.get("properties"), Some(Value::Object(_))) {
        normalized.insert("properties".into(), Value::Object(Map::new()));
    }
    Value::Object(normalized)
}

/// `hasInformativeStructuredContent`.
fn has_informative_structured_content(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(fields)) => !fields.is_empty(),
        Some(_) => true,
    }
}

/// `formatMcpToolResult`: what the model reads of an MCP result (before the screen's stage 1
/// text form and the budget, [`serialize_mcp_tool_result`]).
pub fn format_mcp_tool_result(output: &Value) -> ModelMessageContent {
    let Some(content) = output.get("content").and_then(Value::as_array) else {
        return ModelMessageContent::Text(stringify(output));
    };
    let mut blocks: Vec<Value> = content.iter().flat_map(format_content_block).collect();
    if has_informative_structured_content(output.get("structuredContent")) {
        blocks.push(json!({
            "type": "text",
            "text": format!("Structured content:\n{}", stringify(&output["structuredContent"])),
        }));
    }
    let formatted = if blocks.is_empty() {
        ModelMessageContent::Text(stringify(output))
    } else {
        collapse_model_blocks(blocks)
    };
    if !truthy(output.get("isError")) {
        return formatted;
    }
    let presentation = output
        .get("_meta")
        .and_then(|meta| meta.get(ZCODE_MCP_ERROR_PRESENTATION_META_KEY))
        .and_then(Value::as_str);
    if presentation == Some(ZCODE_MCP_ERROR_PRESENTATION_MESSAGE_ONLY) {
        return formatted;
    }
    ModelMessageContent::Text(format!(
        "MCP tool returned an error:\n{}",
        model_message_content_to_text(&formatted)
    ))
}

/// JavaScript truthiness of an optional JSON value.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// `formatContentBlock`, as the JSON of model content blocks.
fn format_content_block(block: &Value) -> Vec<Value> {
    let kind = block.get("type").and_then(Value::as_str);
    let text_block = |text: String| json!({"type": "text", "text": text});
    match kind {
        Some("text") if block.get("text").is_some_and(Value::is_string) => {
            let text = block["text"].as_str().unwrap_or_default();
            if text.is_empty() {
                Vec::new()
            } else {
                vec![text_block(text.to_string())]
            }
        }
        Some("image") => {
            let mime = block.get("mimeType").and_then(Value::as_str);
            match (block.get("data").and_then(Value::as_str), mime) {
                (Some(data), Some(mime)) => {
                    let mut source = Map::new();
                    source.insert("id".into(), Value::from("mcp-image"));
                    source.insert("kind".into(), Value::from("inline"));
                    source.insert("mimeType".into(), Value::from(mime));
                    source.insert("placeholder".into(), Value::from("MCP image"));
                    if let Some(bytes) = estimate_base64_bytes(data) {
                        source.insert("sizeBytes".into(), Value::from(bytes));
                    }
                    vec![json!({
                        "type": "image",
                        "mediaType": mime,
                        "dataUrl": as_data_url(data, mime),
                        "source": source,
                    })]
                }
                _ => vec![text_block(format!(
                    "[MCP image content omitted: {}]",
                    mime.unwrap_or("unknown")
                ))],
            }
        }
        Some("audio") => vec![text_block(format!(
            "[MCP audio content omitted: {}]",
            block
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
        ))],
        Some("resource") => {
            let resource = block
                .get("resource")
                .filter(|r| !r.is_null())
                .unwrap_or(block);
            vec![text_block(format!(
                "MCP resource content:\n{}",
                stringify(resource)
            ))]
        }
        _ => vec![text_block(stringify(block))],
    }
}

/// `collapseModelBlocks`: text blocks joined by a blank line, else the blocks.
fn collapse_model_blocks(blocks: Vec<Value>) -> ModelMessageContent {
    if blocks.iter().all(|block| block["type"] == "text") {
        let texts: Vec<&str> = blocks
            .iter()
            .map(|block| block["text"].as_str().unwrap_or_default())
            .collect();
        return ModelMessageContent::Text(texts.join("\n\n"));
    }
    let blocks: Vec<ModelMessageContentBlock> = blocks
        .into_iter()
        .filter_map(|block| serde_json::from_value(block).ok())
        .collect();
    ModelMessageContent::Blocks(blocks)
}

/// `estimateBase64Bytes`.
fn estimate_base64_bytes(value: &str) -> Option<usize> {
    let data = base64_payload_from_mcp_image_data(value);
    if data.is_empty() {
        return None;
    }
    Some(data.trim_end_matches('=').len() * 3 / 4)
}

/// `toRecordInput`: an object input, else `{}`.
fn to_record_input(input: &Value) -> Map<String, Value> {
    input.as_object().cloned().unwrap_or_default()
}

/// `JSON.stringify(value, null, 2)`.
fn stringify(value: &Value) -> String {
    zc_json::stringify::to_string_pretty(value, 2)
}

/// What the model reads of an MCP result on the screen and what the row records
/// (`serialization` of result-serialization.ts for this entry's budget).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpResultSerialization {
    /// The model text (an image as its stored text, decision O4), cut to the budget.
    pub content: String,
    /// UTF-8 bytes before the budget.
    pub original_bytes: usize,
    /// UTF-8 bytes after it.
    pub returned_bytes: usize,
    /// The budget cut the text.
    pub truncated: bool,
}

/// [`format_mcp_tool_result`] as text, then the `truncate` budget of 50,000 model bytes: the
/// head that fits in front of the suffix `[Tool output truncated by resultBudget: ...]`.
pub fn serialize_mcp_tool_result(output: &Value) -> McpResultSerialization {
    let content = model_message_content_to_text(&format_mcp_tool_result(output));
    let original_bytes = content.len();
    if original_bytes <= MCP_RESULT_MAX_MODEL_BYTES {
        return McpResultSerialization {
            content,
            original_bytes,
            returned_bytes: original_bytes,
            truncated: false,
        };
    }
    let suffix = format!(
        "\n\n[Tool output truncated by resultBudget: originalBytes={original_bytes}, \
         maxModelBytes={MCP_RESULT_MAX_MODEL_BYTES}, strategy=truncate]"
    );
    let cut = fit_content_with_suffix(&content, MCP_RESULT_MAX_MODEL_BYTES, &suffix);
    McpResultSerialization {
        returned_bytes: cut.len(),
        content: cut,
        original_bytes,
        truncated: true,
    }
}

/// `fitContentWithSuffix` with the head kept.
fn fit_content_with_suffix(content: &str, max_bytes: usize, suffix: &str) -> String {
    if max_bytes == 0 {
        return String::new();
    }
    let suffix = fit_head_to_bytes(suffix, max_bytes);
    let remaining = max_bytes - suffix.len();
    if remaining == 0 {
        return suffix.to_string();
    }
    format!("{}{suffix}", fit_head_to_bytes(content, remaining))
}

/// `fitStringToBytes(value, maxBytes, "head")`: the longest prefix of whole characters that
/// fits in `max_bytes` UTF-8 bytes.
fn fit_head_to_bytes(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::executor::permission_capability::resolve_runtime_permission_capability;
    use zc_contracts::interfaces::mcp_port::{
        McpConnectOptions, McpConnectionSnapshot, McpServerConfig, McpServerStatus,
        McpToolCallResult,
    };
    use zc_contracts::interfaces::shared::JsRecord;
    use zc_rt::CancelToken;
    use zc_rt::clock::SystemClock;

    fn descriptor(extra: Value) -> McpToolDescriptor {
        let mut value = json!({
            "serverName": "stand-in",
            "toolName": "echo",
            "description": "Tool echo.",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}},
        });
        for (key, field) in extra.as_object().cloned().unwrap_or_default() {
            value[key] = field;
        }
        serde_json::from_value(value).expect("a descriptor")
    }

    /// A port that answers every call with the stored result, or waits for the cancel token.
    struct Port {
        answer: Option<McpToolCallResult>,
        seen: std::sync::Mutex<Vec<McpCallToolRequest>>,
    }

    impl McpPort for Port {
        fn connect_configured_servers(
            &self,
            _: &[(String, McpServerConfig)],
            _: &McpConnectOptions,
            _: &CancelToken,
        ) -> Result<McpConnectionSnapshot, PortError> {
            Err(PortError::failed("not here"))
        }
        fn connect_server(
            &self,
            _: &str,
            _: &McpServerConfig,
            _: &McpConnectOptions,
            _: &CancelToken,
        ) -> Result<McpServerStatus, PortError> {
            Err(PortError::failed("not here"))
        }
        fn disconnect_server(&self, _: &str) -> Result<Option<McpServerStatus>, PortError> {
            Ok(None)
        }
        fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
            Err(PortError::failed("not here"))
        }
        fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
            Ok(Vec::new())
        }
        fn call_tool(
            &self,
            request: &McpCallToolRequest,
            _: &McpCallToolOptions,
            cancel: &CancelToken,
        ) -> Result<McpToolCallResult, PortError> {
            self.seen
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request.clone());
            match &self.answer {
                Some(answer) => Ok(answer.clone()),
                None => {
                    cancel.wait(Duration::from_secs(10));
                    Err(PortError::Cancelled(
                        cancel.reason().unwrap_or(CancelReason::Shutdown),
                    ))
                }
            }
        }
        fn close(&self) -> Result<(), PortError> {
            Ok(())
        }
    }

    fn entry_json(entry: &ToolEntry) -> Value {
        json!({
            "capability": entry.declaration.capability,
            "inputSchema": entry.declaration.input_schema,
            "outputSchema": entry.declaration.output_schema,
            "metadata": entry.metadata,
            "permission": entry.declaration.permission,
            "resultBudget": entry.declaration.result_budget,
            "timeout": entry.declaration.timeout,
            "cancellation": entry.declaration.cancellation,
        })
    }

    fn entry_of(extra: Value) -> ToolEntry {
        let port: Arc<dyn McpPort> = Arc::new(Port {
            answer: None,
            seen: Default::default(),
        });
        let d = descriptor(extra);
        create_mcp_tool_entry(
            &to_mcp_tool_name(&d),
            &d,
            port,
            Arc::new(SystemClock::new()),
        )
    }

    /// `P.entry.*` of lanes/t2/mcp_probe.ts: the pieces of the entry the probe printed
    /// (capability, schemas, metadata, permission; the budget, timeout and cancellation from
    /// the original's source).
    #[test]
    fn entries_equal_the_probe() {
        let plain = entry_json(&entry_of(json!({})));
        let output_schema = r#"{"type":"object","required":["content"],"properties":{"content":{"type":"array","items":{"type":"object","additionalProperties":true}},"structuredContent":{},"isError":{"type":"boolean"},"_meta":{"type":"object","additionalProperties":true}},"additionalProperties":false}"#;
        assert_eq!(
            zc_json::stringify::to_string(&plain["outputSchema"]),
            output_schema
        );
        assert_eq!(plain["capability"], "MCP tool exposed by stand-in: echo");
        assert_eq!(
            zc_json::stringify::to_string(&plain["inputSchema"]),
            r#"{"type":"object","properties":{"text":{"type":"string"}}}"#
        );
        assert_eq!(
            zc_json::stringify::to_string(&plain["metadata"]),
            r#"{"shouldDefer":true,"name":"mcp__stand-in__echo","description":"Tool echo.","readOnly":false,"destructive":false,"concurrentSafe":false,"timeoutMs":30000,"sideEffectScope":"network","riskLevel":"medium","needsApproval":true}"#
        );
        assert_eq!(
            zc_json::stringify::to_string(&plain["permission"]),
            r#"{"permission":"mcp","reason":"MCP tool stand-in/echo executes through an external server","riskLevel":"medium","sideEffectScope":"network","needsApproval":true,"patternSources":["toolName","input","network"],"denyPriority":"beforeAsk"}"#
        );
        assert_eq!(
            zc_json::stringify::to_string(&plain["resultBudget"]),
            r#"{"maxInlineBytes":100000,"maxModelBytes":50000,"strategy":"truncate","preview":{"direction":"head"}}"#
        );
        assert_eq!(
            zc_json::stringify::to_string(&plain["timeout"]),
            r#"{"defaultMs":30000,"allowCallOverride":false}"#
        );
        assert_eq!(
            plain["cancellation"]["userVisibleMessage"],
            "MCP tool mcp__stand-in__echo was cancelled"
        );

        let cases = [
            (
                json!({"annotations": {"readOnlyHint": true}}),
                true,
                false,
                true,
                "low",
            ),
            (
                json!({"annotations": {"readOnlyHint": true, "destructiveHint": true}}),
                true,
                true,
                true,
                "high",
            ),
            (
                json!({"annotations": {"idempotentHint": true}}),
                false,
                false,
                true,
                "medium",
            ),
        ];
        for (extra, read_only, destructive, concurrent, risk) in cases {
            let entry = entry_json(&entry_of(extra));
            assert_eq!(entry["metadata"]["readOnly"], read_only);
            assert_eq!(entry["metadata"]["destructive"], destructive);
            assert_eq!(entry["metadata"]["concurrentSafe"], concurrent);
            assert_eq!(entry["metadata"]["riskLevel"], risk);
            assert_eq!(entry["permission"]["riskLevel"], risk);
        }
        let timed = entry_json(&entry_of(json!({"timeoutMs": 1234})));
        assert_eq!(timed["metadata"]["timeoutMs"], 1234);
        assert_eq!(timed["timeout"]["defaultMs"], 1234);
        let loaded = entry_json(&entry_of(
            json!({"alwaysLoad": true, "searchHint": "find things"}),
        ));
        assert_eq!(loaded["metadata"]["alwaysLoad"], true);
        assert_eq!(loaded["metadata"]["searchHint"], "find things");
        let no_props = entry_json(&entry_of(
            json!({"inputSchema": {"type": "object", "properties": ["x"]}}),
        ));
        assert_eq!(
            zc_json::stringify::to_string(&no_props["inputSchema"]),
            r#"{"type":"object","properties":{}}"#
        );
    }

    /// The capability the permission service decides on (its decisions per mode are pinned by
    /// `permission::service` tests for `mcp__srv__*`).
    #[test]
    fn the_capability_is_an_mcp_network_capability() {
        let capability = resolve_runtime_permission_capability(&entry_of(json!({})), None);
        let value = serde_json::to_value(&capability).expect("serializable");
        assert_eq!(value["sideEffectScope"], "network");
        assert_eq!(value["riskLevel"], "medium");
        assert_eq!(value["needsApproval"], true);
        assert_eq!(value["permission"]["permission"], "mcp");
    }

    /// `P.format.*` of the probe.
    #[test]
    fn results_format_as_the_probe() {
        let text = |output: Value| model_message_content_to_text(&format_mcp_tool_result(&output));
        let content = |blocks: Value| json!({"content": blocks});
        assert_eq!(
            text(content(
                json!([{"type":"text","text":"a"},{"type":"text","text":""},{"type":"text","text":"b"}])
            )),
            "a\n\nb"
        );
        assert_eq!(text(content(json!([]))), "{\n  \"content\": []\n}");
        assert_eq!(
            text(json!({"content":[{"type":"text","text":"boom"}],"isError":true})),
            "MCP tool returned an error:\nboom"
        );
        assert_eq!(
            text(
                json!({"content":[{"type":"text","text":"boom"}],"isError":true,"_meta":{"zcode/errorPresentation":"message-only"}})
            ),
            "boom"
        );
        let image = format_mcp_tool_result(&content(json!([
            {"type":"text","text":"t"},
            {"type":"image","data":"AAAA","mimeType":"image/png"}
        ])));
        // Compared as values: the contracts' image source prints `sizeBytes` before
        // `placeholder`; the model never reads this form in stage 1 (decision O4).
        assert_eq!(
            serde_json::to_value(&image).expect("json"),
            serde_json::from_str::<Value>(
                r#"[{"type":"text","text":"t"},{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,AAAA","source":{"id":"mcp-image","kind":"inline","mimeType":"image/png","placeholder":"MCP image","sizeBytes":3}}]"#
            )
            .expect("json")
        );
        assert_eq!(
            text(content(json!([{"type":"image","data":"AAAA"}]))),
            "[MCP image content omitted: unknown]"
        );
        assert_eq!(
            text(content(
                json!([{"type":"audio","data":"AAAA","mimeType":"audio/wav"}])
            )),
            "[MCP audio content omitted: audio/wav]"
        );
        assert_eq!(
            text(content(
                json!([{"type":"resource","resource":{"uri":"file:///x","text":"r"}}])
            )),
            "MCP resource content:\n{\n  \"uri\": \"file:///x\",\n  \"text\": \"r\"\n}"
        );
        assert_eq!(
            text(content(
                json!([{"type":"resource_link","uri":"file:///y","name":"y"}])
            )),
            "{\n  \"type\": \"resource_link\",\n  \"uri\": \"file:///y\",\n  \"name\": \"y\"\n}"
        );
        assert_eq!(
            text(json!({"content":[{"type":"text","text":"a"}],"structuredContent":{"k":[1,2]}})),
            "a\n\nStructured content:\n{\n  \"k\": [\n    1,\n    2\n  ]\n}"
        );
        assert_eq!(
            text(json!({"content":[],"structuredContent":{}})),
            "{\n  \"content\": [],\n  \"structuredContent\": {}\n}"
        );
        assert_eq!(text(json!({"other": 1})), "{\n  \"other\": 1\n}");
        assert_eq!(text(json!("plain")), "\"plain\"");
    }

    /// `T1.req2.toolMsg` / `T1.rows.part` of the probe: the stand-in's results as the model and
    /// the row read them, the image as its stored text (decision O4), the budget.
    #[test]
    fn serialized_results_equal_the_probe_rows() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        let image = serialize_mcp_tool_result(&json!({"content": [
            {"type": "text", "text": "an image follows"},
            {"type": "image", "data": png, "mimeType": "image/png"},
        ]}));
        assert_eq!(
            (
                image.content.as_str(),
                image.original_bytes,
                image.truncated
            ),
            (
                "an image follows\n\n[Attached image/png: MCP image]",
                49,
                false
            )
        );
        let failed = serialize_mcp_tool_result(
            &json!({"content": [{"type": "text", "text": "it broke"}], "isError": true}),
        );
        assert_eq!(
            (failed.content.as_str(), failed.returned_bytes),
            ("MCP tool returned an error:\nit broke", 36)
        );
        let structured = serialize_mcp_tool_result(&json!({
            "content": [
                {"type": "resource", "resource": {"uri": "file:///x.txt", "mimeType": "text/plain", "text": "resource text"}},
                {"type": "audio", "data": "AAAA", "mimeType": "audio/wav"},
            ],
            "structuredContent": {"answer": 42},
        }));
        assert_eq!(
            structured.content,
            "MCP resource content:\n{\n  \"uri\": \"file:///x.txt\",\n  \"mimeType\": \"text/plain\",\n  \"text\": \"resource text\"\n}\n\n[MCP audio content omitted: audio/wav]\n\nStructured content:\n{\n  \"answer\": 42\n}"
        );
        let big = serialize_mcp_tool_result(
            &json!({"content": [{"type": "text", "text": "x".repeat(120_000)}]}),
        );
        let suffix = "\n\n[Tool output truncated by resultBudget: originalBytes=120000, maxModelBytes=50000, strategy=truncate]";
        assert_eq!(big.content.len(), 50_000);
        assert!(big.content.ends_with(suffix));
        assert!(
            big.content[..50_000 - suffix.len()]
                .bytes()
                .all(|b| b == b'x')
        );
        assert_eq!(
            (big.original_bytes, big.returned_bytes, big.truncated),
            (120_000, 50_000, true)
        );
        // A cut never splits a character.
        let wide = serialize_mcp_tool_result(
            &json!({"content": [{"type": "text", "text": format!("x{}", "\u{e9}".repeat(40_000))}]}),
        );
        assert_eq!(wide.returned_bytes, 49_999);
        assert!(
            wide.content
                .ends_with("originalBytes=80001, maxModelBytes=50000, strategy=truncate]")
        );
    }

    /// The handler: the request it sends, the timeout's texts, the user's cancel.
    #[test]
    fn the_handler_calls_the_port_under_the_entry_timeout() {
        let answer: McpToolCallResult =
            serde_json::from_value(json!({"content": [{"type": "text", "text": "echo: hi"}]}))
                .expect("a result");
        let port = Arc::new(Port {
            answer: Some(answer),
            seen: Default::default(),
        });
        let d = descriptor(json!({"toolName": "make.image"}));
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let entries = mcp_tool_entries(
            port.clone(),
            clock.clone(),
            std::slice::from_ref(&d),
            &RegisterMcpToolsOptions::default(),
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].metadata.name, "mcp__stand-in__make_image");
        let mut context =
            ToolExecutionContext::new("call_1", "sess_x", "/w", "/w", CancelToken::new());
        context.turn_id = Some("turn_x".to_string());
        let output = (entries[0].handler)(&json!({"text": "hi"}), &context).expect("output");
        assert_eq!(
            output,
            json!({"content": [{"type": "text", "text": "echo: hi"}]})
        );
        let seen = port.seen.lock().unwrap_or_else(|p| p.into_inner())[0].clone();
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&seen).expect("json")),
            r#"{"serverName":"stand-in","toolName":"make.image","arguments":{"text":"hi"},"trace":{"traceId":"","sessionId":"sess_x","turnId":"turn_x"},"runtimeScope":"main","workspacePath":"/w","workspaceKey":"/w","clientMode":"desktop-continuous","deliveryKind":"desktop-continuous","turnId":"turn_x"}"#
        );

        let waiting: Arc<dyn McpPort> = Arc::new(Port {
            answer: None,
            seen: Default::default(),
        });
        let slow = descriptor(json!({"timeoutMs": 1000}));
        let entry =
            create_mcp_tool_entry("mcp__stand-in__echo", &slow, waiting.clone(), clock.clone());
        let started = Instant::now();
        let error = (entry.handler)(&json!({}), &context).expect_err("a timeout");
        assert_eq!(error.message, "Tool execution timed out after 1000ms");
        assert_eq!(error.type_, CoreErrorType::ToolTimeout);
        assert!(started.elapsed() >= Duration::from_millis(1000));

        let cancel = CancelToken::new();
        let user = ToolExecutionContext::new("call_2", "sess_x", "/w", "/w", cancel.clone());
        let fire = cancel.clone();
        let _guard = clock.schedule(
            Duration::from_millis(50),
            Box::new(move || {
                fire.cancel(CancelReason::User);
            }),
        );
        let error = (entry.handler)(&json!({}), &user).expect_err("cancelled");
        assert_eq!(error.message, "MCP tool mcp__stand-in__echo was cancelled");
        assert_eq!(error.type_, CoreErrorType::ToolCancelled);

        let filtered = mcp_tool_entries(
            waiting,
            clock,
            &[descriptor(json!({})), d],
            &RegisterMcpToolsOptions {
                allowed_tools: None,
                disallowed_tools: Some(vec!["mcp__stand-in__echo".to_string()]),
            },
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].metadata.name, "mcp__stand-in__make_image");
    }

    #[test]
    fn the_presentation_is_the_rows_display() {
        assert_eq!(
            mcp_tool_presentation(&descriptor(json!({"toolName": "make.image"}))),
            json!({"kind": "mcp_tool", "serverName": "stand-in", "toolName": "make.image", "description": "Tool echo."})
        );
    }

    // Pinned by `lanes/t6/run6_mcp_probe.ts` (rows `plain`, `cua`, `allow`, run 2026-12-08).
    #[test]
    fn registers_like_the_original_register_mcp_tools() {
        use std::collections::{BTreeMap, BTreeSet};

        use crate::tool::registry::create_tool_registry;

        let cua_server = "plugin:computer-use:computer-use";
        let descriptors = [
            descriptor(json!({"serverName": cua_server, "toolName": "get_app_state"})),
            descriptor(json!({})),
            descriptor(json!({"toolName": "app_only", "visibility": ["app"]})),
            descriptor(json!({"toolName": "kept", "official": true})),
        ];
        let port: Arc<dyn McpPort> = Arc::new(Port {
            answer: None,
            seen: std::sync::Mutex::new(Vec::new()),
        });
        let run = |options: on_registry::RegisterMcpToolsOptions| {
            let registry = create_tool_registry();
            let names = register_mcp_tools(registry.as_ref(), &port, &descriptors, options);
            let rows: Vec<Value> = names
                .iter()
                .map(|name| {
                    let entry = registry.get(name).expect("registered");
                    json!({
                        "aliases": entry.aliases,
                        "providerVisible": entry.metadata.provider_visible,
                        "group": entry.permission_capability_group.map(|group| group.as_str()),
                        "protection": entry.model_content_protection,
                        "presentation": entry.metadata.mcp_presentation,
                    })
                })
                .collect();
            (names, rows)
        };
        let row = |aliases: Value, visible: Value, cua: bool, presentation: Value| {
            json!({
                "aliases": aliases,
                "providerVisible": visible,
                "group": if cua { json!("official_cua") } else { Value::Null },
                "protection": if cua { json!("official_cua_frame_v1") } else { Value::Null },
                "presentation": presentation,
            })
        };
        let presentation = |server: &str, tool: &str, extra: Value| {
            let mut value =
                json!({"serverName": server, "toolName": tool, "description": "Tool echo."});
            for (key, field) in extra.as_object().cloned().unwrap_or_default() {
                value[key] = field;
            }
            value
        };

        let (names, rows) = run(on_registry::RegisterMcpToolsOptions::default());
        assert_eq!(
            names,
            [
                "mcp__plugin_computer-use_computer-use__get_app_state",
                "mcp__stand-in__echo",
                "mcp__stand-in__app_only",
                "mcp__stand-in__kept"
            ]
        );
        assert_eq!(
            rows,
            [
                row(
                    json!([]),
                    Value::Null,
                    false,
                    presentation(cua_server, "get_app_state", json!({}))
                ),
                row(
                    json!([]),
                    Value::Null,
                    false,
                    presentation("stand-in", "echo", json!({}))
                ),
                row(
                    json!([]),
                    json!(false),
                    false,
                    presentation("stand-in", "app_only", json!({}))
                ),
                row(
                    json!([]),
                    Value::Null,
                    false,
                    presentation("stand-in", "kept", json!({"official": true}))
                ),
            ]
        );

        let official: BTreeSet<String> = [cua_server.to_string()].into_iter().collect();
        let (names, rows) = run(on_registry::RegisterMcpToolsOptions {
            allowed_tools: None,
            disallowed_tools: Some(vec!["mcp__stand-in__echo".to_string()]),
            official_cua_server_names: Some(official.clone()),
            plugin_id_by_server_name: Some(BTreeMap::from([(
                "stand-in".to_string(),
                "plug@1".to_string(),
            )])),
        });
        assert_eq!(
            names,
            [
                "mcp__computer-use__get_app_state",
                "mcp__stand-in__app_only",
                "mcp__stand-in__kept"
            ]
        );
        let cua_row = row(
            json!(["mcp__computer_use__get_app_state"]),
            Value::Null,
            true,
            presentation(cua_server, "get_app_state", json!({})),
        );
        assert_eq!(
            rows,
            [
                cua_row.clone(),
                row(
                    json!([]),
                    json!(false),
                    false,
                    presentation("stand-in", "app_only", json!({"pluginId": "plug@1"}))
                ),
                row(
                    json!([]),
                    Value::Null,
                    false,
                    presentation(
                        "stand-in",
                        "kept",
                        json!({"official": true, "pluginId": "plug@1"})
                    )
                ),
            ]
        );

        let (names, rows) = run(on_registry::RegisterMcpToolsOptions {
            allowed_tools: Some(vec![
                "mcp__plugin_computer-use_computer-use__get_app_state".to_string(),
                "mcp__stand-in__kept".to_string(),
            ]),
            disallowed_tools: None,
            official_cua_server_names: Some(official),
            plugin_id_by_server_name: None,
        });
        assert_eq!(
            names,
            ["mcp__computer-use__get_app_state", "mcp__stand-in__kept"]
        );
        assert_eq!(
            rows,
            [
                cua_row,
                row(
                    json!([]),
                    Value::Null,
                    false,
                    presentation("stand-in", "kept", json!({"official": true}))
                ),
            ]
        );
    }
}
