# Lane t16 status (session event reducer of zc-tui), run 2

`apply_session_event_to_state` (crates/zc-tui/src/app_events.rs, `mod reducer`) equals the
original call for call on 19 recorded event streams (292 events, 443 setter calls; run 1 had 8
streams, 95 events, 149 calls). Test: `app_events::reducer_tests::recorded_streams_give_the_originals_calls`
(it loops over every stream of the fixture).

## Run 2

### Deviation removed: a tool part scheduled again

The original's `upsertToolPart` spreads the new part over the old one (`{ ...item, ...part }`):
a re-scheduled part takes detail lines, status `pending`, title (even absent), call id and tool
name, and KEEPS `error`, `output` and `resultDisplay`. Added `upsert_scheduled_tool_part`
(app_tool_transcript.rs) beside the unchanged `upsert_tool_part`; `apply_tool_transcript_event`
uses it. Pinned by stream `rescheduled` (the badtool stream with a copy of its
tool_call_scheduled event after tool_call_error: the runtime never schedules a call id twice):
the original's call 14 is `setMessages` with the part `pending` and still holding
`error: "Tool input failed inputSchema validation"`; the old function would have dropped it.

### Streams recorded (record_streams_probe.ts), all equal to the original

| stream | events | calls | new event types reached |
|---|---|---|---|
| rescheduled | 22 | 30 | (tool_call_scheduled after an error) |
| permission_allow | 25 | 31 | permission_requested, permission_resolved, session_mode_changed |
| permission_deny | 16 | 18 | permission_requested, permission_resolved |
| steer | 10 | 17 | turn_steer_queued |
| steer_tool | 23 | 31 | turn_steer_queued (with a tool batch) |
| steer_cancel | 7 | 9 | turn_steer_queued then a cancel |
| queue | 17 | 32 | two prompt commands via enqueueRuntimeCommand |
| compact | 24 | 48 | compact_started, compact_boundary, compact_completed (manual `/compact`) |
| model_selected | 10 | 18 | model_selected (intent.modelSelection, reasoningLevel high) |
| network_recovery | 19 | 28 | model_network_status, stream_recovery_started / anchor_selected / tail_discarded / retry_started |
| webfetch | 24 | 32 | network_request_status (scripted HTTP client port, no network) |

Permission uses ExitPlanMode in build mode with plan on (the tool that always asks; Write in
guarded mode, inside or outside the workspace, did not ask). No comparison showed a difference:
the port needed no fix beyond the deviation above.

### Not recorded, with the reason

- session_created: no code of the original's packages emits it (only consumers: the TUI and the
  bootstrap protocol mappers).
- turn_steer_drained, turn_steer_discarded: emitted by steering.ts, but none of the three steer
  scripts (delivered, delivered after a tool batch, cancelled) reaches them on the test runtime.
- dynamic_workflow_run_progress: needs a dynamic workflow run (a workflow store and a run
  engine); not scripted.
- compact_failed, session_resumed, session_compacted, target_changed, model_error,
  assistant_message: not attempted in this run.

## Files

| file | state |
|---|---|
| state.rs, app_event_data.rs, app_model_streaming.rs, app_network_events.rs, app_transcript_errors.rs, app_turn_complete.rs, app_queued_inputs.rs, app_compact_timeline.rs, app_workflow_events.rs, app_workflow_mirror.rs, app_transcript_stream.rs, app_modified_files.rs, app_events.rs, app_session_event_handler.rs, app_subagent_events.rs, app_model_ref.rs | done (run 1) |
| app_tool_transcript.rs | done; run 2 added `upsert_scheduled_tool_part` |
| app_locale.rs | done; run 2: `use zc_i18n::types::TuiCopy` became `pub use` (coordinator request for R-T18-2) |
| app_model.rs | done; run 2 added `DraftAttachment` (+ File/Image structs), `SlashCommand`, `SlashSelectionState` and the effort/model/mode selection state aliases |
| types.rs | done except `TuiOptions` and its callback types (the screen uses its own client); run 2 added the clipboard image, slash suggestion, effort option, submit result, restored transcript, send result |
| app_input.rs | done, whole file (pinned by input_probe.ts) |
| app_submit.rs | partly: the pure transcript functions (pinned by submit_probe.ts); `submitDuringActiveTurn` / `submitIdleTurn` not written (need `TuiOptions`) |
| app_submit_controller.rs | the routing decision of `useSubmitValue` (`route_submitted_value`); the React hook left out |
| theme/index.rs | header only: a barrel over five unported sibling files that are in no lane |
| app_tool_diff_display.rs, app_tool_path_display.rs, app_terminal_width.rs, app_selection_keyboard.rs | unchanged |

## Deviations

- Usage counts are i64 (fraction cut).
- `new Date()` is `SessionEventHandlers::now_ms`.
- Workflow mirror records are BTreeMaps; "same reference" is "the mirror moved through".
- Applied event id set is `AppliedSessionEventIds` (VecDeque + HashSet).
- JavaScript `\s` is `char::is_whitespace` (app_input.rs, app_submit.rs).

## Requests

- To lane t18: a scheduled tool part should go through `upsert_scheduled_tool_part` (the
  original's semantics) wherever the screen today calls `upsert_tool_part` for a scheduled part.
- `TuiOptions` (types.ts lines 301 to 342) is the missing piece for `submitDuringActiveTurn` /
  `submitIdleTurn`; whether it is ported or the screen's client stays is a coordinator decision.

## Probes

All run with `HOME=$PWD/lanes/t16/scratch/home ./x js lanes/t16/<probe>.ts`:
record_streams_probe.ts (writes session_event_streams.json), reducer_probe.ts (writes
reducer_calls.json), submit_probe.ts, input_probe.ts (print).
