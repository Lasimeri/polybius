//! Port of `apps/zcode-cli/packages/i18n/src/locales/en-US.ts`: the English catalog.
//!
//! The catalog is the static `EN_US` (the TypeScript constant `enUS`). Every text is
//! byte-identical to the TypeScript; the catalog functions are non-capturing closures that
//! the compiler turns into `fn` pointers.

use crate::types::{
    CliCopy, CliErrorsCopy, SupportedLocale, TuiCopy, TuiCopyCopy, TuiEffortCopy,
    TuiFileMentionCopy, TuiFileMentionRowInput, TuiInputCopy, TuiLoginRequiredCopy,
    TuiLoginSetupCopy, TuiLoginSetupInputCopy, TuiLoginSetupOptionsBigmodelApiKeyCopy,
    TuiLoginSetupOptionsBigmodelOauthCopy, TuiLoginSetupOptionsCopy,
    TuiLoginSetupOptionsZaiApiKeyCopy, TuiLoginSetupOptionsZaiOauthCopy, TuiLoginSetupPendingCopy,
    TuiModelCopy, TuiModelRetryScheduledInput, TuiSelectionCopy, TuiSelectionFilterLineInput,
    TuiSidebarApiCopy, TuiSidebarCacheCopy, TuiSidebarCacheReadWriteInput, TuiSidebarContextCopy,
    TuiSidebarCopy, TuiSidebarMcpCopy, TuiSidebarMcpStatusCopy, TuiSidebarMcpSummaryInput,
    TuiSidebarModifiedFilesCopy, TuiSidebarRequestCopy, TuiSidebarRunCopy, TuiSidebarSectionsCopy,
    TuiSidebarStatusCopy, TuiSidebarSubagentsCopy, TuiSidebarSubagentsStatusCopy,
    TuiSidebarTodosCopy, TuiSlashCopy, TuiSlashRowInput, TuiStatusCopy, TuiTerminalCopy,
    TuiTranscriptCompactCopy, TuiTranscriptCompactRetryingInput, TuiTranscriptCopy,
    TuiTranscriptRolesCopy, TuiTranscriptThoughtCopy, TuiTranscriptWorkflowActorRowInput,
    TuiTranscriptWorkflowCollapsedInput, TuiTranscriptWorkflowCopy,
    TuiTranscriptWorkflowInterruptedNoticeInput, TuiTranscriptWorkflowNodesInput,
    TuiTranscriptWorkflowStatusCopy, TuiTranscriptWorkflowStopReasonCopy,
    TuiTranscriptWorkflowUsageInput, ZCodeCopy,
};

