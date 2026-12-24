//! Port of `apps/zcode-cli/packages/tui/src/app.tsx`: `TuiApp`, the root of the interface: every
//! state of the screen, the hooks that change it, and the props of [`AppView`](crate::app_view).
//!
//! Differences: the component is [`TuiApp`], which the host draws with [`TuiApp::draw`] (the body
//! of the component with its effects) and reads with [`TuiApp::view`] (the props of `AppView`).
//! All states and refs are one struct behind one lock, since a turn, the session's events and the
//! terminal's theme write to them from threads of their own. Where the original waits for a
//! promise, the work is a [`TuiAppJob`] that the host runs on a thread of its own; it writes its
//! answer itself. No job starts, no turn is stopped and `onExit` is not called while the lock is
//! held. `getMainSessionId` and `hasCopyableSelection` are called under it: they must not call
//! back into the screen.
//!
//! What a callback of the original remembers from the draw it was made in is a [`DrawContext`]: a
//! turn applies its events and its answer with the texts, the workspace and the fallbacks of the
//! draw before its submit, and an input that is refused later is matched against the commands,
//! models and efforts of that draw, as is the draft an image is added to. `useMcpSidebarStatus` belongs to `AppView` in the original; its state is
//! kept here, as [`app_view`](crate::app_view::app_view) only takes its value.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use zc_contracts::config::index::SupportedLocale;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::todo::TodoItem;
use zc_i18n::get_zcode_copy;
use zc_i18n::types::TuiCopy;
use zc_rt::{CancelReason, CancelToken};
use zc_shared::zcode_protocol_v4::workflow_runs_reducer::WorkflowRunProgressEnvelope;

use crate::app_clipboard_image::{
    ClipboardImageHost, ClipboardImageRead, begin_clipboard_image_paste,
    finish_clipboard_image_paste,
};
use crate::app_copy::{SelectionCopyResult, selection_copy_status};
use crate::app_effort_command::EffortCommandController;
use crate::app_events::{SessionEventHandlers, SetStateAction};
use crate::app_file_mentions::{
    FileMentionController, FileMentionHost, FileMentionInputs, FileMentionQuery,
};
use crate::app_input::{
    filter_slash_commands, reconcile_effort_command_selection, reconcile_model_command_selection,
    reconcile_slash_selection,
};
use crate::app_input_history::{
    InputHistory, InputHistoryHost, InputHistoryRead, recall_next_input, recall_previous_input,
};
use crate::app_input_pane::{PromptInputEditor, StaleEditor};
use crate::app_keyboard::{TuiKeyboardControls, TuiKeyboardHost, TuiKeyboardKey};
use crate::app_mcp_status::{McpServersQuery, McpSidebarStatus};
use crate::app_mode::{TuiSetModeResult, next_tui_switchable_mode, switch_tui_mode};
use crate::app_mode_command::{
    TuiModeOption, filter_mode_options, mode_command_query, selected_mode_option,
};
use crate::app_model::{
    ApprovalAnswer, ApprovalPrompt, CacheStats, ContextUsage, DraftAttachment,
    EffortCommandSelectionState, Message, ModeCommandSelectionState, ModelCommandSelectionState,
    ModifiedFileStat, NetworkRequest, QueuedInput, SelectionState, SlashCommand,
    SlashSelectionState, SubmitValueOptions,
};
use crate::app_model_command::{ModelCatalogQuery, ModelCommandController};
use crate::app_permission::{
    TuiPermissionRequesterInput, apply_approval_queue_update, create_tui_permission_requester,
};
use crate::app_result::{
    TuiApplyResultHandlers, TuiApplyResultOptions, TuiResultFallback, apply_tui_result, locale_tag,
};
use crate::app_selection_keyboard::TuiKeyEvent;
use crate::app_selection_state::create_selection_state;
use crate::app_session_event_handler::{SessionEventApplierHook, SessionEventApplierInput};
use crate::app_sidebar_layout::{SidebarController, SidebarSectionId};
use crate::app_subagents::{SubagentItem, SubagentRead, Subagents, SubagentsOptions};
use crate::app_submit::{SubmitHost, TurnRef, append_agent_result};
use crate::app_submit_controller::{SubmitJob, SubmitValueInput, submit_value};
use crate::app_submit_resolver::{ComposerSubmission, resolve_composer_submitted_text};
use crate::app_theme_sync::TuiThemeSync;
use crate::app_view::{AppViewProps, mcp_servers_reader, open_subagent, shell_mouse_up};
use crate::app_workflow_controller::TuiWorkflowRuns;
use crate::app_workflow_events::WorkflowMirrorUpdater;
use crate::app_workflow_mirror::{TuiWorkflowCard, TuiWorkflowRunSeed};
use crate::app_workflow_seed::{WorkflowRunSeedingHost, WorkflowRunSeedingJob};
use crate::theme::{TuiThemeMode, set_active_tui_theme_mode};
use crate::types::{
    TuiEffortOption, TuiGetMainSessionId, TuiModelOption, TuiOptions, TuiRequestPermission,
    TuiSessionEventSink, TuiSetMode, TuiSubmitPromptResult,
};

/// Work that blocks: the host runs it on a thread of its own.
pub type TuiAppJob = Box<dyn FnOnce() + Send>;

/// What the interface needs from its host: the props of `TuiApp` besides the options, and what
/// React and the event loop do for the original.
#[derive(Clone)]
pub struct TuiAppHost {
    /// `copySelection` (blocks).
    pub copy_selection: Arc<dyn Fn() -> SelectionCopyResult + Send + Sync>,
    /// `hasCopyableSelection`.
    pub has_copyable_selection: Arc<dyn Fn() -> bool + Send + Sync>,
    /// `onExit`.
    pub on_exit: Arc<dyn Fn(i32) + Send + Sync>,
    /// Runs a job on a thread of its own.
    pub spawn: Arc<dyn Fn(TuiAppJob) + Send + Sync>,
    /// A state may have changed: the host draws again soon. Called from any thread.
    pub redraw: Arc<dyn Fn() + Send + Sync>,
    /// The wall time in milliseconds.
    pub now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
}

/// What the callbacks made in one draw remember of it.
struct DrawContext {
    copy: &'static TuiCopy,
    fallback: TuiResultFallback,
    get_main_session_id: Option<TuiGetMainSessionId>,
    workspace_directory: Option<String>,
    /// The lists `setDraftValue` matches a draft against. The commands are in the options.
    options: Arc<TuiOptions>,
    model_options: Arc<[TuiModelOption]>,
    effort_options: Arc<[TuiEffortOption]>,
}

impl DrawContext {
    /// `options.slashCommands ?? []`.
    fn slash_commands(&self) -> &[SlashCommand] {
        self.options.slash_commands.as_deref().unwrap_or_default()
    }
}

/// What happens once the lock is released.
enum After {
    /// The requester that waits for this answer goes on: after every setter of the key.
    Answer(ApprovalAnswer),
    /// `abortController.abort()`.
    Abort(CancelToken),
    /// `onExit(code)`.
    Exit(i32),
    Submit(SubmitJob, Arc<DrawContext>),
    ReadImage(ClipboardImageRead, Arc<DrawContext>),
    ReadHistory(InputHistoryRead),
    SetMode {
        previous: CollaborationMode,
        next: CollaborationMode,
        set_mode: TuiSetMode,
    },
    CopySelection(&'static TuiCopy),
    AskPaths(FileMentionQuery),
    AskModels(ModelCatalogQuery),
    AskMcpServers(McpServersQuery),
    SeedWorkflows(WorkflowRunSeedingJob, &'static TuiCopy),
    ReadSubagents(SubagentRead),
}

/// The states and refs of `TuiApp` and of its hooks.
struct State {
    host: TuiAppHost,
    options: Arc<TuiOptions>,
    drawn: Arc<DrawContext>,
    after: Vec<After>,

    messages: Vec<Message>,
    draft: String,
    draft_attachments: Vec<DraftAttachment>,
    busy: bool,
    mode: CollaborationMode,
    model: String,
    thought_level: String,
    locale: SupportedLocale,
    last_event: String,
    last_error: Option<String>,
    login_required: bool,
    status: String,
    status_details: Vec<String>,
    trace_id: Option<String>,
    active_turn_id: Option<String>,
    context_usage: ContextUsage,
    cache_stats: Option<CacheStats>,
    usage: Option<ModelUsageSummary>,
    todos: Vec<TodoItem>,
    network_requests: Vec<NetworkRequest>,
    modified_files: Vec<ModifiedFileStat>,
    live_model_text: String,
    queued_inputs: Vec<QueuedInput>,
    selection: Option<SelectionState>,
    slash_selection: Option<SlashSelectionState>,
    approval_queue: Vec<ApprovalPrompt>,
    input_cursor_to_end_version: i64,
    effort_options: Arc<[TuiEffortOption]>,

    workflow_runs: TuiWorkflowRuns,
    sidebar: SidebarController,
    subagents: Subagents,
    subagent_reads: Arc<Mutex<Vec<SubagentRead>>>,
    effort_command: EffortCommandController,
    model_command: ModelCommandController,
    mode_selection: Option<ModeCommandSelectionState>,
    file_mentions: FileMentionController,
    keyboard: TuiKeyboardControls,
    mcp_status: McpSidebarStatus,

    turn_ref: TurnRef,
    editor: Option<Box<dyn PromptInputEditor + Send>>,
    history: InputHistory,
    next_attachment_id: u64,
    assistant_message_ids_by_tool_call_id: HashMap<String, String>,
    modified_file_tool_call_ids: HashSet<String>,
    tool_names_by_id: HashMap<String, String>,
    apply_session_event: TuiSessionEventSink,
    request_permission: TuiRequestPermission,

    /// `filteredSlashCommands`, the filtered modes and the cards, as of the last draw.
    filtered_slash_commands: Vec<SlashCommand>,
    filtered_mode_options: Vec<TuiModeOption>,
    workflow_cards: BTreeMap<String, TuiWorkflowCard>,

    key_consumed: bool,
    #[cfg(test)]
    trace: Option<tests::Trace>,
}

fn copy_of(locale: SupportedLocale) -> &'static TuiCopy {
    &get_zcode_copy(Some(locale_tag(locale)), None).tui
}

fn subagents_options(options: &TuiOptions) -> SubagentsOptions {
    SubagentsOptions {
        get_main_session_id: options
            .get_main_session_id
            .clone()
            .unwrap_or_else(|| Arc::new(|| None)),
        read_subagents: options.read_subagents.clone(),
        read_subagent_transcript: options.read_subagent_transcript.clone(),
        workspace_directory: options.workspace_directory.clone(),
    }
}

/// The setters that only store a value.
macro_rules! setters {
    ($($put:ident, $field:ident: $type:ty, $slot:literal;)*) => {
        $(fn $put(&mut self, value: $type) {
            self.$field = value;
            self.note($slot);
        })*
    };
}

impl State {
    /// The states of the first draw.
    fn new(
        options: &Arc<TuiOptions>,
        host: TuiAppHost,
        terminal_width: f64,
        request_permission: TuiRequestPermission,
    ) -> State {
        // Startup sentinels are diagnostics, not user-visible transcript messages.
        let initial = options.initial_result.as_ref();
        let login_required = initial
            .and_then(|result| result.login_required)
            .or(options.login_required)
            .unwrap_or(false);
        let locale = options.locale.unwrap_or(SupportedLocale::EnUs);
        let copy = copy_of(locale);
        let mode = initial
            .and_then(|result| result.mode)
            .or(options.initial_mode)
            .unwrap_or(CollaborationMode::Build);
        let model = initial
            .and_then(|result| result.model.as_ref())
            .or(options.initial_model.as_ref())
            .map_or("unknown", String::as_str)
            .to_string();
        let selection = initial.and_then(|result| result.selection.as_ref());
        let status = match selection {
            Some(selection) => selection.prompt.clone(),
            None if login_required => copy.login_required.status.to_string(),
            None => copy.status.ready.to_string(),
        };
        let subagent_reads: Arc<Mutex<Vec<SubagentRead>>> = Arc::default();
        let reads = Arc::clone(&subagent_reads);
        let model_command = ModelCommandController::new(initial, options.model_options.as_deref());
        let effort_options: Arc<[TuiEffortOption]> = initial
            .and_then(|result| result.effort_options.as_deref())
            .or(options.effort_options.as_deref())
            .unwrap_or_default()
            .into();
        State {
            host,
            options: Arc::clone(options),
            drawn: Arc::new(DrawContext {
                copy,
                fallback: TuiResultFallback {
                    locale,
                    login_required,
                    mode,
                    model: model.clone(),
                },
                get_main_session_id: options.get_main_session_id.clone(),
                workspace_directory: options.workspace_directory.clone(),
                options: Arc::clone(options),
                model_options: model_command.shared_model_options(),
                effort_options: Arc::clone(&effort_options),
            }),
            after: Vec::new(),
            messages: initial.map_or_else(Vec::new, |result| {
                append_agent_result(Vec::new(), result, options.workspace_directory.as_deref())
            }),
            draft: String::new(),
            draft_attachments: Vec::new(),
            busy: false,
            mode,
            model,
            thought_level: initial
                .and_then(|result| result.thought_level.value_ref())
                .or(options.initial_thought_level.as_ref())
                .cloned()
                .unwrap_or_default(),
            locale,
            last_event: "idle".to_string(),
            last_error: None,
            login_required,
            status,
            status_details: Vec::new(),
            trace_id: None,
            active_turn_id: None,
            context_usage: ContextUsage::default(),
            cache_stats: None,
            usage: None,
            todos: Vec::new(),
            network_requests: Vec::new(),
            modified_files: Vec::new(),
            live_model_text: String::new(),
            queued_inputs: Vec::new(),
            selection: create_selection_state(selection.cloned()),
            slash_selection: None,
            approval_queue: Vec::new(),
            input_cursor_to_end_version: 0,
            effort_options,
            workflow_runs: TuiWorkflowRuns::default(),
            sidebar: SidebarController::new(terminal_width),
            subagents: Subagents::new(
                subagents_options(options),
                Arc::new(move |read| lock(&reads).push(read)),
            ),
            subagent_reads,
            effort_command: EffortCommandController::default(),
            model_command,
            mode_selection: None,
            file_mentions: FileMentionController::default(),
            keyboard: TuiKeyboardControls::default(),
            mcp_status: McpSidebarStatus::new(mcp_servers_reader(login_required, options)),
            turn_ref: TurnRef::default(),
            editor: None,
            history: InputHistory::default(),
            next_attachment_id: 1,
            assistant_message_ids_by_tool_call_id: HashMap::new(),
            modified_file_tool_call_ids: HashSet::new(),
            tool_names_by_id: HashMap::new(),
            // The first draw brings the real one.
            apply_session_event: Arc::new(|_| {}),
            request_permission,
            filtered_slash_commands: Vec::new(),
            filtered_mode_options: Vec::new(),
            workflow_cards: BTreeMap::new(),
            key_consumed: false,
            #[cfg(test)]
            trace: None,
        }
    }

