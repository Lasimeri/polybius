//! Port of `apps/zcode-cli/packages/core/src/agent/turn-machine.ts` (344 lines): the turn state
//! machine. Every step returns the next state and leaves the machine's own state unchanged, as
//! in the original; the caller builds the next machine from it.
//!
//! Mapping: the interface's `state` property is the accessor [`TurnMachine::state`]; a thrown
//! `CoreError` is `Err(Box<CoreError>)` (boxed because the error is large); the inline parameter
//! and result objects got names ([`TurnToolCompletion`], [`DrainedTurnPendingInputs`]);
//! `new Date()` is the system clock's wall time; `crypto.randomUUID()` is
//! `zc_shared::uuid::create_uuid`.

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::interfaces::session_port::PendingTurnInput;
use zc_contracts::interfaces::shared::{SessionId, ToolCallId, TraceId, TurnId, create_turn_id};
use zc_contracts::model::index::{ModelMessageContent, model_message_content_to_text};
use zc_rt::Clock;

use crate::agent::turn_state::{
    ModelMessage, ModelRequestState, PermissionDecision, PermissionRequestState,
    PermissionResultState, ToolCall, ToolCallState, ToolCallStateStatus, ToolResultState,
    ToolScheduleState, TurnErrorState, TurnPhase, TurnResultType, TurnState, can_transition_to,
    create_turn_state, is_terminal_phase,
};

/// The `result` parameter of `completeTool`.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnToolCompletion {
    /// Whether the call succeeded.
    pub success: bool,
    /// The content.
    pub content: ModelMessageContent,
}

/// The result of `drainPendingInputs`.
#[derive(Debug, Clone, PartialEq)]
pub struct DrainedTurnPendingInputs {
    /// The drained inputs.
    pub inputs: Vec<PendingTurnInput>,
    /// The state without them.
    pub state: TurnState,
}

/// `TurnMachine`.
pub trait TurnMachine {
    /// `state`.
    fn state(&self) -> &TurnState;
    /// `start()`.
    fn start(&self) -> Result<TurnState, Box<CoreError>>;
    /// `startModelRequest(model, messages)`.
    fn start_model_request(
        &self,
        model: &str,
        messages: Vec<ModelMessage>,
    ) -> Result<TurnState, Box<CoreError>>;
    /// `receiveModelResponse(content)`.
    fn receive_model_response(&self, content: &str) -> Result<TurnState, Box<CoreError>>;
    /// `addStreamingContent(content)`.
    fn add_streaming_content(&self, content: &str) -> Result<TurnState, Box<CoreError>>;
    /// `scheduleTools(toolCalls, schedule)`.
    fn schedule_tools(
        &self,
        tool_calls: &[ToolCall],
        schedule: ToolScheduleState,
    ) -> Result<TurnState, Box<CoreError>>;
    /// `startToolExecution()`.
    fn start_tool_execution(&self) -> Result<TurnState, Box<CoreError>>;
    /// `completeTool(toolCallId, result)`.
    fn complete_tool(&self, tool_call_id: &ToolCallId, result: TurnToolCompletion) -> TurnState;
    /// `queuePendingInput(input)`.
    fn queue_pending_input(&self, input: PendingTurnInput) -> TurnState;
    /// `drainPendingInputs()`.
    fn drain_pending_inputs(&self) -> DrainedTurnPendingInputs;
    /// `requestPermission(request)`.
    fn request_permission(
        &self,
        request: PermissionRequestState,
    ) -> Result<TurnState, Box<CoreError>>;
    /// `resolvePermission(toolCallId, decision, modifiedInput?)`.
    fn resolve_permission(
        &self,
        tool_call_id: &ToolCallId,
        decision: PermissionDecision,
        modified_input: Option<Value>,
    ) -> TurnState;
    /// `aggregateResults()`.
    fn aggregate_results(&self) -> Result<TurnState, Box<CoreError>>;
    /// `complete(response, resultType = "success")`.
    fn complete(
        &self,
        response: &str,
        result_type: Option<TurnResultType>,
    ) -> Result<TurnState, Box<CoreError>>;
    /// `fail(error)`.
    fn fail(&self, error: TurnErrorState) -> TurnState;
    /// `getNextPhase()`.
    fn get_next_phase(&self) -> TurnPhase;
    /// `isComplete()`.
    fn is_complete(&self) -> bool;
}

