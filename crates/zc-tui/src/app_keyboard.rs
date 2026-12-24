//! Port of `apps/zcode-cli/packages/tui/src/app-keyboard.ts`: which part of the screen a key goes
//! to, and what the keys of the whole screen do.
//!
//! Differences: the hook `useTuiKeyboardControls` is [`TuiKeyboardControls`], which keeps the two
//! references that live as long as the screen; the host calls [`TuiKeyboardControls::handle_key`]
//! for each key. What the hook is given (the state it reads, the setters, the calls) is the trait
//! [`TuiKeyboardHost`]. A setter whose value would not change is not called (React draws nothing
//! new for it either). Promises the original leaves alone (`void submitValue(..)`) are calls that
//! must not block. [`TuiKeyEvent`] has no `option`, `raw` or `eventType`: [`TuiKeyboardKey`] adds
//! them.

use std::cell::RefCell;

use crate::app_approval::answer_approval_key;
use crate::app_compact_timeline::latest_retryable_compact_command;
pub use crate::app_keyboard_helpers::{
    CTRL_C_EXIT_CONFIRMATION_WINDOW_MS, complete_effort_command, complete_mode_command,
    complete_model_command, complete_slash_command, create_ctrl_c_exit_guard, is_mode_switch_key,
    reset_ctrl_c_exit_guard, resolve_ctrl_c_exit_intent, should_handle_input_history_navigation,
};
use crate::app_keyboard_helpers::{
    CTRL_C_EXIT_PROMPT, CtrlCExitGuard, CtrlCExitIntent, PROMPT_DRAFT_CLEARED_STATUS,
    WorkflowExpansionAction, should_clear_prompt_draft_on_ctrl_c, workflow_expansion_action_for,
};
use crate::app_keyboard_suggestions::{
    SuggestionNavigationInput, handle_suggestion_navigation_key,
};
use crate::app_model::{
    ApprovalAnswer, ApprovalPrompt, EffortCommandSelectionState, Message,
    ModeCommandSelectionState, ModelCommandSelectionState, SelectionState, SlashCommand,
    SlashSelectionState, SubmitValueOptions,
};
use crate::app_selection_keyboard::{TuiKeyEvent, handle_selection_key};
use crate::app_sidebar_keyboard::{SidebarShortcutHost, handle_sidebar_shortcut_key};
use crate::app_sidebar_layout::SidebarSectionId;
use crate::app_sidebar_shortcut::{SidebarShortcutKey, SidebarShortcutState};
use crate::types::{TuiEffortOption, TuiModeOption, TuiModelOption};

/// The keys that scroll the view of a subagent; it uses up every other one.
const READ_ONLY_VIEW_KEYS: [&str; 8] = [
    "up", "down", "left", "right", "pageup", "pagedown", "home", "end",
];
/// Ctrl+V as a terminal sends it.
const RAW_CTRL_V: &str = "\x16";

/// `KeyEvent.eventType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KeyEventType {
    /// `press`.
    #[default]
    Press,
    /// `repeat`: the key is held.
    Repeat,
    /// `release`.
    Release,
}

/// `KeyEvent`: all that the screen reads of a key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TuiKeyboardKey {
    /// Name, Ctrl, Meta, Shift and the text the key produced.
    pub key: TuiKeyEvent,
    /// `option`: Option was held.
    pub option: bool,
    /// `raw`: what the terminal sent.
    pub raw: String,
    /// `eventType`.
    pub event_type: KeyEventType,
}

