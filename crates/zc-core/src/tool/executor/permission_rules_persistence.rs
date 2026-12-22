//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-rules-persistence.ts`
//! (133 lines): reading and persisting the permission rules, and settling the rule updates of a
//! granted permission (split out of permission-flow.ts). The project-level rules go to the
//! session store, the session-level rules into the in-memory ruleset.
//!
//! Differences: the store's rejections are `Err(RuntimeError)` (the `PortError` mapped as the
//! other executor files map it: cancel stays cancel, a failure keeps its name and message);
//! `applyGrantedPermissionUpdates` takes its options as [`ApplyGrantedPermissionUpdatesOptions`]
//! and cannot reject (its one await is inside `try`), so it returns the `Option` itself.
//! `session?.projectID` is falsy for an empty id, as in JavaScript.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::permission_port::{
    PermissionRuleset, PermissionRulesetScope, PermissionRulesetVersion1, PermissionUpdate,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::UpdateSessionInput;
use zc_contracts::interfaces::shared::ProjectId;
use zc_contracts::logging::logger::{LogContext, LogStatus};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_json::Maybe;

use crate::runtime::types::RuntimeError;
use crate::tool::executor::errors::create_error_result;
use crate::tool::executor::permission_rules::apply_permission_updates;
use crate::tool::executor::types::ToolExecutorDeps;
use crate::tool::types::{ExecutableToolCall, ToolExecutionResult};

/// A rejected store call as the thrown error.
fn port_error(error: PortError) -> RuntimeError {
    match error {
        PortError::Cancelled(reason) => RuntimeError::Cancelled(reason),
        PortError::Failed { name, message } => RuntimeError::named(name, message),
        other => RuntimeError::new(other.to_string()),
    }
}

/// `traceContextToLogContext(traceContext)` plus `event`, `module` and `status`.
fn log_context(trace_context: &TraceContext, event: &str) -> LogContext {
    let mut context = trace_context_to_log_context(trace_context);
    context.event = Some(event.to_string());
    context.module = Some("core.tool.executor".to_string());
    context.status = Some(LogStatus::Completed);
    context
}

/// `loadProjectPermissionRuleset(deps)`.
pub fn load_project_permission_ruleset(
    deps: &ToolExecutorDeps,
) -> Result<Option<PermissionRuleset>, RuntimeError> {
    let Some(session_store) = &deps.session_store else {
        return Ok(None);
    };
    let session = session_store
        .get_session(&deps.session_id)
        .map_err(port_error)?;
    if let Some(permission) = session
        .as_ref()
        .and_then(|session| session.permission.as_ref())
        .filter(|permission| permission.scope == Some(PermissionRulesetScope::Session))
    {
        return Ok(Some(permission.clone()));
    }
    let Some(project_id) = session
        .map(|session| session.project_id)
        .filter(|project_id| !project_id.is_empty())
    else {
        return Ok(None);
    };
    session_store
        .get_project_permission(&project_id)
        .map_err(port_error)
}

/// `persistProjectPermissionUpdates(deps, updates, traceContext)`.
pub fn persist_project_permission_updates(
    deps: &ToolExecutorDeps,
    updates: &[PermissionUpdate],
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    if updates.is_empty() {
        return Ok(());
    }

    let Some(session_store) = &deps.session_store else {
        if let Some(logger) = &deps.logger {
            logger.warn(
                "Project permission update skipped without session store",
                Some(&log_context(
                    trace_context,
                    "tool.permission.project_update.skipped",
                )),
            );
        }
        return Ok(());
    };

    let session = session_store
        .get_session(&deps.session_id)
        .map_err(port_error)?;
    if let Some(permission) = session
        .as_ref()
        .and_then(|session| session.permission.as_ref())
        .filter(|permission| permission.scope == Some(PermissionRulesetScope::Session))
    {
        session_store
            .update_session(&UpdateSessionInput {
                id: deps.session_id.clone(),
                permission: Maybe::Value(apply_permission_updates(permission, updates)),
                ..UpdateSessionInput::default()
            })
            .map_err(port_error)?;
        return Ok(());
    }
    let Some(project_id) = resolve_project_id(deps)? else {
        if let Some(logger) = &deps.logger {
            logger.warn(
                "Project permission update skipped without persisted session",
                Some(&log_context(
                    trace_context,
                    "tool.permission.project_update.skipped",
                )),
            );
        }
        return Ok(());
    };

    let current = session_store
        .get_project_permission(&project_id)
        .map_err(port_error)?
        .unwrap_or(PermissionRuleset {
            version: Some(PermissionRulesetVersion1),
            ..PermissionRuleset::default()
        });
    let next = apply_permission_updates(&current, updates);
    session_store
        .save_project_permission(&project_id, &next)
        .map_err(port_error)?;

    if let Some(logger) = &deps.logger {
        let mut context = log_context(trace_context, "tool.permission.project_update.saved");
        context
            .extra
            .insert("updateCount".into(), Value::from(updates.len()));
        logger.info("Project permission updated", Some(&context));
    }
    Ok(())
}

