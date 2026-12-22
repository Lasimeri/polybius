//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash.ts`: the Bash tool (handler,
//! execution request, progress events, registry entry).
//!
//! Differences from the TypeScript:
//! - The background lifecycle is the context's `bash_background_lifecycle` port (the original
//!   asks the execution port at run time whether it has `runBashWithBackgroundLifecycle`).
//! - No command telemetry (docs/PORTING.md section 7): `context.telemetry` has no Rust field, so
//!   `startBashCommandTelemetry`, `finishBashCommandTelemetry`, `commandCategory` and
//!   `commandShellKind` (which exist only to feed it) are not ported.
//! - The embedded-search prelude needs `context.embeddedSearch`, which is not a context field
//!   yet; the request therefore never carries `bashPrelude` (the original's answer when embedded
//!   search is off). The tool description is the caller's choice
//!   ([`CreateBashToolEntryOptions::embedded_search_enabled`]).
//! - `resolveBashPermissionCapability` is [`resolve_bash_permission_capability`], with one
//!   addition in guarded mode (see the function). The Rust `ToolEntry` has no resolver fields,
//!   so the screen's permission gate calls it, and `resolvePermissionRulePolicy`
//!   (`bash_command_permission_policy::resolve_bash_permission_rule_policy`), itself.
//! - NOT YET PORTED: `applyBashReadFileStateEffects` (`bash-read-file-state.ts`, outside this
//!   brief).
//! - `formatPersistedModelContent` and `outputSchema` have no `ToolEntry` field; the output
//!   schema is the declaration's.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionStartResult, ExecutionCommand, ExecutionEnvOverlay, ExecutionEvent,
    ExecutionOutputLimit, ExecutionPersistOutput, ExecutionRequest, ExecutionRunOptions,
    ExecutionSandboxPolicy, ExecutionShellProfile,
};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::tools::bash::{
    BashInput, BashOutput, BashOutputStatus, bash_input_json_schema, bash_input_schema,
    bash_output_json_schema, bash_output_schema,
};
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultArtifactRetention, ToolResultBudget, ToolResultBudgetArtifact,
    ToolResultBudgetPreview, ToolResultBudgetStrategy, ToolResultPreviewDirection,
    ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy, ToolTraceRecording, True,
};
use zc_contracts::tools::performance::ToolExecutionTelemetry;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{Clock, SystemClock};

use super::bash_background_lifecycle::{
    BashBackgroundLifecycleMode, BashBackgroundLifecycleResult,
};
use super::bash_background_policy::is_bash_auto_background_eligible;
use super::bash_cwd_policy::{BashCwdPolicyInput, decide_bash_cwd_policy};
use super::bash_git_runtime_safety::BashReadonlyRuntimeContext;
use super::bash_metadata::read_string_property;
pub use super::bash_metadata::{
    get_bash_activity_description, get_bash_auto_classifier_input, get_bash_description,
    get_bash_tool_use_summary, get_bash_user_facing_name,
};
use super::bash_model_content::format_bash_model_content;
use super::bash_output::{
    BashOutputOptions, BashProgressTiming, create_bash_background_performance_telemetry,
    create_empty_bash_performance_telemetry, to_bash_output,
};
use super::bash_prompt::{BashProviderDescriptionInput, create_bash_provider_description};
use super::bash_semantics::{
    BashPermissionMatcher, is_bash_read_only_command, is_runtime_read_only_bash_command,
    prepare_bash_permission_matcher_for_command,
};
use super::guarded::command::{DangerousCommandResult, match_dangerous_command};
use super::tool_perf::attach_tool_execution_telemetry;
use crate::permission::service::PermissionCapabilitySpec;
use crate::tool::bash_timeout_policy::{
    BashTimeoutPolicy, DEFAULT_BASH_TIMEOUT_POLICY, resolve_bash_timeout_ms,
};
use crate::tool::path_policy::{ToolPathOperation, resolve_tool_working_directory};
use crate::tool::types::{
    ToolEntry, ToolError, ToolExecutionContext, ToolExecutionModelContext, ToolHandler,
    ToolMetadata, ToolRuntimePermissionCapability, ToolRuntimePermissionCapabilityContext,
};
use zc_contracts::interfaces::execution_port::ExecutionShellSelectionDialect;
use zc_contracts::interfaces::session_port::CollaborationMode;

/// The dialect the guarded matcher reads a command in while the session's shell selection is
/// not set yet: POSIX, as the read-only reading assumes (`GUARDED_DEFAULT_DIALECT`).
const GUARDED_DEFAULT_DIALECT: ExecutionShellSelectionDialect =
    ExecutionShellSelectionDialect::Posix;

const MAX_INLINE_OUTPUT_BYTES: i64 = 30_000;
const MAX_RUNTIME_PERSISTED_OUTPUT_BYTES: i64 = 5 * 1024 * 1024 * 1024;

/// The description of the Bash tool for a timeout policy (embedded search off).
pub fn get_bash_prompt(timeout_policy: &BashTimeoutPolicy) -> String {
    create_bash_provider_description(BashProviderDescriptionInput {
        default_timeout_ms: timeout_policy.default_timeout_ms,
        embedded_search_enabled: false,
        max_timeout_ms: timeout_policy.max_timeout_ms,
    })
}

