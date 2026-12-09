//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-activation.ts`
//! (182 lines): the on-demand activation of the dynamic workflow tool surface
//! (docs/dynamic-workflow/launch.md, "On demand: activation").
//!
//! A session whose rollout mode is `onDemand` is born without the ten workflow tools (and
//! without the CreateWorkflow line in the Agent / Task descriptions) until it first needs them:
//! the user types `/workflow`, the GUI presses Resume / configure on a run of this session, a
//! saved workflow is started from the hub, or a session whose record already has a workflow is
//! resumed. Activation only adds: once a session has had a run, the model keeps needing
//! GetWorkflowRun and the others to receive notifications, and compaction does not turn it off
//! (unlike the skill gate, which asks "can the model still see it now", this one asks "has this
//! session ever had a workflow"). The state's owner is the runtime
//! (`dynamicWorkflowToolsActivated`), not the config: the runtime copies the config when it is
//! built, so the assembly layer's closure never sees a flip made at run time.
//!
//! Mapping: the functions over `this` / `runtime` take `runtime: &AgentRuntime` (lanes/t5/
//! STATUS.md section 2); a synchronous stretch is one lock, released before every port call and
//! every call of another runtime function. `Date.now()` is the system clock's wall time.
//!
//! Compiled now: [`DynamicWorkflowActivationSource`], [`DynamicWorkflowActivationEntryData`],
//! [`resolve_initial_dynamic_workflow_tools_activated`],
//! [`build_dynamic_workflow_activation_entry`], the command pattern,
//! [`persisted_messages_show_dynamic_workflow`],
//! [`write_dynamic_workflow_activation_entry_if_activated`], and (ninth run) every function
//! over the runtime: the whole file compiles. Their tests WAIT ON `AgentRuntime::new`.

use serde::{Deserialize, Serialize};
use zc_contracts::interfaces::session_store_port::{
    EntryTime, SESSION_ENTRY_DYNAMIC_WORKFLOW_ACTIVATION, SessionEntryInfo,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_rt::{Clock, SystemClock};

use crate::runtime::types::AgentRuntimeConfig;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::methods::embedded_search_branch::refresh_branch_aware_built_in_tools;
use crate::runtime::types::RuntimeError;
use crate::tool::handlers::index::is_dynamic_workflow_tool_name;
use std::sync::OnceLock;
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, MessageWithParts, SessionStoreOptionalMethod,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::json;
use zc_regex::JsRegex;

/// The source of an activation, written into the session entry for diagnosis; the four behave
/// the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DynamicWorkflowActivationSource {
    /// `"command"`
    #[serde(rename = "command")]
    Command,
    /// `"run_control"`
    #[serde(rename = "run_control")]
    RunControl,
    /// `"resume_entry"`
    #[serde(rename = "resume_entry")]
    ResumeEntry,
    /// `"resume_history"`
    #[serde(rename = "resume_history")]
    ResumeHistory,
}

impl DynamicWorkflowActivationSource {
    /// The literal of the original's union.
    pub fn as_str(self) -> &'static str {
        match self {
            DynamicWorkflowActivationSource::Command => "command",
            DynamicWorkflowActivationSource::RunControl => "run_control",
            DynamicWorkflowActivationSource::ResumeEntry => "resume_entry",
            DynamicWorkflowActivationSource::ResumeHistory => "resume_history",
        }
    }
}

/// `DynamicWorkflowActivationEntryData`: `{ activated: true, source }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicWorkflowActivationEntryData {
    /// Always `true`.
    pub activated: bool,
    /// The source.
    pub source: DynamicWorkflowActivationSource,
}

/// `WORKFLOW_COMMAND_TEXT_PATTERN`: the built-in `/workflow` command name
/// (bootstrap/src/builtin-workflow-command.ts, `BUILTIN_WORKFLOW_COMMAND_NAME`). Core does not
/// depend on bootstrap, so the literal of the reserved-word table is written here; a user
/// message persists its `displayInput`, the command's original text.
fn workflow_command_text_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(r"^\/workflow(?:\s|$)", "i").expect("the pattern is a valid expression")
    })
}

/// A session activated at birth: not on-demand (alwaysOn; the TUI, headless and subagents
/// leave the field unset).
pub fn resolve_initial_dynamic_workflow_tools_activated(config: &AgentRuntimeConfig) -> bool {
    config.dynamic_workflow_tools_on_demand != Some(true)
}

/// The input of `activateDynamicWorkflowTools`.
pub struct ActivateDynamicWorkflowToolsInput {
    /// The source.
    pub source: DynamicWorkflowActivationSource,
    /// The trace (`traceContext?`).
    pub trace_context: Option<TraceContext>,
}

