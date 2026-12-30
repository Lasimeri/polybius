//! Port of `apps/zcode-cli/packages/tui/src/app-view.tsx`: the whole screen: the shell with the
//! sidebar, the read-only view of a subagent, the transcript, and under it the approval panel,
//! the selection panel or the composer with its panels.
//!
//! Differences: the element tree is an [`AppView`]; it names the components of other files with
//! the arguments of their functions, the host draws them. `useMcpSidebarStatus` is a
//! [`McpSidebarStatus`](crate::app_mcp_status::McpSidebarStatus) the host keeps, reads with
//! [`mcp_servers_reader`] and passes as a value. The callbacks are functions of their own:
//! [`shell_mouse_up`] and [`open_subagent`]; the composer's `setDraftValue` and `submitValue` do
//! nothing in a read-only view, which [`AppView::accepts_input`] says.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::todo::TodoItem;
use zc_term::node::Node;
use zc_term::widgets::scroll::ScrollState;

use crate::app_approval_panel::{approval_panel, approval_panel_node};
use crate::app_components::{
    AppShellView, action_panel_content_width_for_terminal, app_shell, app_shell_node,
    login_required_panel, login_required_panel_node, slash_suggestion_panel,
    slash_suggestion_panel_node,
};
use crate::app_effort_suggestion_panel::{effort_suggestion_panel, effort_suggestion_panel_node};
use crate::app_empty_transcript::EmptyTranscriptLogoView;
use crate::app_file_mention_panel::{file_mention_panel, file_mention_panel_node};
use crate::app_file_mentions::FileMentionState;
use crate::app_input_pane::{
    InputPaneProps, PromptInputEditor, StaleEditor, input_pane, input_pane_editor_node,
    input_pane_node,
};
use crate::app_input_status::{input_active_status, input_active_status_node};
use crate::app_locale::TuiCopy;
use crate::app_markdown::{markdown_text, markdown_text_node};
use crate::app_mode_suggestion_panel::{mode_suggestion_panel, mode_suggestion_panel_node};
use crate::app_model::{
    ApprovalPrompt, CacheStats, ContextUsage, EffortCommandSelectionState, McpSidebarState,
    Message, MessageRole, ModeCommandSelectionState, ModelCommandSelectionState, ModifiedFileStat,
    NetworkRequest, QueuedInput, SelectionState, SidebarState, SlashCommand, SlashSelectionState,
};
use crate::app_model_suggestion_panel::{model_suggestion_panel, model_suggestion_panel_node};
use crate::app_question_panel::{question_panel, question_panel_node};
use crate::app_queued_inputs::{queued_input_panel, queued_input_panel_node};
use crate::app_selection_panel::{selection_panel, selection_panel_node};
use crate::app_sidebar::{SidebarProps, SidebarSubagents, sidebar, sidebar_node};
use crate::app_sidebar_layout::{SidebarLayout, SidebarSectionExpansion};
use crate::app_subagent_view::{SubagentView, subagent_view, subagent_view_node};
use crate::app_subagents::{SubagentItem, Subagents};
use crate::app_thought_components::{ThoughtTranscriptPartViews, thought_transcript_part_node};
use crate::app_tool_components::{
    ToolDiffViews, tool_transcript_part_node, tool_transcript_part_view,
};
use crate::app_transcript_components::{
    ContentPaneProps, TranscriptElement, content_pane, content_pane_node, plain_text_node,
};
use crate::app_workflow_card::{workflow_run_card_node, workflow_run_card_view};
use crate::app_workflow_mirror::TuiWorkflowCard;
use crate::types::{
    TuiEffortOption, TuiListMcpServers, TuiModeOption, TuiModelOption, TuiOptions,
    TuiSelectionPlacement,
};

/// The id of the box around the main conversation.
pub const MAIN_CONVERSATION_VIEW_ID: &str = "main-conversation-view";
/// The id of its transcript.
pub const MAIN_TRANSCRIPT_ID: &str = "main-transcript";

/// The props of `AppView`, its callbacks aside.
#[derive(Clone, Copy)]
pub struct AppViewProps<'a> {
    /// `subagents`.
    pub subagents: Option<&'a Subagents>,
    /// `activeTurnId`.
    pub active_turn_id: Option<&'a str>,
    /// `approvalQueue`.
    pub approval_queue: &'a [ApprovalPrompt],
    /// `busy`.
    pub busy: bool,
    /// `cacheStats`.
    pub cache_stats: Option<CacheStats>,
    /// `contextUsage`.
    pub context_usage: ContextUsage,
    /// `copy`.
    pub copy: &'a TuiCopy,
    /// `draft`.
    pub draft: &'a str,
    /// `effortOptions`.
    pub effort_options: &'a [TuiEffortOption],
    /// `effortSelection`.
    pub effort_selection: Option<EffortCommandSelectionState>,
    /// `fileMention`.
    pub file_mention: Option<&'a FileMentionState>,
    /// `inputCursorToEndVersion`.
    pub input_cursor_to_end_version: i64,
    /// `lastError`.
    pub last_error: Option<&'a str>,
    /// `lastEvent`.
    pub last_event: &'a str,
    /// `loginRequired`.
    pub login_required: bool,
    /// `liveModelText`.
    pub live_model_text: &'a str,
    /// The value of `useMcpSidebarStatus`.
    pub mcp_status: &'a McpSidebarState,
    /// `mode`.
    pub mode: &'a str,
    /// `modeOptions`.
    pub mode_options: &'a [TuiModeOption],
    /// `modeSelection`.
    pub mode_selection: Option<ModeCommandSelectionState>,
    /// `model`.
    pub model: &'a str,
    /// `modifiedFiles`.
    pub modified_files: &'a [ModifiedFileStat],
    /// `modelOptions`.
    pub model_options: &'a [TuiModelOption],
    /// `modelSelection`.
    pub model_selection: Option<ModelCommandSelectionState>,
    /// `messages`.
    pub messages: &'a [Message],
    /// `networkRequests`.
    pub network_requests: &'a [NetworkRequest],
    /// `options`.
    pub options: &'a TuiOptions,
    /// `queuedInputs` (none: an empty slice).
    pub queued_inputs: &'a [QueuedInput],
    /// `selection`.
    pub selection: Option<&'a SelectionState>,
    /// `sidebarLayout`.
    pub sidebar_layout: SidebarLayout,
    /// `sidebarSections`.
    pub sidebar_sections: SidebarSectionExpansion,
    /// `slashCommands`.
    pub slash_commands: &'a [SlashCommand],
    /// `slashSelection`.
    pub slash_selection: Option<SlashSelectionState>,
    /// `status`.
    pub status: &'a str,
    /// `statusDetails`.
    pub status_details: &'a [String],
    /// `thoughtLevel`.
    pub thought_level: &'a str,
    /// `todos`.
    pub todos: &'a [TodoItem],
    /// `traceId`.
    pub trace_id: Option<&'a str>,
    /// `terminalWidth`.
    pub terminal_width: f64,
    /// `usage`.
    pub usage: Option<&'a ModelUsageSummary>,
    /// `workflowCardsByToolCallId`.
    pub workflow_cards_by_tool_call_id: Option<&'a BTreeMap<String, TuiWorkflowCard>>,
    /// `expandedWorkflowRunIds`.
    pub expanded_workflow_run_ids: Option<&'a BTreeSet<String>>,
}

/// The whole screen.
#[derive(Clone)]
pub struct AppView<'a> {
    /// `AppShell`: a click anywhere in it is [`shell_mouse_up`].
    pub shell: AppShellView,
    /// `Sidebar`, when the layout shows it.
    pub sidebar: Option<AppSidebar<'a>>,
    /// `SubagentView`, while a subagent is selected: above the main conversation, which is
    /// hidden then.
    pub subagent_view: Option<AppSubagentView<'a>>,
    /// The box [`MAIN_CONVERSATION_VIEW_ID`] is visible: a column that takes the free height. A
    /// hidden one keeps its parts, and with them their state.
    pub conversation_visible: bool,
    /// The transcript in it.
    pub transcript: MainTranscript<'a>,
    /// What is under the transcript.
    pub input_area: AppInputArea<'a>,
}

