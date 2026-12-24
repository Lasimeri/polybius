//! Port of `apps/zcode-cli/packages/tui/src/app-submit-controller.ts`: `useSubmitValue`, the input
//! box's submit callback. The submitted value is resolved and trimmed; an empty text sets the
//! empty-prompt status, a busy screen sends the text into the running turn, an idle one starts a
//! turn.
//!
//! Differences: the hook only keeps its callback, which is [`submit_value`]; it gives a
//! [`SubmitJob`] where the original waits: the host runs it on a thread of its own and hands the
//! answer to [`SubmitJob::finish`]. [`route_submitted_value`] is the decision alone.

use zc_contracts::interfaces::shared::TurnId;
use zc_shared::model_selection::ModelSelection;

use crate::app_model::{DraftAttachment, SubmitValueOptions};
use crate::app_submit::{
    ActiveTurnSubmit, IdleTurnSubmit, SubmitDuringActiveTurnInput, SubmitHost, SubmitIdleTurnInput,
    submit_during_active_turn, submit_idle_turn,
};
use crate::types::{
    TuiOptions, TuiRequestPermission, TuiSendInputResult, TuiSessionEventSink,
    TuiSubmitPromptResult,
};

/// Where a submitted value goes.
#[derive(Debug, Clone, PartialEq)]
pub enum SubmitRoute {
    /// Nothing to send: the status becomes the empty-prompt status.
    Empty,
    /// The screen is busy: `submitDuringActiveTurn` with this text and model.
    DuringActiveTurn {
        /// The trimmed text.
        text: String,
        /// The model the picker resolved.
        model_selection: Option<ModelSelection>,
    },
    /// The screen is idle: `submitIdleTurn` with this text and model.
    IdleTurn {
        /// The trimmed text.
        text: String,
        /// The model the picker resolved.
        model_selection: Option<ModelSelection>,
    },
}

/// `resolveSubmittedModel`: the model a picker command names.
pub type ResolveSubmittedModel<'a> = &'a dyn Fn(&str) -> Option<ModelSelection>;

/// The body of `useSubmitValue`'s callback up to the driver call.
pub fn route_submitted_value(
    submitted_value: &str,
    busy: bool,
    resolve_submitted_text: &dyn Fn(&str) -> String,
    resolve_submitted_model: Option<ResolveSubmittedModel<'_>>,
) -> SubmitRoute {
    let text = resolve_submitted_text(submitted_value).trim().to_string();
    let model_selection = resolve_submitted_model.and_then(|resolve| resolve(submitted_value));
    if text.is_empty() {
        return SubmitRoute::Empty;
    }
    if busy {
        SubmitRoute::DuringActiveTurn {
            text,
            model_selection,
        }
    } else {
        SubmitRoute::IdleTurn {
            text,
            model_selection,
        }
    }
}

/// What `useSubmitValue` is given besides the setters ([`SubmitHost`]).
#[derive(Clone, Copy)]
pub struct SubmitValueInput<'a> {
    /// `activeTurnId`.
    pub active_turn_id: Option<&'a TurnId>,
    /// `applySessionEvent`.
    pub apply_session_event: &'a TuiSessionEventSink,
    /// `busy`.
    pub busy: bool,
    /// `draftAttachmentsRef.current`.
    pub draft_attachments: &'a [DraftAttachment],
    /// `emptyPromptStatus`.
    pub empty_prompt_status: &'a str,
    /// `messageInsertIndex`.
    pub message_insert_index: f64,
    /// `options`.
    pub options: &'a TuiOptions,
    /// `requestPermission`.
    pub request_permission: &'a TuiRequestPermission,
    /// `resolveSubmittedText`.
    pub resolve_submitted_text: &'a dyn Fn(&str) -> String,
    /// `resolveSubmittedModel`.
    pub resolve_submitted_model: Option<ResolveSubmittedModel<'a>>,
}

/// A submitted value on its way.
pub enum SubmitJob {
    /// `submitDuringActiveTurn`.
    DuringActiveTurn(Box<ActiveTurnSubmit>),
    /// `submitIdleTurn`.
    IdleTurn(Box<IdleTurnSubmit>),
}

/// The answer of a [`SubmitJob`].
pub enum SubmitAnswer {
    /// Of `options.sendInput`.
    DuringActiveTurn(Result<TuiSendInputResult, String>),
    /// Of `options.submitPrompt`.
    IdleTurn(Result<TuiSubmitPromptResult, String>),
}