/// What one Bash input changes in the tool's permission capability
/// (`resolveBashPermissionCapability`).
///
/// - Guarded mode: a dangerous command (`guarded::command::match_dangerous_command` answers
///   `Matched`) carries its rule (`user_approval_rule`, for example
///   `safety.bash.remove-critical-path`), which the permission service turns into a single-use
///   question. A command the matcher does not support (a subshell, an `if` block, `bash -c`, a
///   line the shell parser rejects) carries no rule and runs without a question, as in the
///   original (`mode.yolo`; the user's decision of 2026-12-01 withdrew the port's interim
///   question for unparseable lines).
/// - Any mode: a read-only command (`isRuntimeReadOnlyBashCommand` in the call's working
///   directory) carries the read-only capability (no approval, low risk, no side effect).
pub fn resolve_bash_permission_capability(
    input: &Value,
    context: Option<&ToolRuntimePermissionCapabilityContext>,
) -> Option<ToolRuntimePermissionCapability> {
    let command = read_string_property(input, "command").filter(|command| !command.is_empty());
    if let Some(command) = command
        && let Some(context) = context
        && context.mode == Some(CollaborationMode::Guarded)
    {
        let dialect = context
            .bash_shell_selection
            .as_ref()
            .map_or(GUARDED_DEFAULT_DIALECT, |selection| selection.dialect);
        if let DangerousCommandResult::Matched { rule_id: rule, .. } =
            match_dangerous_command(command, dialect)
        {
            return Some(ToolRuntimePermissionCapability {
                user_approval_rule: Some(rule),
                ..ToolRuntimePermissionCapability::default()
            });
        }
    }
    let command = command?;
    let runtime = context.map(|context| BashReadonlyRuntimeContext {
        working_directory: context.working_directory.clone(),
        workspace_root: context.workspace_root.clone(),
    });
    if !is_runtime_read_only_bash_command(command, runtime.as_ref()) {
        return None;
    }
    Some(ToolRuntimePermissionCapability {
        destructive: Some(false),
        needs_approval: Some(false),
        read_only: Some(true),
        risk_level: Some(RiskLevel::Low),
        side_effect_scope: Some(ToolSideEffectScope::None),
        permission: Some(PermissionCapabilitySpec {
            needs_approval: Some(false),
            risk_level: Some(RiskLevel::Low),
            side_effect_scope: Some(ToolSideEffectScope::None),
            ..PermissionCapabilitySpec::default()
        }),
        ..ToolRuntimePermissionCapability::default()
    })
}

/// `isBashInputReadOnly`: the input's command is read-only (no working directory known).
pub fn is_bash_input_read_only(input: &Value) -> bool {
    read_string_property(input, "command")
        .filter(|command| !command.is_empty())
        .is_some_and(is_bash_read_only_command)
}

/// `isBashInputConcurrencySafe`: read-only calls may run concurrently.
pub fn is_bash_input_concurrency_safe(input: &Value) -> bool {
    is_bash_input_read_only(input)
}

/// `checkBashInputPermissions`: `true` (`{ behavior: "allow" }`) when the input carries a
/// capability without a context (a read-only command).
pub fn check_bash_input_permissions(input: &Value) -> bool {
    resolve_bash_permission_capability(input, None).is_some()
}

/// The permission matcher of a call's command; `None` when the input has no string `command`.
pub fn prepare_bash_permission_matcher(input: &Value) -> Option<BashPermissionMatcher> {
    read_string_property(input, "command").map(prepare_bash_permission_matcher_for_command)
}

/// The Bash handler with the default timeout policy.
pub fn bash_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    execute_bash_handler(input, context, &DEFAULT_BASH_TIMEOUT_POLICY)
}

/// The Bash handler's output and the execution telemetry the original attaches to it as the
/// non-enumerable `perf` property (what the call runner's `readToolExecutionTelemetry(output)`
/// reads right after the handler). The value is the handler's output without `perf`, as the
/// entry's handler returns it.
pub fn bash_handler_with_telemetry(
    input: &Value,
    context: &ToolExecutionContext,
    timeout_policy: &BashTimeoutPolicy,
) -> Result<(Value, Option<ToolExecutionTelemetry>), ToolError> {
    let output = run_bash(input, context, timeout_policy)?;
    let perf = output.perf.clone();
    Ok((output_value(output)?, perf))
}

fn create_bash_handler(timeout_policy: BashTimeoutPolicy) -> ToolHandler {
    Arc::new(move |input, context| execute_bash_handler(input, context, &timeout_policy))
}