/// What the keyboard reads and calls (`UseTuiKeyboardControlsOptions`).
pub trait TuiKeyboardHost {
    /// Whether the view of a subagent is open (`readOnlyView`).
    fn read_only_view(&self) -> bool;
    /// `approvalQueue`.
    fn approval_queue(&self) -> &[ApprovalPrompt];
    /// `busy`: whether a turn runs.
    fn busy(&self) -> bool;
    /// `draftValue`.
    fn draft_value(&self) -> &str;
    /// `workflowExpansion.hasCards`; false without `workflowExpansion`.
    fn has_workflow_cards(&self) -> bool;
    /// `filteredEffortOptions`.
    fn filtered_effort_options(&self) -> &[TuiEffortOption];
    /// `filteredModeOptions`.
    fn filtered_mode_options(&self) -> &[TuiModeOption];
    /// `filteredModelOptions`.
    fn filtered_model_options(&self) -> &[TuiModelOption];
    /// `filteredSlashCommands`.
    fn filtered_slash_commands(&self) -> &[SlashCommand];
    /// `inputHistoryActive`: whether a recalled input is shown.
    fn input_history_active(&self) -> bool;
    /// `messages`.
    fn messages(&self) -> &[Message];
    /// `effortSelection`.
    fn effort_selection(&self) -> Option<EffortCommandSelectionState>;
    /// `modelSelection`.
    fn model_selection(&self) -> Option<ModelCommandSelectionState>;
    /// `modeSelection`.
    fn mode_selection(&self) -> Option<ModeCommandSelectionState>;
    /// `slashSelection`.
    fn slash_selection(&self) -> Option<SlashSelectionState>;
    /// `selection`.
    fn selection(&self) -> Option<&SelectionState>;

    /// `consumeKey`: nobody else gets the key.
    fn consume_key(&mut self);
    /// `readOnlyView.back`.
    fn back(&mut self);
    /// `abortControllerRef.current?.abort()`: the running turn ends; nothing without one.
    fn abort(&mut self);
    /// `copyCurrentSelection`: whether text was selected.
    fn copy_current_selection(&mut self) -> bool;
    /// `handleFileMentionKey`: whether the file list used the key.
    fn handle_file_mention_key(&mut self, key: &TuiKeyEvent) -> bool;
    /// `onExit`.
    fn on_exit(&mut self, code: i32);
    /// `pasteClipboardImage`.
    fn paste_clipboard_image(&mut self);
    /// `recallNextInput`.
    fn recall_next_input(&mut self);
    /// `recallPreviousInput`.
    fn recall_previous_input(&mut self);
    /// `approval.resolve(result)`. The host delivers the answer after the calls that follow for the
    /// same key: the requester that waits must not go on before them.
    fn answer_approval(&mut self, answer: ApprovalAnswer);
    /// `setApprovalQueue`.
    fn set_approval_queue(&mut self, queue: Vec<ApprovalPrompt>);
    /// `setDraftAttachments([])`.
    fn clear_draft_attachments(&mut self);
    /// `setDraftValue`.
    fn set_draft_value(&mut self, value: &str);
    /// `setEffortSelection`.
    fn set_effort_selection(&mut self, selection: Option<EffortCommandSelectionState>);
    /// `setModelSelection`.
    fn set_model_selection(&mut self, selection: Option<ModelCommandSelectionState>);
    /// `setModeSelection`.
    fn set_mode_selection(&mut self, selection: Option<ModeCommandSelectionState>);
    /// `setSlashSelection`.
    fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>);
    /// `setSelection`.
    fn set_selection(&mut self, selection: Option<SelectionState>);
    /// `setStatus`.
    fn set_status(&mut self, status: &str);
    /// `submitValue`.
    fn submit_value(&mut self, value: &str, options: Option<SubmitValueOptions>);
    /// `switchMode`.
    fn switch_mode(&mut self);
    /// `toggleSidebar`: whether the sidebar is shown now.
    fn toggle_sidebar(&mut self) -> bool;
    /// `toggleSidebarSection`: whether the section is unfolded now.
    fn toggle_sidebar_section(&mut self, section: SidebarSectionId) -> bool;
    /// `workflowExpansion.expandAll`.
    fn expand_all_workflow_cards(&mut self);
    /// `workflowExpansion.collapseAll`.
    fn collapse_all_workflow_cards(&mut self);
}

/// The screen's host as the sidebar's keys need it.
struct SidebarKeys<'a>(&'a mut dyn TuiKeyboardHost);

