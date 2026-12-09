//! Port of `apps/zcode-cli/packages/core/src/hooks/configured-runner.ts` (191 lines): the hook
//! runner of the configuration. It registers the enabled configured hooks and the workspace
//! hooks of the admitted snapshot (each behind its dispatch admission), the workspace hooks of
//! an event placed before its first non-user hook.
//!
//! Differences: the runner is returned as `Arc<dyn HookRunner>` (the runtime shares it with the
//! tool executor). `Object.entries(config.events)` walks the events in the contracts struct's
//! field order; the original walks the configuration's key order, which only orders hooks of
//! different events against each other, and a run filters by event. The inline input of
//! `createHookRegistration` is [`CreateHookRegistrationInput`] (Rust only). The snapshot's
//! shared event and shell types become the contracts ones ([`hook_event_name`]). The
//! workspace admission gate (`admission.evaluateDispatch`) reports a failure as an `Err`, not
//! a throw: the registration's admission closes on it through the same warning and decision
//! as the runner's `catch` (`runner_helpers::hook_admission_failed_closed`).

use std::sync::Arc;

use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
use zc_contracts::hooks::{
    HookCommandConfig, HookConfig, HookConfigSource, HookConfigSourceKind, HookEventName,
    HookInput, HookMatcherConfig, HookProcessConfig, HookShell, HookSourceKind,
};
use zc_shared::workspace_hook_config::{
    WorkspaceHookCommandShell, WorkspaceHookEventName, resolve_workspace_hook_max_output_bytes,
};
use zc_shared::workspace_hook_digest::{
    CanonicalWorkspaceHookEntryData, CanonicalWorkspaceHookType,
};

use super::configured_runner_callback::{ConfiguredHookExecution, create_configured_hook_callback};
use super::configured_runner_input::{expand_plugin_variables, resolve_hook_timeout_ms};
use super::display_metadata::create_hook_execution_descriptor;
use super::runner::InMemoryHookRunner;
use super::runner_helpers::hook_admission_failed_closed;
use super::types::{
    ConfiguredHookRunnerOptions, HookAdmission, HookRegistration, HookRegistrationDescriptor,
    HookRunAdmissionDecision, HookRunner, HookRunnerOptions,
};
use super::workspace_hook_runtime_admission::{
    WorkspaceHookDispatchDecision, WorkspaceHookDispatchInput,
};

/// The events of `HooksRuntimeConfig.events`, in the contracts struct's field order.
const CONFIG_EVENTS: [HookEventName; 7] = [
    HookEventName::SessionStart,
    HookEventName::UserPromptSubmit,
    HookEventName::PreToolUse,
    HookEventName::PermissionRequest,
    HookEventName::PostToolUse,
    HookEventName::PostToolUseFailure,
    HookEventName::Stop,
];

/// `createConfiguredHookRunner(options)`.
pub fn create_configured_hook_runner(
    options: &ConfiguredHookRunnerOptions,
) -> Option<Arc<dyn HookRunner>> {
    let configured_hooks = if options.config.enabled {
        create_configured_hook_registrations(options)
    } else {
        Vec::new()
    };
    let workspace_hooks = create_workspace_hook_registrations(options);
    let hooks = insert_workspace_hooks(configured_hooks, workspace_hooks);
    if hooks.is_empty() {
        return None;
    }
    Some(Arc::new(InMemoryHookRunner::new(Some(HookRunnerOptions {
        default_timeout_ms: Some(options.config.timeout_ms),
        emit_event: options.emit_event.clone(),
        hooks: Some(hooks),
        logger: options.logger.clone(),
    }))))
}

fn create_configured_hook_registrations(
    options: &ConfiguredHookRunnerOptions,
) -> Vec<HookRegistration> {
    let mut registrations = Vec::new();

    for event in CONFIG_EVENTS {
        let matcher_configs = options.config.events.get(event).unwrap_or(&[]);
        for (matcher_index, matcher_config) in matcher_configs.iter().enumerate() {
            registrations.extend(create_hook_registrations_for_matcher(
                options,
                event,
                matcher_config,
                matcher_index,
            ));
        }
    }

    registrations
}

