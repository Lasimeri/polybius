//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/index.ts` (395 lines): the method
//! table. The original assigns every method function to the runtime prototype
//! (`proto.x = x`); here that table is the two trait impls for `AgentRuntime`: the trait of
//! internal_methods.rs (`AgentRuntimeCoreMethods`) and the trait of internal_turn_methods.rs
//! (`AgentRuntimeTurnMethods`). Ruling R-T5-15: every method is a free function with
//! `runtime: &AgentRuntime` first; the trait's signature binds; the table only delegates and
//! holds no logic.
//!
//! Both impls compile without a gate (twenty-second run of lane t5). The delegation lines were
//! generated from the trait declarations, one per method, in the traits' order.

/// `AgentRuntimeCoreMethods` for `AgentRuntime`.
mod core_impl {
    use std::sync::Arc;

    use serde_json::{Map, Value};
    use zc_contracts::events::session_events::{
        ContextUsageBreakdownItem, ModelStreamingPayload, SessionEvent,
    };
    use zc_contracts::interfaces::context_source_port::ContextSourceSnapshot;
    use zc_contracts::interfaces::execution_port::ExecutionShellSelection;
    use zc_contracts::interfaces::mcp_port::McpConnectionSnapshot;
    use zc_contracts::interfaces::session_port::{
        CollaborationMode, SessionEventSink, TurnSteerRejectReason, TurnSteerResult,
    };
    use zc_contracts::interfaces::shared::{MessageId, ProjectId, TurnId};
    use zc_contracts::interfaces::subagent_port::SubagentPort;
    use zc_contracts::model::index::{ModelToolCall, ModelToolContract};
    use zc_contracts::model::model::Model;
    use zc_contracts::skills::index::SkillLoadOutcome;
    use zc_contracts::tools::target::SessionGoal;
    use zc_contracts::tools::todo::TodoItem;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::CancelToken;
    use zc_shared::model_selection::ModelSelection;

    use crate::agent::message_history::ModelInputMessage;
    use crate::agent::turn_state::ToolScheduleState;
    use crate::runtime as rt;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::command_queue::RuntimeCommand;
    use crate::runtime::internal_methods::*;
    use crate::runtime::types::{
        AcquireForegroundPromotionLeaseResult, ActiveTurnInfo, ActiveTurnKind,
        ActiveTurnSteeringState, AgentRuntimeDeps, ContextUsageCategory,
        ContextUsageCategorySource, ContextUsageConfidence, ContextUsageMessageRoleBreakdown,
        ContextUsageMetric, ContextUsageSkillDetail, ContextUsageToolDetail,
        ContinueActiveTargetLoopOptions, DrainedPendingInputDiagnostics,
        EnqueueSubagentMessageInput, RunModelTextRequestOptions, RuntimeContextBuilder,
        RuntimeError, RuntimeModelTextResult, SealBackgroundTaskNotificationsInput, SharedPromise,
        StopActiveForegroundExecutionOptions, StopActiveForegroundExecutionResult, TurnResult,
    };
    use crate::tool::executor::types::ToolExecutor;
    use crate::tool::registry::ToolRegistry;
    use crate::tool::scheduler::ToolSchedule;