impl SidebarShortcutHost for SidebarKeys<'_> {
    fn consume_key(&mut self, _key: &SidebarShortcutKey) {
        self.0.consume_key();
    }

    fn set_status(&mut self, status: &str) {
        self.0.set_status(status);
    }

    fn toggle_sidebar(&mut self) -> bool {
        self.0.toggle_sidebar()
    }

    fn toggle_sidebar_section(&mut self, section: SidebarSectionId) -> bool {
        self.0.toggle_sidebar_section(section)
    }
}

/// A call an open selection makes, in its order.
enum SelectionCall {
    Status(String),
    Submit(String, Option<SubmitValueOptions>),
    Abort,
}

/// `useTuiKeyboardControls`: the first of two Ctrl-C and the armed keys of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TuiKeyboardControls {
    ctrl_c_exit_guard: CtrlCExitGuard,
    sidebar_shortcut: SidebarShortcutState,
}

impl TuiKeyboardControls {
    /// A key was pressed at `now_ms`. In this order: the view of a subagent, an approval, an open
    /// selection, the sidebar's keys, Ctrl-C, the other keys of the screen, the file list, the
    /// suggestion lists, the input history, the workflow cards, the draft.
    pub fn handle_key(
        &mut self,
        event: &TuiKeyboardKey,
        now_ms: i64,
        host: &mut dyn TuiKeyboardHost,
    ) {
        if event.event_type == KeyEventType::Release {
            return;
        }
        let key = &event.key;
        let name = key.name.as_str();
        if host.read_only_view() {
            reset_ctrl_c_exit_guard(&mut self.ctrl_c_exit_guard);
            if !self.handle_sidebar_key(event, now_ms, host) {
                read_only_view_key(key, host);
            }
            return;
        }
        if !host.approval_queue().is_empty() {
            reset_ctrl_c_exit_guard(&mut self.ctrl_c_exit_guard);
            host.consume_key();
            approval_key(key, now_ms, host);
            return;
        }
        if let Some(selection) = host.selection().cloned() {
            reset_ctrl_c_exit_guard(&mut self.ctrl_c_exit_guard);
            host.consume_key();
            selection_key(key, selection, host);
            return;
        }
        if self.handle_sidebar_key(event, now_ms, host) {
            reset_ctrl_c_exit_guard(&mut self.ctrl_c_exit_guard);
            return;
        }
        if name == "c" && key.ctrl {
            self.ctrl_c(now_ms, host);
            return;
        }
        reset_ctrl_c_exit_guard(&mut self.ctrl_c_exit_guard);
        if name == "y" && key.ctrl {
            host.consume_key();
            if !host.copy_current_selection() {
                host.set_status("No selected text to copy.");
            }
            return;
        }
        if name == "r"
            && key.ctrl
            && let Some(command) = latest_retryable_compact_command(host.messages())
        {
            host.consume_key();
            if host.busy() {
                host.set_status("Agent is still responding.");
                return;
            }
            let options = SubmitValueOptions {
                abort_status: None,
                preserve_selection: Some(true),
            };
            host.submit_value(&command, Some(options));
            return;
        }
        // Mode switching belongs to the composer, including while @ suggestions
        // are open; file completion must only receive the remaining Tab keys.
        if is_mode_switch_key(key) {
            host.consume_key();
            host.switch_mode();
            return;
        }
        if host.handle_file_mention_key(key) {
            host.consume_key();
            return;
        }
        if name == "tab" {
            host.consume_key();
            complete_suggestion(host);
            return;
        }
        if name == "escape" {
            host.consume_key();
            escape(host);
            return;
        }
        if suggestion_key(key, host) {
            return;
        }
        if matches!(name, "up" | "down")
            && should_handle_input_history_navigation(
                host.draft_value(),
                host.input_history_active(),
            )
        {
            host.consume_key();
            if name == "up" {
                host.recall_previous_input();
            } else {
                host.recall_next_input();
            }
            return;
        }
        // `+` / `-` unfold or fold all workflow cards: no card can be selected, so the keys can
        // only act on all of them. The keys and both gates (an empty draft, at least one card)
        // are all in the pure function, which is tested directly.
        let expansion =
            workflow_expansion_action_for(key, host.draft_value(), host.has_workflow_cards());
        if let Some(action) = expansion {
            host.consume_key();
            match action {
                WorkflowExpansionAction::Expand => host.expand_all_workflow_cards(),
                WorkflowExpansionAction::Collapse => host.collapse_all_workflow_cards(),
            }
            return;
        }
        if name == "u" && key.ctrl {
            host.consume_key();
            clear_draft(host);
            return;
        }
        if (name == "v" && (key.ctrl || key.meta)) || event.raw == RAW_CTRL_V {
            host.consume_key();
            host.paste_clipboard_image();
        }
    }