fn create_hook_registrations_for_matcher(
    options: &ConfiguredHookRunnerOptions,
    event: HookEventName,
    matcher_config: &HookMatcherConfig,
    matcher_index: usize,
) -> Vec<HookRegistration> {
    matcher_config
        .hooks
        .iter()
        .enumerate()
        .flat_map(|(hook_index, hook)| {
            if hook_enabled(hook) == Some(false) {
                return Vec::new();
            }
            let plugin_id = hook_plugin_id(hook);
            vec![create_hook_registration(CreateHookRegistrationInput {
                admission: None,
                event,
                hook: hook.clone(),
                hook_index,
                matcher: matcher_config.matcher.clone(),
                matcher_index,
                max_output_bytes: resolve_workspace_hook_max_output_bytes(
                    options.config.max_output_bytes as f64,
                ),
                options,
                source: match &plugin_id {
                    Some(plugin_id) => format!(
                        "plugin.{plugin_id}.{}.{matcher_index}.{hook_index}",
                        event.as_str()
                    ),
                    None => format!("config.{}.{matcher_index}.{hook_index}", event.as_str()),
                },
                source_kind: if plugin_id.is_some() {
                    HookSourceKind::Plugin
                } else {
                    hook_source_kind(hook)
                },
                timeout_ms: resolve_hook_timeout_ms(hook, options.config.timeout_ms as f64),
            })]
        })
        .collect()
}

fn create_workspace_hook_registrations(
    options: &ConfiguredHookRunnerOptions,
) -> Vec<HookRegistration> {
    let (Some(admission), Some(snapshot)) = (
        &options.workspace_hook_admission,
        &options.workspace_hook_snapshot,
    ) else {
        return Vec::new();
    };
    snapshot
        .hooks
        .iter()
        .flat_map(|entry| {
            let hook = workspace_entry_to_hook_config(snapshot, entry);
            let source = format!("project.{}", entry.review_item_id);
            let gate: HookAdmission = {
                let admission = Arc::clone(admission);
                let dispatch = WorkspaceHookDispatchInput {
                    bundle_digest: None,
                    hook_declaration_digest: entry.hook_declaration_digest.clone(),
                    review_item_id: entry.review_item_id.clone(),
                };
                let logger = options.logger.clone();
                let source = source.clone();
                Arc::new(
                    move |input: &HookInput| match admission.evaluate_dispatch(&dispatch) {
                        Ok(decision) => admission_decision(decision),
                        Err(error) => hook_admission_failed_closed(
                            Some(&source),
                            input,
                            logger.as_deref(),
                            error.to_string(),
                        ),
                    },
                )
            };
            vec![create_hook_registration(CreateHookRegistrationInput {
                admission: Some(gate),
                event: hook_event_name(entry.event),
                hook,
                hook_index: usize::try_from(entry.hook_index).unwrap_or(usize::MAX),
                matcher: entry.matcher.clone(),
                matcher_index: usize::try_from(entry.matcher_index).unwrap_or(usize::MAX),
                max_output_bytes: entry.resolved_max_output_bytes,
                options,
                source,
                source_kind: HookSourceKind::Project,
                timeout_ms: entry.resolved_timeout_ms,
            })]
        })
        .collect()
}

/// The structural `WorkspaceHookDispatchDecision` as the registration's admission decision.
fn admission_decision(decision: WorkspaceHookDispatchDecision) -> HookRunAdmissionDecision {
    match decision {
        WorkspaceHookDispatchDecision::Allowed => HookRunAdmissionDecision {
            allowed: true,
            reason_code: None,
            skip_lifecycle: None,
        },
        WorkspaceHookDispatchDecision::Denied {
            reason_code,
            skip_lifecycle,
        } => HookRunAdmissionDecision {
            allowed: false,
            reason_code: Some(reason_code.as_str().to_string()),
            skip_lifecycle,
        },
    }
}