/// The callback of `useSubmitValue` up to the driver's `await`. `None`: nothing is sent.
pub fn submit_value(
    submitted_value: &str,
    options: SubmitValueOptions,
    input: &SubmitValueInput<'_>,
    host: &mut dyn SubmitHost,
) -> Option<SubmitJob> {
    let route = route_submitted_value(
        submitted_value,
        input.busy,
        input.resolve_submitted_text,
        input.resolve_submitted_model,
    );
    match route {
        SubmitRoute::Empty => {
            host.set_status(input.empty_prompt_status);
            None
        }
        SubmitRoute::DuringActiveTurn {
            text,
            model_selection,
        } => {
            let signal = host.turn_ref().current().cloned();
            submit_during_active_turn(
                SubmitDuringActiveTurnInput {
                    active_turn_id: input.active_turn_id.cloned(),
                    apply_session_event: input.apply_session_event.clone(),
                    draft_attachments: input.draft_attachments.to_vec(),
                    send_input: input.options.send_input.clone(),
                    request_permission: input.request_permission.clone(),
                    message_insert_index: input.message_insert_index,
                    signal,
                    text,
                    model_selection,
                },
                host,
            )
            .map(|submit| SubmitJob::DuringActiveTurn(Box::new(submit)))
        }
        SubmitRoute::IdleTurn {
            text,
            model_selection,
        } => Some(SubmitJob::IdleTurn(Box::new(submit_idle_turn(
            SubmitIdleTurnInput {
                apply_session_event: input.apply_session_event.clone(),
                draft_attachments: input.draft_attachments.to_vec(),
                submit_prompt: input.options.submit_prompt.clone(),
                request_permission: input.request_permission.clone(),
                submit_options: options,
                text,
                model_selection,
            },
            host,
        )))),
    }
}

impl SubmitJob {
    /// Sends the text or runs the turn (blocks).
    pub fn run(&self) -> SubmitAnswer {
        match self {
            SubmitJob::DuringActiveTurn(submit) => SubmitAnswer::DuringActiveTurn(submit.run()),
            SubmitJob::IdleTurn(submit) => SubmitAnswer::IdleTurn(submit.run()),
        }
    }