    impl AgentRuntimeCoreMethods for AgentRuntime {
        fn update_config(&self, patch: AgentRuntimeConfigUpdate) -> Result<(), RuntimeError> {
            rt::methods::config::on_runtime::update_config(self, patch)
        }
        fn initialize_session_shell_environment_if_needed(
            &self,
            selection: ShellSelectionArg,
        ) -> Result<bool, RuntimeError> {
            rt::methods::session_shell_environment::initialize_session_shell_environment_if_needed(
                self, selection,
            )
        }
        fn get_session_shell_selection(&self) -> Option<ExecutionShellSelection> {
            rt::methods::session_shell_environment::get_session_shell_selection(self)
        }
        fn get_mode(&self) -> CollaborationMode {
            rt::methods::config::on_runtime::get_mode(self)
        }
        fn get_plan_enabled(&self) -> bool {
            rt::methods::config::on_runtime::get_plan_enabled(self)
        }
        fn grant_permission_full_access(
            &self,
            interaction_id: &str,
            signal: Option<&CancelToken>,
        ) -> Result<String, RuntimeError> {
            rt::permission_full_access::grant_permission_full_access(self, interaction_id, signal)
        }
        fn set_execution_state(
            &self,
            input: SetExecutionStateInput,
            trace_context: Option<&TraceContext>,
        ) -> Result<(), RuntimeError> {
            rt::methods::config::on_runtime::set_execution_state(self, input, trace_context)
        }
        fn get_session_model_selection(&self) -> Option<ModelSelection> {
            rt::methods::config::on_runtime::get_session_model_selection(self)
        }
        fn set_session_model_selection(&self, selection: Option<ModelSelection>) {
            rt::methods::config::on_runtime::set_session_model_selection(self, selection)
        }
        fn get_project_id(&self) -> ProjectId {
            rt::methods::config::on_runtime::get_project_id(self)
        }
        fn set_working_directory(&self, cwd: &str) {
            rt::methods::config::on_runtime::set_working_directory(self, cwd)
        }
        fn ensure_session_persisted_for_external_activity(
            &self,
            input: &str,
            options: Option<EnsureSessionPersistedOptions>,
        ) -> Result<(), RuntimeError> {
            rt::methods::config::on_runtime::ensure_session_persisted_for_external_activity(
                self, input, options,
            )
        }
        fn maybe_start_session_title_generation_from_external_input(
            &self,
            input: &str,
            options: Option<SessionTitleFromExternalInputOptions>,
        ) {
            rt::methods::session_title::maybe_start_session_title_generation_from_external_input(
                self, input, options,
            )
        }
        fn set_custom_session_title(
            &self,
            input: SetCustomSessionTitleInput,
        ) -> Result<(), RuntimeError> {
            rt::methods::session_title::set_custom_session_title(self, input)
        }
        fn record_user_input_auto_resolution_update(
            &self,
            input: UserInputAutoResolutionUpdateInput,
        ) -> Result<(), RuntimeError> {
            rt::methods::interaction_auto_resolution::record_user_input_auto_resolution_update(
                self, input,
            )
        }
        fn record_dynamic_workflow_run_progress(
            &self,
            input: DynamicWorkflowRunProgressInput,
        ) -> Result<(), RuntimeError> {
            rt::methods::dynamic_workflow_run_progress::record_dynamic_workflow_run_progress(
                self, input,
            )
        }
        fn maybe_start_goal_summary_title_generation(
            &self,
            input: &str,
            target_id: &str,
            options: Option<GoalSummaryTitleOptions>,
        ) -> bool {
            rt::methods::goal_summary_title::maybe_start_goal_summary_title_generation(
                self, input, target_id, options,
            )
        }
        fn record_external_user_prompt(
            &self,
            input: &str,
            options: Option<RecordExternalUserPromptOptions>,
        ) -> Result<MessageId, RuntimeError> {
            rt::methods::control_only_turn::record_external_user_prompt(self, input, options)
        }
        fn get_active_turn_info(&self) -> Option<ActiveTurnInfo> {
            rt::methods::config::on_runtime::get_active_turn_info(self)
        }
        fn enqueue_deferred_input(
            &self,
            input: SteerInputArg,
        ) -> Result<TurnSteerResult, RuntimeError> {
            rt::methods::steering::enqueue_deferred_input(self, input)
        }
        fn steer_turn(&self, input: SteerInputArg) -> Result<TurnSteerResult, RuntimeError> {
            rt::methods::steering::steer_turn(self, input)
        }
        fn begin_active_turn(
            &self,
            turn_id: &TurnId,
            trace_context: &TraceContext,
            kind: ActiveTurnKind,
            steerable: bool,
            options: Option<BeginActiveTurnOptions>,
        ) -> Result<ActiveTurnSteeringState, RuntimeError> {
            rt::methods::steering::begin_active_turn(
                self,
                turn_id,
                trace_context,
                kind,
                steerable,
                options,
            )
        }
        fn reserve_turn_start(
            &self,
            turn_id: &TurnId,
            trace_context: &TraceContext,
            kind: ActiveTurnKind,
        ) -> Result<(), RuntimeError> {
            rt::methods::steering::reserve_turn_start(self, turn_id, trace_context, kind)
        }
        fn release_turn_start(&self, turn_id: &TurnId) {
            rt::methods::steering::release_turn_start(self, turn_id)
        }
        fn finish_active_turn(&self, active_turn: Option<&ActiveTurnSteeringState>) {
            rt::methods::steering::finish_active_turn(self, active_turn)
        }
        fn create_pending_input_id(&self, turn_id: &TurnId) -> String {
            rt::methods::steering::create_pending_input_id(self, turn_id)
        }
        fn reject_turn_steer(
            &self,
            reason: TurnSteerRejectReason,
            options: RejectTurnSteerOptions<'_>,
        ) -> Result<TurnSteerResult, RuntimeError> {
            rt::methods::steering::reject_turn_steer(self, reason, options)
        }
        fn has_pending_input(&self, active_turn: &ActiveTurnSteeringState) -> bool {
            rt::methods::steering::has_pending_input(self, active_turn)
        }
        fn has_inline_guide_pending_input(&self, active_turn: &ActiveTurnSteeringState) -> bool {
            rt::methods::steering::has_inline_guide_pending_input(self, active_turn)
        }
        fn fallback_pending_guides_to_queue(
            &self,
            options: FallbackPendingGuidesToQueueOptions<'_>,
        ) -> Result<usize, RuntimeError> {
            rt::methods::steering::fallback_pending_guides_to_queue(self, options)
        }
        fn drain_pending_input(
            &self,
            options: DrainPendingInputOptions<'_>,
        ) -> Result<Option<DrainedPendingInputDiagnostics>, RuntimeError> {
            rt::methods::steering::drain_pending_input(self, options)
        }
        fn enqueue_runtime_command(&self, command: RuntimeCommand) {
            rt::methods::runtime_command_queue::enqueue_runtime_command(self, command)
        }
        fn drain_runtime_command_queue(&self) -> Result<(), RuntimeError> {
            rt::methods::runtime_command_queue::drain_runtime_command_queue(self)
        }
        fn has_active_or_queued_turn_work(&self) -> bool {
            rt::methods::runtime_command_queue::has_active_or_queued_turn_work(self)
        }
        fn has_residency_blocking_work(&self) -> bool {
            rt::methods::residency::has_residency_blocking_work(self)
        }
        fn track_residency_blocking_work<T>(
            &self,
            work: impl FnOnce() -> Result<T, RuntimeError>,
        ) -> Result<T, RuntimeError> {
            rt::methods::residency::track_residency_blocking_work(self, work)
        }
        fn get_active_foreground_execution_id(&self) -> Option<String> {
            rt::methods::runtime_command_queue::get_active_foreground_execution_id(self)
        }
        fn acquire_foreground_promotion_lease(
            &self,
            options: AcquireForegroundPromotionLeaseOptions,
        ) -> AcquireForegroundPromotionLeaseResult {
            rt::methods::runtime_command_queue::acquire_foreground_promotion_lease(self, options)
        }
        fn release_foreground_promotion_lease(&self, lease_id: &str) -> bool {
            rt::methods::runtime_command_queue::release_foreground_promotion_lease(self, lease_id)
        }
        fn stop_active_foreground_execution(
            &self,
            options: Option<StopActiveForegroundExecutionOptions>,
        ) -> StopActiveForegroundExecutionResult {
            rt::methods::runtime_command_queue::stop_active_foreground_execution(self, options)
        }
        fn enqueue_background_task_notification(
            &self,
            notification: BackgroundTaskNotificationInput,
        ) {
            rt::methods::background_notifications::enqueue_background_task_notification(
                self,
                notification,
            )
        }
        fn enqueue_subagent_message(&self, input: EnqueueSubagentMessageInput) {
            rt::methods::subagent_messages::on_runtime::enqueue_subagent_message(self, input)
        }
        fn drain_pending_runtime_commands_for_active_loop(
            &self,
        ) -> Result<DrainedActiveLoopRuntimeCommands, RuntimeError> {
            rt::methods::runtime_command_active_loop::drain_pending_runtime_commands_for_active_loop(
                self,
            )
        }
        fn seal_background_task_notifications(&self, input: SealBackgroundTaskNotificationsInput) {
            rt::methods::background_notifications::seal_background_task_notifications(self, input)
        }
        fn discard_pending_input(
            &self,
            options: DiscardPendingInputOptions<'_>,
        ) -> Result<(), RuntimeError> {
            rt::methods::steering::discard_pending_input(self, options)
        }
        fn remove_pending_input_by_id(
            &self,
            options: RemovePendingInputByIdOptions,
        ) -> Result<bool, RuntimeError> {
            rt::methods::steering::remove_pending_input_by_id(self, options)
        }
        fn reserve_pending_input_by_id(
            &self,
            options: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            rt::methods::steering::reserve_pending_input_by_id(self, options)
        }
        fn mark_pending_input_promoting(
            &self,
            options: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            rt::methods::steering::mark_pending_input_promoting(self, options)
        }
        fn release_pending_input_reservation(
            &self,
            options: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            rt::methods::steering::release_pending_input_reservation(self, options)
        }
        fn edit_pending_input_by_id(
            &self,
            options: EditPendingInputByIdOptions,
        ) -> Result<bool, RuntimeError> {
            rt::methods::steering::edit_pending_input_by_id(self, options)
        }
        fn reorder_pending_input(
            &self,
            options: ReorderPendingInputOptions,
        ) -> Result<bool, RuntimeError> {
            rt::methods::steering::reorder_pending_input(self, options)
        }
        fn set_queue_auto_drain(
            &self,
            options: SetQueueAutoDrainOptions,
        ) -> Result<(), RuntimeError> {
            rt::methods::steering::set_queue_auto_drain(self, options)
        }
        fn complete_external_queue_drain(&self) {
            rt::methods::steering::complete_external_queue_drain(self)
        }
        fn set_followup_mode(&self, options: SetFollowupModeOptions) -> Result<(), RuntimeError> {
            rt::methods::steering::set_followup_mode(self, options)
        }
        fn emit_model_selected(
            &self,
            options: EmitModelSelectedOptions,
        ) -> Result<(), RuntimeError> {
            rt::methods::steering::emit_model_selected(self, options)
        }
        fn emit_mode_changed(&self, options: EmitModeChangedOptions) -> Result<(), RuntimeError> {
            rt::methods::steering::emit_mode_changed(self, options)
        }
        fn discard_persisted_pending_steer_inputs(
            &self,
            trace_context: &TraceContext,
        ) -> Result<usize, RuntimeError> {
            rt::methods::steering::discard_persisted_pending_steer_inputs(self, trace_context)
        }
        fn discard_held_pending_input_by_id(
            &self,
            pending_input_id: &str,
            trace_context: &TraceContext,
            reservation_id: Option<&str>,
            reason: Option<PendingInputRemovalReason>,
        ) -> Result<bool, RuntimeError> {
            rt::methods::steering::discard_held_pending_input_by_id(
                self,
                pending_input_id,
                trace_context,
                reservation_id,
                reason,
            )
        }
        fn clear_all_pending_inputs(
            &self,
            trace_context: &TraceContext,
        ) -> Result<usize, RuntimeError> {
            rt::methods::steering::clear_all_pending_inputs(self, trace_context)
        }
        fn create_default_subagent_port(
            &self,
            deps: &AgentRuntimeDeps,
        ) -> Option<Arc<dyn SubagentPort>> {
            rt::methods::subagent::on_runtime::create_default_subagent_port(self, deps)
        }
        fn get_tools(
            &self,
            model: Option<&Arc<dyn Model>>,
        ) -> Result<Vec<ModelToolContract>, RuntimeError> {
            rt::methods::config::on_runtime::get_tools(self, model)
        }
        fn invalidate_tool_cache(&self) {
            rt::methods::config::on_runtime::invalidate_tool_cache(self)
        }
        fn get_tool_registry(&self) -> Arc<dyn ToolRegistry> {
            rt::methods::config::on_runtime::get_tool_registry(self)
        }
        fn get_tool_executor(&self) -> Arc<dyn ToolExecutor> {
            rt::methods::config::on_runtime::get_tool_executor(self)
        }
        fn subscribe_events(&self, sink: Arc<dyn SessionEventSink>) -> Unsubscribe {
            rt::methods::config::on_runtime::subscribe_events(self, sink)
        }
        fn get_context_builder(&self) -> Result<RuntimeContextBuilder, RuntimeError> {
            rt::methods::config::on_runtime::get_context_builder(self)
        }
        fn ensure_context_initialized(
            &self,
            trace_context: &TraceContext,
            model: Option<&Arc<dyn Model>>,
        ) -> Result<(), RuntimeError> {
            rt::methods::context::ensure_context_initialized(self, trace_context, model)
        }
        fn get_skill_catalog(
            &self,
            trace_context: &TraceContext,
        ) -> Result<SkillLoadOutcome, RuntimeError> {
            rt::methods::context::get_skill_catalog(self, trace_context)
        }
        fn create_context_builder_from_snapshot(
            &self,
            snapshot: &ContextSourceSnapshot,
            memory_root: Option<&str>,
            options: Option<ContextBuilderFromSnapshotOptions>,
        ) -> Result<RuntimeContextBuilder, RuntimeError> {
            rt::methods::context::create_context_builder_from_snapshot(
                self,
                snapshot,
                memory_root,
                options,
            )
        }
        fn load_project_memory_root(
            &self,
            trace_context: &TraceContext,
        ) -> Result<Option<String>, RuntimeError> {
            rt::methods::context::load_project_memory_root(self, trace_context)
        }
        fn log_memory_skipped(
            &self,
            trace_context: &TraceContext,
            reason: &str,
            context: Option<&Map<String, Value>>,
        ) {
            rt::methods::context::log_memory_skipped(self, trace_context, reason, context)
        }
        fn inject_plugin_reference_reminder_from_turn(
            &self,
            user_input: &str,
            trace_context: &TraceContext,
            tool_disallowlist: Option<&[String]>,
        ) -> Result<(), RuntimeError> {
            rt::methods::plugin_reference::inject_plugin_reference_reminder_from_turn(
                self,
                user_input,
                trace_context,
                tool_disallowlist,
            )
        }
        fn start_mcp_startup(
            &self,
            trace_context: &TraceContext,
        ) -> Option<SharedPromise<McpConnectionSnapshot>> {
            rt::methods::mcp::start_mcp_startup(self, trace_context)
        }
        fn initialize_mcp(&self, trace_context: &TraceContext) -> Result<(), RuntimeError> {
            rt::methods::mcp::initialize_mcp(self, trace_context)
        }
        fn refresh_mcp_tools_if_changed(
            &self,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::mcp::refresh_mcp_tools_if_changed(self, trace_context)
        }
        fn discover_skills_for_context(
            &self,
            trace_context: &TraceContext,
        ) -> Result<Option<SkillLoadOutcome>, RuntimeError> {
            rt::methods::context::discover_skills_for_context(self, trace_context)
        }
        fn create_config_only_context_snapshot(
            &self,
            working_directory: &str,
        ) -> ContextSourceSnapshot {
            rt::methods::context::create_config_only_context_snapshot(self, working_directory)
        }
        fn initialize_message_history_from_context(
            &self,
            context_builder: &RuntimeContextBuilder,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::context::initialize_message_history_from_context(
                self,
                context_builder,
                trace_context,
            )
        }
        fn extract_tool_calls_from_result(&self, result: &Value) -> Vec<ModelToolCall> {
            rt::methods::context::extract_tool_calls_from_result(self, result)
        }
        fn should_stream_model_text(&self) -> bool {
            rt::methods::context::should_stream_model_text(self)
        }
        fn run_model_text_request(
            &self,
            options: RunModelTextRequestOptions,
        ) -> Result<RuntimeModelTextResult, RuntimeError> {
            rt::methods::model::run_model_text_request(self, options)
        }
        fn log_context_usage_snapshot(
            &self,
            options: &RunModelTextRequestOptions,
            snapshot: Option<&Map<String, Value>>,
        ) {
            rt::methods::context_usage::log_context_usage_snapshot(self, options, snapshot)
        }
        fn log_model_request_steering_context(
            &self,
            options: ModelRequestSteeringContextOptions<'_>,
        ) {
            rt::methods::context_usage::log_model_request_steering_context(self, options)
        }
        fn build_model_message_tail_diagnostics(
            &self,
            messages: &[ModelInputMessage],
            limit: Option<&Value>,
        ) -> Vec<Map<String, Value>> {
            rt::methods::context_usage::build_model_message_tail_diagnostics(self, messages, limit)
        }
        fn build_context_usage_snapshot(
            &self,
            options: &RunModelTextRequestOptions,
        ) -> Map<String, Value> {
            rt::methods::context_usage::build_context_usage_snapshot(self, options)
        }
        fn build_context_usage_breakdown_from_snapshot(
            &self,
            snapshot: &Map<String, Value>,
        ) -> Vec<ContextUsageBreakdownItem> {
            rt::methods::context_usage::build_context_usage_breakdown_from_snapshot(self, snapshot)
        }
        fn build_context_usage_category(
            &self,
            name: &str,
            source: ContextUsageCategorySource,
            metric: ContextUsageMetric,
        ) -> ContextUsageCategory {
            rt::methods::context_usage::build_context_usage_category(self, name, source, metric)
        }
        fn build_tool_usage_detail(&self, tool: &ModelToolContract) -> ContextUsageToolDetail {
            rt::methods::context_usage::build_tool_usage_detail(self, tool)
        }
        fn build_skill_usage_details(&self) -> Vec<ContextUsageSkillDetail> {
            rt::methods::context_usage::build_skill_usage_details(self)
        }
        fn build_message_role_breakdown(
            &self,
            messages: &[ModelInputMessage],
        ) -> Vec<ContextUsageMessageRoleBreakdown> {
            rt::methods::context_usage::build_message_role_breakdown(self, messages)
        }
        fn estimated_metric(
            &self,
            content: &str,
            confidence: ContextUsageConfidence,
        ) -> ContextUsageMetric {
            rt::methods::context_usage::estimated_metric(self, content, confidence)
        }
        fn estimated_metric_from_known(
            &self,
            chars: u64,
            tokens: u64,
            confidence: ContextUsageConfidence,
        ) -> ContextUsageMetric {
            rt::methods::context_usage::estimated_metric_from_known(self, chars, tokens, confidence)
        }
        fn sum_metrics(
            &self,
            values: &[ContextUsageMetricSize],
            confidence: ContextUsageConfidence,
        ) -> ContextUsageMetric {
            rt::methods::context_usage::sum_metrics(self, values, confidence)
        }
        fn emit_model_streaming_event(
            &self,
            payload: ModelStreamingPayload,
            trace_context: &TraceContext,
            events: &mut Vec<SessionEvent>,
        ) -> Result<(), RuntimeError> {
            rt::methods::model_streaming_event::emit_model_streaming_event(
                self,
                payload,
                trace_context,
                events,
            )
        }
        fn is_project_memory_enabled(&self) -> bool {
            rt::helpers::project_memory_extraction::is_project_memory_enabled(self)
        }
        fn drain_memory_extractions(&self, timeout_ms: Option<Option<i64>>) {
            rt::helpers::project_memory_extraction::drain_memory_extractions(self, timeout_ms)
        }
        fn to_schedule_state(&self, schedule: &ToolSchedule) -> ToolScheduleState {
            rt::methods::resume::to_schedule_state(self, schedule)
        }
        fn resume_from_store(
            &self,
            options: Option<crate::runtime::types::ResumeSessionOptions>,
        ) -> Result<crate::runtime::types::ResumeSessionResult, RuntimeError> {
            rt::methods::resume::resume_from_store(self, options)
        }
        fn read_session_todos_for_context(
            &self,
            trace_context: &TraceContext,
        ) -> Result<Vec<TodoItem>, RuntimeError> {
            rt::methods::resume::read_session_todos_for_context(self, trace_context)
        }
        fn read_session_target_for_context(
            &self,
            trace_context: &TraceContext,
        ) -> Result<Option<SessionGoal>, RuntimeError> {
            rt::methods::resume::read_session_target_for_context(self, trace_context)
        }
        fn inject_target_state_into_message_history(&self, target: Option<&SessionGoal>) {
            rt::methods::resume::inject_target_state_into_message_history(self, target)
        }
        fn record_target_changed(
            &self,
            input: RecordTargetChangedInput,
        ) -> Result<(), RuntimeError> {
            rt::methods::target::record_target_changed(self, input)
        }
        fn record_goal_state_change_reminder(
            &self,
            input: GoalStateChangeReminderInput,
        ) -> Result<(), RuntimeError> {
            rt::methods::goal_state_reminder::record_goal_state_change_reminder(self, input)
        }
        fn continue_active_target_if_idle(
            &self,
            options: Option<ContinueActiveTargetIfIdleOptions>,
        ) -> Result<Option<TurnResult>, RuntimeError> {
            rt::methods::target::continue_active_target_if_idle(self, options)
        }
        fn continue_active_target_loop(
            &self,
            options: ContinueActiveTargetLoopOptions,
        ) -> Result<Option<TurnResult>, RuntimeError> {
            rt::methods::target_continuation_loop::continue_active_target_loop(self, options)
        }
        fn target_continuation_candidate(
            &self,
            trace_context: &TraceContext,
        ) -> Result<Option<SessionGoal>, RuntimeError> {
            rt::methods::target::target_continuation_candidate(self, trace_context)
        }
        fn account_target_turn_completion(&self, input: AccountTargetTurnCompletionInput) {
            rt::methods::target::account_target_turn_completion(self, input)
        }
        fn start_target_turn_accounting(
            &self,
            input: StartTargetTurnAccountingInput,
        ) -> Option<SessionGoal> {
            rt::methods::target::start_target_turn_accounting(self, input)
        }
        fn heartbeat_target_turn_accounting(&self, input: HeartbeatTargetTurnAccountingInput) {
            rt::methods::target::heartbeat_target_turn_accounting(self, input)
        }
        fn finish_target_turn_accounting(
            &self,
            input: FinishTargetTurnAccountingInput,
        ) -> Option<SessionGoal> {
            rt::methods::target::finish_target_turn_accounting_for_method(self, input)
        }
        fn pause_active_target_for_cancellation(
            &self,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::target::pause_active_target_for_cancellation(self, trace_context)
        }
        fn activate_paused_target_after_resume(
            &self,
            trace_context: &TraceContext,
        ) -> Result<Option<SessionGoal>, RuntimeError> {
            rt::methods::target::activate_paused_target_after_resume(self, trace_context)
        }
    }
}