impl AppView<'_> {
    /// What is typed into the composer and submitted there reaches `setDraftValue` and
    /// `submitValue`: not while a subagent is read.
    pub fn accepts_input(&self) -> bool {
        self.conversation_visible
    }
}

/// `Sidebar` as this screen shows it.
#[derive(Clone)]
pub struct AppSidebar<'a> {
    /// The state.
    pub state: SidebarState,
    /// `subagents`.
    pub subagents: Option<&'a Subagents>,
    /// `copy`.
    pub copy: &'a TuiCopy,
    /// `developerMode`.
    pub developer_mode: bool,
    /// `sectionExpansion`.
    pub section_expansion: SidebarSectionExpansion,
    /// `version`.
    pub version: Option<&'a str>,
}

impl<'a> AppSidebar<'a> {
    /// The props beside the state; `ended_open` is the state of the subagents section and
    /// `terminal_height` the terminal's.
    pub fn props(&self, ended_open: bool, terminal_height: usize) -> SidebarProps<'a> {
        SidebarProps {
            subagents: self.subagents.map(|controller| SidebarSubagents {
                controller,
                ended_open,
                terminal_height,
            }),
            copy: Some(self.copy),
            developer_mode: self.developer_mode,
            section_expansion: Some(self.section_expansion),
            version: self.version,
        }
    }
}

/// The arguments of [`subagent_view`].
#[derive(Clone, Copy)]
pub struct AppSubagentView<'a> {
    /// `controller`.
    pub controller: &'a Subagents,
    /// `copy`.
    pub copy: &'a TuiCopy,
    /// `contentWidth`.
    pub content_width: usize,
    /// `pendingMain`: the main conversation waits for the user.
    pub pending_main: bool,
}

impl AppSubagentView<'_> {
    /// The view.
    pub fn view(&self) -> Option<SubagentView> {
        subagent_view(
            self.controller,
            self.copy,
            self.content_width,
            self.pending_main,
        )
    }
}

/// `ContentPane` of the main conversation.
#[derive(Debug, Clone)]
pub struct MainTranscript<'a> {
    /// The messages, the live text as the last one.
    pub messages: Cow<'a, [Message]>,
    /// `animateEmptyLogo`.
    pub animate_empty_logo: bool,
    /// `copy`.
    pub copy: &'a TuiCopy,
    /// `terminalWidth`: the content's, not the terminal's.
    pub terminal_width: usize,
    /// `workflowCardsByToolCallId`.
    pub workflow_cards_by_tool_call_id: Option<&'a BTreeMap<String, TuiWorkflowCard>>,
    /// `expandedWorkflowRunIds`.
    pub expanded_workflow_run_ids: Option<&'a BTreeSet<String>>,
}

impl MainTranscript<'_> {
    /// The props of `ContentPane`.
    pub fn props(&self) -> ContentPaneProps<'_> {
        ContentPaneProps {
            animate_empty_logo: self.animate_empty_logo,
            copy: self.copy,
            expanded_workflow_run_ids: self.expanded_workflow_run_ids,
            empty_text: None,
            id: Some(MAIN_TRANSCRIPT_ID),
            focused: false,
            messages: &self.messages,
            terminal_width: self.terminal_width,
            workflow_cards_by_tool_call_id: self.workflow_cards_by_tool_call_id,
        }
    }
}

/// What is under the transcript.
#[derive(Clone)]
pub enum AppInputArea<'a> {
    /// `ApprovalPanel` of the first approval of the queue.
    Approval {
        /// `approval`.
        approval: &'a ApprovalPrompt,
        /// `contentWidth`.
        content_width: usize,
    },
    /// `SelectionPanel` of a selection that does not belong to the composer.
    Selection {
        /// `selection`.
        selection: &'a SelectionState,
        /// `contentWidth`.
        content_width: usize,
    },
    /// `ComposerInputArea`: its parts, top to bottom.
    Composer(Vec<ComposerPart<'a>>),
}

/// A part of the composer: a component of another file and what it is given beside the copy.
#[derive(Debug, Clone)]
pub enum ComposerPart<'a> {
    /// `LoginRequiredPanel`.
    LoginRequired,
    /// `FileMentionPanel`.
    FileMention {
        /// `contentWidth`.
        content_width: usize,
        /// `state`.
        state: &'a FileMentionState,
    },
    /// `SelectionPanel`.
    Selection {
        /// `contentWidth`.
        content_width: usize,
        /// `selection`.
        selection: &'a SelectionState,
    },
    /// `ModelSuggestionPanel`.
    Models {
        /// `contentWidth`.
        content_width: usize,
        /// `currentModel`.
        current_model: &'a str,
        /// `models`.
        models: &'a [TuiModelOption],
        /// `selectedIndex`.
        selected_index: i64,
    },
    /// `EffortSuggestionPanel`.
    Efforts {
        /// `contentWidth`.
        content_width: usize,
        /// `currentEffort`.
        current_effort: &'a str,
        /// `efforts`.
        efforts: &'a [TuiEffortOption],
        /// `selectedIndex`.
        selected_index: i64,
    },
    /// `ModeSuggestionPanel`.
    Modes {
        /// `contentWidth`.
        content_width: usize,
        /// `currentMode`.
        current_mode: &'a str,
        /// `modes`.
        modes: &'a [TuiModeOption],
        /// `selectedIndex`.
        selected_index: i64,
    },
    /// `SlashSuggestionPanel`.
    SlashCommands {
        /// `contentWidth`.
        content_width: usize,
        /// `commands`.
        commands: &'a [SlashCommand],
        /// `selectedIndex`.
        selected_index: i64,
    },
    /// `QueuedInputPanel` (it draws nothing without an input).
    QueuedInputs {
        /// `contentWidth`.
        content_width: usize,
        /// `inputs`.
        inputs: &'a [QueuedInput],
    },
    /// `InputPane`.
    Input {
        /// Its props.
        props: InputPaneProps<'a>,
        /// `resetCursorToEndVersion`.
        reset_cursor_to_end_version: i64,
    },
    /// `InputActiveStatus`.
    ActiveStatus {
        /// `active`.
        active: bool,
        /// `contentWidth`.
        content_width: usize,
        /// `contextUsage`.
        context_usage: ContextUsage,
    },
}

/// What the host keeps while the screen is mounted and [`app_view_node`] draws from.
#[derive(Debug, Clone, Copy)]
pub struct AppViewState<'a> {
    /// Where the main transcript is scrolled to.
    pub transcript_scroll: &'a ScrollState,
    /// The thoughts of the main transcript, which stays mounted under a subagent's view.
    /// [`ThoughtTranscriptPartViews::draw`] got the messages before the screen is drawn.
    pub transcript_thoughts: &'a ThoughtTranscriptPartViews,
    /// Where the subagent's transcript is scrolled to; a new one for each child session shown.
    pub subagent_scroll: &'a ScrollState,
    /// The thoughts of the subagent's transcript; new ones for each child session shown.
    pub subagent_thoughts: &'a ThoughtTranscriptPartViews,
    /// The patches of the main transcript, which stays mounted under a subagent's view.
    /// [`ToolDiffViews::draw`] got the messages before the screen is drawn.
    pub transcript_diffs: &'a ToolDiffViews,
    /// The patches of the subagent's transcript; new ones for each child session shown.
    pub subagent_diffs: &'a ToolDiffViews,
    /// Where the sidebar's list of subagents is scrolled to.
    pub directory_scroll: &'a ScrollState,
    /// Whether that list shows the ended ones.
    pub ended_subagents_open: bool,
    /// The terminal's rows.
    pub terminal_height: usize,
    /// The logo of an empty transcript, as its animation stands.
    pub logo: &'a EmptyTranscriptLogoView,
    /// How long the spinner of a running turn has been shown, in milliseconds.
    pub spinner_ms: f64,
    /// The editor of the input box. Where it is not there the box shows the draft as a label.
    pub editor: &'a crate::renderer_editor::TuiInputEditor,
}