fn configuration_error(context: &ToolExecutionContext, message: &str) -> ToolError {
    let mut error_context = Map::new();
    error_context.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.clone()),
    );
    error_context.insert("toolName".to_string(), Value::from("Bash"));
    Box::new(create_core_error(
        CoreErrorType::ConfigurationError,
        message,
        Some(CreateCoreErrorOptions {
            context: Some(error_context),
            recoverable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

fn parse_bash_input(input: &Value) -> Result<BashInput, ToolError> {
    let failed = |message: String| -> ToolError {
        Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &message,
            Some(CreateCoreErrorOptions {
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        ))
    };
    let parsed = zc_schema::zod3::parse(&bash_input_schema(), input)
        .map_err(|error| failed(error.to_string()))?;
    serde_json::from_value(parsed)
        .map_err(|error| failed(format!("Bash input is invalid: {error}")))
}

fn output_value(output: BashOutput) -> Result<Value, ToolError> {
    // `perf` is a non-enumerable property in the original: the JSON of the output leaves it out.
    let visible = BashOutput {
        perf: None,
        ..output
    };
    serde_json::to_value(visible).map_err(|error| {
        Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &format!("Bash output could not be serialized: {error}"),
            None,
        ))
    })
}

fn execute_bash_handler(
    input: &Value,
    context: &ToolExecutionContext,
    timeout_policy: &BashTimeoutPolicy,
) -> Result<Value, ToolError> {
    output_value(run_bash(input, context, timeout_policy)?)
}

/// `bashHandler`: the output with its `perf` (left out of the JSON by [`output_value`]).
fn run_bash(
    input: &Value,
    context: &ToolExecutionContext,
    timeout_policy: &BashTimeoutPolicy,
) -> Result<BashOutput, ToolError> {
    let parsed = parse_bash_input(input)?;
    let Some(execution_port) = context.execution_port.clone() else {
        return Err(configuration_error(
            context,
            "ExecutionPort is not configured for Bash tool",
        ));
    };

    if parsed
        .command
        .trim_matches(zc_json::number::is_js_whitespace)
        .is_empty()
    {
        return Ok(empty_bash_output(&parsed));
    }

    let request = create_execution_request(&parsed, context, timeout_policy)?;
    let progress_timing = Arc::new(Mutex::new(BashProgressTiming::default()));
    let run_options = create_execution_run_options(context, Some(progress_timing.clone()));
    // Idle-time background ownership stays with the runtime lifecycle; Bash reuses the normal
    // explicit and timeout background paths.
    let eligible_for_auto_background = is_bash_auto_background_eligible(&parsed);
    let background_lifecycle_port = context.bash_background_lifecycle.clone();

    if parsed.run_in_background == Some(true) && background_lifecycle_port.is_none() {
        return Err(configuration_error(
            context,
            "ExecutionPort does not support the Bash background lifecycle",
        ));
    }

    let run_result = match (
        &background_lifecycle_port,
        parsed.run_in_background == Some(true),
    ) {
        (Some(port), true) => port.run_bash_with_background_lifecycle(
            &request,
            BashBackgroundLifecycleMode::Explicit,
            &run_options,
            &context.cancel,
        ),
        (Some(port), false) if eligible_for_auto_background => port
            .run_bash_with_background_lifecycle(
                &request,
                BashBackgroundLifecycleMode::AutoOnTimeout,
                &run_options,
                &context.cancel,
            ),
        _ => execution_port
            .run(&request, &run_options, &context.cancel)
            .map(|result| BashBackgroundLifecycleResult::Foreground {
                result: Box::new(result),
            }),
    }
    .map_err(|error| {
        Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &error.to_string(),
            None,
        ))
    })?;

    let result = match run_result {
        BashBackgroundLifecycleResult::Backgrounded { task } => {
            return Ok(to_backgrounded_bash_output(&task, &parsed));
        }
        BashBackgroundLifecycleResult::Foreground { result } => result,
    };

    let cwd_decision = decide_bash_cwd_policy(BashCwdPolicyInput {
        resolved_cwd: result.resolved_cwd.as_deref(),
        status: result.status,
        exit_code: result.exit_code,
        workspace_root: &context.workspace_root,
        runtime_scope: context.runtime_scope,
    });
    if let Some(next) = &cwd_decision.next_working_directory {
        // A successful Bash call of the main agent keeps a directory inside the project; one
        // that leaves the project resets to the workspace and says so on stderr.
        if let Some(set_working_directory) = &context.set_working_directory {
            set_working_directory(next);
        }
    }
    let progress_timing = *progress_timing
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Ok(to_bash_output(
        &result,
        &parsed,
        &BashOutputOptions {
            progress_timing: Some(progress_timing),
            stderr_suffix: cwd_decision.stderr_suffix,
            now_ms: u64::try_from(SystemClock::new().wall_ms()).unwrap_or(0),
        },
    ))
}

fn empty_bash_output(input: &BashInput) -> BashOutput {
    attach_tool_execution_telemetry(
        BashOutput {
            stdout: String::new(),
            stderr: String::new(),
            interrupted: false,
            is_image: Some(false),
            no_output_expected: Some(false),
            status: Some(BashOutputStatus::Completed),
            dangerously_disable_sandbox: input.dangerously_disable_sandbox,
            ..blank_output()
        },
        create_empty_bash_performance_telemetry(input),
    )
}

fn to_backgrounded_bash_output(
    task: &BackgroundExecutionStartResult,
    input: &BashInput,
) -> BashOutput {
    attach_tool_execution_telemetry(
        BashOutput {
            stdout: String::new(),
            stderr: String::new(),
            interrupted: false,
            status: Some(BashOutputStatus::Backgrounded),
            background_task_id: Some(task.task_id.clone()),
            raw_output_path: task.output_path.clone(),
            persisted_output_path: task.output_path.clone(),
            stdout_persisted_output_path: task.stdout_persisted_output_path.clone(),
            stderr_persisted_output_path: task.stderr_persisted_output_path.clone(),
            dangerously_disable_sandbox: input.dangerously_disable_sandbox,
            ..blank_output()
        },
        create_bash_background_performance_telemetry(input),
    )
}

fn blank_output() -> BashOutput {
    BashOutput {
        stdout: String::new(),
        stderr: String::new(),
        status: None,
        exit_code: None,
        signal: None,
        timed_out: None,
        cancelled: None,
        stdout_truncated: None,
        stderr_truncated: None,
        stdout_bytes: None,
        stderr_bytes: None,
        raw_output_path: None,
        interrupted: false,
        is_image: None,
        background_task_id: None,
        backgrounded_by_user: None,
        assistant_auto_backgrounded: None,
        dangerously_disable_sandbox: None,
        return_code_interpretation: None,
        no_output_expected: None,
        structured_content: None,
        persisted_output_path: None,
        stdout_persisted_output_path: None,
        stderr_persisted_output_path: None,
        persisted_output_size: None,
        stdout_persisted_output_size: None,
        stderr_persisted_output_size: None,
        stale_read_file_state_hint: None,
        gh_rate_limit_hint: None,
        perf: None,
    }
}