    /// What follows the `await`, with the answer of this job's [`SubmitJob::run`]. (The answer of
    /// the other kind of job cannot come from it and changes nothing.)
    pub fn finish(self, answer: SubmitAnswer, host: &mut dyn SubmitHost) {
        match (self, answer) {
            (SubmitJob::DuringActiveTurn(submit), SubmitAnswer::DuringActiveTurn(answer)) => {
                submit.finish(answer, host);
            }
            (SubmitJob::IdleTurn(submit), SubmitAnswer::IdleTurn(answer)) => {
                submit.finish(answer, host);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::permission_port::PermissionBrokerRequest;
    use zc_regex::JsRegex;
    use zc_rt::{CancelReason, CancelToken};

    use super::*;
    use crate::app_events::SetStateAction;
    use crate::app_model::{Message, QueuedInput};
    use crate::app_submit::TurnRef;
    use crate::types::tests::tui_options;

    type Trace = Arc<Mutex<Vec<Value>>>;

    fn say(trace: &Trace, row: Value) {
        trace.lock().unwrap().push(row);
    }

    /// The screen of the probe.
    struct Screen {
        trace: Trace,
        messages: Vec<Message>,
        queued: Vec<QueuedInput>,
        turn_ref: TurnRef,
    }

    impl Screen {
        fn say(&self, row: Value) {
            say(&self.trace, row);
        }
    }

    /// A result as the records write it: the members the probe's results have.
    fn result_value(result: &TuiSubmitPromptResult) -> Value {
        let mut value = json!({"response": result.response});
        if let Some(id) = &result.session_id {
            value["sessionId"] = json!(id);
        }
        if let Some(messages) = &result.restored_messages {
            value["restoredMessages"] = json!(messages);
        }
        value
    }

    fn result(value: &Value) -> TuiSubmitPromptResult {
        TuiSubmitPromptResult {
            response: value["response"].as_str().unwrap().to_string(),
            session_id: value["sessionId"].as_str().map(str::to_string),
            restored_messages: serde_json::from_value(value["restoredMessages"].clone()).unwrap(),
            ..TuiSubmitPromptResult::default()
        }
    }

    impl SubmitHost for Screen {
        fn apply_result(&mut self, result: TuiSubmitPromptResult, preserve_turn_state: bool) {
            self.say(json!([
                "applyResult",
                result_value(&result),
                preserve_turn_state
            ]));
        }
        fn set_busy(&mut self, busy: bool) {
            self.say(json!(["busy", busy]));
        }
        fn clear_draft_attachments(&mut self) {
            self.say(json!(["attachments", []]));
        }
        fn set_draft_value(&mut self, value: &str) {
            self.say(json!(["draft", value]));
        }
        fn set_last_error(&mut self, message: Option<&str>) {
            self.say(json!(["lastError", message]));
        }
        fn set_live_model_text(&mut self, text: &str) {
            self.say(json!(["live", text]));
        }
        fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
            self.messages = action.apply(std::mem::take(&mut self.messages));
            self.say(json!(["messages", self.messages]));
        }
        fn set_queued_inputs(&mut self, action: SetStateAction<Vec<QueuedInput>>) {
            self.queued = action.apply(std::mem::take(&mut self.queued));
            self.say(json!(["queued", self.queued]));
        }
        fn clear_selection(&mut self) {
            self.say(json!(["selection", null]));
        }
        fn clear_slash_selection(&mut self) {
            self.say(json!(["slash", null]));
        }
        fn set_status(&mut self, status: &str) {
            self.say(json!(["status", status]));
        }
        fn clear_status_details(&mut self) {
            self.say(json!(["details", []]));
        }
        fn turn_ref(&mut self) -> &mut TurnRef {
            &mut self.turn_ref
        }
    }

    /// The scripted side of a call into the options: its row, an event, a permission, an abort.
    struct Script {
        case: Value,
        trace: Trace,
    }

    impl Script {
        fn act(
            &self,
            call: &str,
            prompt: &Value,
            mut options: Value,
            signal: Option<&CancelToken>,
            on_event: Option<&TuiSessionEventSink>,
            request_permission: Option<&TuiRequestPermission>,
        ) -> Result<(), String> {
            options["signal"] = json!(signal.map(|_| "turn"));
            say(&self.trace, json!([call, prompt, options]));
            if self.case["events"] == true {
                let event: SessionEvent = serde_json::from_value(json!({
                    "id": "e1", "sessionId": "s", "type": "model_streaming",
                    "timestamp": "2026-01-01T00:00:00.000Z", "traceId": "t",
                    "sequenceNumber": 1, "payload": {}
                }))
                .unwrap();
                on_event.unwrap()(&event);
                let request: PermissionBrokerRequest = serde_json::from_value(json!({
                    "requestId": "r1", "sessionId": "s", "traceId": "t", "toolCallId": "c",
                    "toolName": "Write", "input": {}, "mode": "build", "ruleId": "r",
                    "riskLevel": "low", "reason": "r", "requestedAt": 0
                }))
                .unwrap();
                let answer = request_permission.unwrap()(&request, None);
                say(&self.trace, json!(["permission", answer.unwrap_err()]));
            }
            if self.case["aborts"] == true {
                signal.unwrap().cancel(CancelReason::User);
            }
            match self.case["throwsText"]
                .as_str()
                .or(self.case["fails"].as_str())
            {
                Some(message) => Err(message.to_string()),
                None => Ok(()),
            }
        }

        fn sent(&self) -> TuiSendInputResult {
            let answer = &self.case["answer"];
            match answer["kind"].as_str().unwrap() {
                "started_turn" => TuiSendInputResult::StartedTurn(result(&answer["result"])),
                "command_result" => TuiSendInputResult::CommandResult(result(&answer["result"])),
                _ => TuiSendInputResult::Steer(serde_json::from_value(answer.clone()).unwrap()),
            }
        }
    }

    fn options_of(script: &Arc<Script>) -> TuiOptions {
        let mut options = tui_options();
        let sender = Arc::clone(script);
        options.send_input =
            (script.case["sendInput"] != false).then(|| -> crate::types::TuiSendInput {
                Arc::new(move |prompt, options| {
                    let mut shown = json!({"delivery": options.delivery});
                    if let Some(turn) = &options.expected_turn_id {
                        shown["expectedTurnId"] = json!(turn);
                    }
                    sender.act(
                        "sendInput",
                        &json!(prompt),
                        shown,
                        options.abort_signal.as_ref(),
                        options.on_event.as_ref(),
                        options.request_permission.as_ref(),
                    )?;
                    Ok(sender.sent())
                })
            });
        let submitter = Arc::clone(script);
        options.submit_prompt = Arc::new(move |prompt, options| {
            submitter.act(
                "submitPrompt",
                &json!(prompt),
                json!({}),
                Some(&options.abort_signal),
                options.on_event.as_ref(),
                options.request_permission.as_ref(),
            )?;
            Ok(result(&submitter.case["answer"]))
        });
        options
    }

    #[test]
    fn a_submitted_value_does_what_the_record_says() {
        let ids = JsRegex::new(r"local-(user|compact)-\d+", "g").unwrap();
        let mut cases = 0;
        for line in include_str!("../../../lanes/t18/submit_probe.out").lines() {
            let record: Value =
                serde_json::from_str(line.strip_prefix("submit\t").unwrap()).unwrap();
            cases += 1;
            let case = &record["case"];
            let busy = case["busy"] == true;
            let trace = Trace::default();
            let mut messages = json!([
                {"role": "user", "content": "First"},
                {"role": "agent", "content": "Working", "streaming": true}
            ]);
            if case["compacting"] == true {
                messages.as_array_mut().unwrap().push(json!({
                    "role": "timeline", "content": "",
                    "timeline": {
                        "type": "context_compaction", "operationId": "o1", "status": "started"
                    }
                }));
            }
            let mut screen = Screen {
                trace: Arc::clone(&trace),
                messages: serde_json::from_value(messages).unwrap(),
                queued: Vec::new(),
                turn_ref: TurnRef::default(),
            };
            if case["waiting"] == true {
                let id = if case["same"] == true { "p1" } else { "p0" };
                screen.queued.push(QueuedInput {
                    id: id.to_string(),
                    text: "Earlier".to_string(),
                });
            }
            if busy && case["noTurn"] != true {
                screen.turn_ref.begin(CancelToken::new());
            }
            let script = Arc::new(Script {
                case: case.clone(),
                trace: Arc::clone(&trace),
            });
            let options = options_of(&script);
            let events = Arc::clone(&trace);
            let apply_session_event: TuiSessionEventSink =
                Arc::new(move |event| say(&events, json!(["event", event.id])));
            let request_permission: TuiRequestPermission =
                Arc::new(|request, _| Err(format!("asked {}", request.request_id)));
            let attachments: Vec<DraftAttachment> = if case["attachments"] == true {
                serde_json::from_value(json!([{
                    "type": "image", "id": 1, "mediaType": "image/png",
                    "dataUrl": "data:image/png;base64,AA==", "placeholder": "[Image 1]"
                }]))
                .unwrap()
            } else {
                Vec::new()
            };
            let resolve_text = |value: &str| case["resolved"].as_str().unwrap_or(value).to_string();
            let resolve_model = |_: &str| {
                Some(ModelSelection {
                    provider_id: "local".to_string(),
                    model_id: "m2".to_string(),
                    options: None,
                })
            };
            let active_turn_id = "t1".to_string();
            let input = SubmitValueInput {
                active_turn_id: busy.then_some(&active_turn_id),
                apply_session_event: &apply_session_event,
                busy,
                draft_attachments: &attachments,
                empty_prompt_status: "Type something.",
                message_insert_index: case["index"].as_f64().unwrap_or(1.0),
                options: &options,
                request_permission: &request_permission,
                resolve_submitted_text: &resolve_text,
                resolve_submitted_model: (case["model"] == true).then_some(&resolve_model),
            };
            let submit_options = SubmitValueOptions {
                abort_status: case["options"]["abortStatus"].as_str().map(str::to_string),
                preserve_selection: case["options"]["preserveSelection"].as_bool(),
            };
            let job = submit_value(
                case["text"].as_str().unwrap(),
                submit_options,
                &input,
                &mut screen,
            );
            let mut replaced = false;
            if let Some(job) = job {
                let answer = job.run();
                if case["clears"] == true {
                    screen.messages.clear();
                }
                if case["replaces"] == true {
                    screen.turn_ref.begin(CancelToken::new());
                    replaced = true;
                }
                job.finish(answer, &mut screen);
            }
            let turn = screen
                .turn_ref
                .current()
                .map(|_| if replaced { "other" } else { "own" });
            assert_eq!(json!(turn), record["turn"], "{case}");
            let shown = json!(*trace.lock().unwrap()).to_string();
            let shown: Value =
                serde_json::from_str(&ids.replace_all(&shown, "local-$1-N")).unwrap();
            // `submitIdleTurn` calls `applyResult` without its second argument.
            let mut expected = record["trace"].clone();
            for call in expected.as_array_mut().unwrap() {
                if call[0] == "applyResult" && call[2].is_null() {
                    call[2] = json!(false);
                }
            }
            assert_eq!(shown, expected, "{case}");
        }
        assert_eq!(cases, 153);
    }

    #[test]
    fn the_route_follows_text_and_busy() {
        let same = |value: &str| value.to_string();
        assert_eq!(
            route_submitted_value("   ", false, &same, None),
            SubmitRoute::Empty
        );
        assert_eq!(
            route_submitted_value(" hi ", true, &same, None),
            SubmitRoute::DuringActiveTurn {
                text: "hi".to_string(),
                model_selection: None
            }
        );
        assert_eq!(
            route_submitted_value("hi", false, &same, None),
            SubmitRoute::IdleTurn {
                text: "hi".to_string(),
                model_selection: None
            }
        );
    }
}