    fn handle_sidebar_key(
        &mut self,
        event: &TuiKeyboardKey,
        now_ms: i64,
        host: &mut dyn TuiKeyboardHost,
    ) -> bool {
        let key = SidebarShortcutKey {
            option: event.option,
            ..SidebarShortcutKey::from(&event.key)
        };
        handle_sidebar_shortcut_key(
            &key,
            now_ms as f64,
            &mut self.sidebar_shortcut,
            &mut SidebarKeys(host),
        )
    }

    /// Ctrl-C copies a selection, else clears the draft, else asks, else leaves.
    fn ctrl_c(&mut self, now_ms: i64, host: &mut dyn TuiKeyboardHost) {
        host.consume_key();
        if host.copy_current_selection() {
            reset_ctrl_c_exit_guard(&mut self.ctrl_c_exit_guard);
            return;
        }
        if should_clear_prompt_draft_on_ctrl_c(host.draft_value()) {
            reset_ctrl_c_exit_guard(&mut self.ctrl_c_exit_guard);
            clear_draft(host);
            return;
        }
        // A single Ctrl-C used to exit immediately, which made long sessions easy to lose.
        match resolve_ctrl_c_exit_intent(&mut self.ctrl_c_exit_guard, now_ms, None) {
            CtrlCExitIntent::ConfirmExit => {
                host.abort();
                host.on_exit(0);
            }
            CtrlCExitIntent::ShowPrompt => host.set_status(CTRL_C_EXIT_PROMPT),
        }
    }
}

/// A key while the view of a subagent is open.
fn read_only_view_key(key: &TuiKeyEvent, host: &mut dyn TuiKeyboardHost) {
    let name = key.name.as_str();
    if name == "escape" {
        host.consume_key();
        host.back();
    } else if matches!(name, "c" | "y") && key.ctrl {
        host.consume_key();
        host.copy_current_selection();
    } else if !READ_ONLY_VIEW_KEYS.contains(&name) {
        host.consume_key();
    }
}

/// A key while an approval waits.
fn approval_key(key: &TuiKeyEvent, now_ms: i64, host: &mut dyn TuiKeyboardHost) {
    let mut queue = host.approval_queue().to_vec();
    let mut statuses = Vec::new();
    let answer = answer_approval_key(key, &mut queue, &mut |status| statuses.push(status), now_ms);
    if let Some(answer) = answer {
        host.answer_approval(answer);
    }
    if queue != host.approval_queue() {
        host.set_approval_queue(queue);
    }
    for status in statuses {
        host.set_status(&status);
    }
}

/// A key while a selection is open.
fn selection_key(key: &TuiKeyEvent, selection: SelectionState, host: &mut dyn TuiKeyboardHost) {
    let mut next = Some(selection);
    let calls = RefCell::new(Vec::new());
    handle_selection_key(
        key,
        &mut next,
        &mut |status| calls.borrow_mut().push(SelectionCall::Status(status)),
        &mut |value, options| {
            calls
                .borrow_mut()
                .push(SelectionCall::Submit(value, options));
        },
        Some(&mut || calls.borrow_mut().push(SelectionCall::Abort)),
    );
    if next.as_ref() != host.selection() {
        host.set_selection(next);
    }
    for call in calls.into_inner() {
        match call {
            SelectionCall::Status(status) => host.set_status(&status),
            SelectionCall::Submit(value, options) => host.submit_value(&value, options),
            SelectionCall::Abort => host.abort(),
        }
    }
}