fn workspace_entry_to_hook_config(
    snapshot: &WorkspaceHookBundleSnapshot,
    entry: &CanonicalWorkspaceHookEntryData,
) -> HookConfig {
    let source_path = usize::try_from(entry.source_file_index)
        .ok()
        .and_then(|index| snapshot.source_files.get(index))
        .map(|source_file| source_file.canonical_path.clone())
        .filter(|source_path| !source_path.is_empty());
    let source = HookConfigSource {
        kind: HookConfigSourceKind::Project,
        path: source_path,
    };
    let status_message = entry
        .status_message
        .clone()
        .filter(|status_message| !status_message.is_empty());
    match entry.type_ {
        CanonicalWorkspaceHookType::Command => HookConfig::Command(HookCommandConfig {
            async_: entry.async_,
            command: entry.command.clone(),
            enabled: None,
            plugin: None,
            shell: entry.shell.as_ref().map(|shell| match shell {
                WorkspaceHookCommandShell::Default(_) => HookShell::Default,
                WorkspaceHookCommandShell::Path(path) => HookShell::Path(path.clone()),
            }),
            source: Some(source),
            status_message,
            timeout: None,
            timeout_ms: Some(entry.resolved_timeout_ms),
        }),
        CanonicalWorkspaceHookType::Process => HookConfig::Process(HookProcessConfig {
            args: entry.args.clone(),
            command: entry.command.clone(),
            enabled: None,
            plugin: None,
            source: Some(source),
            status_message,
            timeout_ms: Some(entry.resolved_timeout_ms),
        }),
    }
}

/// The inline input of `createHookRegistration`.
struct CreateHookRegistrationInput<'a> {
    admission: Option<HookAdmission>,
    event: HookEventName,
    hook: HookConfig,
    hook_index: usize,
    matcher: Option<String>,
    matcher_index: usize,
    max_output_bytes: i64,
    options: &'a ConfiguredHookRunnerOptions,
    source: String,
    source_kind: HookSourceKind,
    timeout_ms: i64,
}

fn create_hook_registration(input: CreateHookRegistrationInput<'_>) -> HookRegistration {
    let descriptor = {
        let hook = input.hook.clone();
        let timeout_ms = input.timeout_ms;
        let get_working_directory = Arc::clone(&input.options.get_working_directory);
        HookRegistrationDescriptor::Function(Arc::new(move |hook_input: &HookInput| {
            let expand = |value: &str| -> String {
                // Display metadata must never introduce a new execution failure.
                expand_plugin_variables(
                    value,
                    hook_plugin(&hook),
                    hook_input,
                    &get_working_directory(),
                )
                .unwrap_or_else(|_| value.to_string())
            };
            create_hook_execution_descriptor(&hook, timeout_ms, Some(&expand))
        }))
    };
    HookRegistration {
        admission: input.admission,
        async_: Some(matches!(
            &input.hook,
            HookConfig::Command(command) if command.async_ == Some(true)
        )),
        callback: create_configured_hook_callback(
            input.options,
            input.event,
            &input.hook,
            input.matcher_index,
            input.hook_index,
            ConfiguredHookExecution {
                max_output_bytes: input.max_output_bytes,
                timeout_ms: input.timeout_ms,
            },
        ),
        descriptor: Some(descriptor),
        event: input.event,
        matcher: input.matcher,
        source: Some(input.source),
        source_kind: Some(input.source_kind),
        timeout_ms: Some(input.timeout_ms),
    }
}

fn insert_workspace_hooks(
    configured: Vec<HookRegistration>,
    workspace: Vec<HookRegistration>,
) -> Vec<HookRegistration> {
    let mut result = configured;
    let mut events: Vec<HookEventName> = Vec::new();
    for registration in &workspace {
        if !events.contains(&registration.event) {
            events.push(registration.event);
        }
    }
    for event in events {
        let event_workspace: Vec<HookRegistration> = workspace
            .iter()
            .filter(|registration| registration.event == event)
            .cloned()
            .collect();
        let first_non_user_index = result.iter().position(|registration| {
            registration.event == event && registration.source_kind != Some(HookSourceKind::User)
        });
        match first_non_user_index {
            None => result.extend(event_workspace),
            Some(index) => {
                result.splice(index..index, event_workspace);
            }
        }
    }
    result
}