    /// The setter of this state slot was called (the tests compare the calls with the record).
    fn note(&self, slot: &'static str) {
        #[cfg(test)]
        if let Some(trace) = &self.trace {
            let row = serde_json::json!(["set", slot, tests::slot_value(self, slot)]);
            lock(trace).push(row);
        }
        #[cfg(not(test))]
        let _ = slot;
    }

    setters! {
        put_draft_attachments, draft_attachments: Vec<DraftAttachment>, "draftAttachments";
        put_busy, busy: bool, "busy";
        put_mode, mode: CollaborationMode, "mode";
        put_model, model: String, "model";
        put_thought_level, thought_level: String, "thoughtLevel";
        put_locale, locale: SupportedLocale, "locale";
        put_last_event, last_event: String, "lastEvent";
        put_last_error, last_error: Option<String>, "lastError";
        put_login_required, login_required: bool, "loginRequired";
        put_status, status: String, "status";
        put_status_details, status_details: Vec<String>, "statusDetails";
        put_trace_id, trace_id: Option<String>, "traceId";
        put_active_turn_id, active_turn_id: Option<String>, "activeTurnId";
        put_context_usage, context_usage: ContextUsage, "contextUsage";
        put_cache_stats, cache_stats: Option<CacheStats>, "cacheStats";
        put_usage, usage: Option<ModelUsageSummary>, "usage";
        put_todos, todos: Vec<TodoItem>, "todos";
        put_network_requests, network_requests: Vec<NetworkRequest>, "networkRequests";
        put_modified_files, modified_files: Vec<ModifiedFileStat>, "modifiedFiles";
        put_live_model_text, live_model_text: String, "liveModelText";
        put_queued_inputs, queued_inputs: Vec<QueuedInput>, "queuedInputs";
        put_selection, selection: Option<SelectionState>, "selection";
        put_slash_selection, slash_selection: Option<SlashSelectionState>, "slashSelection";
        put_approval_queue, approval_queue: Vec<ApprovalPrompt>, "approvalQueue";
        put_effort_options, effort_options: Arc<[TuiEffortOption]>, "effortOptions";
        put_mode_selection, mode_selection: Option<ModeCommandSelectionState>,
            "modeCommand.selection";
    }

    fn put_messages(&mut self, action: SetStateAction<Vec<Message>>) {
        self.messages = action.apply(std::mem::take(&mut self.messages));
        self.note("messages");
    }

    /// `setDraftState`, with the ref that always holds the same text.
    fn put_draft(&mut self, value: &str) {
        self.draft = value.to_string();
        self.note("draft");
    }

    fn put_effort_selection(&mut self, selection: Option<EffortCommandSelectionState>) {
        self.effort_command.selection = selection;
        self.note("effortCommand.selection");
    }

    fn put_model_selection(&mut self, selection: Option<ModelCommandSelectionState>) {
        self.model_command.selection = selection;
        self.note("modelCommand.selection");
    }

    fn move_cursor_to_end(&mut self) {
        self.input_cursor_to_end_version += 1;
        self.note("inputCursorToEndVersion");
    }

    /// The slots of `useSubagents`, whose setters are its own.
    fn note_subagents(&self) {
        for slot in [
            "subagents.directory",
            "subagents.directoryError",
            "subagents.selected",
            "subagents.transcript",
            "subagents.error",
            "subagents.loading",
        ] {
            self.note(slot);
        }
    }

    /// The body of the component and the effects of its hooks. The subscription to the session's
    /// events and the theme are the caller's: they call the host.
    fn draw(&mut self, options: &Arc<TuiOptions>, terminal_width: f64) {
        let other_options = !Arc::ptr_eq(&self.options, options);
        if other_options {
            self.options = Arc::clone(options);
            self.subagents.set_options(subagents_options(options));
        }
        let copy = copy_of(self.locale);
        self.drawn = Arc::new(DrawContext {
            copy,
            fallback: TuiResultFallback {
                locale: self.locale,
                login_required: self.login_required,
                mode: self.mode,
                model: self.model.clone(),
            },
            get_main_session_id: options.get_main_session_id.clone(),
            workspace_directory: options.workspace_directory.clone(),
            options: Arc::clone(options),
            model_options: self.model_command.shared_model_options(),
            effort_options: Arc::clone(&self.effort_options),
        });
        self.sidebar.set_terminal_width(terminal_width);

        // The mirror of the running workflows: the shared reducer keeps it event by event, one
        // seeding fills it at a cold start; there is no second clock.
        if let Some(job) = self.workflow_runs.update(options) {
            self.after.push(After::SeedWorkflows(job, copy));
        }
        self.workflow_cards = self.workflow_runs.cards_by_tool_call_id();
        self.subagents.sync_main_session();
        self.note_subagents();

        self.filtered_slash_commands =
            filter_slash_commands(&self.draft, self.drawn.slash_commands());
        self.effort_command
            .update(&self.draft, &self.effort_options);
        let query = self
            .model_command
            .update(&self.draft, options.list_model_options.as_ref());
        self.after.extend(query.map(After::AskModels));
        self.note("modelCommand.selection");
        self.filtered_mode_options = filter_mode_options(&self.draft);

        let editor = self.editor.as_deref();
        let query = self.file_mentions.update(&FileMentionInputs {
            busy: self.busy,
            draft: &self.draft,
            editor: editor.map(|editor| editor as &dyn PromptInputEditor),
            list_workspace_path_suggestions: options.list_workspace_path_suggestions.as_ref(),
        });
        self.after.extend(query.map(After::AskPaths));
        self.note("fileMentions.state");
        let reader = mcp_servers_reader(self.login_required, options);
        let query = self.mcp_status.update(reader);
        self.after.extend(query.map(After::AskMcpServers));
    }

    /// [`State::edit_draft_as`] for a callback of the last draw.
    fn edit_draft(&mut self, value: &str) {
        let drawn = Arc::clone(&self.drawn);
        self.edit_draft_as(value, &drawn);
    }

    /// `setDraftValue` as the draw `drawn` made it: the draft is edited. An attachment whose
    /// placeholder is gone goes too, the walk through the history ends, and one list at most is
    /// open: that of the models, else of the efforts, else of the modes, else of the commands.
    /// The lists are those of that draw (the two `reconcileDraft` are its closures as well).
    fn edit_draft_as(&mut self, value: &str, drawn: &DrawContext) {
        self.put_draft(value);
        let mut attachments = std::mem::take(&mut self.draft_attachments);
        attachments.retain(|attachment| value.contains(attachment.placeholder()));
        self.put_draft_attachments(attachments);
        self.history = InputHistory::default();

        let selection = reconcile_model_command_selection(value, &drawn.model_options);
        let model = selection.is_some();
        self.put_model_selection(selection);
        let mut effort = false;
        if !model {
            let selection = reconcile_effort_command_selection(value, &drawn.effort_options);
            effort = selection.is_some();
            self.put_effort_selection(selection);
        }
        let mut mode = false;
        if !model && !effort {
            let selection = mode_command_query(value)
                .is_some()
                .then_some(ModeCommandSelectionState { selected_index: 0 });
            mode = selection.is_some();
            self.put_mode_selection(selection);
        }
        if model {
            self.put_effort_selection(None);
            self.put_mode_selection(None);
        } else if effort {
            self.put_model_selection(None);
            self.put_mode_selection(None);
        } else if mode {
            self.put_effort_selection(None);
            self.put_model_selection(None);
        }
        let slash = if model || effort || mode {
            None
        } else {
            reconcile_slash_selection(value, drawn.slash_commands())
        };
        self.put_slash_selection(slash);
    }

    /// `resolveSubmittedText`.
    fn resolve_submitted_text(&self, submitted_value: &str) -> String {
        let model_option = self.model_command.selected_option(submitted_value);
        let effort_option = match model_option {
            Some(_) => None,
            None => self.effort_command.selected_option(submitted_value),
        };
        let mode_option = if model_option.is_some() || effort_option.is_some() {
            None
        } else {
            let selected = self.mode_selection.map(|selection| {
                // A selection never lies before the first row.
                usize::try_from(selection.selected_index).unwrap_or(0)
            });
            selected_mode_option(submitted_value, selected, &self.filtered_mode_options)
        };
        resolve_composer_submitted_text(&ComposerSubmission {
            effort_option: effort_option.as_ref(),
            mode_option: mode_option.as_ref(),
            model_option: model_option.as_ref(),
            slash_commands: &self.filtered_slash_commands,
            slash_selection: self.slash_selection,
            submitted_value,
        })
    }