/// `AgentRuntimeTurnMethods` for `AgentRuntime`.
mod turn_impl {
    use std::sync::Arc;

    use serde_json::Value;
    use zc_contracts::compact::index::{CompactBoundaryPayload, CompactTimelinePayload};
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::interfaces::execution_port::BackgroundExecutionSnapshot;
    use zc_contracts::interfaces::permission_port::PermissionBrokerRequest;
    use zc_contracts::interfaces::session_port::{
        BackgroundTaskCancelResult, BackgroundTaskInfo, SessionProjection,
    };
    use zc_contracts::interfaces::session_store_port::{
        CopyFrom, MessageInfo, MessagePart, MessageWithParts,
    };
    use zc_contracts::interfaces::shared::{MessageId, SessionId, ToolCallId, TurnId};
    use zc_contracts::model::index::{ModelNetworkStatusEvent, ModelStatusSink};
    use zc_contracts::model::model::Model;
    use zc_contracts::rewind::index::WorkspaceCheckpointArtifact;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::CancelToken;
    use zc_shared::background_bash_output::BackgroundBashOutputResult;

    use crate::agent::turn_state::{ToolCall, TurnAttachment};
    use crate::runtime as rt;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::internal_turn_methods::*;
    use crate::runtime::methods::turn_loop_state::{
        AutoCompactLoopContext, AutoCompactOutcome, CompactAttemptOutcome,
        ReactiveCompactLoopContext,
    };
    use crate::runtime::types::{
        ActiveTurnStartReservation, CompactTimelineContext, ConversationBeforeInputForkOptions,
        ConversationRewindResult, ExecuteToolsOptions, ExecuteToolsResult, ExecuteTurnOptions,
        ParsedRewindCommand, PermissionDecisionResult, PromptAdmissionOptions,
        PromptAdmissionReceipt, ResolvedTurnAttachment, RuntimeError,
        SelectionSideChatCreateOptions, StableConversationForkOptions, TurnResult,
        WorkspaceCheckpointSummary, WorkspaceFileRewindApplyResult, WorkspaceFileRewindPreview,
        WorkspaceForkResult, WorkspaceRewindRestoredFile, WorkspaceRewindResult,
    };
    use crate::tool::scheduler::ToolSchedule;