/// The options of [`apply_granted_permission_updates`].
#[derive(Clone, Copy)]
pub struct ApplyGrantedPermissionUpdatesOptions<'a> {
    /// The executor's dependencies.
    pub deps: &'a ToolExecutorDeps,
    /// The project-level rules to persist.
    pub permission_updates: Option<&'a [PermissionUpdate]>,
    /// The permission request.
    pub request_id: &'a str,
    /// The session-level rules.
    pub session_permission_updates: Option<&'a [PermissionUpdate]>,
    /// The tool call.
    pub tool_call: &'a ExecutableToolCall,
    /// The trace.
    pub trace_context: &'a TraceContext,
}

/// `applyGrantedPermissionUpdates(options)`: the rule updates of a granted permission. The
/// project-level rules are written first, then the session-level rules go into the in-memory
/// ruleset. A failed write returns a tool failure result (the user's "always allow" could not
/// be remembered, which must not pass as if nothing happened), and then the session-level rules
/// are not applied either.
pub fn apply_granted_permission_updates(
    options: ApplyGrantedPermissionUpdatesOptions<'_>,
) -> Option<ToolExecutionResult> {
    let ApplyGrantedPermissionUpdatesOptions {
        deps,
        permission_updates,
        request_id,
        session_permission_updates,
        tool_call,
        trace_context,
    } = options;
    if let Some(permission_updates) = permission_updates.filter(|updates| !updates.is_empty())
        && let Err(error) =
            persist_project_permission_updates(deps, permission_updates, trace_context)
    {
        let mut context = Map::new();
        context.insert("requestId".into(), Value::String(request_id.to_string()));
        context.insert("sessionId".into(), Value::String(deps.session_id.clone()));
        context.insert("toolCallId".into(), Value::String(tool_call.id.clone()));
        context.insert("toolName".into(), Value::String(tool_call.name.clone()));
        let failure = create_core_error(
            CoreErrorType::StorageError,
            "Failed to persist project permission update",
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(error)),
                context: Some(context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        );
        return Some(create_error_result(tool_call, &failure, None, None));
    }

    if let Some(session_permission_updates) =
        session_permission_updates.filter(|updates| !updates.is_empty())
    {
        // Session approval without asking (docs/dynamic-workflow/launch.md "Always allow in
        // this session"): only into the in-memory session ruleset, invisible to the
        // project-level persistence above.
        deps.permission_service
            .grant_session_permission(session_permission_updates);
        if let Some(logger) = &deps.logger {
            let mut context = log_context(trace_context, "tool.permission.session_grant.applied");
            context.tool_call_id = Some(tool_call.id.clone());
            context
                .extra
                .insert("requestId".into(), Value::String(request_id.to_string()));
            context
                .extra
                .insert("toolName".into(), Value::String(tool_call.name.clone()));
            context.extra.insert(
                "updateCount".into(),
                Value::from(session_permission_updates.len()),
            );
            logger.info("Session permission granted", Some(&context));
        }
    }
    None
}