    /// `submitValue`.
    fn submit(&mut self, value: &str, options: Option<SubmitValueOptions>) {
        let text = self.resolve_submitted_text(value);
        let model_option = self.model_command.selected_option(value);
        let model_selection = model_option.map(|option| option.ref_);
        let drawn = Arc::clone(&self.drawn);
        let (tui_options, active_turn_id) =
            (Arc::clone(&self.options), self.active_turn_id.clone());
        let apply_session_event = Arc::clone(&self.apply_session_event);
        let request_permission = Arc::clone(&self.request_permission);
        let draft_attachments = self.draft_attachments.clone();
        let input = SubmitValueInput {
            active_turn_id: active_turn_id.as_ref(),
            apply_session_event: &apply_session_event,
            busy: self.busy,
            draft_attachments: &draft_attachments,
            empty_prompt_status: drawn.copy.input.type_prompt,
            message_insert_index: self.messages.len() as f64,
            options: &tui_options,
            request_permission: &request_permission,
            resolve_submitted_text: &|_| text.clone(),
            resolve_submitted_model: Some(&|_| model_selection.clone()),
        };
        let mut setters = Setters {
            state: self,
            drawn: &drawn,
        };
        let job = submit_value(value, options.unwrap_or_default(), &input, &mut setters);
        self.after
            .extend(job.map(|job| After::Submit(job, Arc::clone(&drawn))));
    }

    /// `copyCurrentSelection`.
    fn copy_selection(&mut self) -> bool {
        if !(self.host.has_copyable_selection)() {
            return false;
        }
        self.after.push(After::CopySelection(self.drawn.copy));
        true
    }

    fn toggle_section(&mut self, section: SidebarSectionId) -> bool {
        let unfolded = self.sidebar.toggle_sidebar_section(section);
        self.note("sidebar.state");
        unfolded
    }

    fn toggle_whole_sidebar(&mut self) -> bool {
        let shown = self.sidebar.toggle_sidebar();
        self.note("sidebar.state");
        shown
    }
}

/// The setters as a callback of one draw has them (`useTuiApplyResult`, `useSessionEventApplier`
/// and `useSubmitValue` get the same ones).
struct Setters<'a> {
    state: &'a mut State,
    drawn: &'a DrawContext,
}

impl SessionEventHandlers for Setters<'_> {
    fn set_active_turn_id(&mut self, turn_id: Option<String>) {
        self.state.put_active_turn_id(turn_id);
    }
    fn set_cache_stats(&mut self, action: SetStateAction<Option<CacheStats>>) {
        let next = action.apply(self.state.cache_stats.take());
        self.state.put_cache_stats(next);
    }
    fn set_context_usage(&mut self, action: SetStateAction<ContextUsage>) {
        let next = action.apply(self.state.context_usage);
        self.state.put_context_usage(next);
    }
    fn set_last_error(&mut self, message: Option<String>) {
        self.state.put_last_error(message);
    }
    fn set_live_model_text(&mut self, action: SetStateAction<String>) {
        let next = action.apply(std::mem::take(&mut self.state.live_model_text));
        self.state.put_live_model_text(next);
    }
    fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
        self.state.put_messages(action);
    }
    fn set_model(&mut self, model: String) {
        self.state.put_model(model);
    }
    fn set_thought_level(&mut self, level: String) {
        self.state.put_thought_level(level);
    }
    fn has_modified_files(&self) -> bool {
        true
    }
    fn set_modified_files(&mut self, action: SetStateAction<Vec<ModifiedFileStat>>) {
        let next = action.apply(std::mem::take(&mut self.state.modified_files));
        self.state.put_modified_files(next);
    }
    fn set_network_requests(&mut self, action: SetStateAction<Vec<NetworkRequest>>) {
        let next = action.apply(std::mem::take(&mut self.state.network_requests));
        self.state.put_network_requests(next);
    }
    fn set_queued_inputs(&mut self, action: SetStateAction<Vec<QueuedInput>>) {
        let next = action.apply(std::mem::take(&mut self.state.queued_inputs));
        self.state.put_queued_inputs(next);
    }
    fn set_status(&mut self, status: String) {
        self.state.put_status(status);
    }
    fn set_todos(&mut self, action: SetStateAction<Vec<TodoItem>>) {
        let next = action.apply(std::mem::take(&mut self.state.todos));
        self.state.put_todos(next);
    }
    fn set_usage(&mut self, action: SetStateAction<Option<ModelUsageSummary>>) {
        let next = action.apply(self.state.usage.take());
        self.state.put_usage(next);
    }
    fn has_workflow_mirror(&self) -> bool {
        true
    }
    fn set_workflow_mirror(&mut self, updater: WorkflowMirrorUpdater) {
        let runs = &mut self.state.workflow_runs;
        runs.set_mirror(SetStateAction::Update(updater));
        self.state.note("workflowRuns.mirror");
    }
    fn assistant_message_ids_by_tool_call_id(&mut self) -> &mut HashMap<String, String> {
        &mut self.state.assistant_message_ids_by_tool_call_id
    }
    fn modified_file_tool_call_ids(&mut self) -> Option<&mut HashSet<String>> {
        Some(&mut self.state.modified_file_tool_call_ids)
    }
    fn tool_names_by_id(&mut self) -> &mut HashMap<String, String> {
        &mut self.state.tool_names_by_id
    }
    fn workspace_directory(&self) -> Option<String> {
        self.drawn.workspace_directory.clone()
    }
    fn now_ms(&self) -> i64 {
        (self.state.host.now_ms)()
    }
}

impl SessionEventApplierInput for Setters<'_> {
    fn observe_session_event(&mut self, event: &SessionEvent) {
        self.state.subagents.on_event(event);
        self.state.note_subagents();
    }
    fn copy(&self) -> &'static TuiCopy {
        self.drawn.copy
    }
    fn get_main_session_id(&self) -> Option<String> {
        self.drawn
            .get_main_session_id
            .as_ref()
            .and_then(|get| get())
    }
    fn set_last_event(&mut self, event: String) {
        self.state.put_last_event(event);
    }
}

impl TuiApplyResultHandlers for Setters<'_> {
    fn set_effort_options(&mut self, options: Vec<TuiEffortOption>) {
        self.state.put_effort_options(options.into());
    }
    fn set_last_event(&mut self, event: String) {
        self.state.put_last_event(event);
    }
    fn set_locale(&mut self, locale: SupportedLocale) {
        self.state.put_locale(locale);
    }
    fn set_login_required(&mut self, login_required: bool) {
        self.state.put_login_required(login_required);
    }
    fn set_mode(&mut self, mode: CollaborationMode) {
        self.state.put_mode(mode);
    }
    fn set_model_options(&mut self, options: Vec<TuiModelOption>) {
        self.state.model_command.set_model_options(options);
        self.state.note("modelCommand.modelOptions");
    }
    fn set_selection(&mut self, selection: Option<SelectionState>) {
        self.state.put_selection(selection);
    }
    fn set_trace_id(&mut self, trace_id: Option<String>) {
        self.state.put_trace_id(trace_id);
    }
}

impl SubmitHost for Setters<'_> {
    fn apply_result(&mut self, result: TuiSubmitPromptResult, preserve_turn_state: bool) {
        let options = TuiApplyResultOptions {
            preserve_turn_state,
        };
        let drawn = self.drawn;
        apply_tui_result(&result, options, &drawn.fallback, self);
    }
    fn set_busy(&mut self, busy: bool) {
        self.state.put_busy(busy);
    }
    fn clear_draft_attachments(&mut self) {
        self.state.put_draft_attachments(Vec::new());
    }
    fn set_draft_value(&mut self, value: &str) {
        self.state.edit_draft_as(value, self.drawn);
    }
    fn set_last_error(&mut self, message: Option<&str>) {
        self.state.put_last_error(message.map(str::to_string));
    }
    fn set_live_model_text(&mut self, text: &str) {
        self.state.put_live_model_text(text.to_string());
    }
    fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
        self.state.put_messages(action);
    }
    fn set_queued_inputs(&mut self, action: SetStateAction<Vec<QueuedInput>>) {
        SessionEventHandlers::set_queued_inputs(self, action);
    }
    fn clear_selection(&mut self) {
        self.state.put_selection(None);
    }
    fn clear_slash_selection(&mut self) {
        self.state.put_slash_selection(None);
    }
    fn set_status(&mut self, status: &str) {
        self.state.put_status(status.to_string());
    }
    fn clear_status_details(&mut self) {
        self.state.put_status_details(Vec::new());
    }
    fn turn_ref(&mut self) -> &mut TurnRef {
        &mut self.state.turn_ref
    }
}

impl ClipboardImageHost for Setters<'_> {
    fn draft_value(&self) -> String {
        self.state.draft.clone()
    }
    fn input_editor(&mut self) -> Option<&mut dyn PromptInputEditor> {
        let editor = self.state.editor.as_deref_mut();
        editor.map(|editor| editor as &mut dyn PromptInputEditor)
    }
    fn next_attachment_id(&mut self) -> &mut u64 {
        &mut self.state.next_attachment_id
    }
    fn add_draft_attachment(&mut self, attachment: DraftAttachment) {
        let mut attachments = std::mem::take(&mut self.state.draft_attachments);
        attachments.push(attachment);
        self.state.put_draft_attachments(attachments);
    }
    fn set_draft_value(&mut self, value: &str) {
        self.state.edit_draft_as(value, self.drawn);
    }
    fn set_status(&mut self, status: &str) {
        self.state.put_status(status.to_string());
    }
    fn set_status_details(&mut self, details: Vec<String>) {
        self.state.put_status_details(details);
    }
}

impl InputHistoryHost for State {
    fn history(&mut self) -> &mut InputHistory {
        &mut self.history
    }
    fn draft(&self) -> String {
        self.draft.clone()
    }
    fn draft_attachments(&self) -> Vec<DraftAttachment> {
        self.draft_attachments.clone()
    }
    fn next_attachment_id(&mut self) -> &mut u64 {
        &mut self.next_attachment_id
    }
    fn set_draft_attachments(&mut self, attachments: Vec<DraftAttachment>) {
        self.put_draft_attachments(attachments);
    }
    fn set_draft_state(&mut self, value: &str) {
        self.put_draft(value);
    }
    fn set_draft_value(&mut self, value: &str) {
        self.edit_draft(value);
    }
    fn move_input_cursor_to_end(&mut self) {
        self.move_cursor_to_end();
    }
    fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>) {
        self.put_slash_selection(selection);
    }
    fn set_status(&mut self, status: &str) {
        self.put_status(status.to_string());
    }
    fn set_status_details(&mut self, details: Vec<String>) {
        self.put_status_details(details);
    }
}

impl FileMentionHost for State {
    fn draft(&self) -> String {
        self.draft.clone()
    }
    fn editor(&mut self) -> Option<&mut dyn PromptInputEditor> {
        let editor = self.editor.as_deref_mut();
        editor.map(|editor| editor as &mut dyn PromptInputEditor)
    }
    fn next_attachment_id(&mut self) -> u64 {
        let id = self.next_attachment_id;
        self.next_attachment_id += 1;
        id
    }
    fn draft_attachments(&self) -> Vec<DraftAttachment> {
        self.draft_attachments.clone()
    }
    fn set_draft_attachments(&mut self, attachments: Vec<DraftAttachment>) {
        self.put_draft_attachments(attachments);
    }
    fn set_draft_value(&mut self, value: &str) {
        self.edit_draft(value);
    }
    fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>) {
        self.put_slash_selection(selection);
    }
    fn set_status(&mut self, status: &str) {
        self.put_status(status.to_string());
    }
}