    impl AgentRuntimeTurnMethods for AgentRuntime {
        fn admit_prompt(
            &self,
            input: &str,
            attachments: Option<Vec<TurnAttachment>>,
            options: Option<PromptAdmissionOptions>,
        ) -> Result<PromptAdmissionReceipt, RuntimeError> {
            rt::methods::prompt_admission::admit_prompt(self, input, attachments, options)
        }
        fn execute_turn(
            &self,
            input: &str,
            attachments: Option<Vec<TurnAttachment>>,
            options: Option<ExecuteTurnOptions>,
        ) -> Result<TurnResult, RuntimeError> {
            rt::methods::turn::execute_turn(self, input, attachments, options)
        }
        fn execute_turn_command(
            &self,
            input: &str,
            attachments: Option<Vec<TurnAttachment>>,
            options: Option<ExecuteTurnOptions>,
            start_reservation: Option<ActiveTurnStartReservation>,
        ) -> Result<TurnResult, RuntimeError> {
            rt::methods::turn::execute_turn_command(
                self,
                input,
                attachments,
                options,
                start_reservation,
            )
        }
        fn execute_manual_compact(
            &self,
            input: &str,
            custom_instructions: Option<&str>,
            turn_id: &TurnId,
            turn_trace_context: &TraceContext,
            tail: ManualCompactTail<'_>,
        ) -> Result<TurnResult, RuntimeError> {
            rt::methods::compact::execute_manual_compact(
                self,
                input,
                custom_instructions,
                turn_id,
                turn_trace_context,
                tail,
            )
        }
        fn execute_rewind_command(
            &self,
            input: &str,
            command: &ParsedRewindCommand,
            turn_id: &TurnId,
            turn_trace_context: &TraceContext,
            abort_signal: Option<&CancelToken>,
            input_id: Option<&str>,
        ) -> Result<TurnResult, RuntimeError> {
            rt::methods::rewind::execute_rewind_command(
                self,
                input,
                command,
                turn_id,
                turn_trace_context,
                abort_signal,
                input_id,
            )
        }
        fn format_rewind_status(&self) -> Result<String, RuntimeError> {
            rt::methods::rewind::format_rewind_status(self)
        }
        fn rewind_workspace_to_checkpoint(
            &self,
            options: RewindWorkspaceToCheckpointOptions<'_>,
        ) -> Result<WorkspaceRewindResult, RuntimeError> {
            rt::methods::rewind::rewind_workspace_to_checkpoint(self, options)
        }
        fn rewind_to_message(
            &self,
            options: RewindToMessageOptions<'_>,
        ) -> Result<RewindResult, RuntimeError> {
            rt::methods::rewind_message::rewind_to_message(self, options)
        }
        fn rewind_cascade_to_message(
            &self,
            options: RewindToMessageOptions<'_>,
        ) -> Result<RewindResult, RuntimeError> {
            rt::methods::rewind_message::rewind_cascade_to_message(self, options)
        }
        fn rewind_conversation_to_message(
            &self,
            options: RewindConversationToMessageOptions<'_>,
        ) -> Result<ConversationRewindResult, RuntimeError> {
            rt::methods::rewind_message::rewind_conversation_to_message(self, options)
        }
        fn rewind_workspace_to_message(
            &self,
            options: RewindToMessageOptions<'_>,
        ) -> Result<WorkspaceRewindResult, RuntimeError> {
            rt::methods::rewind_message::rewind_workspace_to_message(self, options)
        }
        fn finish_unavailable_rewind(
            &self,
            options: FinishUnavailableRewindOptions<'_>,
        ) -> Result<WorkspaceRewindResult, RuntimeError> {
            rt::methods::rewind::finish_unavailable_rewind(self, options)
        }
        fn restore_workspace_checkpoint_artifact(
            &self,
            artifact: &WorkspaceCheckpointArtifact,
            trace_context: &TraceContext,
            abort_signal: Option<&CancelToken>,
        ) -> Result<Vec<WorkspaceRewindRestoredFile>, RuntimeError> {
            rt::methods::workspace_checkpoints::restore_workspace_checkpoint_artifact(
                self,
                artifact,
                trace_context,
                abort_signal,
            )
        }
        fn copy_session_messages_for_fork(
            &self,
            options: CopySessionMessagesForForkOptions,
        ) -> Result<CopiedSessionMessages, RuntimeError> {
            rt::methods::workspace_checkpoints::copy_session_messages_for_fork(self, options)
        }
        fn auto_compact_if_needed(
            &self,
            turn_trace_context: &TraceContext,
            events: &mut Vec<SessionEvent>,
            abort_signal: Option<&CancelToken>,
            context: &mut AutoCompactLoopContext,
        ) -> Result<AutoCompactOutcome, RuntimeError> {
            rt::methods::compact::auto_compact_if_needed(
                self,
                turn_trace_context,
                events,
                abort_signal,
                context,
            )
        }
        fn microcompact_if_needed(
            &self,
            turn_trace_context: &TraceContext,
            events: &mut Vec<SessionEvent>,
            abort_signal: Option<&CancelToken>,
            context: MicrocompactContext<'_>,
        ) -> Result<(), RuntimeError> {
            rt::methods::microcompact::microcompact_if_needed(
                self,
                turn_trace_context,
                events,
                abort_signal,
                context,
            )
        }
        fn reactive_compact_after_context_exceeded(
            &self,
            original_error: &RuntimeError,
            turn_trace_context: &TraceContext,
            events: &mut Vec<SessionEvent>,
            abort_signal: Option<&CancelToken>,
            context: &mut ReactiveCompactLoopContext,
        ) -> Result<CompactAttemptOutcome, RuntimeError> {
            rt::methods::compact::reactive_compact_after_context_exceeded(
                self,
                original_error,
                turn_trace_context,
                events,
                abort_signal,
                context,
            )
        }
        fn compact_active_conversation(
            &self,
            custom_instructions: Option<&str>,
            turn_trace_context: &TraceContext,
            events: &mut Vec<SessionEvent>,
            options: Option<CompactActiveConversationOptions>,
        ) -> Result<CompactActiveConversationResult, RuntimeError> {
            rt::methods::compact_active::on_runtime::compact_active_conversation(
                self,
                custom_instructions,
                turn_trace_context,
                events,
                options,
            )
        }
        fn schedule_tools(&self, tool_calls: &[ToolCall]) -> Result<ToolSchedule, RuntimeError> {
            rt::methods::tools::schedule_tools(self, tool_calls)
        }
        fn execute_tools(
            &self,
            tool_calls: &[ToolCall],
            schedule: &ToolSchedule,
            options: Option<ExecuteToolsOptions>,
        ) -> Result<ExecuteToolsResult, RuntimeError> {
            rt::methods::tools::execute_tools(self, tool_calls, schedule, options)
        }
        fn emit_tool_scheduled_events(
            &self,
            tool_calls: &[ToolCall],
            schedule: &ToolSchedule,
            assistant_message_id: &MessageId,
            trace_context: &TraceContext,
        ) -> Result<Vec<SessionEvent>, RuntimeError> {
            rt::methods::tools::emit_tool_scheduled_events(
                self,
                tool_calls,
                schedule,
                assistant_message_id,
                trace_context,
            )
        }
        fn emit_file_mutation_checkpoint(
            &self,
            options: EmitFileMutationCheckpointOptions<'_>,
        ) -> Result<(), RuntimeError> {
            rt::methods::tools::emit_file_mutation_checkpoint(self, options)
        }
        fn emit_permission_request(
            &self,
            tool_call_id: &ToolCallId,
            tool_name: &str,
            risk_level: &str,
        ) -> Result<(), RuntimeError> {
            rt::methods::tools::emit_permission_request(self, tool_call_id, tool_name, risk_level)
        }
        fn resolve_permission(
            &self,
            tool_call_id: &ToolCallId,
            decision: PermissionDecisionResult,
        ) -> Result<(), RuntimeError> {
            rt::methods::tools::resolve_permission(self, tool_call_id, decision)
        }
        fn get_pending_permission_requests(&self) -> Vec<PermissionBrokerRequest> {
            rt::methods::config::on_runtime::get_pending_permission_requests(self)
        }
        fn get_projection(&self) -> Result<SessionProjection, RuntimeError> {
            rt::methods::config::on_runtime::get_projection(self)
        }
        fn read_background_bash_output(
            &self,
            work_id: &str,
            session_id: Option<&SessionId>,
        ) -> Result<BackgroundBashOutputResult, RuntimeError> {
            rt::methods::background_bash_output::read_background_bash_output(
                self, work_id, session_id,
            )
        }
        fn cancel_background_task(
            &self,
            task_id: &str,
            options: Option<CancelBackgroundTaskOptions>,
        ) -> Result<BackgroundTaskCancelResult, RuntimeError> {
            rt::methods::background::cancel_background_task(self, task_id, options)
        }
        fn stop_background_task(
            &self,
            task_id: &str,
            options: crate::runtime::methods::background::RuntimeBackgroundStopOptions,
        ) -> Result<crate::runtime::methods::background::RuntimeBackgroundStopResult, RuntimeError>
        {
            rt::methods::background::stop_background_task(self, task_id, options)
        }
        fn cancel_running_runtime_background_tasks(
            &self,
            input: CancelRunningRuntimeBackgroundTasksInput,
        ) -> Result<(), RuntimeError> {
            rt::methods::background::cancel_running_runtime_background_tasks(self, input)
        }
        fn has_running_background_tasks(&self) -> bool {
            rt::methods::background::has_running_background_tasks(self)
        }
        fn get_session_id(&self) -> SessionId {
            rt::methods::config::on_runtime::get_session_id(self)
        }
        fn list_workspace_checkpoints(
            &self,
            options: Option<ListWorkspaceCheckpointsOptions>,
        ) -> Result<Vec<WorkspaceCheckpointSummary>, RuntimeError> {
            rt::methods::workspace_checkpoints::list_workspace_checkpoints(self, options)
        }
        fn fork_workspace_from_checkpoint(
            &self,
            options: Option<ForkWorkspaceFromCheckpointOptions>,
        ) -> Result<WorkspaceForkResult, RuntimeError> {
            rt::methods::workspace_checkpoints::fork_workspace_from_checkpoint(self, options)
        }
        fn fork_stable_conversation_at_message(
            &self,
            options: StableConversationForkOptions,
        ) -> Result<WorkspaceForkResult, RuntimeError> {
            rt::methods::session_fork::fork_stable_conversation_at_message(self, options)
        }
        fn create_selection_side_conversation(
            &self,
            options: SelectionSideChatCreateOptions,
        ) -> Result<WorkspaceForkResult, RuntimeError> {
            rt::methods::session_fork::create_selection_side_conversation(self, options)
        }
        fn fork_conversation_before_message(
            &self,
            options: ConversationBeforeInputForkOptions,
        ) -> Result<WorkspaceForkResult, RuntimeError> {
            rt::methods::session_fork::fork_conversation_before_message(self, options)
        }
        fn preview_workspace_file_rewind(
            &self,
            options: Option<PreviewWorkspaceFileRewindOptions>,
        ) -> Result<WorkspaceFileRewindPreview, RuntimeError> {
            rt::methods::file_rewind::preview_workspace_file_rewind(self, options)
        }
        fn apply_workspace_file_rewind(
            &self,
            options: Option<ApplyWorkspaceFileRewindOptions>,
        ) -> Result<WorkspaceFileRewindApplyResult, RuntimeError> {
            rt::methods::file_rewind::apply_workspace_file_rewind(self, options)
        }
        fn load_checkpoint_message_previews(
            &self,
        ) -> Result<Vec<(MessageId, String)>, RuntimeError> {
            rt::methods::workspace_checkpoints::load_checkpoint_message_previews(self)
        }
        fn create_model_status_sink(
            &self,
            trace_context: &TraceContext,
            events: &Arc<std::sync::Mutex<Vec<SessionEvent>>>,
            options: Option<CreateModelStatusSinkOptions>,
        ) -> Arc<dyn ModelStatusSink> {
            rt::methods::model_status::create_model_status_sink(
                self,
                trace_context,
                events,
                options,
            )
        }
        fn log_model_network_status(
            &self,
            status_event: &ModelNetworkStatusEvent,
            trace_context: &TraceContext,
        ) {
            rt::methods::model_status::log_model_network_status(self, status_event, trace_context)
        }
        fn build_background_task_payload(
            &self,
            task_id: &str,
            existing: Option<&BackgroundTaskInfo>,
            snapshot: Option<&BackgroundExecutionSnapshot>,
            overrides: BackgroundTaskPayloadOverrides,
        ) -> BackgroundTaskInfo {
            // The original's function reads no member of `this`: no runtime to pass.
            rt::methods::background::build_background_task_payload(
                task_id, existing, snapshot, overrides,
            )
        }
        fn create_event(
            &self,
            type_: SessionEventType,
            payload: Value,
            trace_context: &TraceContext,
        ) -> SessionEvent {
            rt::methods::events::create_event(self, type_, payload, trace_context)
        }
        fn append_event(
            &self,
            event: SessionEvent,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::events::append_event(self, event, trace_context)
        }
        fn notify_event_sinks(
            &self,
            event: &SessionEvent,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::events::notify_event_sinks(self, event, trace_context)
        }
        fn ensure_session_persisted(
            &self,
            input: &str,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::events::ensure_session_persisted(self, input, trace_context)
        }
        fn build_compact_timeline_payload(
            &self,
            timeline: &CompactTimelineContext,
            update: CompactTimelineUpdate,
        ) -> CompactTimelinePayload {
            rt::methods::compact_persistence::build_compact_timeline_payload(self, timeline, update)
        }
        fn persist_compact_timeline(
            &self,
            payload: &CompactTimelinePayload,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::compact_persistence::persist_compact_timeline(self, payload, trace_context)
        }
        fn finish_compact_timeline_failure(
            &self,
            options: FinishCompactTimelineFailureOptions<'_>,
        ) -> Result<(), RuntimeError> {
            rt::methods::compact_persistence::finish_compact_timeline_failure(self, options)
        }
        fn recover_interrupted_compact_timelines(
            &self,
            messages: &mut [MessageWithParts],
            trace_context: &TraceContext,
        ) -> Result<usize, RuntimeError> {
            rt::methods::compact_persistence::recover_interrupted_compact_timelines(
                self,
                messages,
                trace_context,
            )
        }
        fn persist_compact_summary(
            &self,
            message_id: &MessageId,
            content: &str,
            summary: &str,
            compact_boundary: &CompactBoundaryPayload,
            trace_context: &TraceContext,
            options: Option<PersistCompactSummaryOptions>,
        ) -> Result<(), RuntimeError> {
            rt::methods::compact_persistence::persist_compact_summary(
                self,
                message_id,
                content,
                summary,
                compact_boundary,
                trace_context,
                options,
            )
        }
        fn persist_user_prompt(
            &self,
            message_id: &MessageId,
            input: &str,
            attachments: Option<&[ResolvedTurnAttachment]>,
            trace_context: &TraceContext,
            options: Option<PersistUserPromptOptions>,
        ) -> Result<(), RuntimeError> {
            rt::methods::message_persistence::persist_user_prompt(
                self,
                message_id,
                input,
                attachments,
                trace_context,
                options,
            )
        }
        fn record_pending_model_change(&self, input: PendingModelChangeInput) {
            rt::methods::timeline_persistence::record_pending_model_change(self, input)
        }
        fn persist_pending_model_change_timeline(
            &self,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::timeline_persistence::persist_pending_model_change_timeline(
                self,
                trace_context,
            )
        }
        fn persist_synthetic_user_notice(
            &self,
            message_id: &MessageId,
            text: &str,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            rt::methods::message_persistence::persist_synthetic_user_notice(
                self,
                message_id,
                text,
                trace_context,
            )
        }
        fn persist_synthetic_user_notice_for_session(
            &self,
            options: PersistSyntheticUserNoticeForSessionOptions,
        ) -> Result<(), RuntimeError> {
            rt::methods::message_persistence::persist_synthetic_user_notice_for_session(
                self, options,
            )
        }
        fn persist_assistant_timeline_part_for_session(
            &self,
            options: PersistAssistantTimelinePartOptions,
        ) -> Result<PersistedTimelinePart, RuntimeError> {
            rt::methods::timeline_persistence::persist_assistant_timeline_part_for_session(
                self, options,
            )
        }
        fn persist_assistant_message(
            &self,
            message_id: &MessageId,
            parent_id: &MessageId,
            created: i64,
            update: Option<AssistantMessageUpdate>,
            trace_context: &TraceContext,
            model: Option<&Arc<dyn Model>>,
        ) -> Result<(), RuntimeError> {
            rt::methods::message_persistence::persist_assistant_message(
                self,
                message_id,
                parent_id,
                created,
                update,
                trace_context,
                model,
            )
        }
        fn persist_message(
            &self,
            input: &MessageInfo,
            trace_context: &TraceContext,
            copy_from: Option<&CopyFrom>,
        ) -> Result<(), RuntimeError> {
            rt::methods::message_persistence::persist_message(self, input, trace_context, copy_from)
        }
        fn persist_part(
            &self,
            input: &MessagePart,
            trace_context: &TraceContext,
            copy_from: Option<&CopyFrom>,
        ) -> Result<(), RuntimeError> {
            rt::methods::message_persistence::persist_part(self, input, trace_context, copy_from)
        }
        fn rebuild_projection(&self) -> Result<SessionProjection, RuntimeError> {
            rt::methods::message_persistence::rebuild_projection(self)
        }
    }
}