/// The element tree of the screen, to be laid out over the whole terminal.
pub fn app_view_node(view: &AppView<'_>, state: &AppViewState<'_>) -> Node {
    let mut children = Vec::new();
    if let Some(subagent) = view.subagent_view.as_ref().and_then(AppSubagentView::view) {
        children.push(subagent_view_node(
            &subagent,
            view.transcript.copy,
            state.subagent_scroll,
            state.logo,
            &mut |part| {
                let (thoughts, diffs) = (state.subagent_thoughts, state.subagent_diffs);
                transcript_part_node(part, view.transcript.copy, thoughts, diffs)
            },
        ));
    }
    // A box that is not visible takes no part in the layout.
    if view.conversation_visible {
        children.push(conversation_node(view, state));
    }
    let sidebar = view.sidebar.as_ref().map(|bar| {
        let props = bar.props(state.ended_subagents_open, state.terminal_height);
        sidebar_node(&sidebar(&bar.state, &props), state.directory_scroll)
    });
    app_shell_node(&view.shell, children, sidebar)
}

/// The element tree of a part of a message; `thoughts` and `diffs` are those of its transcript.
pub(crate) fn transcript_part_node(
    part: &TranscriptElement<'_>,
    copy: &TuiCopy,
    thoughts: &ThoughtTranscriptPartViews,
    diffs: &ToolDiffViews,
) -> Node {
    match part {
        TranscriptElement::Text { fg, text } => plain_text_node(fg, text),
        TranscriptElement::Markdown(props) => markdown_text_node(&markdown_text(props)),
        TranscriptElement::Thought { part, place } => {
            let frame = thoughts.view(*place).frame(part, Some(copy));
            thought_transcript_part_node(&frame)
        }
        TranscriptElement::Tool {
            part,
            place,
            terminal_width,
        } => {
            let view = tool_transcript_part_view(part, *terminal_width);
            tool_transcript_part_node(&view, diffs.view(*place))
        }
        TranscriptElement::WorkflowCard {
            card,
            expanded,
            terminal_width,
        } => {
            let rows = workflow_run_card_view(card, copy, *expanded, *terminal_width);
            workflow_run_card_node(&rows)
        }
    }
}

/// The box of the main conversation: the transcript and what is under it.
fn conversation_node(view: &AppView<'_>, state: &AppViewState<'_>) -> Node {
    let pane = content_pane(&view.transcript.props());
    let pane = content_pane_node(&pane, state.transcript_scroll, state.logo, &mut |part| {
        let (thoughts, diffs) = (state.transcript_thoughts, state.transcript_diffs);
        transcript_part_node(part, view.transcript.copy, thoughts, diffs)
    });
    let mut children = vec![pane];
    match &view.input_area {
        AppInputArea::Approval {
            approval,
            content_width,
        } => children.push(approval_node(approval, *content_width)),
        AppInputArea::Selection {
            selection,
            content_width,
        } => {
            let panel = selection_panel(selection, Some(*content_width), view.transcript.copy);
            children.push(selection_panel_node(&panel));
        }
        AppInputArea::Composer(parts) => {
            let parts = parts.iter();
            children.extend(
                parts.filter_map(|part| composer_part_node(part, view.transcript.copy, state)),
            );
        }
    }
    Node::column(children).flex(1)
}

/// `ApprovalPanel`, which hands a request with questions to `QuestionPanel`.
fn approval_node(approval: &ApprovalPrompt, content_width: usize) -> Node {
    match &approval.question_state {
        Some(state) => question_panel_node(&question_panel(state)),
        None => approval_panel_node(&approval_panel(approval, Some(content_width as f64))),
    }
}

/// The element tree of a part of the composer; none for one that draws nothing.
fn composer_part_node(
    part: &ComposerPart<'_>,
    copy: &TuiCopy,
    state: &AppViewState<'_>,
) -> Option<Node> {
    match part {
        ComposerPart::LoginRequired => Some(login_required_panel_node(&login_required_panel(copy))),
        ComposerPart::FileMention {
            content_width,
            state,
        } => {
            let view = file_mention_panel(Some(*content_width as f64), copy, state);
            Some(file_mention_panel_node(&view))
        }
        ComposerPart::Selection {
            content_width,
            selection,
        } => {
            let panel = selection_panel(selection, Some(*content_width), copy);
            Some(selection_panel_node(&panel))
        }
        ComposerPart::Models {
            content_width,
            current_model,
            models,
            selected_index,
        } => Some(model_suggestion_panel_node(&model_suggestion_panel(
            Some(*content_width as f64),
            current_model,
            models,
            *selected_index,
        ))),
        ComposerPart::Efforts {
            content_width,
            current_effort,
            efforts,
            selected_index,
        } => Some(effort_suggestion_panel_node(&effort_suggestion_panel(
            Some(*content_width as f64),
            current_effort,
            efforts,
            *selected_index,
        ))),
        ComposerPart::Modes {
            content_width,
            current_mode,
            modes,
            selected_index,
        } => Some(mode_suggestion_panel_node(&mode_suggestion_panel(
            Some(*content_width as f64),
            current_mode,
            modes,
            *selected_index,
        ))),
        ComposerPart::SlashCommands {
            content_width,
            commands,
            selected_index,
        } => {
            let width = Some(*content_width as f64);
            slash_suggestion_panel(commands, width, copy, *selected_index)
                .as_ref()
                .map(slash_suggestion_panel_node)
        }
        ComposerPart::QueuedInputs {
            content_width,
            inputs,
        } => queued_input_panel(inputs, Some(*content_width), copy)
            .as_ref()
            .map(queued_input_panel_node),
        ComposerPart::Input { props, .. } => {
            let pane = input_pane(props, copy);
            let editor = state.editor.node(&pane);
            let editor = editor.unwrap_or_else(|| input_pane_editor_node(&pane, props.value));
            Some(input_pane_node(&pane, editor))
        }
        ComposerPart::ActiveStatus {
            active,
            content_width,
            context_usage,
        } => Some(input_active_status_node(&input_active_status(
            *active,
            Some(*content_width as f64),
            Some(*context_usage),
            copy,
            Some(state.spinner_ms),
        ))),
    }
}

/// The reader for `useMcpSidebarStatus`: none before a login.
pub fn mcp_servers_reader(
    login_required: bool,
    options: &TuiOptions,
) -> Option<&TuiListMcpServers> {
    options
        .list_mcp_servers
        .as_ref()
        .filter(|_| !login_required)
}

/// `AppView`.
pub fn app_view<'a>(props: &AppViewProps<'a>) -> AppView<'a> {
    let subagent = props
        .subagents
        .filter(|controller| controller.selected().is_some());
    let read_only = subagent.is_some();
    let content_width = action_panel_content_width_for_terminal(
        props.terminal_width,
        props.sidebar_layout.reserved_width,
    );
    let messages = transcript_messages(props.messages, props.live_model_text);
    let sidebar = props
        .sidebar_layout
        .visible
        .then(|| app_sidebar(props, messages.len()));
    let (composer_selection, action_selection) = match props.selection {
        Some(state) if state.selection.placement == Some(TuiSelectionPlacement::Composer) => {
            (Some(state), None)
        }
        other => (None, other),
    };
    let input_area = if let Some(approval) = props.approval_queue.first() {
        AppInputArea::Approval {
            approval,
            content_width,
        }
    } else if let Some(selection) = action_selection {
        AppInputArea::Selection {
            selection,
            content_width,
        }
    } else {
        AppInputArea::Composer(composer_input_area(
            props,
            content_width,
            composer_selection,
            !read_only,
        ))
    };
    AppView {
        shell: app_shell(sidebar.is_some(), &props.sidebar_layout),
        sidebar,
        subagent_view: subagent.map(|controller| AppSubagentView {
            controller,
            copy: props.copy,
            content_width,
            pending_main: !props.approval_queue.is_empty() || props.selection.is_some(),
        }),
        conversation_visible: !read_only,
        transcript: MainTranscript {
            messages,
            animate_empty_logo: !props.options.no_color,
            copy: props.copy,
            terminal_width: content_width,
            workflow_cards_by_tool_call_id: props.workflow_cards_by_tool_call_id,
            expanded_workflow_run_ids: props.expanded_workflow_run_ids,
        },
        input_area,
    }
}