impl TuiKeyboardHost for State {
    fn read_only_view(&self) -> bool {
        self.subagents.selected().is_some()
    }
    fn approval_queue(&self) -> &[ApprovalPrompt] {
        &self.approval_queue
    }
    fn busy(&self) -> bool {
        self.busy
    }
    fn draft_value(&self) -> &str {
        &self.draft
    }
    fn has_workflow_cards(&self) -> bool {
        !self.workflow_cards.is_empty()
    }
    fn filtered_effort_options(&self) -> &[TuiEffortOption] {
        self.effort_command.filtered_options()
    }
    fn filtered_mode_options(&self) -> &[TuiModeOption] {
        &self.filtered_mode_options
    }
    fn filtered_model_options(&self) -> &[TuiModelOption] {
        self.model_command.filtered_options()
    }
    fn filtered_slash_commands(&self) -> &[SlashCommand] {
        &self.filtered_slash_commands
    }
    fn input_history_active(&self) -> bool {
        self.history.draft.is_some()
    }
    fn messages(&self) -> &[Message] {
        &self.messages
    }
    fn effort_selection(&self) -> Option<EffortCommandSelectionState> {
        self.effort_command.selection
    }
    fn model_selection(&self) -> Option<ModelCommandSelectionState> {
        self.model_command.selection
    }
    fn mode_selection(&self) -> Option<ModeCommandSelectionState> {
        self.mode_selection
    }
    fn slash_selection(&self) -> Option<SlashSelectionState> {
        self.slash_selection
    }
    fn selection(&self) -> Option<&SelectionState> {
        self.selection.as_ref()
    }
    fn consume_key(&mut self) {
        self.key_consumed = true;
        #[cfg(test)]
        if let Some(trace) = &self.trace {
            lock(trace).push(serde_json::json!(["consumed"]));
        }
    }
    fn back(&mut self) {
        self.subagents.back();
        self.note_subagents();
    }
    fn abort(&mut self) {
        let turn = self.turn_ref.current().cloned();
        self.after.extend(turn.map(After::Abort));
    }
    fn copy_current_selection(&mut self) -> bool {
        self.copy_selection()
    }
    fn handle_file_mention_key(&mut self, key: &TuiKeyEvent) -> bool {
        // The list is out of its place while the key works on the draft; nothing reads it then.
        let mut mentions = std::mem::take(&mut self.file_mentions);
        let used = mentions.handle_key(key, self);
        self.file_mentions = mentions;
        self.note("fileMentions.state");
        used
    }
    fn on_exit(&mut self, code: i32) {
        self.after.push(After::Exit(code));
    }
    fn paste_clipboard_image(&mut self) {
        let signal = self.turn_ref.current().cloned().unwrap_or_default();
        let options = Arc::clone(&self.options);
        let reader = options.read_clipboard_image.as_ref();
        let drawn = Arc::clone(&self.drawn);
        let busy = self.busy;
        let mut setters = Setters {
            state: self,
            drawn: &drawn,
        };
        let read = begin_clipboard_image_paste(busy, reader, signal, &mut setters);
        self.after
            .extend(read.map(|read| After::ReadImage(read, Arc::clone(&drawn))));
    }
    fn recall_next_input(&mut self) {
        let (options, copy) = (Arc::clone(&self.options), self.drawn.copy);
        let read = recall_next_input(options.recall_previous_input.as_ref(), copy, self);
        self.after.extend(read.map(After::ReadHistory));
    }
    fn recall_previous_input(&mut self) {
        let (options, copy) = (Arc::clone(&self.options), self.drawn.copy);
        let read = recall_previous_input(options.recall_previous_input.as_ref(), copy, self);
        self.after.extend(read.map(After::ReadHistory));
    }
    fn answer_approval(&mut self, answer: ApprovalAnswer) {
        self.after.push(After::Answer(answer));
    }
    fn set_approval_queue(&mut self, queue: Vec<ApprovalPrompt>) {
        self.put_approval_queue(queue);
    }
    fn clear_draft_attachments(&mut self) {
        self.put_draft_attachments(Vec::new());
    }
    fn set_draft_value(&mut self, value: &str) {
        self.edit_draft(value);
    }
    fn set_effort_selection(&mut self, selection: Option<EffortCommandSelectionState>) {
        self.put_effort_selection(selection);
    }
    fn set_model_selection(&mut self, selection: Option<ModelCommandSelectionState>) {
        self.put_model_selection(selection);
    }
    fn set_mode_selection(&mut self, selection: Option<ModeCommandSelectionState>) {
        self.put_mode_selection(selection);
    }
    fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>) {
        self.put_slash_selection(selection);
    }
    fn set_selection(&mut self, selection: Option<SelectionState>) {
        self.put_selection(selection);
    }
    fn set_status(&mut self, status: &str) {
        self.put_status(status.to_string());
    }
    fn submit_value(&mut self, value: &str, options: Option<SubmitValueOptions>) {
        self.submit(value, options);
    }
    /// `switchMode` up to its `await`: the next mode shows at once.
    fn switch_mode(&mut self) {
        let previous = self.mode;
        let Some(set_mode) = self.options.set_mode.clone() else {
            let (_, status) = switch_tui_mode(previous, None);
            self.put_status(status);
            return;
        };
        let next = next_tui_switchable_mode(previous);
        self.put_mode(next);
        self.after.push(After::SetMode {
            previous,
            next,
            set_mode,
        });
    }
    fn toggle_sidebar(&mut self) -> bool {
        self.toggle_whole_sidebar()
    }
    fn toggle_sidebar_section(&mut self, section: SidebarSectionId) -> bool {
        self.toggle_section(section)
    }
    fn expand_all_workflow_cards(&mut self) {
        self.workflow_runs.expand_all();
        self.note("workflowRuns.expandedRunIds");
    }
    fn collapse_all_workflow_cards(&mut self) {
        self.workflow_runs.collapse_all();
        self.note("workflowRuns.expandedRunIds");
    }
}

fn lock<T: ?Sized>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The state and its host, shared with the jobs and the callbacks.
struct Shared {
    host: TuiAppHost,
    state: Mutex<State>,
}

#[derive(Clone)]
struct Handle(Arc<Shared>);

impl Handle {
    /// Runs `change` with the state; what it asks for happens after the lock is released.
    fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let result = self.change_quietly(change);
        (self.0.host.redraw)();
        result
    }

    /// [`Handle::change`] without a redraw: for the draw itself.
    fn change_quietly<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let (result, after) = {
            let mut state = lock(&self.0.state);
            let result = change(&mut state);
            let reads = std::mem::take(&mut *lock(&state.subagent_reads));
            state
                .after
                .extend(reads.into_iter().map(After::ReadSubagents));
            (result, std::mem::take(&mut state.after))
        };
        for after in after {
            self.run(after);
        }
        result
    }

    fn spawn(&self, work: impl FnOnce(&Handle) + Send + 'static) {
        let app = self.clone();
        (self.0.host.spawn)(Box::new(move || work(&app)));
    }

    fn run(&self, after: After) {
        match after {
            After::Answer(answer) => answer.deliver(),
            After::Abort(turn) => {
                turn.cancel(CancelReason::User);
            }
            After::Exit(code) => (self.0.host.on_exit)(code),
            After::Submit(job, drawn) => self.spawn(move |app| {
                let answer = job.run();
                app.change(|state| {
                    let drawn = &*drawn;
                    job.finish(answer, &mut Setters { state, drawn });
                });
            }),
            After::ReadImage(read, drawn) => self.spawn(move |app| {
                let answer = read.read();
                app.change(|state| {
                    let drawn = &*drawn;
                    finish_clipboard_image_paste(answer, &mut Setters { state, drawn });
                });
            }),
            After::ReadHistory(read) => self.spawn(move |app| {
                let answer = read.read();
                app.change(|state| read.finish(answer, state));
            }),
            After::SetMode {
                previous,
                next,
                set_mode,
            } => self.spawn(move |app| {
                let answer = set_mode(next);
                app.change(|state| finish_mode_switch(state, previous, &answer));
            }),
            After::CopySelection(copy) => self.spawn(move |app| {
                let result = (app.0.host.copy_selection)();
                let shown = selection_copy_status(&result, &copy.copy);
                app.change(|state| {
                    if let Some(status) = shown.status.filter(|status| !status.is_empty()) {
                        state.put_status(status);
                    }
                    if let Some(details) = shown.details {
                        state.put_status_details(details);
                    }
                });
            }),
            After::AskPaths(query) => self.spawn(move |app| {
                let answer = query.ask();
                app.change(|state| {
                    state.file_mentions.settle(&query, answer);
                    state.note("fileMentions.state");
                });
            }),
            After::AskModels(query) => self.spawn(move |app| {
                let answer = query.ask();
                app.change(|state| {
                    state.model_command.settle(&query, answer);
                    state.note("modelCommand.modelOptions");
                });
            }),
            After::AskMcpServers(query) => self.spawn(move |app| {
                let answer = query.ask();
                let now_ms = (app.0.host.now_ms)() as f64;
                app.change(|state| state.mcp_status.settle(&query, answer, now_ms));
            }),
            After::SeedWorkflows(job, copy) => self.spawn(move |app| {
                job.run(&SeedingHost { app, copy });
            }),
            After::ReadSubagents(read) => self.spawn(move |app| {
                let result = read();
                app.change(|state| {
                    state.subagents.settle(result);
                    state.note_subagents();
                });
            }),
        }
    }
}

/// What follows the `await` of `switchMode`: the session's mode, or the one before the switch.
fn finish_mode_switch(
    state: &mut State,
    previous: CollaborationMode,
    answer: &Result<TuiSetModeResult, String>,
) {
    let (mode, status) = switch_tui_mode(previous, Some(&mut |_| answer.clone()));
    state.put_mode(mode);
    state.put_status(status);
}

/// What the seeding of the workflow runs writes to.
struct SeedingHost<'a> {
    app: &'a Handle,
    copy: &'static TuiCopy,
}

impl WorkflowRunSeedingHost for SeedingHost<'_> {
    fn copy(&self) -> &'static TuiCopy {
        self.copy
    }
    fn known_run_ids(&self) -> HashSet<String> {
        lock(&self.app.0.state).workflow_runs.known_run_ids()
    }
    fn replay(&self, envelopes: Vec<WorkflowRunProgressEnvelope>) {
        self.app.change(|state| {
            state.workflow_runs.replay(&envelopes);
            state.note("workflowRuns.mirror");
        });
    }
    fn seed(&self, seeds: Vec<TuiWorkflowRunSeed>) {
        self.app.change(|state| {
            state.workflow_runs.seed(&seeds);
            state.note("workflowRuns.mirror");
        });
    }
    fn set_messages(&self, action: SetStateAction<Vec<Message>>) {
        self.app.change(|state| state.put_messages(action));
    }
}

/// The requester of the turns: it writes to the screen as long as there is one.
fn permission_requester(app: &Weak<Shared>, host: &TuiAppHost) -> TuiRequestPermission {
    let (queue, status) = (Weak::clone(app), Weak::clone(app));
    let ask = create_tui_permission_requester(TuiPermissionRequesterInput {
        set_approval_queue: Arc::new(move |update| {
            if let Some(app) = queue.upgrade() {
                Handle(app).change(|state| {
                    let mut queue = std::mem::take(&mut state.approval_queue);
                    apply_approval_queue_update(&mut queue, update);
                    state.put_approval_queue(queue);
                });
            }
        }),
        set_status: Arc::new(move |text| {
            if let Some(app) = status.upgrade() {
                Handle(app).change(|state| state.put_status(text));
            }
        }),
        now_ms: Arc::clone(&host.now_ms),
    });
    Arc::new(move |request, options| {
        let cancel = options.and_then(|options| options.cancel.clone());
        ask(request.clone(), &cancel.unwrap_or_default()).map_err(|error| error.to_string())
    })
}

/// `TuiApp`.
pub struct TuiApp {
    app: Handle,
    theme: TuiThemeSync,
    /// Where the active mode goes: the root says so when it is not the process's.
    pub(crate) set_active_theme: fn(TuiThemeMode),
    session_events: SessionEventApplierHook,
}

impl TuiApp {
    /// The interface before its first draw, in a terminal `terminal_width` columns wide.
    pub fn new(options: &Arc<TuiOptions>, host: TuiAppHost, terminal_width: f64) -> TuiApp {
        let theme = TuiThemeSync::new(options.initial_theme_mode, Arc::clone(&host.redraw));
        let app = Arc::new_cyclic(|app| Shared {
            state: Mutex::new(State::new(
                options,
                host.clone(),
                terminal_width,
                permission_requester(app, &host),
            )),
            host,
        });
        TuiApp {
            app: Handle(app),
            theme,
            set_active_theme: set_active_tui_theme_mode,
            session_events: SessionEventApplierHook::default(),
        }
    }