/// Methods called through the two traits on a constructed runtime; values pinned by
/// `lanes/t5/method_table_probe.ts` (2026-12-21, the original's `createTestAgentRuntime`).
#[cfg(test)]
mod tests {
    use zc_contracts::interfaces::session_port::CollaborationMode;

    use crate::runtime::agent_runtime::test_support::{test_runtime, test_trace};
    use crate::runtime::internal_methods::{
        AgentRuntimeConfigUpdate, AgentRuntimeCoreMethods, StartTargetTurnAccountingInput,
    };
    use crate::runtime::internal_turn_methods::{
        AgentRuntimeTurnMethods, ListWorkspaceCheckpointsOptions,
    };
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn methods_answer_through_the_traits_as_the_original() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        assert_eq!(runtime.get_mode(), CollaborationMode::Build);
        assert!(!runtime.get_plan_enabled());

        runtime
            .update_config(AgentRuntimeConfigUpdate {
                plan_enabled: Some(true),
                ..AgentRuntimeConfigUpdate::default()
            })
            .unwrap();
        assert_eq!(runtime.get_mode(), CollaborationMode::Build);
        assert!(runtime.get_plan_enabled());
        assert!(!runtime.lock().needs_plan_mode_exit_reminder);

        runtime
            .update_config(AgentRuntimeConfigUpdate {
                plan_enabled: Some(false),
                ..AgentRuntimeConfigUpdate::default()
            })
            .unwrap();
        assert!(!runtime.get_plan_enabled());
        assert!(runtime.lock().needs_plan_mode_exit_reminder);

        runtime
            .update_config(AgentRuntimeConfigUpdate {
                mode: Some(CollaborationMode::Auto),
                ..AgentRuntimeConfigUpdate::default()
            })
            .unwrap();
        assert_eq!(runtime.get_mode(), CollaborationMode::Auto);

        assert!(runtime.get_pending_permission_requests().is_empty());
        assert_eq!(
            runtime.get_session_id(),
            "sess_00000000-0000-4000-8000-000000000001"
        );
        assert!(runtime.get_active_turn_info().is_none());
        assert!(
            runtime
                .load_checkpoint_message_previews()
                .unwrap()
                .is_empty()
        );
        assert!(
            runtime
                .list_workspace_checkpoints(Some(ListWorkspaceCheckpointsOptions {
                    limit: Some(2)
                }))
                .unwrap()
                .is_empty()
        );
        // No scheduler on the fixture: returns at once (the original resolves).
        runtime.drain_memory_extractions(None);
        assert_eq!(
            runtime.start_target_turn_accounting(StartTargetTurnAccountingInput {
                input_id: "input-1".to_string(),
                started_at_ms: 0,
                started_target: None,
                trace_context: test_trace(),
            }),
            None
        );
    }
}