/// The snapshot's event as the contracts event (the same seven names).
fn hook_event_name(event: WorkspaceHookEventName) -> HookEventName {
    match event {
        WorkspaceHookEventName::SessionStart => HookEventName::SessionStart,
        WorkspaceHookEventName::UserPromptSubmit => HookEventName::UserPromptSubmit,
        WorkspaceHookEventName::PreToolUse => HookEventName::PreToolUse,
        WorkspaceHookEventName::PermissionRequest => HookEventName::PermissionRequest,
        WorkspaceHookEventName::PostToolUse => HookEventName::PostToolUse,
        WorkspaceHookEventName::PostToolUseFailure => HookEventName::PostToolUseFailure,
        WorkspaceHookEventName::Stop => HookEventName::Stop,
    }
}

/// `hook.enabled`.
fn hook_enabled(hook: &HookConfig) -> Option<bool> {
    match hook {
        HookConfig::Command(command) => command.enabled,
        HookConfig::Process(process) => process.enabled,
    }
}

/// `hook.plugin`.
fn hook_plugin(hook: &HookConfig) -> Option<&zc_contracts::hooks::HookPluginContext> {
    match hook {
        HookConfig::Command(command) => command.plugin.as_ref(),
        HookConfig::Process(process) => process.plugin.as_ref(),
    }
}

/// `hook.plugin.id` when the hook comes from a plugin.
fn hook_plugin_id(hook: &HookConfig) -> Option<String> {
    hook_plugin(hook).map(|plugin| plugin.id.clone())
}