/// Activates this session's workflow tool surface. Already active (including active at birth):
/// a no-op that answers `false`. Order: flip the state, then re-register (the gate both
/// registration entries share reads that state), then write the entry; the re-registration
/// finishes synchronously, so the first model request a caller sends after this returns carries
/// the ten tools.
pub fn activate_dynamic_workflow_tools(
    runtime: &AgentRuntime,
    input: ActivateDynamicWorkflowToolsInput,
) -> bool {
    if runtime.lock().dynamic_workflow_tools_activated {
        return false;
    }
    mark_dynamic_workflow_tools_activated(runtime, input.source);
    // A failed entry write only warns and is not thrown. Throwing used to make `/workflow` /
    // Resume report an error while the tool surface was already active (it only adds), after
    // which every call was a no-op: "the operation failed but its state took effect". The entry
    // is only a shortcut for the cold-resume history scan: every activation source leaves a
    // `/workflow` or a CreateWorkflow call in the record, and
    // restoreDynamicWorkflowActivationOnResume finds the activation from the history when the
    // entry is missing and writes it then.
    let persisted = persist_dynamic_workflow_activation(runtime);
    let (logger, trace_context, session_id) = {
        let internal = runtime.lock();
        (
            internal.logger.clone(),
            input
                .trace_context
                .clone()
                .unwrap_or_else(|| internal.root_trace_context.clone()),
            internal.session_id.clone(),
        )
    };
    if let Err(error) = persisted
        && let Some(logger) = &logger
    {
        logger.warn(
            "Dynamic workflow activation entry write failed",
            Some(&trace_log_context(
                &trace_context,
                json!({
                    "error": error.message(),
                    "event": "dynamic_workflow.activation_entry_write_failed",
                    "module": "core.runtime",
                    "sessionId": session_id,
                }),
            )),
        );
    }
    if let Some(logger) = &logger {
        logger.info(
            "Dynamic workflow tools activated",
            Some(&trace_log_context(
                &trace_context,
                json!({
                    "event": "dynamic_workflow.tools_activated",
                    "module": "core.runtime",
                    "sessionId": session_id,
                    "source": input.source.as_str(),
                }),
            )),
        );
    }
    true
}

