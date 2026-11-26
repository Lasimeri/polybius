# Lane t1 status: tools and the agent loop for `polybius chat`

Where I am: slice A done and reported; the lane stops here (the coordinator takes slices B, C and
everything after). Design and seams: lanes/t1/API.md.

Stage reached: slice A: the agent loop on the screen with Read end to end.

## Checks (last run)

- `ZC_LANE=t1 ./x mine -p polybius -p zc-core -p zc-tui -p zc-adapters`: no diagnostics, whole
  build 0 errors 0 warnings.
- `ZC_LANE=t1 ./x clippy-mine` (same packages): no findings.
- `ZC_LANE=t1 timeout 600 ./x test -p polybius -p zc-core -p zc-tui`: polybius 35 unit + 3
  agent_loop + 3 home_file + 2 tools, zc-core 53, zc-tui 10, all pass. zc-adapters `fs::` 7 pass.
- `./x build -p polybius`: Finished.

## Tools

| tool | state |
|---|---|
| Read | working end to end (text files); images, videos and PDF not ported: an image or video path is a tool error saying so, a PDF is read as text (the reference's behaviour for a model without PDF input) |
| Write, Edit, Bash, TaskOutput, TaskStop | not offered: coordinator's slices B and C |
| TodoWrite, TodoRead, AskUserQuestion, WebFetch, EnterPlanMode, ExitPlanMode | not offered: stage 3 (coordinator) |
| ReadSessionContext, Skill, SendMessage, ReplyToChannel, Agent | not offered: stage 4 (coordinator) |

## Decisions

- Model side: zc-aisdk (`compat_provider` + `stream_text`); chat_client.rs keeps the model list,
  the event type and the raw chunk parser. Live statistics: provider options for
  `timings_per_token` / `return_progress` / `max_completion_tokens`, raw chunks for `timings` and
  `prompt_progress`, a `LanguageModel` wrapper for the response head time.
- Statistics of a reply describe its current model request; a new step starts them over.
- System prompt: the port of `core/src/context/builder.ts`; the home instruction file goes into
  the `context_prefix` meta user message as ZCodium puts instruction files.
- Reasoning goes back to the model as the reasoning of its assistant message (also across turns,
  as ZCodium does for one model), normalized as reasoning-history-normalization.ts does; a stopped
  stream keeps its partial output in the history, a failed one does not.

## Files

| file | state |
|---|---|
| zc-core context/utils.rs, types.rs, dynamic_sections.rs, builder.rs | done (builder pinned against req-001's system message) |
| zc-core context/sections/{cli_prefix,identity,current_date,request_user_context,memory,env_info,desktop,skills,workflow_actor}.rs | done |
| zc-core memory/index_content.rs | unverified: top-level HTML comments found with pulldown-cmark, not marked |
| zc-core memory/project_memory_retrieval_branch.rs | done |
| zc-core runtime/methods/turn_output_token_continuation.rs | partial: texts, limit and classification; the runtime-entry functions need the agent runtime |
| zc-core tool/types.rs | partial: context ports joined only as tools need them |
| zc-core tool/path_normalization.rs | done for POSIX (Windows branch and NFC not carried) |
| zc-core tool/path_policy.rs, read_file_state.rs, provider_visible_order.rs, handlers/read_text.rs | done |
| zc-core tool/handlers/read.rs | partial: images, videos, PDF not ported; no read-state metadata recorder |
| zc-adapters fs/text_metadata.rs, text_range_reader.rs | done |
| zc-adapters fs/index.rs | partial: searchFiles / searchText answer `unsupported` |
| zc-tui app_model.rs | partial: the transcript model, approval decisions, queued input, context usage |
| zc-tui app_terminal_width.rs, app_tool_path_display.rs (POSIX), app_thought_components.rs | done |
| zc-tui app_tool_transcript.rs | done except `applyToolTranscriptEvent` (session event dispatcher; the screen feeds the same transitions) |
| zc-tui app_tool_components.rs | done except the Shiki side-by-side diff view |
| polybius chat.rs, chat_client.rs, chat_state.rs, chat_view.rs, chat_agent.rs, chat_parts.rs, chat_tools.rs, chat_tool_view.rs, chat_session.rs | done for slice A |
| polybius chat_approval.rs | empty slot (the coordinator's approval panel) |
| polybius tests/agent_loop.rs, tests/tools.rs | done |