/// The English catalog.
pub static EN_US: ZCodeCopy = ZCodeCopy {
    locale: SupportedLocale::EnUs,
    cli: CliCopy {
        errors: CliErrorsCopy {
            locale_unsupported: |value| {
                format!(
                    "Unsupported --locale value: {value}. Supported locales: en-US, zh-CN, fa-IR, auto."
                )
            },
        },
        help: |version| {
            format!(
                r#"zcode {version}

Usage:
  zcode [command] [options]

With no command, zcode opens the full-screen TUI.

Commands:
  app-server Run the ZCode Protocol stdio app server
  commands   List custom slash commands (`commands list`)
  doctor     Inspect runtime and packaging assumptions
  login [zai|bigmodel]  Sign in through browser authorization
  logout     Remove the shared Z.AI login credentials
  plugins    Manage plugins and marketplaces (`plugins list|install|uninstall|enable|disable|update|validate|marketplace ...`; alias: plugin)
  skills     List local skills (`skills list`)
  tui        Open the terminal UI
  version    Print the CLI version

Options:
  -h, --help       Show help
  -v, --version    Show version
  -p, --prompt <text>  Run a single prompt without opening the TUI
  --memory-bench   With --prompt, enable automatic Memory extraction and wait before exiting (requires Memory enabled)
  --browser-use <mode> Enable Browser Use backend (supported: headless)
  --surface <surface>  Presentation surface for headless prompts/app-server: terminal or desktop
  --browser-executable <path> Chrome/Chromium executable for headless Browser Use
  --attach <path>  Attach a local file to --prompt; repeat for multiple files
  --cwd <path>     Run this command from the given directory
  --disallowed-tools, --disallowedTools <tools...>
    Remove whole tools for this prompt/TUI run only; saved settings are unchanged.
    Comma or space-separated tool names, e.g. "Bash Edit".
    "Bash(git *)" removes all of Bash; command patterns are not matched.
  --toolsearch-mode <auto|native|local|off> ToolSearch mode (default: off; this launch only)
  --force-mcs      Force mid-conversation system projection for Anthropic providers
  --locale <locale>  UI locale: en-US, zh-CN, or auto
  --mode <mode>    Permission mode for prompts: build, edit, plan, yolo, or guarded (default: yolo for --prompt)
  --resume <sessionId>  Resume a persisted session by sessionId (sess_...)
  --target <text>  Run or set the session goal in headless mode
  --target-replace Replace any existing session goal set by --target
  --workflow-mode <mode>  Dynamic workflows for prompts/TUI: disabled, onDemand, or alwaysOn (default: disabled)
  -c, --continue        Resume the latest session for the current directory
  --json           Print machine-readable JSON where supported
  --no-browser     Print the OAuth URL without opening a browser
  --no-color       Disable ANSI colors
  --verbose        Print extra diagnostic detail

Slash Commands:
  /help [command]       Show slash command help
  /login                Choose Z.AI or BigModel browser login
  /logout               Remove the shared Z.AI login credentials
  /compact [instructions]  Compact the current conversation
  /expert [status|resume|stop|<task>]  Run or manage the expert workflow
  /dwf [list|cancel|resume]  List, cancel, or resume dynamic workflow runs
  /fork [latest|checkpointId]  Fork a new session from a workspace checkpoint
  /mcp [list|status|connect|disconnect]  Show or manage MCP servers
  /mode [mode]          Show or switch permission mode: build, edit, plan, yolo, or guarded
  /model [id]           Show or switch the current session model
  /new                  Start a fresh session in the TUI
  /resume [sessionId]   Resume a session by sessionId; omit it for latest in cwd
  /rewind [latest|checkpointId]  Show latest checkpoint or restore workspace files
  /skill [name] [task]  List skills, or force the next prompt to load one
  /goal [action]        Show or set the current session goal
"#
            )
        },
    },
    tui: TuiCopy {
        copy: TuiCopyCopy {
            copied: "Copied selected text to clipboard.",
            failed: "Could not copy selected text.",
            unavailable: "Text clipboard copy is not available in this terminal.",
        },
        effort: TuiEffortCopy {
            disabled: "disabled",
            enabled: "enabled",
        },
        input: TuiInputCopy {
            active_status_hint: "esc to interrupt",
            busy_placeholder: "Type to queue input",
            placeholder: "Type a prompt",
            queued_more: |count| format!("+ {count} more queued"),
            queued_submit_hint: "Submitted after the next tool call.",
            queued_title: |count| format!(" Queue ({count}) "),
            title: "Input",
            no_history_source: "No input history source is configured.",
            no_previous_input: "No previous input for this project.",
            restored_previous_input: "Restored previous input.",
            restored_previous_input_with_attachments: |count| {
                format!("Restored previous input with {count} attachment(s).")
            },
            restore_previous_input_failed: "Could not restore previous input.",
            type_prompt: "Type a question and press Enter.",
        },
        login_required: TuiLoginRequiredCopy {
            help: "Use /model to view models, or /login to connect a Coding Plan account.",
            message: "No available models. Configure a provider or sign in with /login.",
            status: "No available models. Configure a provider or sign in with /login.",
            title: "model setup required",
        },
        login_setup: TuiLoginSetupCopy {
            empty_message: "No login options are available.",
            help: "Use Up/Down to choose, Enter to select.",
            options: TuiLoginSetupOptionsCopy {
                bigmodel_api_key: TuiLoginSetupOptionsBigmodelApiKeyCopy {
                    input_primary: "Enter BigModel Coding Plan API Key",
                    input_secondary: "Paste the key here. It is hidden while typing.",
                    primary: "BigModel Coding Plan API Key",
                    secondary: "Paste a Coding Plan API key manually.",
                },
                bigmodel_oauth: TuiLoginSetupOptionsBigmodelOauthCopy {
                    pending_primary: "Waiting for BigModel authorization",
                    pending_secondary: "Complete sign-in in your browser. Authorization is detected automatically.",
                    primary: "BigModel Coding Plan",
                    secondary: "Open browser login; authorization is detected automatically.",
                },
                zai_api_key: TuiLoginSetupOptionsZaiApiKeyCopy {
                    input_primary: "Enter Z.AI Coding Plan API Key",
                    input_secondary: "Paste the key here. It is hidden while typing.",
                    primary: "Z.AI Coding Plan API Key",
                    secondary: "Paste a Coding Plan API key manually.",
                },
                zai_oauth: TuiLoginSetupOptionsZaiOauthCopy {
                    pending_primary: "Waiting for Z.AI authorization",
                    pending_secondary: "Complete sign-in in your browser. I will continue when authorization finishes.",
                    primary: "Z.AI Coding Plan",
                    secondary: "Open browser login and create a Coding Plan API key.",
                },
            },
            pending: TuiLoginSetupPendingCopy {
                cancel_status: "Login cancelled. Choose a setup method.",
                help: "Esc cancels and returns to setup choices.",
                status: "Waiting for browser authorization...",
            },
            input: TuiLoginSetupInputCopy {
                cancel_status: "API key entry cancelled. Choose a setup method.",
                clear_status: "API key input cleared.",
                empty_status: "API key is required.",
                help: "Enter saves the key. Esc returns to setup choices.",
                placeholder: "Paste API key",
                status: "Enter the API key, then press Enter.",
                submit_status: "Saving API key...",
            },
            prompt: "Choose a login or API key setup method.",
            response: "Choose how to set up a Coding Plan provider.",
            title: "Set Up Coding Plan",
        },
        model: TuiModelCopy {
            request_failed: |message| format!("Model request failed: {message}"),
            response_received: "Model response received.",
            response_received_with_tokens: |tokens| {
                format!("Model response received. {tokens} tokens.")
            },
            retry_scheduled: |&TuiModelRetryScheduledInput {
                                  attempt,
                                  delay,
                                  max_attempts,
                                  reason,
                              }| {
                format!(
                    "Retrying model request {attempt}/{} in {delay}: {reason}",
                    max_attempts.saturating_sub(1).max(1)
                )
            },
            stream_stalled: "Model stream stalled.",
        },
        sidebar: TuiSidebarCopy {
            subagents: TuiSidebarSubagentsCopy {
                title: "Subagents",
                empty: "No subagents yet.",
                empty_output: "No output yet.",
                back: "← Main conversation",
                readonly: "Read-only · Esc to return",
                loading: "Loading subagent output...",
                unavailable: "Subagent output unavailable.",
                retry: "Retry",
                more: "Load more",
                pending_main: "Main conversation needs your input \u{2014} return to respond",
                ended: |count| format!("Ended ({count})"),
                status: TuiSidebarSubagentsStatusCopy {
                    running: "running",
                    waiting: "waiting",
                    blocked: "blocked",
                    success: "completed",
                    failed: "failed",
                    cancelled: "cancelled",
                    lost: "lost",
                },
            },
            api: TuiSidebarApiCopy {
                empty: "No API calls yet.",
                model: "Model",
                more: |count| format!("+{count} more"),
                requests: "Requests",
                server: "Server",
            },
            cache: TuiSidebarCacheCopy {
                hit: "hit",
                last_hit: "last hit",
                last_miss: "last miss",
                read_write: |&TuiSidebarCacheReadWriteInput { read, write }| {
                    format!("{read} read / {write} write")
                },
                total: "total",
            },
            context: TuiSidebarContextCopy {
                cache: "Cache",
                cache_read_write: "Cache R/W",
                input_output: "I/O",
                reason: "Reason",
                tokens: "Tokens",
                used: "Used",
                window: "Window",
            },
            modified_files: TuiSidebarModifiedFilesCopy {
                empty: "No file changes yet.",
                more: |count| format!("+{count} more"),
            },
            mcp: TuiSidebarMcpCopy {
                empty: "No MCP servers configured.",
                load_failed: "MCP status unavailable.",
                loading: "Loading MCP status...",
                more: |count| format!("+{count} more"),
                servers: "Servers",
                status: TuiSidebarMcpStatusCopy {
                    connected: "connected",
                    connecting: "connecting",
                    disabled: "disabled",
                    disconnected: "disconnected",
                    failed: "failed",
                    untrusted: "untrusted",
                },
                summary: |&TuiSidebarMcpSummaryInput { connected, total }| {
                    format!("{connected}/{total} connected")
                },
                tools: |count| format!("{count} {}", if count == 1 { "tool" } else { "tools" }),
            },
            request: TuiSidebarRequestCopy {
                complete: "complete",
                error: "error",
                error_with_status: |status_code| format!("error {status_code}"),
                pending: "pending",
            },
            status: TuiSidebarStatusCopy { last: "Last" },
            run: TuiSidebarRunCopy {
                draft: "Draft",
                draft_chars: |count| format!("{count} chars"),
                draft_empty: "empty",
                messages: "Messages",
                mode: "Mode",
                model: "Model",
                provider: "Provider",
                thought: "Thought",
                trace: "Trace",
                turn: "Turn",
                workspace: "Workspace",
            },
            sections: TuiSidebarSectionsCopy {
                apis: "APIs",
                context: "Context",
                mcp: "MCP",
                modified_files: "Modified Files",
                run: "Run",
                status: "Status",
                todos: "Todos",
            },
            shell_subtitle: "OpenTUI shell",
            title: "Sidebar",
            todos: TuiSidebarTodosCopy {
                empty: "No todos yet.",
                more: |count| format!("+{count} more"),
                progress: "Progress",
            },
        },
        status: TuiStatusCopy {
            compact_failed: "Context compression failed.",
            compacted: "Conversation compacted.",
            compacting: "Compressing context...",
            interrupted_stream_discarded: "Interrupted model stream discarded.",
            model_calling: "Calling model...",
            permission_requested: |tool_name| format!("Permission requested for {tool_name}."),
            permission_resolved: |tool_name| format!("Permission resolved for {tool_name}."),
            ready: "Ready.",
            recovering_stream: "Recovering interrupted model stream...",
            retrying_stream: "Retrying model stream...",
            session_resumed: "Session resumed.",
            target_changed: |action| format!("Target {action}."),
            thinking: "Thinking...",
            tool_completed: |tool_name| format!("Tool {tool_name} completed."),
            tool_failed: |tool_name| format!("Tool {tool_name} failed."),
            tool_pending: |tool_name| format!("Tool {tool_name} pending."),
            tool_running: |tool_name| format!("Tool {tool_name} running."),
            turn_failed: "Turn failed.",
        },
        terminal: TuiTerminalCopy {
            requires_interactive: "TUI requires an interactive terminal.",
            starting: "Starting ZCode... Ctrl+C to exit",
        },
        transcript: TuiTranscriptCopy {
            compact: TuiTranscriptCompactCopy {
                completed: "Context compressed",
                failed: "Context compression failed",
                interrupted: "Context compression interrupted",
                retry: |command| format!("Ctrl-R to retry {command}"),
                retrying: |&TuiTranscriptCompactRetryingInput {
                               attempt,
                               max_attempts,
                           }| {
                    if max_attempts > 0 {
                        format!("Retrying context compression ({attempt}/{max_attempts})")
                    } else {
                        "Retrying context compression".to_owned()
                    }
                },
                skipped: "Context is up to date; no compression needed",
                started: "Compressing context",
            },
            roles: TuiTranscriptRolesCopy {
                agent: "Agent",
                system: "System",
                user: "User",
            },
            thought: TuiTranscriptThoughtCopy {
                complete: "Thought",
                thinking: "Thinking...",
            },
            title: "Transcript",
            workflow: TuiTranscriptWorkflowCopy {
                actors: "actors:",
                actor_row: |&TuiTranscriptWorkflowActorRowInput { name, status }| {
                    format!("{name} - {status}")
                },
                usage: |&TuiTranscriptWorkflowUsageInput { spent_tokens }| {
                    format!("usage: {spent_tokens} tokens")
                },
                collapsed: |&TuiTranscriptWorkflowCollapsedInput {
                                label,
                                status,
                                nodes_settled,
                                nodes_total,
                            }| {
                    format!("Workflow {label} - {status} ({nodes_settled}/{nodes_total} steps)")
                },
                error: |message| format!("error: {message}"),
                expand_hint: "+ to expand",
                collapse_hint: "- to collapse",
                log: "log:",
                nodes: |&TuiTranscriptWorkflowNodesInput {
                            nodes_settled,
                            nodes_total,
                        }| {
                    format!("{nodes_settled}/{nodes_total} steps settled")
                },
                result: |preview| format!("result: {preview}"),
                status: TuiTranscriptWorkflowStatusCopy {
                    completed: "completed",
                    errored: "errored",
                    pending: "pending",
                    running: "running",
                    stopped: "stopped",
                },
                stop_reason: TuiTranscriptWorkflowStopReasonCopy {
                    user: "by you",
                    model: "by the agent",
                    provider: "model error",
                    interrupted: "process exited",
                    superseded: "superseded by an amended run",
                },
                truncated: "(truncated - full history in the run journal)",
                interrupted_notice: |&TuiTranscriptWorkflowInterruptedNoticeInput {
                                         label,
                                         run_id,
                                     }| {
                    format!(
                        "Workflow {label} was interrupted and can be resumed: /dwf resume {run_id}"
                    )
                },
            },
        },
        selection: TuiSelectionCopy {
            default_help: "Enter selects, Esc cancels",
            disabled: |reason| format!(" [disabled: {reason}]"),
            filter_line: |&TuiSelectionFilterLineInput { filter, help }| {
                format!(
                    "filter: {} | {}",
                    if filter.is_empty() { "-" } else { filter },
                    help.unwrap_or("Enter selects, Esc cancels")
                )
            },
            no_filter: "-",
        },
        file_mention: TuiFileMentionCopy {
            empty: "No matching workspace paths.",
            loading: "Loading workspace paths...",
            row: |&TuiFileMentionRowInput { path, selected }| {
                format!("{} {path}", if selected { ">" } else { " " })
            },
            title: "Files",
        },
        slash: TuiSlashCopy {
            title: "Commands",
            row: |&TuiSlashRowInput {
                      name,
                      selected,
                      summary,
                  }| {
                format!("{} /{name}  {summary}", if selected { ">" } else { " " })
            },
        },
    },
};