/// `TurnMachineImpl`.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnMachineImpl {
    /// `state`.
    pub state: TurnState,
}

fn now() -> i64 {
    zc_rt::SystemClock::new().wall_ms()
}

fn invalid_turn_phase(message: &str, context: Map<String, Value>) -> Box<CoreError> {
    Box::new(create_core_error(
        CoreErrorType::InvalidTurnPhase,
        message,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

impl TurnMachineImpl {
    /// `new TurnMachineImpl(state)`.
    pub fn new(state: TurnState) -> TurnMachineImpl {
        TurnMachineImpl { state }
    }

    /// `TurnMachineImpl.create(sessionId, turnNumber, input, traceId?, turnId?)`.
    pub fn create(
        session_id: SessionId,
        turn_number: i64,
        input: String,
        trace_id: Option<TraceId>,
        turn_id: Option<TurnId>,
    ) -> TurnMachineImpl {
        let state = create_turn_state(
            turn_id.unwrap_or_else(|| create_turn_id(None)),
            session_id,
            turn_number,
            trace_id.unwrap_or_else(zc_shared::uuid::create_uuid),
            input,
            None,
        );
        TurnMachineImpl::new(state)
    }

    fn transition(&self, phase: TurnPhase) -> Result<TurnState, Box<CoreError>> {
        if !can_transition_to(self.state.phase, phase) {
            let mut context = Map::new();
            context.insert("current".to_string(), json!(self.state.phase));
            context.insert("target".to_string(), json!(phase));
            return Err(invalid_turn_phase(
                &format!(
                    "Cannot transition from {} to {}",
                    self.state.phase.as_str(),
                    phase.as_str()
                ),
                context,
            ));
        }
        let mut state = self.state.clone();
        state.phase = phase;
        Ok(state)
    }
}

impl TurnMachine for TurnMachineImpl {
    fn state(&self) -> &TurnState {
        &self.state
    }

    fn start(&self) -> Result<TurnState, Box<CoreError>> {
        self.transition(TurnPhase::ProcessingInput)
    }

    fn start_model_request(
        &self,
        model: &str,
        messages: Vec<ModelMessage>,
    ) -> Result<TurnState, Box<CoreError>> {
        if self.state.phase != TurnPhase::ProcessingInput
            && self.state.phase != TurnPhase::AggregatingResults
        {
            let mut context = Map::new();
            context.insert("current".to_string(), json!(self.state.phase));
            return Err(invalid_turn_phase(
                "Must be in ProcessingInput or AggregatingResults phase",
                context,
            ));
        }

        let mut state = self.transition(TurnPhase::AwaitingModelResponse)?;
        state.model_request = Some(ModelRequestState {
            model: model.to_string(),
            messages,
            temperature: None,
            max_tokens: None,
            stop_reason: None,
            usage: None,
        });
        Ok(state)
    }

    fn receive_model_response(&self, content: &str) -> Result<TurnState, Box<CoreError>> {
        let mut state = self.transition(TurnPhase::Streaming)?;
        state.streaming_content.push_str(content);
        Ok(state)
    }

    fn add_streaming_content(&self, content: &str) -> Result<TurnState, Box<CoreError>> {
        let mut state = self.transition(TurnPhase::Streaming)?;
        state.streaming_content.push_str(content);
        Ok(state)
    }

    fn schedule_tools(
        &self,
        tool_calls: &[ToolCall],
        schedule: ToolScheduleState,
    ) -> Result<TurnState, Box<CoreError>> {
        let mut state = self.transition(TurnPhase::SchedulingTools)?;
        state.tool_calls = tool_calls
            .iter()
            .map(|tc| ToolCallState {
                id: tc.id.clone(),
                name: tc.name.clone(),
                input: tc.input.clone(),
                status: ToolCallStateStatus::Scheduled,
                scheduled_at: Some(now()),
                started_at: None,
                completed_at: None,
                result: None,
            })
            .collect();
        state.scheduled_tools = schedule;
        Ok(state)
    }

    fn start_tool_execution(&self) -> Result<TurnState, Box<CoreError>> {
        let needs_permission = self
            .state
            .tool_calls
            .iter()
            .any(|tc| tc.status == ToolCallStateStatus::WaitingPermission);
        let next_phase = if needs_permission {
            TurnPhase::AwaitingPermission
        } else {
            TurnPhase::ExecutingTools
        };

        let mut state = self.transition(next_phase)?;
        for tc in &mut state.tool_calls {
            if tc.status != ToolCallStateStatus::WaitingPermission {
                tc.status = ToolCallStateStatus::Running;
                tc.started_at = Some(now());
            }
        }
        Ok(state)
    }

    fn complete_tool(&self, tool_call_id: &ToolCallId, result: TurnToolCompletion) -> TurnState {
        let error_message = if result.success {
            None
        } else {
            Some(model_message_content_to_text(&result.content))
        };
        let mut state = self.state.clone();
        for tc in &mut state.tool_calls {
            if tc.id == *tool_call_id {
                tc.status = if result.success {
                    ToolCallStateStatus::Completed
                } else {
                    ToolCallStateStatus::Failed
                };
                tc.completed_at = Some(now());
                tc.result = Some(ToolResultState {
                    success: result.success,
                    content: result.content.clone(),
                    error: None,
                });
            }
        }
        state.tool_results.push(ToolResultState {
            success: result.success,
            content: result.content,
            error: if result.success {
                None
            } else {
                Some(TurnErrorState {
                    type_: "tool_error".to_string(),
                    message: error_message.unwrap_or_default(),
                    recoverable: true,
                })
            },
        });
        state
    }

    fn queue_pending_input(&self, input: PendingTurnInput) -> TurnState {
        let mut state = self.state.clone();
        state.pending_inputs.push(input);
        state
    }

    fn drain_pending_inputs(&self) -> DrainedTurnPendingInputs {
        let mut state = self.state.clone();
        state.pending_inputs = Vec::new();
        DrainedTurnPendingInputs {
            inputs: self.state.pending_inputs.clone(),
            state,
        }
    }

    fn request_permission(
        &self,
        request: PermissionRequestState,
    ) -> Result<TurnState, Box<CoreError>> {
        let mut state = self.transition(TurnPhase::AwaitingPermission)?;
        for tc in &mut state.tool_calls {
            if tc.id == request.tool_call_id {
                tc.status = ToolCallStateStatus::WaitingPermission;
            }
        }
        state.pending_permissions.push(request);
        Ok(state)
    }

    fn resolve_permission(
        &self,
        tool_call_id: &ToolCallId,
        decision: PermissionDecision,
        modified_input: Option<Value>,
    ) -> TurnState {
        let mut state = self.state.clone();
        for tc in &mut state.tool_calls {
            if tc.id == *tool_call_id {
                if decision == PermissionDecision::Deny {
                    tc.status = ToolCallStateStatus::PermissionDenied;
                }
                // `modifiedInput ?? tc.input`: null and undefined keep the input.
                if let Some(input) = modified_input.as_ref().filter(|input| !input.is_null()) {
                    tc.input = input.clone();
                }
            }
        }
        state
            .pending_permissions
            .retain(|p| p.tool_call_id != *tool_call_id);
        state.resolved_permissions.push(PermissionResultState {
            tool_call_id: tool_call_id.clone(),
            decision,
            reason: None,
            modified_input,
            resolved_at: now(),
        });
        state
    }

    fn aggregate_results(&self) -> Result<TurnState, Box<CoreError>> {
        self.transition(TurnPhase::AggregatingResults)
    }

    fn complete(
        &self,
        response: &str,
        result_type: Option<TurnResultType>,
    ) -> Result<TurnState, Box<CoreError>> {
        let mut state = self.transition(TurnPhase::Completing)?;
        state.final_response = Some(response.to_string());
        state.result_type = result_type.unwrap_or(TurnResultType::Success);
        state.completed_at = Some(now());
        Ok(state)
    }

    fn fail(&self, error: TurnErrorState) -> TurnState {
        let mut state = self.state.clone();
        state.phase = TurnPhase::Error;
        state.error = Some(error);
        state.completed_at = Some(now());
        state
    }

    fn get_next_phase(&self) -> TurnPhase {
        let TurnState {
            phase,
            tool_calls,
            streaming_content,
            ..
        } = &self.state;
        let phase = *phase;

        if phase == TurnPhase::Streaming && !tool_calls.is_empty() {
            return TurnPhase::SchedulingTools;
        }

        if phase == TurnPhase::Streaming && tool_calls.is_empty() && !streaming_content.is_empty() {
            return TurnPhase::Completing;
        }

        if phase == TurnPhase::ExecutingTools {
            let pending_tools = tool_calls
                .iter()
                .filter(|tc| {
                    tc.status == ToolCallStateStatus::Running
                        || tc.status == ToolCallStateStatus::WaitingPermission
                })
                .count();
            if pending_tools == 0 {
                return TurnPhase::AggregatingResults;
            }
        }

        if phase == TurnPhase::AggregatingResults {
            let failed_tools = tool_calls
                .iter()
                .filter(|tc| {
                    tc.status == ToolCallStateStatus::Failed
                        || tc.status == ToolCallStateStatus::PermissionDenied
                })
                .count();
            if failed_tools > 0 {
                return TurnPhase::Completing;
            }
            return TurnPhase::AwaitingModelResponse;
        }

        phase
    }

    fn is_complete(&self) -> bool {
        is_terminal_phase(self.state.phase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::interfaces::shared::create_tool_call_id;

    fn error_json(error: &CoreError) -> String {
        serde_json::to_string(&json!({
            "type": error.type_,
            "code": error.code,
            "message": error.message,
            "context": error.context,
            "recoverable": error.recoverable,
            "retryable": error.retryable,
        }))
        .unwrap()
    }

    fn create() -> TurnMachineImpl {
        TurnMachineImpl::create("sess_123".to_string(), 1, "Hello".to_string(), None, None)
    }

    fn started_machine() -> TurnMachineImpl {
        TurnMachineImpl::new(create().start().unwrap())
    }

    fn model_waiting_machine() -> TurnMachineImpl {
        TurnMachineImpl::new(
            started_machine()
                .start_model_request("claude", Vec::new())
                .unwrap(),
        )
    }

    fn call(id: &str, name: &str, input: Value) -> ToolCall {
        serde_json::from_value(json!({"id": id, "name": name, "input": input})).unwrap()
    }

    fn single_schedule(id: &str) -> ToolScheduleState {
        serde_json::from_value(json!({
            "items": [{"toolCallId": id, "dependencies": [], "canRunParallel": true}],
            "parallelGroups": [[id]],
            "executionOrder": [id],
        }))
        .unwrap()
    }

    fn text(value: &str) -> ModelMessageContent {
        ModelMessageContent::Text(value.to_string())
    }

    // tests/turn-machine.test.ts, "state transitions".
    #[test]
    fn state_transitions() {
        let machine = create();
        assert_eq!(machine.state.phase, TurnPhase::Idle);
        assert_eq!(machine.state.input, "Hello");
        assert_eq!(machine.start().unwrap().phase, TurnPhase::ProcessingInput);
        assert_eq!(
            started_machine()
                .start_model_request("claude", Vec::new())
                .unwrap()
                .phase,
            TurnPhase::AwaitingModelResponse
        );

        let tool_call_id = create_tool_call_id(Some("loop"));
        let streaming =
            TurnMachineImpl::new(model_waiting_machine().receive_model_response("").unwrap());
        let scheduled = TurnMachineImpl::new(
            streaming
                .schedule_tools(
                    &[call(&tool_call_id, "Read", json!({}))],
                    single_schedule(&tool_call_id),
                )
                .unwrap(),
        );
        let executing = TurnMachineImpl::new(scheduled.start_tool_execution().unwrap());
        let completed = TurnMachineImpl::new(executing.complete_tool(
            &tool_call_id,
            TurnToolCompletion {
                success: true,
                content: text("ok"),
            },
        ));
        let aggregating = TurnMachineImpl::new(completed.aggregate_results().unwrap());
        assert_eq!(
            aggregating
                .start_model_request("claude", Vec::new())
                .unwrap()
                .phase,
            TurnPhase::AwaitingModelResponse
        );

        let goodbye = model_waiting_machine().complete("Goodbye", None).unwrap();
        assert_eq!(goodbye.phase, TurnPhase::Completing);
        assert_eq!(goodbye.final_response.as_deref(), Some("Goodbye"));
        assert!(create().complete("test", None).is_err());
    }

    // tests/turn-machine.test.ts, "preserves structured tool result content".
    #[test]
    fn preserves_structured_tool_result_content() {
        let tool_call_id = create_tool_call_id(Some("image-result"));
        let image_content: ModelMessageContent = serde_json::from_value(json!([{
            "type": "image",
            "mediaType": "image/png",
            "dataUrl": "data:image/png;base64,aW1hZ2U=",
            "source": {"id": "read-image", "kind": "inline", "placeholder": "Read image"},
        }]))
        .unwrap();
        let streaming =
            TurnMachineImpl::new(model_waiting_machine().receive_model_response("").unwrap());
        let scheduled = TurnMachineImpl::new(
            streaming
                .schedule_tools(
                    &[call(&tool_call_id, "ReadImage", json!({}))],
                    single_schedule(&tool_call_id),
                )
                .unwrap(),
        );
        let executing = TurnMachineImpl::new(scheduled.start_tool_execution().unwrap());
        let completed = executing.complete_tool(
            &tool_call_id,
            TurnToolCompletion {
                success: true,
                content: image_content.clone(),
            },
        );
        assert_eq!(
            completed.tool_results.last().unwrap().content,
            image_content
        );
        assert_eq!(
            completed
                .tool_calls
                .last()
                .unwrap()
                .result
                .as_ref()
                .unwrap()
                .content,
            image_content
        );
    }

    // Pinned by lanes/t5/substrate_probe.ts (the "tm.*" lines).
    #[test]
    fn every_step_matches_the_original() {
        let created = TurnMachineImpl::create(
            "sess_123".to_string(),
            1,
            "Hello".to_string(),
            Some("trace_1".to_string()),
            Some("turn_1".to_string()),
        );
        let mut value = serde_json::to_value(&created.state).unwrap();
        value["startedAt"] = json!("object");
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            r#"{"id":"turn_1","sessionId":"sess_123","turnNumber":1,"phase":"idle","traceId":"trace_1","input":"Hello","streamingContent":"","toolCalls":[],"toolResults":[],"scheduledTools":{"items":[],"parallelGroups":[],"executionOrder":[]},"pendingInputs":[],"acceptsPendingInput":true,"pendingPermissions":[],"resolvedPermissions":[],"resultType":"success","startedAt":"object"}"#
        );
        assert_eq!(
            error_json(&created.complete("test", None).unwrap_err()),
            r#"{"type":"invalid_turn_phase","code":"INVALID_TURN_PHASE","message":"Cannot transition from idle to completing","context":{"current":"idle","target":"completing"},"recoverable":true,"retryable":false}"#
        );
        assert_eq!(
            error_json(
                &created
                    .start_model_request("claude", Vec::new())
                    .unwrap_err()
            ),
            r#"{"type":"invalid_turn_phase","code":"INVALID_TURN_PHASE","message":"Must be in ProcessingInput or AggregatingResults phase","context":{"current":"idle"},"recoverable":true,"retryable":false}"#
        );

        let started = TurnMachineImpl::new(created.start().unwrap());
        let message: ModelMessage =
            serde_json::from_value(json!({"role": "user", "content": "x"})).unwrap();
        let waiting = TurnMachineImpl::new(
            started
                .start_model_request("claude", vec![message])
                .unwrap(),
        );
        assert_eq!(
            serde_json::to_string(&waiting.state.model_request).unwrap(),
            r#"{"model":"claude","messages":[{"role":"user","content":"x"}]}"#
        );
        let once = TurnMachineImpl::new(waiting.receive_model_response("a").unwrap());
        assert_eq!(
            error_json(&once.receive_model_response("b").unwrap_err()),
            r#"{"type":"invalid_turn_phase","code":"INVALID_TURN_PHASE","message":"Cannot transition from streaming to streaming","context":{"current":"streaming","target":"streaming"},"recoverable":true,"retryable":false}"#
        );
        let streaming = TurnMachineImpl::new(waiting.receive_model_response("ab").unwrap());
        assert_eq!(streaming.state.streaming_content, "ab");
        assert_eq!(streaming.get_next_phase(), TurnPhase::Completing);

        let schedule: ToolScheduleState = serde_json::from_value(json!({
            "items": [], "parallelGroups": [["c1", "c2"]], "executionOrder": ["c1", "c2"]
        }))
        .unwrap();
        let scheduled = TurnMachineImpl::new(
            streaming
                .schedule_tools(
                    &[
                        call("c1", "Read", json!({"p": 1})),
                        call("c2", "Bash", json!({})),
                    ],
                    schedule,
                )
                .unwrap(),
        );
        let mut calls = serde_json::to_value(&scheduled.state.tool_calls).unwrap();
        for entry in calls.as_array_mut().unwrap() {
            assert!(entry["scheduledAt"].as_i64().unwrap() > 0);
            entry["scheduledAt"] = json!("object");
        }
        assert_eq!(
            serde_json::to_string(&calls).unwrap(),
            r#"[{"id":"c1","name":"Read","input":{"p":1},"status":"scheduled","scheduledAt":"object"},{"id":"c2","name":"Bash","input":{},"status":"scheduled","scheduledAt":"object"}]"#
        );
        assert_eq!(scheduled.get_next_phase(), TurnPhase::SchedulingTools);

        let statuses = |state: &TurnState| -> String {
            serde_json::to_string(
                &state
                    .tool_calls
                    .iter()
                    .map(|c| c.status)
                    .collect::<Vec<_>>(),
            )
            .unwrap()
        };
        let inputs = |state: &TurnState| -> String {
            serde_json::to_string(
                &state
                    .tool_calls
                    .iter()
                    .map(|c| &c.input)
                    .collect::<Vec<_>>(),
            )
            .unwrap()
        };
        let request: PermissionRequestState = serde_json::from_value(json!({
            "toolCallId": "c2", "toolName": "Bash", "riskLevel": "high", "requestedAt": 0
        }))
        .unwrap();
        let permission = TurnMachineImpl::new(scheduled.request_permission(request).unwrap());
        assert_eq!(
            statuses(&permission.state),
            r#"["scheduled","waiting_permission"]"#
        );
        assert_eq!(
            error_json(&permission.start_tool_execution().unwrap_err()),
            r#"{"type":"invalid_turn_phase","code":"INVALID_TURN_PHASE","message":"Cannot transition from awaiting_permission to awaiting_permission","context":{"current":"awaiting_permission","target":"awaiting_permission"},"recoverable":true,"retryable":false}"#
        );
        let resolved = permission.resolve_permission(
            &"c2".to_string(),
            PermissionDecision::Deny,
            Some(Value::Null),
        );
        assert_eq!(statuses(&resolved), r#"["scheduled","permission_denied"]"#);
        assert_eq!(inputs(&resolved), r#"[{"p":1},{}]"#);
        assert!(resolved.pending_permissions.is_empty());
        let mut resolutions = serde_json::to_value(&resolved.resolved_permissions).unwrap();
        resolutions[0]["resolvedAt"] = json!("object");
        assert_eq!(
            serde_json::to_string(&resolutions).unwrap(),
            r#"[{"toolCallId":"c2","decision":"deny","modifiedInput":null,"resolvedAt":"object"}]"#
        );
        let modified = scheduled.resolve_permission(
            &"c1".to_string(),
            PermissionDecision::Modify,
            Some(json!({"p": 2})),
        );
        assert_eq!(statuses(&modified), r#"["scheduled","scheduled"]"#);
        assert_eq!(inputs(&modified), r#"[{"p":2},{}]"#);

        let executing = TurnMachineImpl::new(scheduled.start_tool_execution().unwrap());
        assert_eq!(executing.state.phase, TurnPhase::ExecutingTools);
        assert_eq!(statuses(&executing.state), r#"["running","running"]"#);
        assert!(
            executing
                .state
                .tool_calls
                .iter()
                .all(|c| c.started_at.is_some())
        );
        assert_eq!(executing.get_next_phase(), TurnPhase::ExecutingTools);
        let done1 = TurnMachineImpl::new(executing.complete_tool(
            &"c1".to_string(),
            TurnToolCompletion {
                success: true,
                content: text("ok"),
            },
        ));
        let failure: ModelMessageContent = serde_json::from_value(json!([
            {"type": "text", "text": "boom"}, {"type": "text", "text": "!"}
        ]))
        .unwrap();
        let done2 = TurnMachineImpl::new(done1.complete_tool(
            &"c2".to_string(),
            TurnToolCompletion {
                success: false,
                content: failure,
            },
        ));
        assert_eq!(
            serde_json::to_string(&done2.state.tool_results).unwrap(),
            r#"[{"success":true,"content":"ok"},{"success":false,"content":[{"type":"text","text":"boom"},{"type":"text","text":"!"}],"error":{"type":"tool_error","message":"boom\n\n!","recoverable":true}}]"#
        );
        assert_eq!(statuses(&done2.state), r#"["completed","failed"]"#);
        assert_eq!(done2.get_next_phase(), TurnPhase::AggregatingResults);
        let aggregating = TurnMachineImpl::new(done2.aggregate_results().unwrap());
        assert_eq!(aggregating.get_next_phase(), TurnPhase::Completing);

        let pending: PendingTurnInput = serde_json::from_value(json!({
            "id": "in_1", "input": "more", "queuedAt": "1970-01-01T00:00:00.000Z",
            "traceId": "trace_1", "turnId": "turn_1"
        }))
        .unwrap();
        let queued = TurnMachineImpl::new(aggregating.queue_pending_input(pending));
        let drained = queued.drain_pending_inputs();
        assert_eq!(
            serde_json::to_string(&drained.inputs).unwrap(),
            r#"[{"id":"in_1","input":"more","queuedAt":"1970-01-01T00:00:00.000Z","traceId":"trace_1","turnId":"turn_1"}]"#
        );
        assert!(drained.state.pending_inputs.is_empty());
        let completed = aggregating
            .complete("bye", Some(TurnResultType::Cancelled))
            .unwrap();
        assert_eq!(completed.phase, TurnPhase::Completing);
        assert_eq!(completed.final_response.as_deref(), Some("bye"));
        assert_eq!(completed.result_type, TurnResultType::Cancelled);
        assert!(completed.completed_at.is_some());

        let failed = streaming.fail(TurnErrorState {
            type_: "x".to_string(),
            message: "m".to_string(),
            recoverable: false,
        });
        assert_eq!(failed.phase, TurnPhase::Error);
        assert_eq!(
            serde_json::to_string(&failed.error).unwrap(),
            r#"{"type":"x","message":"m","recoverable":false}"#
        );
        assert!(TurnMachineImpl::new(failed).is_complete());
        assert!(!streaming.is_complete());
    }
}