/// `transcriptMessages`: the live text is a last message that still streams.
fn transcript_messages<'a>(messages: &'a [Message], live_model_text: &str) -> Cow<'a, [Message]> {
    if live_model_text.is_empty() {
        return Cow::Borrowed(messages);
    }
    let mut all = messages.to_vec();
    all.push(Message {
        content: live_model_text.to_string(),
        id: None,
        parts: None,
        role: MessageRole::Agent,
        stream_projected: None,
        streaming: Some(true),
        timeline: None,
    });
    Cow::Owned(all)
}

fn app_sidebar<'a>(props: &AppViewProps<'a>, message_count: usize) -> AppSidebar<'a> {
    let options = props.options;
    AppSidebar {
        state: SidebarState {
            active_turn_id: props.active_turn_id.map(str::to_string),
            busy: props.busy,
            cache_stats: props.cache_stats,
            context_usage: props.context_usage,
            draft: props.draft.to_string(),
            last_error: props.last_error.map(str::to_string),
            last_event: props.last_event.to_string(),
            message_count,
            mode: props.mode.to_string(),
            mcp_status: Some(props.mcp_status.clone()),
            model: props.model.to_string(),
            modified_files: props.modified_files.to_vec(),
            network_requests: props.network_requests.to_vec(),
            status: props.status.to_string(),
            status_details: props.status_details.to_vec(),
            thought_level: props.thought_level.to_string(),
            todos: props.todos.to_vec(),
            trace_id: props.trace_id.map(str::to_string),
            usage: props.usage.cloned(),
            workspace_git_branch: options.workspace_git_branch.clone(),
            workspace_directory: options.workspace_directory.clone(),
        },
        subagents: props.subagents,
        copy: props.copy,
        developer_mode: options.developer_mode.unwrap_or(false),
        section_expansion: props.sidebar_sections,
        version: options.version.as_deref(),
    }
}

/// `ComposerInputArea`: the open panels in their fixed order, then the queue, the box and the
/// row under it. `selection` is one that belongs to the composer.
pub fn composer_input_area<'a>(
    props: &AppViewProps<'a>,
    content_width: usize,
    selection: Option<&'a SelectionState>,
    focused: bool,
) -> Vec<ComposerPart<'a>> {
    let mut parts = Vec::new();
    if props.login_required {
        parts.push(ComposerPart::LoginRequired);
    }
    if let Some(state) = props.file_mention {
        parts.push(ComposerPart::FileMention {
            content_width,
            state,
        });
    }
    if let Some(selection) = selection {
        parts.push(ComposerPart::Selection {
            content_width,
            selection,
        });
    }
    if let Some(selection) = props.model_selection {
        parts.push(ComposerPart::Models {
            content_width,
            current_model: props.model,
            models: props.model_options,
            selected_index: selection.selected_index,
        });
    }
    if let Some(selection) = props.effort_selection {
        parts.push(ComposerPart::Efforts {
            content_width,
            current_effort: props.thought_level,
            efforts: props.effort_options,
            selected_index: selection.selected_index,
        });
    }
    if let Some(selection) = props.mode_selection {
        parts.push(ComposerPart::Modes {
            content_width,
            current_mode: props.mode,
            modes: props.mode_options,
            selected_index: selection.selected_index,
        });
    }
    if let Some(selection) = props.slash_selection {
        parts.push(ComposerPart::SlashCommands {
            content_width,
            commands: props.slash_commands,
            selected_index: selection.selected_index,
        });
    }
    parts.push(ComposerPart::QueuedInputs {
        content_width,
        inputs: props.queued_inputs,
    });
    parts.push(ComposerPart::Input {
        props: InputPaneProps {
            busy: props.busy,
            content_width: Some(content_width as f64),
            focused,
            mode: Some(props.mode),
            model: props.model,
            thought_level: props.thought_level,
            value: props.draft,
        },
        reset_cursor_to_end_version: props.input_cursor_to_end_version,
    });
    parts.push(ComposerPart::ActiveStatus {
        active: props.busy,
        content_width,
        context_usage: props.context_usage,
    });
    parts
}

/// `handleShellMouseUp`: a selected text is copied, and the editor gets the focus back unless a
/// subagent is read.
pub fn shell_mouse_up(
    read_only: bool,
    copy_current_selection: &mut dyn FnMut() -> bool,
    editor: Option<&mut dyn PromptInputEditor>,
) -> Result<(), StaleEditor> {
    copy_current_selection();
    match editor {
        Some(editor) if !read_only => editor.focus(),
        _ => Ok(()),
    }
}