fn create_execution_run_options(
    context: &ToolExecutionContext,
    progress_timing: Option<Arc<Mutex<BashProgressTiming>>>,
) -> ExecutionRunOptions {
    let context = context.clone();
    ExecutionRunOptions {
        on_event: Some(Arc::new(move |event: &ExecutionEvent| {
            let ExecutionEvent::Progress {
                elapsed_ms,
                stdout_bytes,
                stderr_bytes,
                ..
            } = event
            else {
                return;
            };
            if let Some(timing) = &progress_timing {
                let mut timing = timing
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if timing.first_output_ms.is_none() && stdout_bytes + stderr_bytes > 0 {
                    timing.first_output_ms = Some((*elapsed_ms).max(0));
                }
            }
            emit_progress_event(event, &context);
        })),
        context: None,
    }
}

fn emit_progress_event(event: &ExecutionEvent, context: &ToolExecutionContext) {
    let Some(emit_event) = &context.emit_event else {
        return;
    };
    let ExecutionEvent::Progress {
        elapsed_ms,
        pid,
        stdout_bytes,
        stderr_bytes,
        output_preview,
        stdout_tail,
        stderr_tail,
        timestamp,
    } = event
    else {
        return;
    };
    let mut payload = Map::new();
    payload.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.clone()),
    );
    payload.insert("toolName".to_string(), Value::from("Bash"));
    payload.insert("elapsedMs".to_string(), Value::from(*elapsed_ms));
    if let Some(pid) = pid {
        payload.insert("pid".to_string(), Value::from(*pid));
    }
    payload.insert("stdoutBytes".to_string(), Value::from(*stdout_bytes));
    payload.insert("stderrBytes".to_string(), Value::from(*stderr_bytes));
    payload.insert(
        "outputBytes".to_string(),
        Value::from(stdout_bytes + stderr_bytes),
    );
    if let Some(preview) = output_preview
        && let Ok(preview) = serde_json::to_value(preview)
    {
        payload.insert("outputPreview".to_string(), preview);
    }
    if let Some(tail) = stdout_tail {
        payload.insert("stdoutTail".to_string(), Value::from(tail.clone()));
    }
    if let Some(tail) = stderr_tail {
        payload.insert("stderrTail".to_string(), Value::from(tail.clone()));
    }
    emit_event(SessionEvent {
        id: zc_libs::ids::uuid_v4(),
        session_id: context.session_id.clone(),
        turn_id: context.turn_id.clone(),
        type_: SessionEventType::ToolCallProgress,
        timestamp: *timestamp,
        trace_id: context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    });
}

fn create_bash_session_env(context: &ToolExecutionContext) -> Map<String, Value> {
    // The workspace root is the session's starting directory; it does not follow `cd`.
    let mut env = Map::new();
    for (key, value) in [
        ("CLAUDE_CODE_SESSION_ID", &context.session_id),
        ("CLAUDE_PROJECT_DIR", &context.workspace_root),
        ("CLAUDE_SESSION_ID", &context.session_id),
        ("ZCODE_PROJECT_DIR", &context.workspace_root),
        ("ZCODE_SESSION_ID", &context.session_id),
    ] {
        env.insert(key.to_string(), Value::from(value.clone()));
    }
    env
}

fn create_execution_request(
    input: &BashInput,
    context: &ToolExecutionContext,
    timeout_policy: &BashTimeoutPolicy,
) -> Result<ExecutionRequest, ToolError> {
    let run_in_background = input.run_in_background == Some(true);
    let cwd = resolve_tool_working_directory(
        None,
        &context.working_directory,
        &context.workspace_root,
        ToolPathOperation::Execute,
    )?;
    let mut attributes = Map::new();
    attributes.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.clone()),
    );
    attributes.insert("toolName".to_string(), Value::from("Bash"));
    let mut trace = TraceContext::new(context.trace_id.clone());
    trace.span_id = context.span_id.clone();
    trace.parent_span_id = context.parent_span_id.clone();
    trace.session_id = Some(context.session_id.clone());
    trace.turn_id = context.turn_id.clone();
    trace.attributes = Some(attributes);
    let timeout_ms = resolve_bash_timeout_ms(input.timeout, timeout_policy);
    Ok(ExecutionRequest {
        command: ExecutionCommand::Shell {
            command: input.command.clone(),
            shell: None,
            shell_profile: Some(ExecutionShellProfile::PosixBash),
            shell_override: context.bash_shell_selection.clone(),
        },
        cwd: Some(cwd),
        bash_prelude: None,
        // The session context variables match the plugin environment of hooks: plugin scripts
        // read the session id in their own process to tell sessions apart.
        env: Some(ExecutionEnvOverlay {
            base: None,
            set: Some(create_bash_session_env(context)),
            unset: None,
        }),
        capture_cwd_after_success: (!run_in_background).then_some(true),
        stdin: None,
        timeout_ms: Some(timeout_ms as i64),
        output_limit: Some(ExecutionOutputLimit {
            max_inline_bytes: Some(MAX_INLINE_OUTPUT_BYTES),
            max_buffer_bytes: Some(MAX_INLINE_OUTPUT_BYTES),
            persist_output: Some(if run_in_background {
                ExecutionPersistOutput::Always
            } else {
                ExecutionPersistOutput::OnTruncate
            }),
            max_persisted_bytes: Some(MAX_RUNTIME_PERSISTED_OUTPUT_BYTES),
            max_artifact_bytes: None,
            kill_process_on_persisted_limit: None,
        }),
        sandbox: Some(ExecutionSandboxPolicy {
            enabled: input.dangerously_disable_sandbox != Some(true),
            profile: None,
            dangerously_disable_sandbox: input.dangerously_disable_sandbox,
            metadata: None,
        }),
        trace: Some(trace),
    })
}