    /// The screen draws with these options: brings every list up to date and runs the effects.
    /// After it [`TuiApp::view`] has the props.
    pub fn draw(&mut self, options: &Arc<TuiOptions>, terminal_width: f64) {
        self.theme.sync(options, self.set_active_theme);
        let drawn = self.app.change_quietly(|state| {
            state.draw(options, terminal_width);
            Arc::clone(&state.drawn)
        });
        // The state keeps the callback, so the callback must not keep the state.
        let app = Arc::downgrade(&self.app.0);
        let apply_session_event = self.session_events.update_with(
            options.subscribe_session_events.as_ref(),
            Arc::new(move |apply| {
                if let Some(app) = app.upgrade() {
                    let drawn = &*drawn;
                    Handle(app).change(|state| apply(&mut Setters { state, drawn }));
                }
            }),
        );
        lock(&self.app.0.state).apply_session_event = apply_session_event;
    }

    /// The screen goes: every subscription ends, no list is asked for any more.
    pub fn stop(&mut self) {
        self.theme.stop();
        self.app.change_quietly(|state| {
            state.workflow_runs.stop();
            state.model_command.stop();
            state.file_mentions.stop();
            state.mcp_status.stop();
        });
        self.session_events.stop();
    }

    /// Shows the props of `AppView` as of the last draw. `show` must not call the interface.
    pub fn view<R>(&self, show: impl FnOnce(&AppViewProps<'_>) -> R) -> R {
        let state = &*lock(&self.app.0.state);
        show(&AppViewProps {
            subagents: Some(&state.subagents),
            active_turn_id: state.active_turn_id.as_deref(),
            approval_queue: &state.approval_queue,
            busy: state.busy,
            cache_stats: state.cache_stats,
            context_usage: state.context_usage,
            copy: state.drawn.copy,
            draft: &state.draft,
            effort_options: state.effort_command.filtered_options(),
            effort_selection: state.effort_command.selection,
            file_mention: state.file_mentions.state.as_ref(),
            input_cursor_to_end_version: state.input_cursor_to_end_version,
            last_error: state.last_error.as_deref(),
            last_event: &state.last_event,
            login_required: state.login_required,
            live_model_text: &state.live_model_text,
            mcp_status: state.mcp_status.state(),
            mode: state.mode.as_str(),
            mode_options: &state.filtered_mode_options,
            mode_selection: state.mode_selection,
            model: &state.model,
            modified_files: &state.modified_files,
            model_options: state.model_command.filtered_options(),
            model_selection: state.model_command.selection,
            messages: &state.messages,
            network_requests: &state.network_requests,
            options: &state.options,
            queued_inputs: &state.queued_inputs,
            selection: state.selection.as_ref(),
            sidebar_layout: state.sidebar.layout(),
            sidebar_sections: state.sidebar.sections(),
            slash_commands: &state.filtered_slash_commands,
            slash_selection: state.slash_selection,
            status: &state.status,
            status_details: &state.status_details,
            thought_level: &state.thought_level,
            todos: &state.todos,
            trace_id: state.trace_id.as_deref(),
            terminal_width: state.sidebar.terminal_width(),
            usage: state.usage.as_ref(),
            workflow_cards_by_tool_call_id: Some(&state.workflow_cards),
            expanded_workflow_run_ids: Some(state.workflow_runs.expanded_run_ids()),
        })
    }

    /// `editorRef.current`: the editor of the input box, once it exists.
    pub fn set_editor(&self, editor: Option<Box<dyn PromptInputEditor + Send>>) {
        self.app.change_quietly(|state| state.editor = editor);
    }

    /// `useTuiKeyboardControls`: a key was pressed at `now_ms`. Gives whether it was used up
    /// (`preventDefault`); any other key is the editor's.
    pub fn handle_key(&self, event: &TuiKeyboardKey, now_ms: i64) -> bool {
        self.app.change(|state| {
            state.key_consumed = false;
            let mut keyboard = state.keyboard;
            keyboard.handle_key(event, now_ms, state);
            state.keyboard = keyboard;
            state.key_consumed
        })
    }

    /// `setDraftValue`: the text of the editor changed.
    pub fn set_draft_value(&self, value: &str) {
        self.app.change(|state| state.edit_draft(value));
    }

    /// `submitValue`.
    pub fn submit_value(&self, value: &str, options: Option<SubmitValueOptions>) {
        self.app.change(|state| state.submit(value, options));
    }

    /// `copyCurrentSelection`: whether there is a selected text; its copy ends in the status.
    pub fn copy_current_selection(&self) -> bool {
        self.app.change(State::copy_selection)
    }

    /// `toggleSidebar`: whether the sidebar shows now.
    pub fn toggle_sidebar(&self) -> bool {
        self.app.change(State::toggle_whole_sidebar)
    }

    /// `toggleSidebarSection`: whether the section is unfolded now.
    pub fn toggle_sidebar_section(&self, section: SidebarSectionId) -> bool {
        self.app.change(|state| state.toggle_section(section))
    }

    /// `subagents`: the calls of the controller (`back`, `loadMore`, `refreshDirectory`).
    pub fn with_subagents<R>(&self, call: impl FnOnce(&mut Subagents) -> R) -> R {
        self.app.change(|state| {
            let result = call(&mut state.subagents);
            state.note_subagents();
            result
        })
    }

    /// A subagent was chosen in the sidebar ([`open_subagent`]).
    pub fn open_subagent(&self, item: SubagentItem) {
        // The transcript is asked for first, then the sidebar closes; one redraw shows both.
        let layout = self.app.change_quietly(|state| {
            let layout = state.sidebar.layout();
            open_subagent(Some(&mut state.subagents), item, &layout, None);
            state.note_subagents();
            layout
        });
        self.app.change(|state| {
            if layout.overlay {
                state.toggle_whole_sidebar();
            }
        });
    }

    /// The mouse button was released over the screen ([`shell_mouse_up`]).
    pub fn mouse_up(&self) -> Result<(), StaleEditor> {
        // The copy is asked for before the editor gets the focus, and it waits for the lock.
        let copies = self.copy_current_selection();
        self.app.change(|state| {
            let read_only = state.subagents.selected().is_some();
            let mut editor = state.editor.take();
            let focused = shell_mouse_up(
                read_only,
                &mut || copies,
                editor
                    .as_deref_mut()
                    .map(|editor| editor as &mut dyn PromptInputEditor),
            );
            state.editor = editor;
            focused
        })
    }

    /// The time is `now_ms`: the MCP servers are asked again when that is due.
    pub fn tick(&self, now_ms: f64) {
        let asks = self.app.change_quietly(|state| {
            let query = state.mcp_status.refresh_due(now_ms);
            let asks = query.is_some();
            state.after.extend(query.map(After::AskMcpServers));
            asks
        });
        // An empty list shows that it is read again.
        if asks {
            (self.app.0.host.redraw)();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Condvar;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use serde::de::DeserializeOwned;
    use serde_json::{Map, Value, json};
    use zc_contracts::interfaces::permission_port::PermissionBrokerRequestOptions;
    use zc_json::Maybe;

    use super::*;
    use crate::app_input_pane::LogicalCursor;
    use crate::app_keyboard_helpers::tests::{efforts, models};
    use crate::app_view::tests::{landmarks, transcript_landmarks};
    use crate::app_view::{AppInputArea, app_view};
    use crate::app_workflow_card::tests::recorded_card;
    use crate::types::tests::tui_options;
    use crate::types::{
        TuiSelection, TuiSelectionItem, TuiSelectionPlacement, TuiSendInputResult,
        TuiSubmitPromptOptions, TuiThemeModeListener,
    };

    pub(super) type Trace = Arc<Mutex<Vec<Value>>>;

    /// The rows with this label of lanes/t18/app_probe.out.
    fn record(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        include_str!("../../../lanes/t18/app_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The numbers of the ids the screen makes from the clock, as the record masks them.
    fn masked(value: &Value) -> Value {
        let text = value.to_string();
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("local-") {
            let (before, from) = rest.split_at(at);
            out.push_str(before);
            let head = ["local-user-", "local-compact-"]
                .into_iter()
                .find(|head| from.starts_with(head));
            let Some(head) = head else {
                out.push_str("local-");
                rest = &from["local-".len()..];
                continue;
            };
            out.push_str(head);
            rest = &from[head.len()..];
            let tail = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            if tail.len() < rest.len() {
                out.push('N');
            }
            rest = tail;
        }
        out.push_str(rest);
        serde_json::from_str(&out).unwrap()
    }

    fn typed<T: DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{error}: {value}"))
    }

    fn index(selection: Option<SlashSelectionState>) -> Value {
        json!(selection.map(|one| json!({"selectedIndex": one.selected_index})))
    }

    fn selection_value(selection: Option<&SelectionState>) -> Value {
        let Some(state) = selection else {
            return Value::Null;
        };
        let given = &state.selection;
        let items: Vec<Value> = (given.items.iter())
            .map(|one| {
                json!({
                    "id": one.id, "primary": one.primary, "command": one.command,
                    "keywords": one.keywords
                })
            })
            .collect();
        let mut out = json!({
            "title": given.title, "prompt": given.prompt, "emptyMessage": given.empty_message,
            "items": items, "filter": state.filter, "selectedIndex": state.selected_index
        });
        if given.placement == Some(TuiSelectionPlacement::Composer) {
            out["placement"] = json!("composer");
        }
        out
    }

    fn approvals_value(queue: &[ApprovalPrompt]) -> Value {
        let shown = queue
            .iter()
            .map(|one| json!([one.request.request_id, one.selected_decision]));
        shown.collect()
    }

    fn mention_value(state: &State) -> Value {
        let Some(shown) = &state.file_mentions.state else {
            return Value::Null;
        };
        let mut out = json!({
            "endOffset": shown.mention.end_offset, "token": shown.mention.token,
            "triggerIndex": shown.mention.trigger_index, "items": shown.items,
            "loading": shown.loading, "selectedIndex": shown.selected_index,
            "truncated": shown.truncated
        });
        if let Some(error) = &shown.error {
            out["error"] = json!(error);
        }
        out
    }

    fn mirror_value(runs: &TuiWorkflowRuns) -> Value {
        let mirror = runs.mirror();
        let ids: Vec<Value> = (mirror.state.runs.iter())
            .map(|run| json!([run.run_id, run.tool_call_id]))
            .collect();
        let labels: Map<String, Value> = (mirror.seed_by_run_id.iter())
            .map(|(id, seed)| (id.clone(), json!(seed.label)))
            .collect();
        json!([mirror.state.revision, ids, labels])
    }

    /// What a state slot holds, as [`recorded_slot`] reads it from the record.
    pub(super) fn slot_value(state: &State, slot: &str) -> Value {
        match slot {
            "messages" => json!(state.messages),
            "draft" => json!(state.draft),
            "draftAttachments" => json!(state.draft_attachments),
            "busy" => json!(state.busy),
            "mode" => json!(state.mode.as_str()),
            "model" => json!(state.model),
            "thoughtLevel" => json!(state.thought_level),
            "locale" => json!(locale_tag(state.locale)),
            "lastEvent" => json!(state.last_event),
            "lastError" => json!(state.last_error),
            "loginRequired" => json!(state.login_required),
            "status" => json!(state.status),
            "statusDetails" => json!(state.status_details),
            "traceId" => json!(state.trace_id),
            "activeTurnId" => json!(state.active_turn_id),
            "contextUsage" => json!(state.context_usage),
            "cacheStats" => json!(state.cache_stats),
            "usage" => json!(state.usage),
            "todos" => json!(state.todos),
            "networkRequests" => json!(state.network_requests),
            "modifiedFiles" => json!(state.modified_files.len()),
            "liveModelText" => json!(state.live_model_text),
            "queuedInputs" => json!(state.queued_inputs),
            "selection" => selection_value(state.selection.as_ref()),
            "slashSelection" => index(state.slash_selection),
            "approvalQueue" => approvals_value(&state.approval_queue),
            "inputCursorToEndVersion" => json!(state.input_cursor_to_end_version),
            "workflowRuns.mirror" => mirror_value(&state.workflow_runs),
            "workflowRuns.expandedRunIds" => json!(state.workflow_runs.expanded_run_ids()),
            "sidebar.state" => json!([state.sidebar.layout(), state.sidebar.sections()]),
            "subagents.directory" => json!(state.subagents.directory()),
            "subagents.directoryError" => json!(state.subagents.directory_error()),
            "subagents.selected" => {
                let selected = state.subagents.selected();
                json!(selected.map(|item| item.child_session_id().to_string()))
            }
            "subagents.transcript" => {
                json!(state.subagents.transcript().map(|one| json!([
                    one.session_id,
                    one.sequence_number,
                    one.messages,
                    one.live_model_text
                ])))
            }
            "subagents.loading" => json!(state.subagents.loading()),
            "subagents.error" => json!(state.subagents.error()),
            "effortOptions" => json!(&*state.effort_options),
            "effortCommand.selection" => index(state.effort_command.selection),
            "modelCommand.modelOptions" => json!(state.model_command.model_options()),
            "modelCommand.selection" => index(state.model_command.selection),
            "modeCommand.selection" => index(state.mode_selection),
            "fileMentions.state" => mention_value(state),
            other => panic!("no slot {other}"),
        }
    }

    /// The slots of the record in the order of the hooks; the two that belong to the host's
    /// terminal are compared by what follows from them.
    const HOST_SLOTS: [&str; 2] = ["themeSync.terminalThemeMode", "terminalDimensions"];

    /// A recorded slot value in the form of [`slot_value`]; `width` is the terminal's.
    fn recorded_slot(slot: &str, value: &Value, width: f64) -> Value {
        if value.is_null() {
            return Value::Null;
        }
        match slot {
            "modifiedFiles" => json!(value.as_array().unwrap().len()),
            "approvalQueue" => {
                let queue = value.as_array().unwrap().iter();
                let shown =
                    queue.map(|one| json!([one["request"]["requestId"], one["selectedDecision"]]));
                shown.collect()
            }
            "workflowRuns.mirror" => {
                let runs = value["state"]["runs"].as_array().unwrap().iter();
                let ids: Vec<Value> = runs
                    .map(|run| json!([run["runId"], run["toolCallId"]]))
                    .collect();
                let seeds = value["seedByRunId"].as_object().unwrap().iter();
                let labels: Map<String, Value> = seeds
                    .map(|(id, seed)| (id.clone(), seed["label"].clone()))
                    .collect();
                json!([value["state"]["revision"], ids, labels])
            }
            "sidebar.state" => {
                let state = typed(value);
                let layout = crate::app_sidebar_layout::sidebar_layout_for_terminal(width, &state);
                json!([layout, state.sections])
            }
            "subagents.selected" => value["childSessionId"].clone(),
            "subagents.transcript" => json!([
                value["sessionId"],
                value["sequenceNumber"],
                value["messages"],
                value["liveModelText"]
            ]),
            _ => value.clone(),
        }
    }

    /// What `TuiApp` gives `AppView`, as the probe writes it; nothing for an absent prop.
    fn shown(app: &TuiApp) -> Map<String, Value> {
        let cards = {
            let state = lock(&app.app.0.state);
            json!([
                mention_value(&state),
                selection_value(state.selection.as_ref())
            ])
        };
        let value = app.view(|props| {
            let subagents = props.subagents.unwrap();
            let mut controller = json!({"loading": subagents.loading()});
            if let Some(item) = subagents.selected() {
                controller["selected"] = json!(item.child_session_id());
            }
            if let Some(error) = subagents.error() {
                controller["error"] = json!(error);
            }
            let modes: Vec<Value> = (props.mode_options.iter())
                .map(|one| json!([one.id.as_str(), one.label, one.description]))
                .collect();
            let chinese = std::ptr::eq(props.copy, copy_of(SupportedLocale::ZhCn));
            let mut rest = json!({
                "activeTurnId": props.active_turn_id,
                "approvalQueue": approvals_value(props.approval_queue),
                "busy": props.busy,
                "cacheStats": props.cache_stats,
                "contextUsage": props.context_usage,
                "copy": if chinese { "zh-CN" } else { "en-US" },
                "draft": props.draft,
                "effortOptions": props.effort_options,
                "effortSelection": index(props.effort_selection),
                "expandedWorkflowRunIds": props.expanded_workflow_run_ids,
                "fileMention": cards[0],
                "inputCursorToEndVersion": props.input_cursor_to_end_version,
                "lastError": props.last_error,
                "lastEvent": props.last_event,
                "liveModelText": props.live_model_text,
                "loginRequired": props.login_required,
                "messages": props.messages,
                "mode": props.mode,
                "modeOptions": modes,
                "modeSelection": index(props.mode_selection),
            });
            let more = json!({
                "model": props.model,
                "modelOptions": props.model_options,
                "modelSelection": index(props.model_selection),
                "modifiedFiles": props.modified_files.len(),
                "networkRequests": props.network_requests,
                "queuedInputs": props.queued_inputs,
                "selection": cards[1],
                "sidebarLayout": props.sidebar_layout,
                "sidebarSections": props.sidebar_sections,
                "slashCommands": props.slash_commands,
                "slashSelection": index(props.slash_selection),
                "status": props.status,
                "statusDetails": props.status_details,
                "subagents": controller,
                "terminalWidth": props.terminal_width as i64,
                "thoughtLevel": props.thought_level,
                "todos": props.todos,
                "traceId": props.trace_id,
                "usage": props.usage,
            });
            let all = rest.as_object_mut().unwrap();
            all.extend(more.as_object().unwrap().clone());
            rest
        });
        let mut shown = value.as_object().unwrap().clone();
        shown.retain(|_, one| !one.is_null());
        shown
    }

    /// A recorded prop in the form of [`shown`].
    fn recorded_prop(name: &str, value: &Value) -> Value {
        match (name, value) {
            ("modifiedFiles", Value::Array(files)) => json!(files.len()),
            ("modeOptions", Value::Array(modes)) => (modes.iter())
                .map(|one| json!([one["id"], one["label"], one["description"]]))
                .collect(),
            _ => value.clone(),
        }
    }

    /// Whether a thread stands still: it waits for an answer of the script, or has ended.
    #[derive(Default)]
    struct Park {
        still: Mutex<bool>,
        changed: Condvar,
    }

    impl Park {
        fn set(&self, still: bool) {
            *self.still.lock().unwrap() = still;
            self.changed.notify_all();
        }

        fn wait(&self) {
            let still = self.still.lock().unwrap();
            let limit = Duration::from_secs(20);
            let waited = self
                .changed
                .wait_timeout_while(still, limit, |still| !*still);
            assert!(
                !waited.unwrap().1.timed_out(),
                "a job neither ends nor asks"
            );
        }
    }

    thread_local! {
        static JOB: RefCell<Option<Arc<Park>>> = const { RefCell::new(None) };
    }

    struct Waiter {
        name: String,
        park: Arc<Park>,
        answer: Sender<Result<Value, String>>,
    }

    /// What the options of a script share.
    #[derive(Clone, Default)]
    struct Stage {
        trace: Trace,
        waiting: Arc<Mutex<Vec<Waiter>>>,
        sinks: Arc<Mutex<HashMap<String, TuiSessionEventSink>>>,
        turn: Arc<Mutex<Option<TuiSubmitPromptOptions>>>,
        listener: Arc<Mutex<Option<TuiThemeModeListener>>>,
        main: Arc<Mutex<String>>,
        copyable: Arc<AtomicBool>,
        clock: Arc<AtomicI64>,
        redraws: Arc<AtomicUsize>,
        /// The permission requests without an answer.
        requests: Arc<AtomicUsize>,
    }

    impl Stage {
        fn say(&self, row: Value) {
            self.trace.lock().unwrap().push(row);
        }

        /// A call of an option that answers when a step tells it to.
        fn ask(&self, name: &str, args: &[Value]) -> Result<Value, String> {
            let mut row = vec![json!("call"), json!(name)];
            row.extend_from_slice(args);
            self.say(Value::Array(row));
            let park = JOB.with(|job| job.borrow().clone()).expect("a job calls");
            let (answer, answered): (_, Receiver<Result<Value, String>>) = channel();
            self.waiting.lock().unwrap().push(Waiter {
                name: name.to_string(),
                park: Arc::clone(&park),
                answer,
            });
            park.set(true);
            // The script is over: its stage is gone.
            answered
                .recv()
                .unwrap_or_else(|_| Err("no answer".to_string()))
        }

        fn job(&self, run: impl FnOnce() + Send + 'static) {
            let park = Arc::new(Park::default());
            let own = Arc::clone(&park);
            thread::spawn(move || {
                JOB.with(|job| *job.borrow_mut() = Some(Arc::clone(&own)));
                run();
                own.set(true);
            });
            park.wait();
        }

        fn answer(&self, step: &Value) {
            let to = step["to"].as_str().unwrap();
            let waiter = {
                let mut waiting = self.waiting.lock().unwrap();
                let at = waiting.iter().position(|one| one.name == to);
                waiting.remove(at.unwrap_or_else(|| panic!("nobody waits for {step}")))
            };
            let answer = match step["fail"].as_str() {
                // The two readers of the subagents give the original's `String(cause)`.
                Some(message) if to.starts_with("readSubagent") => Err(format!("Error: {message}")),
                Some(message) => Err(message.to_string()),
                None => Ok(step["answer"].clone()),
            };
            waiter.park.set(false);
            waiter.answer.send(answer).unwrap();
            waiter.park.wait();
        }

        fn turn_options(signal: &Option<CancelToken>, more: Value) -> Value {
            let aborted = signal.as_ref().is_some_and(CancelToken::is_cancelled);
            let mut out = json!({
                "abortSignal": if aborted { "aborted signal" } else { "signal" },
                "callbacks": ["onEvent", "requestPermission"]
            });
            let all = out.as_object_mut().unwrap();
            all.extend(more.as_object().unwrap().clone());
            out
        }

        /// The options of a script, as `make` of the probe builds them.
        fn options(&self, given: &Value, bare: bool) -> TuiOptions {
            let asks: Vec<String> =
                serde_json::from_value(given["asks"].clone()).unwrap_or_default();
            let asks = |name: &str| asks.iter().any(|one| one == name);
            let mut out = tui_options();
            out.no_color = true;
            out.workspace_directory = Some("/w".to_string());
            if !bare {
                out.initial_mode = Some(CollaborationMode::Build);
                out.initial_model = Some("local/m1".to_string());
                out.initial_thought_level = Some("low".to_string());
                out.model_options = Some(models());
                out.effort_options = Some(efforts());
                let commands = [
                    ("help", "Help"),
                    ("model", "Choose a model"),
                    ("mode", "Choose a mode"),
                ];
                out.slash_commands = Some(
                    commands
                        .map(|(name, summary)| SlashCommand {
                            aliases: None,
                            name: name.to_string(),
                            summary: summary.to_string(),
                            usage: format!("/{name}"),
                        })
                        .to_vec(),
                );
            }
            for (name, value) in given.as_object().into_iter().flatten() {
                match name.as_str() {
                    "asks" | "events" | "themes" => {}
                    "loginRequired" => out.login_required = value.as_bool(),
                    "locale" => out.locale = typed(value),
                    "theme" => out.theme = typed(value),
                    "initialThemeMode" => out.initial_theme_mode = typed(value),
                    "workspaceDirectory" => out.workspace_directory = typed(value),
                    "modelOptions" => out.model_options = typed(value),
                    "effortOptions" => out.effort_options = typed(value),
                    "slashCommands" => out.slash_commands = typed(value),
                    "initialResult" => out.initial_result = Some(result(value)),
                    other => panic!("no option {other}"),
                }
            }
            let stage = self.clone();
            out.submit_prompt = Arc::new(move |prompt, options| {
                *stage.turn.lock().unwrap() = Some(options.clone());
                let signal = Some(options.abort_signal.clone());
                let shown = Stage::turn_options(&signal, json!({}));
                let answer = stage.ask("submitPrompt", &[json!(prompt), shown])?;
                Ok(result(&answer))
            });
            macro_rules! asked {
                ($name:literal, $field:ident, |$stage:ident $(, $arg:ident)*| $body:expr) => {
                    if asks($name) {
                        let $stage = self.clone();
                        out.$field = Some(Arc::new(move |$($arg),*| $body));
                    }
                };
            }
            asked!("sendInput", send_input, |stage, prompt, options| {
                let mut more = json!({"delivery": options.delivery});
                // The probe's record drops a turn that is `undefined`.
                if let Some(turn_id) = &options.expected_turn_id {
                    more["expectedTurnId"] = json!(turn_id);
                }
                let shown = Stage::turn_options(&options.abort_signal, more);
                let answer = stage.ask("sendInput", &[json!(prompt), shown])?;
                Ok(TuiSendInputResult::Steer(typed(&answer)))
            });
            asked!("setMode", set_mode, |stage, mode| {
                let answer = stage.ask("setMode", &[json!(mode.as_str())])?;
                Ok(TuiSetModeResult {
                    mode: typed(&answer["mode"]),
                    response: answer["response"].as_str().map(str::to_string),
                })
            });
            asked!(
                "listWorkspacePathSuggestions",
                list_workspace_path_suggestions,
                |stage, request| {
                    let shown = json!({
                        "abortSignal": "signal", "limit": request.limit, "token": request.token,
                        "callbacks": []
                    });
                    let answer = stage.ask("listWorkspacePathSuggestions", &[shown])?;
                    Ok(typed(&answer))
                }
            );
            asked!(
                "readClipboardImage",
                read_clipboard_image,
                |stage, _signal| {
                    let answer = stage.ask("readClipboardImage", &[json!({"callbacks": []})])?;
                    Ok(typed(&answer))
                }
            );
            asked!(
                "recallPreviousInput",
                recall_previous_input,
                |stage, skip| {
                    let answer = stage.ask("recallPreviousInput", &[json!(skip)])?;
                    Ok(typed(&answer))
                }
            );
            asked!("listModelOptions", list_model_options, |stage| {
                Ok(typed(&stage.ask("listModelOptions", &[])?))
            });
            asked!("listMcpServers", list_mcp_servers, |stage| {
                Ok(typed(&stage.ask("listMcpServers", &[])?))
            });
            asked!("listWorkflowRuns", list_workflow_runs, |stage| {
                Ok(typed(&stage.ask("listWorkflowRuns", &[])?))
            });
            asked!(
                "replayWorkflowRuns",
                replay_workflow_runs,
                |stage, known| {
                    let shown = json!({"excludeRunIds": known});
                    Ok(typed(&stage.ask("replayWorkflowRuns", &[shown])?))
                }
            );
            asked!("readSubagents", read_subagents, |stage, input| {
                let cursor = input.ended_cursor.as_ref();
                let shown = cursor.map(|cursor| json!({"endedCursor": cursor}));
                let args: Vec<Value> = shown.into_iter().collect();
                Ok(typed(&stage.ask("readSubagents", &args)?))
            });
            asked!(
                "readSubagentTranscript",
                read_subagent_transcript,
                |stage, id| Ok(typed(&stage.ask("readSubagentTranscript", &[json!(id)])?))
            );
            if let Some(name) = given["events"].as_str() {
                let (stage, name) = (self.clone(), name.to_string());
                out.subscribe_session_events = Some(Arc::new(move |sink| {
                    stage.say(json!(["call", "subscribeSessionEvents", name]));
                    stage.sinks.lock().unwrap().insert(name.clone(), sink);
                    let (stage, name) = (stage.clone(), name.clone());
                    Box::new(move || {
                        stage.say(json!(["call", "unsubscribe", name]));
                        stage.sinks.lock().unwrap().remove(&name);
                    })
                }));
                let main = Arc::clone(&self.main);
                out.get_main_session_id =
                    Some(Arc::new(move || Some(main.lock().unwrap().clone())));
            }
            if given["themes"] == true {
                let stage = self.clone();
                out.subscribe_theme_mode = Some(Arc::new(move |listener| {
                    stage.say(json!(["call", "subscribeThemeMode"]));
                    *stage.listener.lock().unwrap() = Some(listener);
                    let stage = stage.clone();
                    Box::new(move || stage.say(json!(["call", "unsubscribeThemeMode"])))
                }));
                let stage = self.clone();
                out.set_terminal_background_color = Some(Arc::new(move |color| {
                    stage.say(json!(["call", "setTerminalBackgroundColor", color]));
                }));
            }
            out
        }

        fn host(&self) -> TuiAppHost {
            let (copy, copyable, exit, spawn) =
                (self.clone(), self.clone(), self.clone(), self.clone());
            TuiAppHost {
                copy_selection: Arc::new(move || match copy.ask("copySelection", &[]) {
                    Ok(answer) if answer["kind"] == "copied" => SelectionCopyResult::Copied {
                        character_count: typed(&answer["characterCount"]),
                    },
                    _ => SelectionCopyResult::Empty,
                }),
                has_copyable_selection: Arc::new(move || copyable.copyable.load(Ordering::SeqCst)),
                on_exit: Arc::new(move |code| exit.say(json!(["call", "onExit", code]))),
                spawn: Arc::new(move |job| spawn.job(job)),
                redraw: {
                    let redraws = Arc::clone(&self.redraws);
                    Arc::new(move || {
                        redraws.fetch_add(1, Ordering::SeqCst);
                    })
                },
                now_ms: {
                    let clock = Arc::clone(&self.clock);
                    Arc::new(move || clock.load(Ordering::SeqCst))
                },
            }
        }

        /// A permission request of the turn, on a thread of its own as the runtime makes it.
        fn request(&self, id: &str) {
            let turn = self.turn.lock().unwrap().clone().unwrap();
            let request = typed(&json!({
                "requestId": id, "sessionId": "s1", "turnId": "u", "traceId": "t",
                "toolCallId": "c1", "toolName": "Bash", "input": {"command": "echo one"},
                "mode": "build", "ruleId": "r", "reason": "Tool has side effects",
                "riskLevel": "medium", "requestedAt": "1970-01-01T00:00:00.000Z"
            }));
            let (stage, id) = (self.clone(), id.to_string());
            self.requests.fetch_add(1, Ordering::SeqCst);
            thread::spawn(move || {
                let options = PermissionBrokerRequestOptions {
                    cancel: Some(turn.abort_signal.clone()),
                    ..PermissionBrokerRequestOptions::default()
                };
                let ask = turn.request_permission.unwrap();
                if let Ok(answer) = ask(&request, Some(&options)) {
                    let decision = json!(answer.decision);
                    stage.say(json!(["call", "permission answered", id, decision]));
                }
                stage.requests.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }

    /// An answer of `submitPrompt`.
    fn result(value: &Value) -> TuiSubmitPromptResult {
        let text = |name: &str| value[name].as_str().map(str::to_string);
        let selection = &value["selection"];
        TuiSubmitPromptResult {
            effort_options: typed(&value["effortOptions"]),
            model_options: typed(&value["modelOptions"]),
            locale: typed(&value["locale"]),
            login_required: value["loginRequired"].as_bool(),
            mode: typed(&value["mode"]),
            model: text("model"),
            response: text("response").unwrap(),
            reset_session_projection: value["resetSessionProjection"].as_bool(),
            session_id: text("sessionId"),
            thought_level: text("thoughtLevel").map_or(Maybe::Absent, Maybe::Value),
            selection: selection.is_object().then(|| TuiSelection {
                empty_message: typed(&selection["emptyMessage"]),
                filterable: None,
                help: None,
                items: (selection["items"].as_array().unwrap().iter())
                    .map(|one| TuiSelectionItem {
                        command: typed(&one["command"]),
                        disabled_reason: None,
                        id: typed(&one["id"]),
                        input: None,
                        keywords: typed(&one["keywords"]),
                        meta: None,
                        pending: None,
                        primary: typed(&one["primary"]),
                        secondary: None,
                    })
                    .collect(),
                placement: (selection["placement"] == "composer")
                    .then_some(TuiSelectionPlacement::Composer),
                prompt: typed(&selection["prompt"]),
                selected_index: None,
                title: typed(&selection["title"]),
            }),
            ..TuiSubmitPromptResult::default()
        }
    }

    /// The editor of the probe: one line of ASCII text and a cursor.
    #[derive(Clone)]
    struct Editor {
        stage: Trace,
        line: Arc<Mutex<(String, usize)>>,
    }

    impl PromptInputEditor for Editor {
        fn cursor_offset(&self) -> Result<usize, StaleEditor> {
            Ok(self.line.lock().unwrap().1)
        }
        fn set_cursor_offset(&mut self, offset: usize) -> Result<(), StaleEditor> {
            self.line.lock().unwrap().1 = offset;
            Ok(())
        }
        fn logical_cursor(&self) -> Result<LogicalCursor, StaleEditor> {
            let col = self.cursor_offset()?;
            Ok(LogicalCursor { row: 0, col })
        }
        fn delete_range(
            &mut self,
            start: LogicalCursor,
            end: LogicalCursor,
        ) -> Result<(), StaleEditor> {
            let mut line = self.line.lock().unwrap();
            line.0.replace_range(start.col..end.col, "");
            line.1 = start.col;
            Ok(())
        }
        fn insert_text(&mut self, text: &str) -> Result<(), StaleEditor> {
            let mut line = self.line.lock().unwrap();
            let at = line.1;
            line.0.insert_str(at, text);
            line.1 += text.len();
            Ok(())
        }
        fn plain_text(&self) -> Result<String, StaleEditor> {
            Ok(self.line.lock().unwrap().0.clone())
        }
        fn set_text(&mut self, text: &str) -> Result<(), StaleEditor> {
            self.line.lock().unwrap().0 = text.to_string();
            Ok(())
        }
        fn goto_buffer_end(&mut self) -> Result<(), StaleEditor> {
            let mut line = self.line.lock().unwrap();
            line.1 = line.0.len();
            Ok(())
        }
        fn focus(&mut self) -> Result<(), StaleEditor> {
            let row = json!(["call", "editor.focus"]);
            self.stage.lock().unwrap().push(row);
            Ok(())
        }
        fn focused(&self) -> bool {
            true
        }
    }

    /// One script on its way: the interface, its options and its terminal.
    struct Scene {
        stage: Stage,
        app: TuiApp,
        options: Arc<TuiOptions>,
        editor: Editor,
        width: f64,
    }

    impl Scene {
        fn new(label: &str, given: &Value) -> Scene {
            let stage = Stage::default();
            *stage.main.lock().unwrap() = "s1".to_string();
            let copyable = given["copyable"] == true;
            stage.copyable.store(copyable, Ordering::SeqCst);
            // The probe's record drops options set to `undefined`.
            let bare = label == "nothing given";
            let options = Arc::new(stage.options(&given["options"], bare));
            let width = given["dimensions"]["width"].as_f64().unwrap_or(120.0);
            let mut app = TuiApp::new(&options, stage.host(), width);
            // The active theme belongs to the process, and other tests read colours beside this.
            app.set_active_theme = |_| {};
            lock(&app.app.0.state).trace = Some(Arc::clone(&stage.trace));
            let editor = Editor {
                stage: Arc::clone(&stage.trace),
                line: Arc::default(),
            };
            if given["noEditor"] != true {
                app.set_editor(Some(Box::new(editor.clone())));
            }
            Scene {
                stage,
                app,
                options,
                editor,
                width,
            }
        }

        fn draw(&mut self) {
            for _ in 0..3 {
                self.app.draw(&self.options, self.width);
                let draft = self.app.view(|props| props.draft.to_string());
                let mut line = self.editor.line.lock().unwrap();
                if line.0 != draft {
                    *line = (draft.clone(), draft.len());
                }
            }
        }

        fn step(&mut self, step: &Value) {
            let (stage, app) = (&self.stage, &self.app);
            if let Some(main) = step["main"].as_str() {
                *stage.main.lock().unwrap() = main.to_string();
            }
            if let Some(text) = step["type"].as_str() {
                *self.editor.line.lock().unwrap() = (text.to_string(), text.len());
                app.set_draft_value(text);
            }
            if let Some(text) = step["submit"].as_str() {
                app.submit_value(text, None);
            }
            if step["key"].is_object() {
                let key = &step["key"];
                let event = TuiKeyboardKey {
                    key: TuiKeyEvent {
                        name: typed(&key["name"]),
                        ctrl: key["ctrl"] == true,
                        meta: false,
                        shift: key["shift"] == true,
                        sequence: key["sequence"].as_str().unwrap_or_default().to_string(),
                    },
                    ..TuiKeyboardKey::default()
                };
                app.handle_key(&event, step["at"].as_i64().unwrap_or(0));
            }
            if step["emit"].is_object() {
                let source = step["source"].as_str().unwrap_or("a");
                let sink = stage.sinks.lock().unwrap().get(source).cloned();
                if let Some(sink) = sink {
                    sink(&typed(&step["emit"]));
                }
            }
            if step["turnEvent"].is_object() {
                let turn = stage.turn.lock().unwrap().clone().unwrap();
                turn.on_event.unwrap()(&typed(&step["turnEvent"]));
            }
            if let Some(id) = step["permission"].as_str() {
                let from = stage.trace.lock().unwrap().len();
                stage.request(id);
                wait("the prompt", || {
                    stage.trace.lock().unwrap()[from..]
                        .iter()
                        .any(|row| row[1] == "status")
                });
            }
            if step["mouseUp"] == true {
                app.mouse_up().unwrap();
            }
            if let Some(now) = step["tick"].as_i64() {
                stage.clock.store(now, Ordering::SeqCst);
                let calls = || stage.trace.lock().unwrap().len();
                let (asked, drawn) = (calls(), stage.redraws.load(Ordering::SeqCst));
                app.tick(now as f64);
                let redraws = stage.redraws.load(Ordering::SeqCst) - drawn;
                assert_eq!(redraws, calls() - asked, "a tick that asks draws");
            }
            if step["open"] == true || step["openInSidebar"] == true {
                let child = json!({
                    "childSessionId": "sess_child", "subagentType": "Explore",
                    "title": "Look around", "status": "running"
                });
                app.open_subagent(SubagentItem::Running(typed(&child)));
            }
            if step["loadMore"] == true {
                app.with_subagents(Subagents::load_more);
            }
            if step["section"].is_string() {
                app.toggle_sidebar_section(typed(&step["section"]));
            }
            if step["copyCurrent"] == true {
                let gave = app.copy_current_selection();
                stage.say(json!(["call", "copyCurrentSelection gave", gave]));
            }
            if let Some(copyable) = step["copyable"].as_bool() {
                stage.copyable.store(copyable, Ordering::SeqCst);
            }
            if let Some(theme) = step["theme"].as_str() {
                let listener = stage.listener.lock().unwrap().clone().unwrap();
                listener(typed(&json!(theme)));
            }
            if step["to"].is_string() {
                stage.answer(step);
            }
            if step["options"].is_object() {
                self.options = Arc::new(stage.options(&step["options"], false));
            }
            if let Some(width) = step["width"].as_f64() {
                self.width = width;
            }
            if step["end"] == true {
                self.app.stop();
                return;
            }
            // An answered request says so on its own thread.
            let queue = || self.app.view(|props| props.approval_queue.len());
            wait("the answers to the requests", || {
                queue() == self.stage.requests.load(Ordering::SeqCst)
            });
            self.draw();
        }
    }

    fn wait(what: &str, ready: impl Fn() -> bool) {
        let limit = Instant::now() + Duration::from_secs(20);
        while !ready() {
            assert!(Instant::now() < limit, "no {what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// The calls of a trace and the changes of its setters: a setter called with the value its
    /// slot holds is left out on both sides (React compares objects, not values). The changes of
    /// the file list come last: a key changes it inside its controller, whose own record has the
    /// order, and it is seen here when the key is done.
    fn changes(trace: &[Value], known: &mut HashMap<String, Value>) -> Vec<Value> {
        let mut out = Vec::new();
        for row in trace {
            if row[0] == "set" {
                let value = masked(&row[2]);
                let slot = row[1].as_str().unwrap().to_string();
                if known.insert(slot, value.clone()).as_ref() != Some(&value) {
                    out.push(json!(["set", row[1], value]));
                }
            } else if row[0] != "keep" {
                out.push(row.clone());
            }
        }
        out.sort_by_key(|row| row[1] == "fileMentions.state");
        out
    }

    fn first_slots(app: &TuiApp) -> HashMap<String, Value> {
        let state = lock(&app.app.0.state);
        let rows = record("states");
        let slots = rows[0].as_array().unwrap().iter();
        slots
            .map(|slot| slot[0].as_str().unwrap())
            .filter(|slot| !HOST_SLOTS.contains(slot))
            .map(|slot| (slot.to_string(), slot_value(&state, slot)))
            .collect()
    }

    #[test]
    fn the_first_states_are_the_recorded_ones() {
        let rows = record("states");
        assert_eq!(rows[0].as_array().unwrap().len(), 44);
        let scene = Scene::new("defaults", &json!({}));
        let first = first_slots(&scene.app);
        assert_eq!(first.len(), 42);
        for slot in rows[0].as_array().unwrap() {
            let name = slot[0].as_str().unwrap();
            if let Some(value) = first.get(name) {
                assert_eq!(*value, recorded_slot(name, &slot[1], 120.0), "{name}");
            }
        }
    }

    #[test]
    fn the_screen_follows_the_recorded_scripts() {
        let scripts = record("app");
        assert_eq!(scripts.len(), 48);
        assert_eq!(follow(&scripts), 334);
    }

    /// What `AppView` calls back: the mouse, a subagent of the sidebar, the list of MCP servers.
    #[test]
    fn the_view_calls_back_as_recorded() {
        let scripts = record("view");
        assert_eq!(scripts.len(), 5);
        assert_eq!(follow(&scripts), 46);
    }

    /// Runs the scripts against their rows; the number of rows.
    fn follow(scripts: &[Value]) -> usize {
        let mut count = 0;
        for script in scripts {
            let label = script["label"].as_str().unwrap();
            let mut scene = Scene::new(label, &script["given"]);
            let mut known = first_slots(&scene.app);
            let mut known_by_record = known.clone();
            let mut before = Map::new();
            for row in script["rows"].as_array().unwrap() {
                count += 1;
                let step = &row["step"];
                if step.is_null() {
                    scene.draw();
                } else {
                    scene.step(step);
                }
                let ran = std::mem::take(&mut *scene.stage.trace.lock().unwrap());
                let recorded: Vec<Value> = (row["trace"].as_array().unwrap().iter())
                    .filter(|one| !HOST_SLOTS.iter().any(|slot| one[1] == **slot))
                    .map(|one| match one[0].as_str() {
                        Some("set") => {
                            let slot = one[1].as_str().unwrap();
                            json!(["set", slot, recorded_slot(slot, &one[2], scene.width)])
                        }
                        _ => one.clone(),
                    })
                    .collect();
                assert_eq!(
                    changes(&ran, &mut known),
                    changes(&recorded, &mut known_by_record),
                    "{label}: {step}"
                );

                let mut now = shown(&scene.app);
                if script["given"]["view"] == true {
                    // The servers are a prop of the sidebar: seen only while it shows.
                    let servers = scene.app.view(|props| {
                        let visible = props.sidebar_layout.visible;
                        visible.then(|| json!(props.mcp_status))
                    });
                    now.extend(servers.map(|servers| ("mcpStatus".to_string(), servers)));
                }
                for (name, recorded) in row["state"].as_object().unwrap() {
                    if name == "workflowCardsByToolCallId" {
                        let cards: BTreeMap<String, TuiWorkflowCard> = (recorded.as_object())
                            .into_iter()
                            .flatten()
                            .map(|(id, card)| (id.clone(), recorded_card(card)))
                            .collect();
                        scene.app.view(|props| {
                            let shown = props.workflow_cards_by_tool_call_id.unwrap();
                            assert_eq!(*shown, cards, "{label}: {step}");
                        });
                    } else if recorded.is_null() {
                        before.remove(name);
                    } else {
                        before.insert(name.clone(), recorded_prop(name, recorded));
                    }
                }
                now = masked(&Value::Object(now)).as_object().unwrap().clone();
                assert_eq!(now, before, "{label}: {step}");
            }
            // Requests that still wait end with their turn.
            if let Some(turn) = scene.stage.turn.lock().unwrap().take() {
                turn.abort_signal.cancel(CancelReason::User);
            }
            scene.stage.waiting.lock().unwrap().clear();
        }
        count
    }

    /// The scripts of the record's frames: typed text and keys, and what the options answer.
    #[test]
    fn the_recorded_screens_show_the_parts_of_the_view() {
        let selection = |placement: Value| {
            let row = |id: &str, primary: &str, command: &str| json!({"id": id, "primary": primary, "command": command, "keywords": []});
            json!({"to": "submitPrompt", "answer": {"response": "", "selection": {
                "title": "Pick one", "prompt": "Which?", "emptyMessage": "None.",
                "items": [row("i1", "First", "/first"), row("i2", "Second", "/second")],
                "placement": placement
            }}})
        };
        let mut count = 0;
        for script in record("frame") {
            let label = script["label"].as_str().unwrap();
            let options = match label {
                "mention" => json!({"asks": ["listWorkspacePathSuggestions"]}),
                "login" => json!({"loginRequired": true}),
                _ => json!({}),
            };
            let given = json!({"options": options, "dimensions": {"width": 100}});
            let mut scene = Scene::new(label, &given);
            scene.draw();
            for frame in script["frames"].as_array().unwrap() {
                count += 1;
                let step = &frame["step"];
                if step.is_string() {
                    scene.step(&json!({"type": step}));
                    if label == "mention" {
                        let answer = json!({
                            "items": [{"kind": "file", "path": "src/a.rs"}], "truncated": false
                        });
                        let to = "listWorkspacePathSuggestions";
                        scene.step(&json!({"to": to, "answer": answer}));
                    }
                } else if step["press"] == "enter" {
                    let event = TuiKeyboardKey {
                        key: TuiKeyEvent::named("return"),
                        ..TuiKeyboardKey::default()
                    };
                    // The input box submits an Enter that the screen's keys left alone.
                    if scene.app.handle_key(&event, 0) {
                        scene.step(&json!({}));
                        if label == "approval" {
                            let answer = json!({"response": ""});
                            scene.step(&json!({"to": "submitPrompt", "answer": answer}));
                        }
                    } else {
                        let draft = scene.app.view(|props| props.draft.to_string());
                        scene.step(&json!({"submit": draft}));
                        match label {
                            "approval" => scene.step(&json!({"permission": "p1"})),
                            "selection" => scene.step(&selection(Value::Null)),
                            _ => scene.step(&selection(json!("composer"))),
                        }
                    }
                } else if step["press"].is_string() {
                    scene.step(&json!({"key": {"name": step["press"]}}));
                }

                let screen: Vec<&str> = (frame["screen"].as_array().unwrap().iter())
                    .map(|line| line.as_str().unwrap())
                    .collect();
                scene.app.view(|props| {
                    let view = app_view(props);
                    let mut texts = landmarks(&view);
                    let messages = transcript_landmarks(&view).len();
                    let boxes = screen
                        .iter()
                        .filter(|line| line.trim_start().starts_with(['\u{250c}', '\u{256d}']))
                        .count();
                    assert_eq!(boxes, texts.len() - messages, "{label}: {step}");
                    if matches!(view.input_area, AppInputArea::Composer(_)) {
                        let draft = props.draft.trim_end();
                        let empty = "Type a prompt";
                        texts.push(if draft.is_empty() { empty } else { draft }.to_string());
                    }
                    let mut from = 0;
                    for text in texts {
                        let at = screen[from..]
                            .iter()
                            .position(|line| line.contains(text.as_str()))
                            .unwrap_or_else(|| panic!("{label}: {step}: {text:?} from {from}"));
                        from += at + 1;
                    }
                });
            }
        }
        assert_eq!(count, 30);
    }
}