/// `onOpenSubagent`: the subagent opens; a sidebar that covers the transcript closes, also
/// without a controller.
pub fn open_subagent(
    subagents: Option<&mut Subagents>,
    item: SubagentItem,
    layout: &SidebarLayout,
    toggle_sidebar: Option<&mut dyn FnMut() -> bool>,
) {
    if let Some(subagents) = subagents {
        subagents.open(item);
    }
    if layout.overlay
        && let Some(toggle_sidebar) = toggle_sidebar
    {
        toggle_sidebar();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;

    use serde_json::{Value, json};
    use zc_contracts::interfaces::permission_port::PermissionBrokerRequest;
    use zc_rt::CancelToken;
    use zc_rt::latch::deferred;
    use zc_term::grid::Grid;
    use zc_term::layout::layout_with;
    use zc_term::node::Rect;
    use zc_term::paint::paint;

    use super::*;
    use crate::app_approval_panel::approval_panel;
    use crate::app_components::{VIEW_LAYOUT, login_required_panel, slash_suggestion_panel};
    use crate::app_effort_suggestion_panel::effort_suggestion_panel;
    use crate::app_empty_transcript::empty_transcript_logo;
    use crate::app_file_mention_panel::file_mention_panel;
    use crate::app_file_mentions::ActiveFileMention;
    use crate::app_input_pane::{LogicalCursor, input_pane};
    use crate::app_keyboard_helpers::tests::{efforts, models, modes, slash};
    use crate::app_locale::default_tui_copy;
    use crate::app_markdown::{MarkdownElement, MarkdownTextProps, markdown_text};
    use crate::app_mcp_status::McpSidebarStatus;
    use crate::app_mode_suggestion_panel::mode_suggestion_panel;
    use crate::app_model::ApprovalDecision;
    use crate::app_model_suggestion_panel::model_suggestion_panel;
    use crate::app_queued_inputs::queued_input_panel;
    use crate::app_selection_panel::selection_panel;
    use crate::app_selection_state::create_selection_state;
    use crate::app_shiki_highlighter::ShikiHighlighting;
    use crate::app_shiki_highlighter::tests::ScriptedLibrary;
    use crate::app_startup::tests::{screen_rows, unequal_colors, unequal_rows};
    use crate::app_subagent_view::SubagentViewBody;
    use crate::app_subagent_view::tests::recorded_controller;
    use crate::app_subagents::SubagentsOptions;
    use crate::app_thought_components::ThoughtPlace;
    use crate::app_transcript_components::{
        ContentPaneContent, MessageRowView, TranscriptElement, content_pane,
    };
    use crate::app_workflow_card::tests::recorded_card;
    use crate::theme::legacy_palette::terminal_color;
    use crate::types::tests::tui_options;
    use crate::types::{
        TuiSelection, TuiSelectionItem, TuiWorkspacePathKind, TuiWorkspacePathSuggestion,
    };

    fn record(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        include_str!("../../../lanes/t18/app_view_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn child() -> SubagentItem {
        SubagentItem::Running(
            serde_json::from_value(json!({
                "childSessionId": "sess_child", "subagentType": "Explore",
                "title": "Look around", "status": "running"
            }))
            .unwrap(),
        )
    }

    /// A controller whose reads never end.
    fn controller(open: bool) -> Subagents {
        let mut subagents = Subagents::new(
            SubagentsOptions {
                get_main_session_id: Arc::new(|| None),
                read_subagents: None,
                read_subagent_transcript: Some(Arc::new(|_: &str| Err("not read".to_string()))),
                workspace_directory: None,
            },
            Arc::new(|_| {}),
        );
        if open {
            subagents.open(child());
        }
        subagents
    }

    fn approval(id: &str) -> ApprovalPrompt {
        let request: PermissionBrokerRequest = serde_json::from_value(json!({
            "requestId": id, "sessionId": "s", "turnId": "u", "traceId": "t",
            "toolCallId": "call_1", "toolName": "Bash", "input": {"command": "echo one"},
            "mode": "build", "ruleId": "r", "reason": "Tool has side effects",
            "riskLevel": "medium", "requestedAt": "1970-01-01T00:00:00.000Z"
        }))
        .unwrap();
        ApprovalPrompt {
            question_state: None,
            plan_review: None,
            request,
            resolve: deferred().0,
            selected_decision: ApprovalDecision::AllowOnce,
        }
    }

    fn selection(placement: &str) -> Option<SelectionState> {
        create_selection_state(Some(TuiSelection {
            empty_message: "None.".to_string(),
            filterable: None,
            help: None,
            items: vec![TuiSelectionItem {
                command: "/first".to_string(),
                disabled_reason: None,
                id: "i1".to_string(),
                input: None,
                keywords: Vec::new(),
                meta: None,
                pending: None,
                primary: "First".to_string(),
                secondary: None,
            }],
            placement: match placement {
                "none" => None,
                "action" => Some(TuiSelectionPlacement::Action),
                "composer" => Some(TuiSelectionPlacement::Composer),
                other => panic!("{other}"),
            },
            prompt: "Which?".to_string(),
            selected_index: None,
            title: "Pick one".to_string(),
        }))
    }

    fn layout(name: Option<&str>) -> SidebarLayout {
        let (overlay, reserved_width, visible, wide) = match name.unwrap_or("hidden") {
            "hidden" => (false, 0, false, false),
            "docked" => (false, 42, true, true),
            "overlay" => (true, 0, true, false),
            other => panic!("{other}"),
        };
        SidebarLayout {
            overlay,
            reserved_width,
            visible,
            wide,
        }
    }

    /// Draws the case as the probe does and hands the view to `test`.
    fn draw(case: &Value, test: impl FnOnce(&AppView<'_>)) {
        let text = |name: &str| case[name].as_str();
        let yes = |name: &str| case[name] == json!(true);
        let index = |name: &str| {
            case[name]
                .as_i64()
                .map(|selected_index| SlashSelectionState { selected_index })
        };
        let filled = yes("filled");
        let mut options = tui_options();
        options.no_color = case["noColor"] != json!(false);
        if yes("mcp") {
            options.list_mcp_servers = Some(Arc::new(|| Err("not read".to_string())));
        }
        if filled {
            options.developer_mode = Some(true);
            options.version = Some("1.2.3".to_string());
            options.workspace_directory = Some("/w".to_string());
            options.workspace_git_branch = Some("main".to_string());
        }
        let subagents = (yes("subagents") || yes("readOnly")).then(|| controller(yes("readOnly")));
        let ids: Vec<String> =
            serde_json::from_value(case["approvals"].clone()).unwrap_or_default();
        let approvals: Vec<ApprovalPrompt> = ids.iter().map(|id| approval(id)).collect();
        let queued: Vec<String> =
            serde_json::from_value(case["queued"].clone()).unwrap_or_default();
        let queued: Vec<QueuedInput> = queued
            .into_iter()
            .enumerate()
            .map(|(at, text)| QueuedInput {
                id: format!("q{at}"),
                text,
            })
            .collect();
        let messages: Vec<Message> =
            serde_json::from_value(case["messages"].clone()).unwrap_or_default();
        let mention = text("mention").map(|token| FileMentionState {
            mention: ActiveFileMention {
                end_offset: 2,
                token: token.to_string(),
                trigger_index: 0,
            },
            error: None,
            items: vec![TuiWorkspacePathSuggestion {
                kind: TuiWorkspacePathKind::File,
                path: "src/a.rs".to_string(),
            }],
            loading: false,
            selected_index: 0,
            truncated: false,
        });
        let selection = text("selection").and_then(selection);
        let cards = BTreeMap::from([(
            "c1".to_string(),
            recorded_card(&json!({
                "runId": "run-1", "status": "running", "nodesSettled": 1, "nodesTotal": 3,
                "usage": {"spentTokens": 0}, "actors": [], "logTail": []
            })),
        )]);
        let expanded = BTreeSet::from(["run-1".to_string()]);
        let login_required = yes("login");
        let mcp = McpSidebarStatus::new(mcp_servers_reader(login_required, &options));
        let (efforts, models, modes, slash) = (efforts(), models(), modes(), slash());
        let details = ["one".to_string()];
        test(&app_view(&AppViewProps {
            subagents: subagents.as_ref(),
            active_turn_id: filled.then_some("t1"),
            approval_queue: &approvals,
            busy: yes("busy"),
            cache_stats: filled.then(|| {
                serde_json::from_value(json!({"cachedMessages": 1, "cacheReadTokens": 5})).unwrap()
            }),
            context_usage: ContextUsage {
                context_used: Some(10),
                context_window: Some(100),
            },
            copy: default_tui_copy(),
            draft: text("draft").unwrap_or_default(),
            effort_options: &efforts,
            effort_selection: index("effort"),
            file_mention: mention.as_ref(),
            input_cursor_to_end_version: case["version"].as_i64().unwrap_or(0),
            last_error: filled.then_some("It broke"),
            last_event: "idle",
            login_required,
            live_model_text: text("live").unwrap_or_default(),
            mcp_status: mcp.state(),
            mode: "build",
            mode_options: &modes,
            mode_selection: index("mode"),
            model: "local/m1",
            modified_files: &[],
            model_options: &models,
            model_selection: index("model"),
            messages: &messages,
            network_requests: &[],
            options: &options,
            queued_inputs: &queued,
            selection: selection.as_ref(),
            sidebar_layout: layout(text("sidebar")),
            sidebar_sections: SidebarSectionExpansion {
                subagents: true,
                apis: false,
                mcp: true,
                modified_files: true,
                todos: true,
            },
            slash_commands: &slash,
            slash_selection: index("slash"),
            status: "Ready.",
            status_details: &details,
            thought_level: "high",
            todos: &[],
            trace_id: filled.then_some("trace-1"),
            terminal_width: case["terminalWidth"].as_f64().unwrap_or(100.0),
            usage: None,
            workflow_cards_by_tool_call_id: yes("cards").then_some(&cards),
            expanded_workflow_run_ids: yes("cards").then_some(&expanded),
        }));
    }

    /// A part of the composer as the records write it.
    fn part_tree(part: &ComposerPart<'_>) -> Value {
        match part {
            ComposerPart::LoginRequired => json!(["LoginRequiredPanel", {}, []]),
            ComposerPart::FileMention {
                content_width,
                state,
            } => json!([
                "FileMentionPanel",
                {"contentWidth": content_width, "state": state.mention.token},
                []
            ]),
            ComposerPart::Selection {
                content_width,
                selection,
            } => selection_tree(selection, *content_width),
            ComposerPart::Models {
                content_width,
                current_model,
                models,
                selected_index,
            } => {
                let ids: Vec<Value> = models
                    .iter()
                    .map(|model| json!(model)["ref"]["modelId"].clone())
                    .collect();
                json!([
                    "ModelSuggestionPanel",
                    {"contentWidth": content_width, "currentModel": current_model,
                     "models": ids, "selectedIndex": selected_index},
                    []
                ])
            }
            ComposerPart::Efforts {
                content_width,
                current_effort,
                efforts,
                selected_index,
            } => {
                let ids: Vec<&str> = efforts.iter().map(|effort| effort.id.as_str()).collect();
                json!([
                    "EffortSuggestionPanel",
                    {"contentWidth": content_width, "currentEffort": current_effort,
                     "efforts": ids, "selectedIndex": selected_index},
                    []
                ])
            }
            ComposerPart::Modes {
                content_width,
                current_mode,
                modes,
                selected_index,
            } => {
                let ids: Vec<Value> = modes.iter().map(|mode| json!(mode.id)).collect();
                json!([
                    "ModeSuggestionPanel",
                    {"contentWidth": content_width, "currentMode": current_mode,
                     "modes": ids, "selectedIndex": selected_index},
                    []
                ])
            }
            ComposerPart::SlashCommands {
                content_width,
                commands,
                selected_index,
            } => {
                let names: Vec<&str> = commands.iter().map(|one| one.name.as_str()).collect();
                json!([
                    "SlashSuggestionPanel",
                    {"contentWidth": content_width, "commands": names,
                     "selectedIndex": selected_index},
                    []
                ])
            }
            ComposerPart::QueuedInputs {
                content_width,
                inputs,
            } => {
                let texts: Vec<&str> = inputs.iter().map(|input| input.text.as_str()).collect();
                json!([
                    "QueuedInputPanel",
                    {"contentWidth": content_width, "inputs": texts},
                    []
                ])
            }
            ComposerPart::Input {
                props,
                reset_cursor_to_end_version,
            } => json!([
                "InputPane",
                {"busy": props.busy, "contentWidth": props.content_width.unwrap() as usize,
                 "focused": props.focused, "mode": props.mode, "model": props.model,
                 "resetCursorToEndVersion": reset_cursor_to_end_version,
                 "thoughtLevel": props.thought_level, "value": props.value},
                []
            ]),
            ComposerPart::ActiveStatus {
                active,
                content_width,
                context_usage,
            } => json!([
                "InputActiveStatus",
                {"active": active, "contentWidth": content_width, "contextUsage": context_usage},
                []
            ]),
        }
    }

    fn selection_tree(selection: &SelectionState, content_width: usize) -> Value {
        json!([
            "SelectionPanel",
            {"contentWidth": content_width, "selection": selection.selection.title},
            []
        ])
    }

    fn sidebar_tree(bar: &AppSidebar<'_>, given: &Value) -> Value {
        let props = bar.props(false, 40);
        let mut shown = json!(bar.state);
        if props.subagents.is_some() {
            shown["subagents"] = json!(true);
        }
        shown["sectionExpansion"] = json!(props.section_expansion);
        if let Some(version) = props.version {
            shown["version"] = json!(version);
        }
        // The original leaves out what it was not given; here that is `false`.
        if given[1].get("developerMode").is_some() || props.developer_mode {
            shown["developerMode"] = json!(props.developer_mode);
        }
        json!(["Sidebar", shown, []])
    }

    /// The screen as the records write it.
    fn tree(view: &AppView<'_>, case: &Value, expected: &Value) -> Value {
        let mut children = Vec::new();
        if let Some(subagent) = &view.subagent_view {
            children.push(json!([
                "SubagentView",
                {"controller": subagent.controller.selected().unwrap().child_session_id(),
                 "contentWidth": subagent.content_width, "pendingMain": subagent.pending_main},
                []
            ]));
        }
        let pane = view.transcript.props();
        let mut shown = json!({
            "id": pane.id, "animateEmptyLogo": pane.animate_empty_logo, "focused": pane.focused,
            "messages": pane.messages, "terminalWidth": pane.terminal_width
        });
        if let Some(cards) = pane.workflow_cards_by_tool_call_id {
            shown["workflowCardsByToolCallId"] = json!(cards.keys().collect::<Vec<_>>());
        }
        if let Some(expanded) = pane.expanded_workflow_run_ids {
            shown["expandedWorkflowRunIds"] = json!(expanded);
        }
        let mut conversation = vec![json!(["ContentPane", shown, []])];
        match &view.input_area {
            AppInputArea::Approval {
                approval,
                content_width,
            } => conversation.push(json!([
                "ApprovalPanel",
                {"approval": approval.request.request_id, "contentWidth": content_width},
                []
            ])),
            AppInputArea::Selection {
                selection,
                content_width,
            } => conversation.push(selection_tree(selection, *content_width)),
            AppInputArea::Composer(parts) => conversation.extend(parts.iter().map(part_tree)),
        }
        children.push(json!([
            "box",
            {"id": MAIN_CONVERSATION_VIEW_ID, "visible": view.conversation_visible,
             "style": {"flexDirection": "column", "flexGrow": 1, "minHeight": 0}},
            conversation
        ]));
        let layout = layout(case["sidebar"].as_str());
        assert_eq!(view.shell, app_shell(view.sidebar.is_some(), &layout));
        let given = &expected[0][1]["sidebar"][0];
        let bars: Vec<Value> = view
            .sidebar
            .iter()
            .map(|bar| sidebar_tree(bar, given))
            .collect();
        json!([[
            "AppShell",
            {"sidebarLayout": {"overlay": layout.overlay, "visible": layout.visible,
                "reservedWidth": layout.reserved_width, "wide": layout.wide},
             "sidebar": bars},
            children
        ]])
    }

    #[test]
    fn the_screen_is_put_together_as_recorded() {
        let rows = record("appView");
        assert_eq!(rows.len(), 32);
        for row in rows {
            let case = &row["case"];
            draw(case, |view| {
                assert_eq!(tree(view, case, &row["tree"]), row["tree"], "{case}");
            });
        }
    }

    /// The recorded frames with a drawing, and in how many of their 60 rows each differs.
    const DRAWN_FRAMES: [(&str, usize); 16] = [
        ("messages", 0),
        ("live text", 0),
        ("an approval", 0),
        ("an action selection", 0),
        ("a composer selection", 0),
        ("every panel", 0),
        ("mention", 0),
        ("model", 0),
        ("effort", 0),
        ("mode", 0),
        ("slash", 0),
        ("queued", 0),
        ("docked", 0),
        ("overlay", 0),
        ("read only", 0),
        ("read only, an approval", 0),
    ];

    /// The element tree of a recorded frame, as it is after the first paints.
    fn frame_node(view: &AppView<'_>) -> Node {
        let mut views = PartViews::default();
        views.thoughts.draw(&view.transcript.messages);
        let cards = view.transcript.workflow_cards_by_tool_call_id;
        views.diffs.draw(&view.transcript.messages, cards);
        node_with_views(view, &views, &PartViews::default())
    }

    /// What the host keeps for the parts of one transcript.
    #[derive(Default)]
    struct PartViews {
        thoughts: ThoughtTranscriptPartViews,
        diffs: ToolDiffViews,
    }

    /// The element tree with the views of the main transcript's parts and of the subagent's.
    fn node_with_views(view: &AppView<'_>, transcript: &PartViews, subagent: &PartViews) -> Node {
        let state = AppViewState {
            editor: &crate::renderer_editor::TuiInputEditor::default(),
            transcript_scroll: &ScrollState::following(),
            transcript_thoughts: &transcript.thoughts,
            subagent_scroll: &ScrollState::following(),
            subagent_thoughts: &subagent.thoughts,
            transcript_diffs: &transcript.diffs,
            subagent_diffs: &subagent.diffs,
            directory_scroll: &ScrollState::new(),
            ended_subagents_open: false,
            terminal_height: 60,
            logo: &empty_transcript_logo(None),
            spinner_ms: 0.0,
        };
        app_view_node(view, &state)
    }

    /// Each transcript shows its own thoughts unfolded, though both have one at the same place.
    /// (The two transcripts are put on one screen here; the original hides the main one.)
    #[test]
    fn each_transcript_reads_its_own_thoughts() {
        let messages = |name: &str| {
            json!([{"role": "agent", "content": "", "parts": [
                {"type": "thought", "contentCharCount": 4, "status": "thought", "text": name}
            ]}])
        };
        let controller = recorded_controller(&json!({
            "item": {"childSessionId": "sess_child", "subagentType": "Explore",
                     "title": "Look around", "status": "running"},
            "transcript": {"messages": messages("child"), "liveModelText": ""}
        }));
        draw(&json!({"messages": messages("main")}), |view| {
            let mut view = view.clone();
            view.subagent_view = Some(AppSubagentView {
                controller: &controller,
                copy: view.transcript.copy,
                content_width: 94,
                pending_main: false,
            });
            let (mut folded, mut unfolded) = (PartViews::default(), PartViews::default());
            folded.thoughts.draw(&view.transcript.messages);
            unfolded.thoughts.draw(&view.transcript.messages);
            unfolded.thoughts.toggle(ThoughtPlace {
                message: 0,
                role: MessageRole::Agent,
                part: 0,
            });
            let shown = |transcript, subagent| {
                let node = node_with_views(&view, transcript, subagent);
                let rows = screen_rows(&node, 100, 60);
                ["child", "main"].map(|text| rows.iter().any(|row| row.trim() == text))
            };
            assert_eq!(shown(&folded, &folded), [false, false]);
            assert_eq!(shown(&folded, &unfolded), [true, false]);
            assert_eq!(shown(&unfolded, &folded), [false, true]);
        });
    }

    /// Each transcript shows the colours of its own patch, though both have a call at the same place:
    /// the answer of the library went to one of the two. (Both transcripts are on one screen here.)
    #[test]
    fn each_transcript_reads_its_own_diffs() {
        // A restored message of the subagent's session has an input, one of the main transcript its
        // detail lines; each reader passes over what it does not know.
        let messages = |name: &str| {
            json!([{"role": "agent", "content": "", "parts": [{
                "type": "tool", "toolCallId": "c1", "toolName": "Edit", "status": "completed",
                "title": "Edit", "detailLines": [], "input": {"file_path": "a.rs"},
                "resultDisplay": {
                    "kind": "file_diff", "filePath": "a.rs", "additions": 1, "deletions": 0,
                    "lines": [], "structuredPatch": [
                        {"oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": 1,
                         "lines": [format!("+{name}")]}
                    ]
                }
            }]}])
        };
        let mut restored = messages("child");
        let display = restored[0]["parts"][0]["resultDisplay"].as_object_mut();
        display.unwrap().remove("lines");
        let controller = recorded_controller(&json!({
            "item": {"childSessionId": "sess_child", "subagentType": "Explore",
                     "title": "Look around", "status": "running"},
            "transcript": {"messages": restored, "liveModelText": ""}
        }));
        let highlighting = Arc::new(ShikiHighlighting::new(Arc::new(ScriptedLibrary::default())));
        // The views of these messages, with the colours of their patch or while they are waited for.
        let views = |messages: &[Message], answered: bool| {
            let mut views = PartViews::default();
            let jobs = views.diffs.draw(messages, None);
            assert_eq!(jobs.len(), 1);
            for (place, job) in jobs.into_iter().filter(|_| answered) {
                let colours = job.run(&highlighting, &CancelToken::new());
                views.diffs.settle(place, &job, colours);
            }
            views
        };
        draw(&json!({"messages": messages("main")}), |view| {
            let mut view = view.clone();
            view.subagent_view = Some(AppSubagentView {
                controller: &controller,
                copy: view.transcript.copy,
                content_width: 94,
                pending_main: false,
            });
            let subagent = view.subagent_view.as_ref().unwrap().view().unwrap();
            let SubagentViewBody::Transcript { messages, .. } = &subagent.body else {
                panic!("a transcript");
            };
            // Whether the code of each patch has the colour of the library.
            let coloured = |main: bool, child: bool| {
                let main = views(&view.transcript.messages, main);
                let node = node_with_views(&view, &main, &views(messages, child));
                let mut grid = Grid::new(100, 60);
                let area = Rect::from_size(100, 60);
                paint(&layout_with(&node, area, VIEW_LAYOUT), &mut grid);
                let lines = grid.text_lines();
                ["1 + child", "1 + main"].map(|text| {
                    let row = lines.iter().position(|line| line.trim() == text).unwrap();
                    let cells = grid.row(u16::try_from(row).unwrap()).iter();
                    let last = cells.rev().find(|cell| cell.text() != " ").unwrap();
                    last.style.fg == terminal_color("#112233")
                })
            };
            assert_eq!(coloured(false, false), [false, false]);
            assert_eq!(coloured(false, true), [true, false]);
            assert_eq!(coloured(true, false), [false, true]);
        });
    }

    /// The colours of the recorded frames (lanes/t18/app_view_colors.out), cell by cell: every
    /// background, and the colour and the weight of every cell that is not blank.
    #[test]
    fn all_frames_have_the_recorded_colors() {
        let frames = record("frame");
        let (mut labels, mut letters, mut unequal) = (Vec::new(), 0, Vec::new());
        for line in include_str!("../../../lanes/t18/app_view_colors.out").lines() {
            let (label, rows) = line.split_once('\t').unwrap();
            let rows: Value = serde_json::from_str(rows).unwrap();
            let frame = frames.iter().find(|one| one["case"]["label"] == label);
            let case = &frame.unwrap()["case"];
            let width = case["terminalWidth"].as_u64().unwrap_or(100);
            draw(case, |view| {
                let node = frame_node(view);
                let (count, cells) = unequal_colors(&node, u16::try_from(width).unwrap(), &rows);
                letters += count;
                unequal.extend(cells.iter().map(|cell| format!("{label} {cell}")));
            });
            labels.push(label);
        }
        let count = unequal.len();
        unequal.truncate(5);
        assert_eq!(labels, DRAWN_FRAMES.map(|(label, _)| label));
        assert_eq!((letters, count), (8942, 0), "{}", unequal.join("\n"));
    }

    /// Every row of the frames of lanes/t18/app_view_probe.out.
    #[test]
    fn the_screen_is_drawn_as_recorded() {
        let (mut drawn, mut unequal) = (Vec::new(), Vec::new());
        let frames = record("frame");
        assert_eq!(frames.len(), 16);
        for frame in &frames {
            let label = frame["case"]["label"].as_str().unwrap();
            let width = frame["case"]["terminalWidth"].as_u64().unwrap_or(100);
            draw(&frame["case"], |view| {
                let found = screen_rows(&frame_node(view), u16::try_from(width).unwrap(), 60);
                let rows = unequal_rows(&found, &frame["rows"]);
                drawn.push((label, rows.len()));
                unequal.extend(rows.iter().map(|row| format!("{label} {row}")));
            });
        }
        assert_eq!(drawn, DRAWN_FRAMES, "{}", unequal.join("\n"));
    }

    /// The rows a Markdown text shows, without the empty ones.
    fn shown_markdown(props: &MarkdownTextProps<'_>, width: usize) -> Vec<String> {
        let theme = zc_term::theme::Theme::dark();
        let rows = match markdown_text(props) {
            MarkdownElement::Text { content, .. } => {
                return content.lines().map(str::to_string).collect();
            }
            MarkdownElement::Markdown {
                content, streaming, ..
            }
            | MarkdownElement::Code {
                content, streaming, ..
            } if streaming => zc_term::markdown::render_streaming(&content, width, &theme),
            MarkdownElement::Markdown { content, .. } | MarkdownElement::Code { content, .. } => {
                zc_term::markdown::render(&content, width, &theme)
            }
        };
        rows.iter()
            .map(|row| row.spans.iter().map(|span| span.text.as_str()).collect())
            .map(|row: String| row.trim_end().to_string())
            .filter(|row| !row.is_empty())
            .collect()
    }

    /// The texts of the main conversation as they are shown, top to bottom: the user's, the
    /// agent's and the live text.
    pub(crate) fn transcript_landmarks(view: &AppView<'_>) -> Vec<String> {
        let props = view.transcript.props();
        let ContentPaneContent::Messages(rows) = content_pane(&props).content else {
            return Vec::new();
        };
        let mut all: Vec<String> = Vec::new();
        for row in rows {
            match row {
                MessageRowView::Nothing => {}
                MessageRowView::Timeline { text, .. } => all.push(text),
                MessageRowView::Message { children, .. } => {
                    for child in children {
                        match child {
                            TranscriptElement::Text { text, .. } => {
                                all.extend(text.lines().map(str::to_string));
                            }
                            TranscriptElement::Markdown(text) => {
                                all.extend(shown_markdown(&text, props.terminal_width));
                            }
                            other => panic!("no recorded frame shows {other:?}"),
                        }
                    }
                }
            }
        }
        all
    }

    /// The highlighter's record: what the original shows of a Markdown text once its worker has
    /// answered is what the helper of the frame tests takes for shown.
    #[test]
    fn a_markdown_text_is_shown_without_its_marks_as_recorded() {
        let mut texts = 0;
        for line in include_str!("../../../lanes/t18/markdown_worker_probe.out").lines() {
            let Some(row) = line.strip_prefix("text\t") else {
                continue;
            };
            let row: Value = serde_json::from_str(row).unwrap();
            if row["worker"] != "a web worker" || row["after"] == "the first paint" {
                continue;
            }
            let content = match (row["case"].as_str(), row["after"].as_str()) {
                (Some("changed later"), Some("3 s")) => "Some",
                _ => "Some *text*.",
            };
            let props = MarkdownTextProps {
                background_color: None,
                content,
                foreground_color: None,
                mode: None,
                streaming: false,
            };
            assert_eq!(json!(shown_markdown(&props, 40)), row["screen"], "{row}");
            texts += 1;
        }
        assert_eq!(texts, 3);
    }

    /// The texts that show where each part stands, top to bottom.
    pub(crate) fn landmarks(view: &AppView<'_>) -> Vec<String> {
        let copy = default_tui_copy();
        if let Some(subagent) = &view.subagent_view {
            let shown = subagent.view().unwrap();
            return shown.rows.into_iter().map(|row| row.text).collect();
        }
        let mut all = transcript_landmarks(view);
        let parts = match &view.input_area {
            AppInputArea::Approval {
                approval,
                content_width,
            } => {
                let panel = approval_panel(approval, Some(*content_width as f64));
                all.push(panel.title);
                return all;
            }
            AppInputArea::Selection {
                selection,
                content_width,
            } => {
                all.push(selection_panel(selection, Some(*content_width), copy).title);
                return all;
            }
            AppInputArea::Composer(parts) => parts,
        };
        for part in parts {
            all.extend(match *part {
                ComposerPart::LoginRequired => Some(login_required_panel(copy).title.to_string()),
                ComposerPart::FileMention {
                    content_width,
                    state,
                } => {
                    let panel = file_mention_panel(Some(content_width as f64), copy, state);
                    Some(panel.title.to_string())
                }
                ComposerPart::Selection {
                    content_width,
                    selection,
                } => Some(selection_panel(selection, Some(content_width), copy).title),
                ComposerPart::Models {
                    content_width,
                    current_model,
                    models,
                    selected_index,
                } => {
                    let width = Some(content_width as f64);
                    let panel =
                        model_suggestion_panel(width, current_model, models, selected_index);
                    Some(panel.title.to_string())
                }
                ComposerPart::Efforts {
                    content_width,
                    current_effort,
                    efforts,
                    selected_index,
                } => {
                    let width = Some(content_width as f64);
                    let panel =
                        effort_suggestion_panel(width, current_effort, efforts, selected_index);
                    Some(panel.title.to_string())
                }
                ComposerPart::Modes {
                    content_width,
                    current_mode,
                    modes,
                    selected_index,
                } => {
                    let width = Some(content_width as f64);
                    let panel = mode_suggestion_panel(width, current_mode, modes, selected_index);
                    Some(panel.title.to_string())
                }
                ComposerPart::SlashCommands {
                    content_width,
                    commands,
                    selected_index,
                } => {
                    let width = Some(content_width as f64);
                    slash_suggestion_panel(commands, width, copy, selected_index)
                        .map(|panel| panel.title.to_string())
                }
                ComposerPart::QueuedInputs {
                    content_width,
                    inputs,
                } => queued_input_panel(inputs, Some(content_width), copy).map(|panel| panel.title),
                ComposerPart::Input { ref props, .. } => Some(input_pane(props, copy).title),
                ComposerPart::ActiveStatus { .. } => None,
            });
        }
        all
    }

    /// The same view under the original's renderer: every part stands below the one before it,
    /// and the box takes keys only when the view says so.
    #[test]
    fn the_frames_show_the_parts_in_this_order() {
        let rows = record("frame");
        assert_eq!(rows.len(), 16);
        for row in rows {
            let case = &row["case"];
            let screen: Vec<&str> = row["screen"]
                .as_array()
                .unwrap()
                .iter()
                .map(|line| line.as_str().unwrap())
                .collect();
            draw(case, |view| {
                let mut from = 0;
                for text in landmarks(view) {
                    let at = screen[from..]
                        .iter()
                        .position(|line| line.contains(text.as_str()))
                        .unwrap_or_else(|| panic!("{case}: {text:?} from line {from}"));
                    from += at + 1;
                }
                let name = view.sidebar.as_ref().map(|bar| {
                    let product = sidebar(&bar.state, &bar.props(false, 60)).product;
                    format!("{}{}", product.0, product.1)
                });
                if let Some(name) = name {
                    assert!(screen[0].ends_with(&name), "{case}: {name}");
                }
                let pane = match &view.input_area {
                    AppInputArea::Composer(parts) => parts.iter().find_map(|part| match part {
                        ComposerPart::Input { props, .. } => Some(*props),
                        _ => None,
                    }),
                    _ => None,
                };
                assert_eq!(
                    json!(pane.map(|props| props.focused)),
                    row["focused"],
                    "{case}"
                );
                let takes_keys = pane.is_some() && view.accepts_input();
                for calls in [&row["typed"], &row["entered"]] {
                    assert_eq!(!calls.as_array().unwrap().is_empty(), takes_keys, "{case}");
                }
                assert_eq!(row["clicked"], json!([["copy"]]), "{case}");
            });
        }
        for row in record("composerInput") {
            draw(&json!({"readOnly": row["readOnly"]}), |view| {
                let calls = row["trace"].as_array().unwrap().len();
                assert_eq!(calls, if view.accepts_input() { 2 } else { 0 });
            });
        }
    }

    struct FocusEditor<'a>(&'a RefCell<Vec<Value>>);

    impl PromptInputEditor for FocusEditor<'_> {
        fn cursor_offset(&self) -> Result<usize, StaleEditor> {
            Err(StaleEditor)
        }
        fn set_cursor_offset(&mut self, _offset: usize) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn logical_cursor(&self) -> Result<LogicalCursor, StaleEditor> {
            Err(StaleEditor)
        }
        fn delete_range(
            &mut self,
            _start: LogicalCursor,
            _end: LogicalCursor,
        ) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn insert_text(&mut self, _text: &str) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn plain_text(&self) -> Result<String, StaleEditor> {
            Err(StaleEditor)
        }
        fn set_text(&mut self, _text: &str) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn goto_buffer_end(&mut self) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn focus(&mut self) -> Result<(), StaleEditor> {
            self.0.borrow_mut().push(json!(["focus"]));
            Ok(())
        }
        fn focused(&self) -> bool {
            false
        }
    }

    #[test]
    fn a_click_on_the_shell_makes_the_recorded_calls() {
        let rows = record("shellMouse");
        assert_eq!(rows.len(), 4);
        for row in rows {
            let trace = RefCell::new(Vec::new());
            let mut editor = FocusEditor(&trace);
            let editor =
                (row["editor"] == json!(true)).then_some(&mut editor as &mut dyn PromptInputEditor);
            let mut copy = || {
                trace.borrow_mut().push(json!(["copy"]));
                false
            };
            let read_only = row["readOnly"] == json!(true);
            assert!(shell_mouse_up(read_only, &mut copy, editor).is_ok());
            assert_eq!(json!(*trace.borrow()), row["trace"], "{row}");
        }
    }

    #[test]
    fn a_subagent_opens_from_the_sidebar_as_recorded() {
        let rows = record("openSubagent");
        assert_eq!(rows.len(), 8);
        for row in rows {
            let mut trace = Vec::new();
            let mut subagents = (row["subagents"] == json!(true)).then(|| controller(false));
            let mut toggled = false;
            let mut toggle = || {
                toggled = true;
                true
            };
            open_subagent(
                subagents.as_mut(),
                child(),
                &layout(row["sidebar"].as_str()),
                (row["noToggle"] == json!(false))
                    .then_some(&mut toggle as &mut dyn FnMut() -> bool),
            );
            if let Some(item) = subagents.as_ref().and_then(Subagents::selected) {
                trace.push(json!(["open", item.child_session_id()]));
            }
            if toggled {
                trace.push(json!(["toggleSidebar"]));
            }
            assert_eq!(json!(trace), row["trace"], "{row}");
        }
    }
}