/// Tab: the first open list writes its option into the draft and closes.
fn complete_suggestion(host: &mut dyn TuiKeyboardHost) {
    let mut draft = String::new();
    let mut set = |value: &str| draft = value.to_string();
    if complete_model_command(
        host.filtered_model_options(),
        host.model_selection(),
        &mut set,
    ) {
        host.set_draft_value(&draft);
        host.set_model_selection(None);
    } else if complete_effort_command(
        host.filtered_effort_options(),
        host.effort_selection(),
        &mut set,
    ) {
        host.set_draft_value(&draft);
        host.set_effort_selection(None);
    } else if complete_mode_command(
        host.filtered_mode_options(),
        host.mode_selection(),
        &mut set,
    ) {
        host.set_draft_value(&draft);
        host.set_mode_selection(None);
    } else if complete_slash_command(
        host.filtered_slash_commands(),
        host.slash_selection(),
        &mut set,
    ) {
        host.set_draft_value(&draft);
        host.set_slash_selection(None);
    }
}

/// Escape: the first open list closes, else the running turn ends.
fn escape(host: &mut dyn TuiKeyboardHost) {
    if host.model_selection().is_some() {
        host.set_model_selection(None);
        host.set_status("Model suggestions dismissed.");
    } else if host.effort_selection().is_some() {
        host.set_effort_selection(None);
        host.set_status("Effort suggestions dismissed.");
    } else if host.mode_selection().is_some() {
        host.set_mode_selection(None);
        host.set_status("Mode suggestions dismissed.");
    } else if host.slash_selection().is_some() {
        host.set_slash_selection(None);
        host.set_status("Slash suggestions dismissed.");
    } else if host.busy() {
        host.abort();
        host.set_status("Pausing current output...");
    } else {
        host.set_status("No active output to pause. Press Ctrl-C twice to exit.");
    }
}

/// Up and Down in the open suggestion list; whether there was one.
fn suggestion_key(key: &TuiKeyEvent, host: &mut dyn TuiKeyboardHost) -> bool {
    let (mut effort, mut model) = (host.effort_selection(), host.model_selection());
    let (mut mode, mut slash) = (host.mode_selection(), host.slash_selection());
    let mut consumed = false;
    let handled = handle_suggestion_navigation_key(SuggestionNavigationInput {
        consume_key: &mut |_| consumed = true,
        effort_selection: &mut effort,
        filtered_effort_options: host.filtered_effort_options(),
        filtered_mode_options: host.filtered_mode_options(),
        filtered_model_options: host.filtered_model_options(),
        filtered_slash_commands: host.filtered_slash_commands(),
        key,
        model_selection: &mut model,
        mode_selection: &mut mode,
        slash_selection: &mut slash,
    });
    if model != host.model_selection() {
        host.set_model_selection(model);
    }
    if effort != host.effort_selection() {
        host.set_effort_selection(effort);
    }
    if mode != host.mode_selection() {
        host.set_mode_selection(mode);
    }
    if slash != host.slash_selection() {
        host.set_slash_selection(slash);
    }
    if consumed {
        host.consume_key();
    }
    handled
}