/// The options of [`create_bash_tool_entry`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CreateBashToolEntryOptions {
    /// The timeout policy (default two minutes, at most ten).
    pub bash_timeout_policy: Option<BashTimeoutPolicy>,
    /// The embedded search tools are offered, so the description does not discourage `find`
    /// and `grep`.
    pub embedded_search_enabled: Option<bool>,
}

/// The Bash entry with the default policy and the description without embedded search
/// (`bashToolEntry`).
pub fn bash_tool_entry() -> ToolEntry {
    let policy = DEFAULT_BASH_TIMEOUT_POLICY;
    let mut entry = create_bash_tool_entry(CreateBashToolEntryOptions::default());
    entry.declaration.input_schema = bash_input_json_schema();
    entry.metadata.description = Some(get_bash_prompt(&policy));
    entry
}

/// The Bash entry for a timeout policy and an embedded-search setting.
pub fn create_bash_tool_entry(options: CreateBashToolEntryOptions) -> ToolEntry {
    let timeout_policy = options
        .bash_timeout_policy
        .unwrap_or(DEFAULT_BASH_TIMEOUT_POLICY);
    let default_ms = timeout_policy.default_timeout_ms as i64;
    let max_ms = timeout_policy.max_timeout_ms as i64;
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Execute platform shell commands through the execution adapter"
                .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: create_bash_input_json_schema(&timeout_policy),
            output_schema: bash_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "bash".to_string(),
                reason: "Bash can run subprocesses and may affect workspace, git, network, or system state".to_string(),
                risk_level: RiskLevel::High,
                side_effect_scope: ToolSideEffectScope::System,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::Command],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::Command]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_INLINE_OUTPUT_BYTES,
                max_model_bytes: 30_000,
                strategy: ToolResultBudgetStrategy::Artifact,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(30_000),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Tail),
                }),
                artifact: Some(ToolResultBudgetArtifact {
                    enabled: true,
                    retention: Some(ToolResultArtifactRetention::Session),
                }),
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms,
                    max_ms: Some(max_ms),
                    allow_call_override: true,
                    cleanup_grace_ms: Some(6_000),
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::BestEffort,
                user_visible_message: "Bash was cancelled and the child process was asked to stop"
                    .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: true,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: None,
            always_load: None,
            search_hint: None,
            name: "Bash".to_string(),
            description: Some(create_bash_provider_description(
                BashProviderDescriptionInput {
                    default_timeout_ms: timeout_policy.default_timeout_ms,
                    embedded_search_enabled: options.embedded_search_enabled == Some(true),
                    max_timeout_ms: timeout_policy.max_timeout_ms,
                },
            )),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: false,
            requires_user_interaction: None,
            timeout_ms: Some(default_ms),
            max_output_bytes: Some(10_000_000),
            side_effect_scope: ToolSideEffectScope::System,
            risk_level: RiskLevel::High,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: create_bash_handler(timeout_policy),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_bash_model_content)),
        resolve_timeout_budget_ms: Some(create_bash_timeout_budget_resolver(timeout_policy)),
        runtime_input_schema: Some(bash_input_schema()),
        runtime_output_schema: Some(bash_output_schema()),
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        // `bashToolEntry` sets both resolvers (bash.ts lines 509 and 510).
        resolve_permission_capability: Some(Arc::new(resolve_bash_permission_capability)),
        resolve_permission_rule_policy: Some(Arc::new(|input, context| {
            super::bash_command_permission_policy::resolve_bash_permission_rule_policy(
                input, context,
            )
            .map(|policy| Arc::new(policy) as Arc<dyn crate::tool::types::ToolPermissionRulePolicy>)
        })),
        prepare_approval: None,
    }
}

type TimeoutBudgetResolver =
    Arc<dyn Fn(&Value, Option<&ToolExecutionModelContext>) -> Option<i64> + Send + Sync>;

fn create_bash_timeout_budget_resolver(timeout_policy: BashTimeoutPolicy) -> TimeoutBudgetResolver {
    Arc::new(move |input, _context| {
        // The old watchdog read the raw timeout (0 became 1 ms, numeric strings bypassed the
        // policy); the budget shares `timeout || default` capped at the maximum with the handler.
        let timeout = zc_schema::zod3::parse(&bash_input_schema(), input)
            .ok()
            .and_then(|parsed| serde_json::from_value::<BashInput>(parsed).ok())
            .and_then(|parsed| parsed.timeout);
        Some(resolve_bash_timeout_ms(timeout, &timeout_policy) as i64)
    })
}

