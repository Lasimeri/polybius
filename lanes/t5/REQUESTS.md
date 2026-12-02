# Lane t5 requests (files lane t5 does not own)

## 2026-12-02 (first brief)

### R-T5-1 (coordinator; lane t3 owns the files) the substrate under the runtime struct

The runtime object of the original (agent-runtime.ts constructor, internal.ts fields) holds
values of types that live in files of lane t3 that are still one-line skeletons. Without them
`internal.rs`, `agent_runtime.rs`, `execution_state.rs`, `session_mode_port.rs`,
`permission_grant_recovery.rs`, `runtime.rs` and the three `internal_*_methods.rs` cannot be
written one to one (Rust needs the types to exist; writing them in lane t5 would duplicate
lane t3's files). Needed, in this order (TS lines in brackets), each ported one to one:

1. `agent/turn-state.ts` (266) -> `agent/turn_state.rs`: TurnState, TurnAttachment, ToolCall.
2. `tool/scheduler.ts` (245) -> `tool/scheduler.rs`: ToolScheduler, ToolSchedule, ToolDependency.
3. `tool/registry.ts` (147) -> `tool/registry.rs`: ToolRegistry, createToolRegistry.
4. `hooks/types.ts` (103) -> `hooks/types.rs`: HookRunner, HookRunResult.
5. `agent/message-history.ts` (731) -> `agent/message_history.rs`: MessageHistory,
   MessageHistoryImpl, RuntimeMessageEntry, countContextPrefixMessages.
6. `tool/executor/types.ts` (254) -> `tool/executor/types.rs`: ToolExecutor, ToolExecutorOptions;
   then `tool/executor/impl.ts` (191) with createToolExecutor and the executor files it calls.
7. `permission/broker.ts` (173), `memory/recall/index.ts` (41) + `types.ts` (35),
   `runtime-task/workflow-blocked-reminder.ts` (211), `hooks/workspace-hook-runtime-admission.ts`
   (330), `agent/session-history-hydrator.ts` (598), `agent/turn-machine.ts` (344),
   `subagent/persistent-memory.ts`, `hooks/index.ts` with its runners.

Items 1 to 5 (1,492 lines) unblock the struct's type; item 6 unblocks its construction.
Alternative that keeps three agents busy: move these files to lane t5 or t6.

### R-T5-2 (lane t4: `crates/zc-core/src/runtime/methods/config.rs`) one ActiveTurnKind

`ActiveTurnKind` and `ActiveTurnInfo` are items of `runtime/types.ts`; `methods/config.rs`
declares its own copies (lines 151 and 163). `runtime/types.rs` now declares them one to one
(same names, same fields, same serde). Please replace the copies in config.rs with
`use crate::runtime::types::{ActiveTurnInfo, ActiveTurnKind};` so that the crate has one of
each.

## 2026-12-02 (second brief)

R-T5-1 is answered (17 files moved to lane t5). What the remaining files need from other lanes
(full table in STATUS.md section 5, second-run list):

### R-T5-4 (lane t3) system reminders and the tool registry

1. `system_reminder/source.rs`: `SystemReminderSource` (the union of the prefix, persisted
   and per-request source lists), `SYSTEM_REMINDER_SOURCES`, `getSystemReminderDescriptor`,
   `wrapSystemReminderForSource`. agent/message_history.rs and
   agent/session_history_hydrator.rs need them.
2. `system_reminder/prompt_attachment.rs`: `buildPromptAttachmentReminderBodies`,
   `PromptAttachmentReminderInput` (agent/message_history.rs).
   The wrapped agent/message_history.rs codes against: `SystemReminderSource` as a `Copy`
   serde enum (variants `ContextPrefix`, `SkillsListing`, `TodoReminder`, `PromptAttachment`,
   ...), `SYSTEM_REMINDER_SOURCES` as an array of it, `PromptAttachmentReminderInput` with
   `Option` fields and `Default`, `PromptAttachmentReminderKind::{File, InlineText}`, and a
   conversion from the contracts' `AttachmentPreview` to its preview type. Lane t5 adapts to
   whatever lane t3 writes; these are the names PORTING.md predicts.
3. `tool/registry.rs`: `ToolRegistry`, `createToolRegistry` (tool/executor/types.rs and the
   runtime constructor).
4. `tool/types.rs`: `BackgroundTaskControlPort`, `ToolBatchEvent`, `ToolEntry`,
   `ToolResultSerialization` (tool/executor/types.rs, events.rs).
5. For the runtime constructor: `permission/broker.rs` (`createDenyPermissionBroker`),
   `memory/recall/*` (`MemoryRecallState`, `createMemoryRecallState`),
   `runtime_task/workflow_blocked_reminder.rs` (`WorkflowBlockedReminderClock`),
   `subagent/persistent_memory.rs` (`projectPersistentAgentMemoryTools`).

### R-T5-5 (lane t7) executor helpers first

`tool/executor/validation.rs` (`getInitialInputValidationModelContent`, for errors.rs),
`tool/executor/utils.rs` (`summarizeInput`, for events.rs),
`hooks/workspace_hook_runtime_admission.rs` (`WorkspaceHookRuntimeAdmissionPort`, for
hooks/types.rs), then `tool/executor/impl_.rs` (`createToolExecutor`, for the constructor).

### R-T5-6 (lane t2) tool search history

`tool/search/history.rs`: `compactDiscoveryMetadata` (agent/tool_search_hydration.rs).

### R-T5-7 (coordinator) unported contracts item

`zc-contracts` `hooks/workspace_hook_trust.rs`: `WorkspaceHookBundleSnapshot`
(hooks/types.rs `ConfiguredHookRunnerOptions`). Also `errors/error_payload.rs`
(`projectExecutionErrorPayload`, for tool/executor/errors.rs) is a skeleton; its owner is not
lane t5.

### R-T5-3 (coordinator, for part 5) an integration test file

Part 5 (one turn running end to end) needs `crates/zc-core/tests/runtime_turn.rs` (a scripted
model through the contracts' model port, scratch stores). Please create it empty when part 5
starts.