/// Cold resume: decides from the entry or from the history whether this session ever had a
/// workflow (launch.md, "What activates", third row). The history test covers two kinds of
/// session: born alwaysOn and later flipped to onDemand by the host, and those persisted before
/// this rule. There is only work while the runtime is not yet active; `messages` are all the
/// persisted messages of the session store (including those before a rewind: "ever had" does
/// not change with the branch).
pub fn restore_dynamic_workflow_activation_on_resume(
    runtime: &AgentRuntime,
    messages: &[MessageWithParts],
) -> Result<(), RuntimeError> {
    let (session_store, session_id) = {
        let internal = runtime.lock();
        if internal.dynamic_workflow_tools_activated {
            return Ok(());
        }
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let entries = match &session_store {
        Some(store) if store.implements(SessionStoreOptionalMethod::SessionEntries) => Some(
            store.session_entries(&session_id, Some(SESSION_ENTRY_DYNAMIC_WORKFLOW_ACTIVATION))?,
        ),
        _ => None,
    };
    let source = if entries.as_ref().is_some_and(|entries| !entries.is_empty()) {
        Some(DynamicWorkflowActivationSource::ResumeEntry)
    } else if persisted_messages_show_dynamic_workflow(messages) {
        Some(DynamicWorkflowActivationSource::ResumeHistory)
    } else {
        None
    };
    let Some(source) = source else {
        return Ok(());
    };
    mark_dynamic_workflow_tools_activated(runtime, source);
    // An entry already present is not rewritten; one found from the history is written, so the
    // next resume need not scan again. Written directly and not through
    // persistDynamicWorkflowActivation: during a resume `sessionPersisted` is set only at the
    // end, and a session being resumed always exists in the store.
    if source == DynamicWorkflowActivationSource::ResumeHistory {
        write_dynamic_workflow_activation_entry_if_activated(runtime)?;
    }
    Ok(())
}

/// Whether the persisted messages hold a `/workflow` command or any call of the ten tools.
pub fn persisted_messages_show_dynamic_workflow(messages: &[MessageWithParts]) -> bool {
    for message in messages {
        for part in &message.parts {
            if let (MessageInfo::User(_), MessagePart::Text(text)) = (&message.info, part)
                && workflow_command_text_pattern()
                    .is_match(text.text.trim_matches(zc_json::number::is_js_whitespace))
            {
                return true;
            }
            if let (MessageInfo::Assistant(_), MessagePart::Tool(tool)) = (&message.info, part)
                && is_dynamic_workflow_tool_name(&tool.tool)
            {
                return true;
            }
        }
    }
    false
}

/// Writes the entry at the first persistence (events.ts `ensureSessionPersisted`): when
/// `/workflow` is a session's first turn, the activation precedes the session's persistence,
/// and at that moment persistDynamicWorkflowActivation has nowhere to write.
pub fn write_dynamic_workflow_activation_entry_if_activated(
    runtime: &AgentRuntime,
) -> Result<(), RuntimeError> {
    let (session_store, entry) = {
        let internal = runtime.lock();
        if internal.config.dynamic_workflow_tools_on_demand != Some(true) {
            return Ok(());
        }
        let Some(source) = internal.dynamic_workflow_activation_source else {
            return Ok(());
        };
        if !internal.dynamic_workflow_tools_activated {
            return Ok(());
        }
        (
            internal.session_store.clone(),
            build_dynamic_workflow_activation_entry(&internal.session_id, source),
        )
    };
    if let Some(store) = session_store
        && store.implements(SessionStoreOptionalMethod::SaveSessionEntry)
    {
        store.save_session_entry(&entry)?;
    }
    Ok(())
}

/// `buildDynamicWorkflowActivationEntry(sessionId, source)`.
pub fn build_dynamic_workflow_activation_entry(
    session_id: &SessionId,
    source: DynamicWorkflowActivationSource,
) -> SessionEntryInfo {
    let timestamp = SystemClock::new().wall_ms();
    let data = DynamicWorkflowActivationEntryData {
        activated: true,
        source,
    };
    SessionEntryInfo {
        id: format!("{session_id}:runtime-dynamic-workflow-activation"),
        session_id: session_id.clone(),
        type_: SESSION_ENTRY_DYNAMIC_WORKFLOW_ACTIVATION.to_string(),
        touch_session: Some(false),
        time: EntryTime {
            created: timestamp,
            updated: timestamp,
        },
        data: serde_json::to_value(data).expect("the entry data is plain JSON"),
    }
}

/// `markDynamicWorkflowToolsActivated(runtime, source)`.
fn mark_dynamic_workflow_tools_activated(
    runtime: &AgentRuntime,
    source: DynamicWorkflowActivationSource,
) {
    {
        let mut internal = runtime.lock();
        internal.dynamic_workflow_tools_activated = true;
        internal.dynamic_workflow_activation_source = Some(source);
    }
    // The same entry as the branch refresh: it already re-registers every built-in tool through
    // the shared gate (the Agent / Task descriptions switch back to the version with
    // CreateWorkflow) and clears `cachedTools`.
    refresh_branch_aware_built_in_tools(runtime);
}

/// `persistDynamicWorkflowActivation(runtime)`.
fn persist_dynamic_workflow_activation(runtime: &AgentRuntime) -> Result<(), RuntimeError> {
    if !runtime.lock().session_persisted {
        return Ok(());
    }
    write_dynamic_workflow_activation_entry_if_activated(runtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pinned by `lanes/t5/part2_probe.ts` (section `activation`).
    #[test]
    fn the_activation_entry_and_the_command_pattern_answer_as_the_original() {
        let config = AgentRuntimeConfig::default();
        assert!(resolve_initial_dynamic_workflow_tools_activated(&config));
        let on_demand = AgentRuntimeConfig {
            dynamic_workflow_tools_on_demand: Some(true),
            ..AgentRuntimeConfig::default()
        };
        assert!(!resolve_initial_dynamic_workflow_tools_activated(
            &on_demand
        ));
        let off = AgentRuntimeConfig {
            dynamic_workflow_tools_on_demand: Some(false),
            ..AgentRuntimeConfig::default()
        };
        assert!(resolve_initial_dynamic_workflow_tools_activated(&off));

        let session_id = SessionId::from("ses_probe");
        let entry = build_dynamic_workflow_activation_entry(
            &session_id,
            DynamicWorkflowActivationSource::ResumeHistory,
        );
        assert_eq!(entry.time.created, entry.time.updated);
        let mut printed = serde_json::to_value(&entry).expect("entry serializes");
        printed["time"] = serde_json::json!({ "created": 0, "updated": 0 });
        assert_eq!(
            serde_json::to_string(&printed).expect("value serializes"),
            ACTIVATION_ENTRY
        );
    }

    const ACTIVATION_ENTRY: &str = r#"{"id":"ses_probe:runtime-dynamic-workflow-activation","sessionID":"ses_probe","type":"runtime/dynamic_workflow_activation","touchSession":false,"time":{"created":0,"updated":0},"data":{"activated":true,"source":"resume_history"}}"#;
}