fn resolve_project_id(deps: &ToolExecutorDeps) -> Result<Option<ProjectId>, RuntimeError> {
    let Some(session_store) = &deps.session_store else {
        return Ok(None);
    };
    let session = session_store
        .get_session(&deps.session_id)
        .map_err(port_error)?;
    Ok(session
        .map(|session| session.project_id)
        .filter(|project_id| !project_id.is_empty()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::session_port::CollaborationMode;
    use zc_contracts::interfaces::session_store_port::{
        AccountTargetUsageInput, CopyFrom, CreateSessionInput, CreateTargetInput,
        ListSessionsInput, MessageInfo, MessagePart, MessageWithParts, RevertSummary, SessionInfo,
        SessionRevert, SessionStorePort, SetTargetInput,
    };
    use zc_contracts::interfaces::shared::{MessageId, PartId, SessionId};
    use zc_contracts::tools::target::{GoalStatus, SessionGoal};
    use zc_contracts::tools::todo::TodoItem;

    use zc_contracts::logging::logger::{LogContext, Logger};

    use crate::permission::broker::create_deny_permission_broker;
    use crate::permission::service::PermissionService;
    use crate::tool::registry::create_tool_registry;
    use crate::tool::types::{ReadFileStateMap, ToolRuntimeScope};

    // Ported from tests/group-permission-isolation.test.ts, "reads and writes session-scoped
    // grants without inheriting workspace approval".

    #[derive(Default)]
    struct GroupStore {
        project_permission_reads: Mutex<usize>,
        project_permission_saves: Mutex<usize>,
        updates: Mutex<Vec<UpdateSessionInput>>,
    }

    fn session() -> SessionInfo {
        serde_json::from_value(json!({
            "id": "s", "projectID": "project", "taskType": "interactive", "slug": "", "directory": "",
            "title": "", "version": "", "time": {"created": 0, "updated": 0},
            "permission": {"version": 1, "scope": "session"}
        }))
        .expect("the test session is a SessionInfo")
    }

    fn unused<T>() -> Result<T, PortError> {
        Err(PortError::failed("unused"))
    }

    impl SessionStorePort for GroupStore {
        fn create_session(&self, _: &CreateSessionInput) -> Result<SessionInfo, PortError> {
            unused()
        }
        fn update_session(&self, input: &UpdateSessionInput) -> Result<SessionInfo, PortError> {
            self.updates
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(input.clone());
            Ok(session())
        }
        fn get_session(&self, _: &SessionId) -> Result<Option<SessionInfo>, PortError> {
            Ok(Some(session()))
        }
        fn list_sessions(&self, _: &ListSessionsInput) -> Result<Vec<SessionInfo>, PortError> {
            unused()
        }
        fn save_message(&self, _: &MessageInfo, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unused()
        }
        fn remove_message(&self, _: &SessionId, _: &MessageId) -> Result<(), PortError> {
            unused()
        }
        fn save_part(&self, _: &MessagePart, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unused()
        }
        fn remove_part(&self, _: &SessionId, _: &MessageId, _: &PartId) -> Result<(), PortError> {
            unused()
        }
        fn message_with_parts(
            &self,
            _: &SessionId,
            _: &MessageId,
        ) -> Result<Option<MessageWithParts>, PortError> {
            unused()
        }
        fn messages(&self, _: &SessionId) -> Result<Vec<MessageWithParts>, PortError> {
            unused()
        }
        fn read_todos(&self, _: &SessionId) -> Result<Vec<TodoItem>, PortError> {
            unused()
        }
        fn update_todos(&self, _: &SessionId, _: &[TodoItem]) -> Result<(), PortError> {
            unused()
        }
        fn read_target(&self, _: &SessionId) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn set_target(&self, _: &SetTargetInput) -> Result<SessionGoal, PortError> {
            unused()
        }
        fn create_target(&self, _: &CreateTargetInput) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn update_target_status(
            &self,
            _: &SessionId,
            _: GoalStatus,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn account_target_usage(
            &self,
            _: &AccountTargetUsageInput,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn update_target_summary_title(
            &self,
            _: &SessionId,
            _: &str,
            _: &str,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn clear_target(&self, _: &SessionId) -> Result<bool, PortError> {
            unused()
        }
        fn get_project_permission(
            &self,
            _: &ProjectId,
        ) -> Result<Option<PermissionRuleset>, PortError> {
            *self
                .project_permission_reads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) += 1;
            Ok(Some(
                serde_json::from_value(json!({"version": 1, "allow": [{"toolName": "Bash"}]}))
                    .expect("a PermissionRuleset"),
            ))
        }
        fn save_project_permission(
            &self,
            _: &ProjectId,
            permission: &PermissionRuleset,
        ) -> Result<PermissionRuleset, PortError> {
            *self
                .project_permission_saves
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) += 1;
            Ok(permission.clone())
        }
        fn set_revert(
            &self,
            _: &SessionId,
            _: &SessionRevert,
            _: Option<&RevertSummary>,
        ) -> Result<(), PortError> {
            unused()
        }
        fn clear_revert(&self, _: &SessionId) -> Result<(), PortError> {
            unused()
        }
    }

    fn deps(session_store: Arc<GroupStore>) -> ToolExecutorDeps {
        ToolExecutorDeps {
            session_store: Some(session_store),
            ..bare_deps()
        }
    }

    /// A logger that records `(level, message, context)` (the original tests' `logs.push`).
    #[derive(Default)]
    pub(crate) struct RecordingLogger {
        pub(crate) entries: Mutex<Vec<(&'static str, String, LogContext)>>,
    }

    impl RecordingLogger {
        fn push(&self, level: &'static str, message: &str, context: Option<&LogContext>) {
            self.entries
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((
                    level,
                    message.to_string(),
                    context.cloned().unwrap_or_default(),
                ));
        }

        /// Takes the recorded entries.
        pub(crate) fn take(&self) -> Vec<(&'static str, String, LogContext)> {
            std::mem::take(
                &mut *self
                    .entries
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            )
        }
    }

    impl Logger for RecordingLogger {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.push("debug", message, context);
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.push("info", message, context);
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.push("warn", message, context);
        }
        fn error(
            &self,
            message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            self.push("error", message, context);
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(RecordingLogger::default())
        }
    }

    /// The probes' trace context `{ traceId: "t", spanId: "p" }`.
    pub(crate) fn probe_trace() -> zc_contracts::tracing::tracer::TraceContext {
        serde_json::from_value(json!({ "traceId": "t", "spanId": "p" }))
            .expect("a test trace context parses")
    }

    /// Executor deps with every optional port absent (the other executor files' tests share it).
    pub(crate) fn bare_deps() -> ToolExecutorDeps {
        ToolExecutorDeps {
            agent_telemetry: None,
            agent_telemetry_actor_kind: None,
            registry: create_tool_registry(),
            permission_service: Arc::new(PermissionService::default()),
            permission_broker: create_deny_permission_broker(),
            emit_event: Arc::new(|_event: SessionEvent| Ok(())),
            enqueue_background_task_notification: None,
            should_enqueue_background_task_notification: None,
            session_id: "s".to_string(),
            turn_id: None,
            default_timeout_ms: 0,
            permission_timeout_ms: None,
            logger: None,
            background_task_control_port: None,
            execution_port: None,
            bash_background_lifecycle: None,
            browser_control_port: None,
            browser_documentation_root: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            model: None,
            embedded_search_backend: None,
            native_search_enhancements_enabled: None,
            embedded_search_branch_enabled: None,
            skill_port: None,
            subagent_port: None,
            coordinator_response_port: None,
            workflow_submit_port: None,
            workflow_escalate_port: None,
            artifact_store: None,
            automation_port: None,
            off_peak_port: None,
            topic_resource_port: None,
            session_store: None,
            session_mode_port: None,
            workflow_port: None,
            dynamic_workflow_run_port: None,
            dynamic_workflow_snippet_port: None,
            model_catalog_port: None,
            runtime_task_registry: None,
            read_file_state: Arc::new(Mutex::new(ReadFileStateMap::new())),
            has_loaded_skill: None,
            subagent_background_bash_max_ms: None,
            bash_shell_selection: None,
            get_bash_shell_selection: None,
            get_working_directory: Arc::new(String::new),
            set_working_directory: None,
            get_workspace_root: Arc::new(String::new),
            workspace_identity: None,
            remote_session_id: None,
            client_mode: None,
            delivery_kind: None,
            get_memory_root: None,
            runtime_scope: ToolRuntimeScope::Main,
            trace_context: None,
            get_mode: Arc::new(|| CollaborationMode::Build),
            max_concurrency: 1,
            hook_runner: None,
        }
    }

    #[test]
    fn reads_and_writes_session_scoped_grants_without_inheriting_workspace_approval() {
        let store = Arc::new(GroupStore::default());
        let deps = deps(Arc::clone(&store));
        let loaded = load_project_permission_ruleset(&deps).expect("the store answers");
        assert_eq!(json!(loaded), json!({"version": 1, "scope": "session"}));
        let updates: Vec<PermissionUpdate> = serde_json::from_value(json!([
            {"type": "addRules", "behavior": "allow", "rules": [{"toolName": "Read"}]}
        ]))
        .expect("permission updates");
        persist_project_permission_updates(&deps, &updates, &TraceContext::new("trace"))
            .expect("the store answers");
        assert_eq!(
            *store
                .project_permission_reads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            0
        );
        assert_eq!(
            *store
                .project_permission_saves
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            0
        );
        let updates = store
            .updates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id, "s");
        let Maybe::Value(permission) = &updates[0].permission else {
            panic!("the update carries the permission");
        };
        assert_eq!(permission.scope, Some(PermissionRulesetScope::Session));
        assert_eq!(json!(permission.allow), json!([{"toolName": "Read"}]));
    }
}