fn clear_draft(host: &mut dyn TuiKeyboardHost) {
    host.set_draft_value("");
    host.clear_draft_attachments();
    host.set_status(PROMPT_DRAFT_CLEARED_STATUS);
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_contracts::interfaces::permission_port::{
        PermissionBrokerRequest, PermissionBrokerResult,
    };
    use zc_rt::latch::{Deferred, deferred};

    use super::*;
    use crate::app_effort_command::tests::{components_record, selection_value};
    use crate::app_keyboard_helpers::tests::{efforts, models, selection, slash};
    use crate::app_mode_command::tui_mode_options;
    use crate::app_model::ApprovalDecision;
    use crate::app_selection_state::create_selection_state;
    use crate::types::{TuiSelection, TuiSelectionItem};

    /// The screen of the probe: the setters write its state, every call is a row of the trace.
    struct Screen {
        start: Value,
        trace: Vec<Value>,
        draft: String,
        approvals: Vec<ApprovalPrompt>,
        answers: Vec<Option<Deferred<PermissionBrokerResult>>>,
        selection: Option<SelectionState>,
        model: Option<SlashSelectionState>,
        effort: Option<SlashSelectionState>,
        mode: Option<SlashSelectionState>,
        slash: Option<SlashSelectionState>,
        messages: Vec<Message>,
        models: Vec<TuiModelOption>,
        efforts: Vec<TuiEffortOption>,
        modes: Vec<TuiModeOption>,
        commands: Vec<SlashCommand>,
        sidebar_shown: bool,
        folded: Vec<SidebarSectionId>,
    }

    fn request(index: usize) -> PermissionBrokerRequest {
        serde_json::from_value(json!({
            "requestId": format!("p{index}"),
            "sessionId": "s",
            "traceId": "t",
            "toolCallId": "c",
            "toolName": "Write",
            "input": {"file_path": "a"},
            "mode": "build",
            "ruleId": "r",
            "riskLevel": "low",
            "reason": "r",
            "requestedAt": 0
        }))
        .unwrap()
    }

    fn choice() -> TuiSelection {
        let item = |id: &str, command: &str, primary: &str| TuiSelectionItem {
            command: command.to_string(),
            disabled_reason: None,
            id: id.to_string(),
            input: None,
            keywords: Vec::new(),
            meta: None,
            pending: None,
            primary: primary.to_string(),
            secondary: None,
        };
        TuiSelection {
            empty_message: "E".to_string(),
            filterable: None,
            help: None,
            items: vec![item("i1", "/one", "One"), item("i2", "/two", "Two")],
            placement: None,
            prompt: "P".to_string(),
            selected_index: None,
            title: "T".to_string(),
        }
    }

    impl Screen {
        fn new(start: &Value) -> Screen {
            let empty = start["empty"] == true;
            let mut screen = Screen {
                start: start.clone(),
                trace: Vec::new(),
                draft: start["draft"].as_str().unwrap_or("").to_string(),
                approvals: Vec::new(),
                answers: Vec::new(),
                selection: (start["selection"] == true)
                    .then(|| create_selection_state(Some(choice())).unwrap()),
                model: selection(&start["model"]),
                effort: selection(&start["effort"]),
                mode: selection(&start["mode"]),
                slash: selection(&start["slash"]),
                messages: Vec::new(),
                models: models(),
                efforts: efforts(),
                modes: tui_mode_options()[..2].to_vec(),
                commands: slash(),
                sidebar_shown: true,
                folded: Vec::new(),
            };
            for index in 0..start["approvals"].as_u64().unwrap_or(0) as usize {
                let (resolve, answer) = deferred();
                screen.answers.push(Some(answer));
                screen.approvals.push(ApprovalPrompt {
                    question_state: None,
                    plan_review: None,
                    request: request(index),
                    resolve,
                    selected_decision: ApprovalDecision::AllowOnce,
                });
            }
            if start["compactFailed"] == true {
                screen.messages = serde_json::from_value(json!([{
                    "role": "timeline",
                    "content": "",
                    "timeline": {
                        "type": "context_compaction",
                        "operationId": "o1",
                        "status": "failed",
                        "command": "/compact keep"
                    }
                }]))
                .unwrap();
            }
            if empty {
                screen.models.clear();
                screen.efforts.clear();
                screen.modes.clear();
                screen.commands.clear();
            }
            screen
        }

        fn is(&self, name: &str) -> bool {
            self.start[name] == true
        }

        /// The state the setters of the trace write, by the name they have there.
        fn state(&self, name: &str) -> Value {
            match name {
                "approvals" => self
                    .approvals
                    .iter()
                    .map(|one| json!([one.request.request_id, one.selected_decision.as_str()]))
                    .collect(),
                "selection" => self
                    .selection
                    .as_ref()
                    .map_or(Value::Null, |one| json!([one.filter, one.selected_index])),
                "model" => selection_value(self.model),
                "effort" => selection_value(self.effort),
                "mode" => selection_value(self.mode),
                "slash" => selection_value(self.slash),
                _ => json!("not a compared setter"),
            }
        }

        fn traced(&mut self, name: &str) {
            self.trace.push(json!([name, self.state(name)]));
        }
    }

    impl TuiKeyboardHost for Screen {
        fn read_only_view(&self) -> bool {
            self.is("readOnly")
        }
        fn approval_queue(&self) -> &[ApprovalPrompt] {
            &self.approvals
        }
        fn busy(&self) -> bool {
            self.is("busy")
        }
        fn draft_value(&self) -> &str {
            &self.draft
        }
        fn has_workflow_cards(&self) -> bool {
            self.is("cards")
        }
        fn filtered_effort_options(&self) -> &[TuiEffortOption] {
            &self.efforts
        }
        fn filtered_mode_options(&self) -> &[TuiModeOption] {
            &self.modes
        }
        fn filtered_model_options(&self) -> &[TuiModelOption] {
            &self.models
        }
        fn filtered_slash_commands(&self) -> &[SlashCommand] {
            &self.commands
        }
        fn input_history_active(&self) -> bool {
            self.is("historyActive")
        }
        fn messages(&self) -> &[Message] {
            &self.messages
        }
        fn effort_selection(&self) -> Option<EffortCommandSelectionState> {
            self.effort
        }
        fn model_selection(&self) -> Option<ModelCommandSelectionState> {
            self.model
        }
        fn mode_selection(&self) -> Option<ModeCommandSelectionState> {
            self.mode
        }
        fn slash_selection(&self) -> Option<SlashSelectionState> {
            self.slash
        }
        fn selection(&self) -> Option<&SelectionState> {
            self.selection.as_ref()
        }
        fn consume_key(&mut self) {
            self.trace.push(json!(["consume"]));
        }
        fn back(&mut self) {
            self.trace.push(json!(["back"]));
        }
        fn abort(&mut self) {
            if self.is("inFlight") {
                self.trace.push(json!(["abort"]));
            }
        }
        fn copy_current_selection(&mut self) -> bool {
            self.trace.push(json!(["copy"]));
            self.is("copyable")
        }
        fn handle_file_mention_key(&mut self, key: &TuiKeyEvent) -> bool {
            self.trace.push(json!(["mention", key.name]));
            self.is("mention")
        }
        fn on_exit(&mut self, code: i32) {
            self.trace.push(json!(["exit", code]));
        }
        fn paste_clipboard_image(&mut self) {
            self.trace.push(json!(["paste"]));
        }
        fn recall_next_input(&mut self) {
            self.trace.push(json!(["next"]));
        }
        fn recall_previous_input(&mut self) {
            self.trace.push(json!(["previous"]));
        }
        fn answer_approval(&mut self, answer: ApprovalAnswer) {
            answer.deliver();
            for (index, slot) in self.answers.iter_mut().enumerate() {
                if let Some(waiting) = slot.take_if(|waiting| waiting.is_resolved()) {
                    let result = waiting.wait(&zc_rt::CancelToken::new()).unwrap();
                    self.trace.push(json!(["resolved", index, result.decision]));
                }
            }
        }
        fn set_approval_queue(&mut self, queue: Vec<ApprovalPrompt>) {
            self.approvals = queue;
            self.traced("approvals");
        }
        fn clear_draft_attachments(&mut self) {
            self.trace.push(json!(["attachments", []]));
        }
        fn set_draft_value(&mut self, value: &str) {
            self.draft = value.to_string();
            self.trace.push(json!(["draft", value]));
        }
        fn set_effort_selection(&mut self, selection: Option<EffortCommandSelectionState>) {
            self.effort = selection;
            self.traced("effort");
        }
        fn set_model_selection(&mut self, selection: Option<ModelCommandSelectionState>) {
            self.model = selection;
            self.traced("model");
        }
        fn set_mode_selection(&mut self, selection: Option<ModeCommandSelectionState>) {
            self.mode = selection;
            self.traced("mode");
        }
        fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>) {
            self.slash = selection;
            self.traced("slash");
        }
        fn set_selection(&mut self, selection: Option<SelectionState>) {
            self.selection = selection;
            self.traced("selection");
        }
        fn set_status(&mut self, status: &str) {
            self.trace.push(json!(["status", status]));
        }
        fn submit_value(&mut self, value: &str, options: Option<SubmitValueOptions>) {
            let options = options.map(|one| {
                assert_eq!(one.abort_status, None);
                json!({"preserveSelection": one.preserve_selection})
            });
            self.trace.push(json!(["submit", value, options]));
        }
        fn switch_mode(&mut self) {
            self.trace.push(json!(["switchMode"]));
        }
        fn toggle_sidebar(&mut self) -> bool {
            self.sidebar_shown = !self.sidebar_shown;
            self.trace.push(json!(["sidebar", self.sidebar_shown]));
            self.sidebar_shown
        }
        fn toggle_sidebar_section(&mut self, section: SidebarSectionId) -> bool {
            let folded = self.folded.contains(&section);
            if folded {
                self.folded.retain(|one| *one != section);
            } else {
                self.folded.push(section);
            }
            self.trace.push(json!(["section", section, folded]));
            folded
        }
        fn expand_all_workflow_cards(&mut self) {
            self.trace.push(json!(["expandAll"]));
        }
        fn collapse_all_workflow_cards(&mut self) {
            self.trace.push(json!(["collapseAll"]));
        }
    }

    fn keyboard_key(row: &Value) -> TuiKeyboardKey {
        let text = |name: &str| row[name].as_str().unwrap_or("").to_string();
        TuiKeyboardKey {
            key: TuiKeyEvent {
                name: text("name"),
                ctrl: row["ctrl"] == true,
                meta: row["meta"] == true,
                shift: row["shift"] == true,
                sequence: text("sequence"),
            },
            option: row["option"] == true,
            raw: text("raw"),
            event_type: match row["eventType"].as_str() {
                None => KeyEventType::Press,
                Some("release") => KeyEventType::Release,
                Some(other) => panic!("{other}"),
            },
        }
    }

    /// Every recorded key makes the recorded calls in the recorded order. A recorded setter call
    /// whose value is the one the state already has is left out of the comparison: the port does
    /// not make it (see the file's header). There are 8 of them.
    #[test]
    fn every_key_makes_the_recorded_calls() {
        let records = components_record("keyboard");
        assert_eq!(records.len(), 578);
        let mut unchanged = 0;
        for record in records {
            let mut controls = TuiKeyboardControls::default();
            let mut screen = Screen::new(&record["start"]);
            for row in record["rows"].as_array().unwrap() {
                screen.trace.clear();
                let expected: Vec<Value> = row["trace"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|call| call[1] != screen.state(call[0].as_str().unwrap()))
                    .cloned()
                    .collect();
                unchanged += row["trace"].as_array().unwrap().len() - expected.len();
                let at = 1_000_000 + row["at"].as_i64().unwrap();
                controls.handle_key(&keyboard_key(&row["key"]), at, &mut screen);
                assert_eq!(screen.trace, expected, "{} {}", record["label"], row["key"]);
                let consumed = screen.trace.contains(&json!(["consume"]));
                assert_eq!(row["used"], if consumed { "prevent stop" } else { "" });
            }
        }
        assert_eq!(unchanged, 8);
    }
}