/// `hook.source?.kind ?? "internal"`.
fn hook_source_kind(hook: &HookConfig) -> HookSourceKind {
    let source = match hook {
        HookConfig::Command(command) => command.source.as_ref(),
        HookConfig::Process(process) => process.source.as_ref(),
    };
    match source.map(|source| source.kind) {
        Some(HookConfigSourceKind::User) => HookSourceKind::User,
        Some(HookConfigSourceKind::Project) => HookSourceKind::Project,
        Some(HookConfigSourceKind::Internal) | None => HookSourceKind::Internal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, Value, json};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use zc_contracts::errors::index::ContractsError;
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::hooks::HooksRuntimeConfig;
    use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookReasonCode;
    use zc_contracts::interfaces::execution_port::{
        ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
    };
    use zc_contracts::interfaces::session_port::PortError;
    use zc_rt::{CancelReason, CancelToken};

    use crate::hooks::types::{HookEmitEvent, HookRunOptions};
    use crate::hooks::workspace_hook_runtime_admission::{
        WorkspaceHookActivationSource, WorkspaceHookRuntimeAdmissionPort,
    };

    // Pinned by lanes/t7/batch4_probe.ts (section "configured runner": the registrations of one
    // configuration and one snapshot, in the original's order, with their descriptors and
    // admissions). The case of tests/hook-runner-lifecycle.test.ts "emits actual configured
    // path, protocol, timeout, and redacted full command" runs here with a cancelled signal:
    // the lifecycle starts, the configured callback (which would write its stdin transcript
    // under the system temporary directory) never runs.

    const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}";

    #[derive(Default)]
    struct RecordingAdmission {
        dispatches: Mutex<Vec<(String, String)>>,
    }

    impl WorkspaceHookRuntimeAdmissionPort for RecordingAdmission {
        fn activate(
            &self,
            _source: WorkspaceHookActivationSource,
            _signal: Option<&CancelToken>,
        ) -> Result<(), CancelReason> {
            Ok(())
        }

        fn evaluate_dispatch(
            &self,
            input: &WorkspaceHookDispatchInput,
        ) -> Result<WorkspaceHookDispatchDecision, ContractsError> {
            self.dispatches
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((
                    input.hook_declaration_digest.clone(),
                    input.review_item_id.clone(),
                ));
            Ok(WorkspaceHookDispatchDecision::Denied {
                reason_code: WorkspaceHookReasonCode::PendingTrust,
                skip_lifecycle: None,
            })
        }

        fn get_current_snapshot(&self) -> WorkspaceHookBundleSnapshot {
            snapshot()
        }

        fn replace_snapshot(
            &self,
            _snapshot: WorkspaceHookBundleSnapshot,
        ) -> Result<(), ContractsError> {
            Ok(())
        }

        fn invalidate(&self, _reason_code: WorkspaceHookReasonCode) {}
    }

    struct UnusedExecution;

    impl ExecutionPort for UnusedExecution {
        fn run(
            &self,
            _request: &ExecutionRequest,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            Err(PortError::failed("not run"))
        }
    }

    fn snapshot() -> WorkspaceHookBundleSnapshot {
        let common = json!({
            "sourceRelativePath": ".zcode/config.json", "sourceRootEnabled": true,
            "declarationEnabled": true, "runtimeHooksEnabled": true, "configuredEnabled": true,
            "editable": true, "declarationDigestAlgorithm": "sha256"
        });
        let entry = |fields: Value| {
            let mut map: Map<String, Value> = common.as_object().cloned().unwrap_or_default();
            map.extend(fields.as_object().cloned().unwrap_or_default());
            Value::Object(map)
        };
        serde_json::from_value(json!({
            "schemaVersion": 1,
            "workspaceIdentity": "local:/workspace",
            "discoveredAt": "2026-08-06T00:00:00.000Z",
            "sourceFiles": [{
                "canonicalPath": "/workspace/.zcode/config.json", "baseDir": "/workspace",
                "discoveryOrder": 0, "configFileKind": ".zcode/config.json",
                "explicitProjectConfig": false, "editable": true, "hooksRoot": {"enabled": true}
            }],
            "hooks": [
                entry(json!({
                    "reviewItemId": "item-0", "event": "PreToolUse", "matcherIndex": 0,
                    "hookIndex": 0, "sourceFileIndex": 0, "matcher": "Bash", "type": "command",
                    "command": "echo project", "async": true, "shell": "bash",
                    "statusMessage": "Project check", "resolvedTimeoutMs": 7000,
                    "resolvedMaxOutputBytes": 2048, "hookDeclarationDigest": "a".repeat(64)
                })),
                entry(json!({
                    "reviewItemId": "item-1", "event": "Stop", "matcherIndex": 1, "hookIndex": 2,
                    "sourceFileIndex": 5, "matcher": null, "type": "process", "command": "check",
                    "args": ["--x"], "resolvedTimeoutMs": 8000, "resolvedMaxOutputBytes": 4096,
                    "hookDeclarationDigest": "b".repeat(64)
                })),
            ],
            "digestAlgorithm": "sha256",
            "bundleDigest": "c".repeat(64)
        }))
        .expect("the test snapshot is a WorkspaceHookBundleSnapshot")
    }

    fn options(
        admission: Arc<RecordingAdmission>,
        emit_event: Option<HookEmitEvent>,
    ) -> ConfiguredHookRunnerOptions {
        let config: HooksRuntimeConfig = serde_json::from_value(json!({
            "enabled": true,
            "events": {
                "PreToolUse": [
                    {"matcher": "Bash", "hooks": [
                        {"type": "command", "command": "user-a", "source": {"kind": "user", "path": "/u.json"}, "timeout": 2},
                        {"type": "process", "command": "off", "enabled": false},
                        {"type": "process", "command": "internal-b"}
                    ]},
                    {"hooks": [{
                        "type": "command", "command": "${ZCODE_PLUGIN_ROOT}/x.sh --token t", "async": true,
                        "plugin": {"dataPath": "/p/data", "id": "policy@example", "name": "Policy", "rootPath": "/p/root", "sourcePath": "/p/root/hooks/hooks.json"}
                    }]}
                ],
                "Stop": [{"hooks": [{"type": "process", "command": "user-stop", "source": {"kind": "user"}, "timeoutMs": 1500}]}]
            },
            "maxOutputBytes": 999,
            "timeoutMs": 60000
        }))
        .expect("the test configuration is a HooksRuntimeConfig");
        ConfiguredHookRunnerOptions {
            config,
            emit_event,
            execution_port: Arc::new(UnusedExecution),
            get_working_directory: Arc::new(|| "/wd".to_string()),
            logger: None,
            workspace_hook_admission: Some(admission),
            workspace_hook_snapshot: Some(snapshot()),
        }
    }

    fn input(event: &str) -> HookInput {
        let mut value = json!({
            "cwd": "/workspace", "hookEventName": event, "mode": "build",
            "sessionId": "session-1", "timestamp": "2026-08-06T00:00:00.000Z",
            "traceId": "trace-1", "turnId": "turn-1"
        });
        let extra = if event == "Stop" {
            json!({"responsePreview": "", "stopHookActive": false, "toolCallCount": 0})
        } else {
            json!({"riskLevel": "low", "toolCallId": "c1", "toolInput": {}, "toolName": "Bash"})
        };
        if let (Value::Object(target), Value::Object(extra)) = (&mut value, extra) {
            target.extend(extra);
        }
        serde_json::from_value(value).expect("the test input is a HookInput")
    }

    /// A JSON object with its keys sorted (the original's descriptor builders sort them).
    fn sorted(value: Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut entries: Vec<(String, Value)> = map.into_iter().collect();
                entries.sort_by(|left, right| left.0.cmp(&right.0));
                Value::Object(entries.into_iter().collect())
            }
            other => other,
        }
    }

    /// A registration as the probe prints it.
    fn shown_registration(registration: &HookRegistration) -> String {
        let hook_input = input(registration.event.as_str());
        let mut map = Map::new();
        map.insert("event".into(), json!(registration.event));
        if let Some(matcher) = &registration.matcher {
            map.insert("matcher".into(), json!(matcher));
        }
        map.insert("source".into(), json!(registration.source));
        map.insert("sourceKind".into(), json!(registration.source_kind));
        map.insert("async".into(), json!(registration.async_));
        map.insert("timeoutMs".into(), json!(registration.timeout_ms));
        map.insert(
            "admission".into(),
            registration
                .admission
                .as_ref()
                .map(|admission| json!(admission(&hook_input)))
                .unwrap_or(Value::Null),
        );
        let descriptor = match &registration.descriptor {
            Some(HookRegistrationDescriptor::Function(descriptor)) => descriptor(&hook_input),
            Some(HookRegistrationDescriptor::Value(descriptor)) => descriptor.clone(),
            None => panic!("a configured registration has a descriptor"),
        };
        map.insert("descriptor".into(), sorted(json!(descriptor)));
        Value::Object(map).to_string()
    }

    const REGISTRATIONS: [&str; 6] = [
        r#"{"event":"PreToolUse","matcher":"Bash","source":"config.PreToolUse.0.0","sourceKind":"user","async":false,"timeoutMs":2000,"admission":null,"descriptor":{"clientVisible":true,"commandDisplay":"user-a","executionMode":"foreground","executionType":"command","sourceKind":"user","sourcePath":"/u.json","timeoutMs":2000}}"#,
        r#"{"event":"PreToolUse","matcher":"Bash","source":"project.item-0","sourceKind":"project","async":true,"timeoutMs":7000,"admission":{"allowed":false,"reasonCode":"workspace_hooks_pending_trust"},"descriptor":{"clientVisible":true,"commandDisplay":"echo project","executionMode":"background","executionType":"command","sourceKind":"project","sourcePath":"/workspace/.zcode/config.json","statusMessage":"Project check","timeoutMs":7000}}"#,
        r#"{"event":"PreToolUse","matcher":"Bash","source":"config.PreToolUse.0.2","sourceKind":"internal","async":false,"timeoutMs":60000,"admission":null,"descriptor":{"clientVisible":false,"commandDisplay":"internal-b","executionMode":"foreground","executionType":"process","sourceKind":"internal","timeoutMs":60000}}"#,
        r#"{"event":"PreToolUse","source":"plugin.policy@example.PreToolUse.1.0","sourceKind":"plugin","async":true,"timeoutMs":60000,"admission":null,"descriptor":{"clientVisible":true,"commandDisplay":"/p/root/x.sh --token <MASK>","executionMode":"background","executionType":"command","pluginId":"policy@example","pluginName":"Policy","sourceKind":"plugin","sourcePath":"/p/root/hooks/hooks.json","timeoutMs":60000}}"#,
        r#"{"event":"Stop","source":"config.Stop.0.0","sourceKind":"user","async":false,"timeoutMs":1500,"admission":null,"descriptor":{"clientVisible":true,"commandDisplay":"user-stop","executionMode":"foreground","executionType":"process","sourceKind":"user","timeoutMs":1500}}"#,
        r#"{"event":"Stop","source":"project.item-1","sourceKind":"project","async":false,"timeoutMs":8000,"admission":{"allowed":false,"reasonCode":"workspace_hooks_pending_trust"},"descriptor":{"clientVisible":true,"commandDisplay":"check --x","executionMode":"foreground","executionType":"process","sourceKind":"project","timeoutMs":8000}}"#,
    ];

    #[test]
    fn registrations_their_order_and_admissions_match_the_original() {
        let admission = Arc::new(RecordingAdmission::default());
        let options = options(Arc::clone(&admission), None);
        let registrations = insert_workspace_hooks(
            create_configured_hook_registrations(&options),
            create_workspace_hook_registrations(&options),
        );
        let shown: Vec<String> = registrations.iter().map(shown_registration).collect();
        let expected: Vec<String> = REGISTRATIONS
            .iter()
            .map(|line| line.replace("<MASK>", MASK))
            .collect();
        assert_eq!(shown, expected);
        assert_eq!(
            *admission
                .dispatches
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            vec![
                ("a".repeat(64), "item-0".to_string()),
                ("b".repeat(64), "item-1".to_string())
            ]
        );

        let mut disabled = options.clone();
        disabled.config = serde_json::from_value(json!({
            "enabled": false,
            "events": {"Stop": [{"hooks": [{"type": "process", "command": "x"}]}]},
            "maxOutputBytes": 1,
            "timeoutMs": 1
        }))
        .expect("a HooksRuntimeConfig");
        disabled.workspace_hook_snapshot = None;
        assert!(create_configured_hook_runner(&disabled).is_none());
    }

    #[test]
    fn events_carry_the_configured_path_protocol_timeout_and_redacted_command() {
        let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::default();
        let sink = Arc::clone(&events);
        let emit: HookEmitEvent = Arc::new(move |event| {
            sink.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(event);
            Ok(())
        });
        let runner = create_configured_hook_runner(&options(
            Arc::new(RecordingAdmission::default()),
            Some(emit),
        ))
        .expect("the configuration has hooks");
        let signal = CancelToken::new();
        signal.cancel(CancelReason::User);
        runner
            .run(
                &input("PreToolUse"),
                Some(HookRunOptions {
                    signal: Some(signal),
                    ..HookRunOptions::default()
                }),
            )
            .expect("the run succeeds");
        // user-a started and failed, the project hook blocked, internal-b started and failed,
        // the async plugin hook started and (on its background thread, its last step) failed.
        let deadline = Instant::now() + Duration::from_secs(10);
        while events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
            < 7
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(2));
        }
        let events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let types: Vec<SessionEventType> = events.iter().map(|event| event.type_).collect();
        assert_eq!(
            types,
            vec![
                SessionEventType::HookRunStarted,
                SessionEventType::HookRunFailed,
                SessionEventType::HookRunBlocked,
                SessionEventType::HookRunStarted,
                SessionEventType::HookRunFailed,
                SessionEventType::HookRunStarted,
                SessionEventType::HookRunFailed,
            ]
        );
        let plugin_started = &events[5];
        let expected: Value = serde_json::from_str(&REGISTRATIONS[3].replace("<MASK>", MASK))
            .expect("the registration line is JSON");
        assert_eq!(
            plugin_started.payload["descriptor"].to_string(),
            expected["descriptor"].to_string()
        );
        assert_eq!(plugin_started.payload["hookCount"], json!(3));
        assert_eq!(
            events[2].payload["errorCode"],
            json!("workspace_hooks_pending_trust")
        );
        assert_eq!(events[6].payload["outcome"], json!("cancelled"));
    }
}