fn create_bash_input_json_schema(timeout_policy: &BashTimeoutPolicy) -> Map<String, Value> {
    let mut schema = bash_input_json_schema();
    if let Some(Value::Object(properties)) = schema.get_mut("properties")
        && let Some(Value::Object(timeout)) = properties.get_mut("timeout")
    {
        timeout.insert(
            "description".to_string(),
            Value::from(format!(
                "Optional timeout in milliseconds (max {})",
                zc_json::number::to_js_string(timeout_policy.max_timeout_ms)
            )),
        );
    }
    schema
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::interfaces::execution_port::{
        ExecutionPort, ExecutionResult, ExecutionStatus, ExecutionStreamResult,
    };
    use zc_contracts::interfaces::session_port::PortError;
    use zc_rt::CancelToken;

    use super::*;

    /// A port that records the request and answers with a fixed result.
    struct FixedPort {
        seen: Mutex<Option<ExecutionRequest>>,
        result: ExecutionResult,
    }

    impl ExecutionPort for FixedPort {
        fn run(
            &self,
            request: &ExecutionRequest,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            *self.seen.lock().unwrap() = Some(request.clone());
            Ok(self.result.clone())
        }
    }

    fn stream(text: &str) -> ExecutionStreamResult {
        ExecutionStreamResult {
            text: text.to_string(),
            bytes: text.len() as i64,
            truncated: false,
            artifact_path: None,
            artifact_bytes: None,
            artifact_truncated: None,
        }
    }

    fn port(resolved_cwd: Option<&str>) -> Arc<FixedPort> {
        Arc::new(FixedPort {
            seen: Mutex::new(None),
            result: ExecutionResult {
                status: ExecutionStatus::Completed,
                exit_code: Some(0),
                signal: None,
                stdout: stream("hi\n"),
                stderr: stream(""),
                duration_ms: 3,
                timed_out: false,
                cancelled: false,
                started_at: 0,
                completed_at: 3,
                pid: Some(9),
                error: None,
                resolved_cwd: resolved_cwd.map(str::to_string),
            },
        })
    }

    fn context(port: Option<Arc<FixedPort>>) -> ToolExecutionContext {
        let mut context =
            ToolExecutionContext::new("call_1", "sess_1", "/w/sub", "/w", CancelToken::new());
        context.trace_id = "trace".to_string();
        if let Some(port) = port {
            context.execution_port = Some(port);
        }
        context
    }

    #[test]
    fn the_request_carries_the_original_fields() {
        let port = port(None);
        let output = bash_handler(
            &json!({ "command": "echo hi", "timeout": "5000" }),
            &context(Some(port.clone())),
        )
        .unwrap();
        assert_eq!(output["stdout"], "hi\n");
        assert!(output.get("perf").is_none());
        let request = port.seen.lock().unwrap().clone().unwrap();
        assert_eq!(request.cwd.as_deref(), Some("/w/sub"));
        assert_eq!(request.timeout_ms, Some(5000));
        assert_eq!(request.capture_cwd_after_success, Some(true));
        assert_eq!(
            serde_json::to_value(&request.command).unwrap(),
            json!({ "mode": "shell", "command": "echo hi", "shellProfile": "posix-bash" })
        );
        assert_eq!(
            serde_json::to_value(request.env.as_ref().unwrap()).unwrap(),
            json!({ "set": {
                "CLAUDE_CODE_SESSION_ID": "sess_1", "CLAUDE_PROJECT_DIR": "/w",
                "CLAUDE_SESSION_ID": "sess_1", "ZCODE_PROJECT_DIR": "/w", "ZCODE_SESSION_ID": "sess_1"
            } })
        );
        assert_eq!(
            serde_json::to_value(request.output_limit.as_ref().unwrap()).unwrap(),
            json!({ "maxInlineBytes": 30000, "maxBufferBytes": 30000,
                "persistOutput": "on_truncate", "maxPersistedBytes": 5368709120_i64 })
        );
        assert_eq!(
            serde_json::to_value(request.trace.as_ref().unwrap()).unwrap(),
            json!({ "traceId": "trace", "sessionId": "sess_1",
                "attributes": { "toolCallId": "call_1", "toolName": "Bash" } })
        );
    }

    #[test]
    fn missing_port_blank_command_and_background_without_lifecycle() {
        let error = bash_handler(&json!({ "command": "ls" }), &context(None)).unwrap_err();
        assert_eq!(
            error.message,
            "ExecutionPort is not configured for Bash tool"
        );
        let blank = bash_handler(&json!({ "command": "  " }), &context(Some(port(None)))).unwrap();
        assert_eq!(
            blank,
            json!({ "stdout": "", "stderr": "", "status": "completed", "interrupted": false,
                "isImage": false, "noOutputExpected": false })
        );
        let error = bash_handler(
            &json!({ "command": "sleep 1", "run_in_background": true }),
            &context(Some(port(None))),
        )
        .unwrap_err();
        assert_eq!(
            error.message,
            "ExecutionPort does not support the Bash background lifecycle"
        );
    }

    #[test]
    fn a_cd_inside_the_workspace_moves_the_working_directory() {
        let moved = Arc::new(Mutex::new(None::<String>));
        let mut context = context(Some(port(Some("/w/sub/deeper"))));
        let sink = moved.clone();
        context.set_working_directory = Some(Arc::new(move |dir: &str| {
            *sink.lock().unwrap() = Some(dir.to_string());
        }));
        bash_handler(&json!({ "command": "cd deeper" }), &context).unwrap();
        assert_eq!(moved.lock().unwrap().as_deref(), Some("/w/sub/deeper"));

        let mut outside = self::context(Some(port(Some("/elsewhere"))));
        let sink = moved.clone();
        outside.set_working_directory = Some(Arc::new(move |dir: &str| {
            *sink.lock().unwrap() = Some(dir.to_string());
        }));
        let output = bash_handler(&json!({ "command": "cd /elsewhere" }), &outside).unwrap();
        assert_eq!(moved.lock().unwrap().as_deref(), Some("/w"));
        assert_eq!(output["stderr"], "Shell cwd was reset to /w");
    }

    #[test]
    fn the_entry_matches_the_original() {
        let entry = create_bash_tool_entry(CreateBashToolEntryOptions {
            bash_timeout_policy: Some(BashTimeoutPolicy {
                default_timeout_ms: 1_000.0,
                max_timeout_ms: 9_000.0,
            }),
            embedded_search_enabled: Some(true),
        });
        assert_eq!(
            entry.declaration.input_schema["properties"]["timeout"]["description"],
            "Optional timeout in milliseconds (max 9000)"
        );
        let budget = entry.resolve_timeout_budget_ms.as_ref().unwrap();
        assert_eq!(
            budget(&json!({ "command": "x", "timeout": 0 }), None),
            Some(1_000)
        );
        assert_eq!(
            budget(&json!({ "command": "x", "timeout": "99999" }), None),
            Some(9_000)
        );
        assert_eq!(
            serde_json::to_value(entry.declaration.timeout).unwrap(),
            json!({ "defaultMs": 1000, "maxMs": 9000, "allowCallOverride": true, "cleanupGraceMs": 6000 })
        );
        let default = bash_tool_entry();
        assert_eq!(
            default.metadata.description,
            Some(get_bash_prompt(&DEFAULT_BASH_TIMEOUT_POLICY))
        );
        assert!(prepare_bash_permission_matcher(&json!({ "command": 1 })).is_none());
    }

    #[test]
    fn guarded_mode_asks_for_dangerous_commands() {
        // Original (lanes/t2/guarded_probe.ts `capability` rows, lanes/t2/capability_probe.ts):
        // guarded `rm -rf x` carries safety.bash.remove-critical-path, `git push -f`
        // safety.bash.git-push-force; build mode and a missing mode carry no rule; a legacy
        // shell carries nothing.
        let mode = |mode: Option<CollaborationMode>| ToolRuntimePermissionCapabilityContext {
            mode,
            ..ToolRuntimePermissionCapabilityContext::default()
        };
        let rule = |command: &str, context: &ToolRuntimePermissionCapabilityContext| {
            resolve_bash_permission_capability(&json!({ "command": command }), Some(context))
                .and_then(|capability| capability.user_approval_rule)
        };
        let guarded = mode(Some(CollaborationMode::Guarded));
        assert_eq!(
            rule("rm -rf x", &guarded).as_deref(),
            Some("safety.bash.remove-critical-path")
        );
        assert_eq!(
            rule("git push -f", &guarded).as_deref(),
            Some("safety.bash.git-push-force")
        );
        assert_eq!(
            rule("rm -rf x", &mode(Some(CollaborationMode::Build))),
            None
        );
        assert_eq!(rule("ls -la", &guarded), None);
        assert_eq!(rule("rm x", &guarded), None);
        assert!(
            resolve_bash_permission_capability(&json!({ "command": "rm -rf x" }), None).is_none()
        );
        assert!(resolve_bash_permission_capability(&json!({}), Some(&guarded)).is_none());
        // Command lines the parser reads: the original's rules (capability_probe.ts).
        for (command, expected) in [
            ("rm -rf \"x\"", "safety.bash.remove-critical-path"),
            ("cd x && rm -rf y", "safety.bash.remove-critical-path"),
            ("x=1 rm -rf y", "safety.bash.remove-critical-path"),
            ("r''m -rf x", "safety.bash.remove-critical-path"),
            ("ls; rm -rf y", "safety.bash.remove-critical-path"),
            ("git push origin '+main'", "safety.bash.git-push-force"),
            ("/sbin/mkfs.ext4 \"/dev/x\"", "safety.bash.system-storage"),
        ] {
            assert_eq!(
                rule(command, &guarded).as_deref(),
                Some(expected),
                "{command}"
            );
        }
        // No rule in the original and here (capability_probe.ts, guarded: none or readOnly,
        // never a rule): harmless lines, a dynamic word, a subshell the matcher does not
        // support, lines the parser rejects (a parse error; an early stop, which the original
        // even judges read-only).
        for command in [
            "ls | wc -l",
            "cat \"a b\"",
            "echo $HOME",
            "git log --oneline | head",
            "(rm -rf x)",
            "echo 'unterminated",
            "rm -rf 'unterminated",
            "ls; valueOf; rm -rf build",
        ] {
            assert_eq!(rule(command, &guarded), None, "{command}");
        }
        // Read-only lines carry the read-only capability in every mode (capability_probe.ts).
        let build = mode(Some(CollaborationMode::Build));
        let read_only = |command: &str, context: &ToolRuntimePermissionCapabilityContext| {
            resolve_bash_permission_capability(&json!({ "command": command }), Some(context))
                .is_some_and(|capability| {
                    capability.read_only == Some(true)
                        && capability.needs_approval == Some(false)
                        && capability.user_approval_rule.is_none()
                })
        };
        for command in [
            "ls -la",
            "ls | wc -l",
            "cat \"a b\"",
            "cat f | grep x",
            "git log --oneline | head",
        ] {
            assert!(read_only(command, &build), "{command}");
            assert!(read_only(command, &guarded), "{command}");
        }
        for command in [
            "rm x",
            "ls; rm -rf y",
            "echo $HOME",
            "ls; valueOf; rm -rf build",
        ] {
            assert!(!read_only(command, &build), "{command}");
        }
        assert!(is_bash_input_read_only(&json!({ "command": "ls -la" })));
        assert!(!is_bash_input_concurrency_safe(
            &json!({ "command": "rm x" })
        ));
        assert!(check_bash_input_permissions(&json!({ "command": "pwd" })));
        let legacy = ToolRuntimePermissionCapabilityContext {
            mode: Some(CollaborationMode::Guarded),
            bash_shell_selection: Some(serde_json::from_value(json!({
                "dialect": "legacy-shell", "source": "legacy-fallback", "display": { "name": "system shell" }
            })).unwrap()),
            ..ToolRuntimePermissionCapabilityContext::default()
        };
        assert_eq!(rule("rm -rf x", &legacy), None);
        assert_eq!(rule("rm -rf \"x\"", &legacy), None);
    }

    /// Counts the broker's requests and answers each with `allow`.
    struct CountingBroker(Arc<Mutex<usize>>);

    impl zc_contracts::interfaces::permission_port::PermissionBrokerPort for CountingBroker {
        fn request_permission(
            &self,
            _request: &zc_contracts::interfaces::permission_port::PermissionBrokerRequest,
            _options: &zc_contracts::interfaces::permission_port::PermissionBrokerRequestOptions,
        ) -> Result<zc_contracts::interfaces::permission_port::PermissionBrokerResult, PortError>
        {
            *self.0.lock().unwrap() += 1;
            Ok(serde_json::from_value(json!({"decision": "allow"})).unwrap())
        }
    }

    /// R-T18-6: the entry carries both resolvers of `bashToolEntry`. Expected rows printed by
    /// the original (lanes/t5/bash_permission_probe.ts, the assembled app with a scripted model
    /// calling Bash once): the number of permission requests per mode and command.
    #[test]
    fn bash_entry_asks_as_the_original_per_mode_and_command() {
        use crate::hooks::types::HookRunResult;
        use crate::tool::executor::permission_flow::{
            ResolveToolPermissionInput, resolve_tool_permission,
        };
        use crate::tool::executor::permission_rules_persistence::tests::{bare_deps, probe_trace};
        // A real directory as in the probe (`lanes/t5/scratch/bash-*/project`): the git safety
        // check of a read-only `git` command reads the working directory. It lives under the
        // build's target directory (`./x` sets CARGO_TARGET_DIR to target/<lane>; without it,
        // the workspace's target/), never in the source tree.
        let target = option_env!("CARGO_TARGET_DIR")
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}/../../target", env!("CARGO_MANIFEST_DIR")));
        let dir = format!("{target}/zc-core-test-scratch/bash-permission/project");
        std::fs::create_dir_all(&dir).unwrap();
        let dir: &'static str = Box::leak(dir.into_boxed_str());
        let entry = bash_tool_entry();
        assert!(entry.resolve_permission_capability.is_some());
        assert!(entry.resolve_permission_rule_policy.is_some());
        let mut rows = Vec::new();
        for (name, mode) in [
            ("build", CollaborationMode::Build),
            ("edit", CollaborationMode::Edit),
            ("guarded", CollaborationMode::Guarded),
        ] {
            for command in [
                "echo hi",
                "ls",
                "cat notes.txt",
                "rm -f x.txt",
                "git status",
            ] {
                let asked = Arc::new(Mutex::new(0usize));
                let mut deps = bare_deps();
                deps.get_working_directory = Arc::new(move || dir.to_string());
                deps.get_workspace_root = Arc::new(move || dir.to_string());
                deps.permission_broker = Arc::new(CountingBroker(asked.clone()));
                let call = crate::tool::types::ExecutableToolCall {
                    model_call_wrapper: None,
                    id: "call_b".to_string(),
                    name: "Bash".to_string(),
                    input: json!({"command": command, "description": "Run it"}),
                };
                let signal = CancelToken::new();
                let _ = resolve_tool_permission(ResolveToolPermissionInput {
                    deps: &deps,
                    tool_call: &call,
                    entry: &entry,
                    execution_input: call.input.clone(),
                    pre_tool_hook_result: &HookRunResult::default(),
                    mode,
                    trace_context: &probe_trace(),
                    signal: Some(&signal),
                    telemetry: None,
                    prepared_context: None,
                });
                let asked = *asked.lock().unwrap();
                rows.push(format!("mode {name} command {command:?} asked {asked}"));
            }
        }
        assert_eq!(
            rows,
            [
                r#"mode build command "echo hi" asked 0"#,
                r#"mode build command "ls" asked 0"#,
                r#"mode build command "cat notes.txt" asked 0"#,
                r#"mode build command "rm -f x.txt" asked 1"#,
                r#"mode build command "git status" asked 0"#,
                r#"mode edit command "echo hi" asked 0"#,
                r#"mode edit command "ls" asked 0"#,
                r#"mode edit command "cat notes.txt" asked 0"#,
                r#"mode edit command "rm -f x.txt" asked 1"#,
                r#"mode edit command "git status" asked 0"#,
                r#"mode guarded command "echo hi" asked 0"#,
                r#"mode guarded command "ls" asked 0"#,
                r#"mode guarded command "cat notes.txt" asked 0"#,
                r#"mode guarded command "rm -f x.txt" asked 0"#,
                r#"mode guarded command "git status" asked 0"#,
            ]
        );
    }
}
