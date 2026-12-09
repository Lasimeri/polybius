# Lane t8, second brief (2026-12-02): the rest of the items the runtime waits on

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (with its last
section, "How to work"), `lanes/t8/BRIEF.md` (its rules and its order bind you),
`lanes/t8/STATUS.md` whole (what is done, every new public signature, the next steps),
`lanes/t8/REQUESTS.md`, then this file. Bind the lane with `./x claim t8` before the first
edit; builds use `ZC_LANE=t8`.

## State you start from

- Commit 780214c is verified (3,545 tests passed, 0 failed, 2 ignored): 8 of your files are
  done (system reminder source and prompt attachment, tool types items, tool registry, error
  payload, input normalization, the permission broker port and the broker).
- R-T8-4 is answered by giving you the file: `crates/zc-core/src/tool/tool_input_validation_issues.rs`
  is yours now (23 files in `guard-manifest/lanes/t8.files`).
- R-T8-1 (the missing FIELDS of seven structs of `tool/types.rs`, 146 struct literals in other
  lanes' files) is the coordinator's and will be done in one sweep when the other agents
  pause; do not add those fields. R-T8-2 and R-T8-3 are forwarded to their lanes.

## Work, in this order. Stop and report when all are done, or at a finished file when your
## context has grown large.

1. `tool/tool_input_validation_issues.rs`, then `tool/json_schema.rs` and
   `tool/input_validation_model_content.rs` (lane t7's `validation.rs` waits on
   `validate_json_schema_value` and `create_initial_input_validation_model_content`).
2. `memory/project_root.rs`, `memory/memory_file_path.rs`, `memory/recall/` (types, content,
   manifest, selector, index: `MemoryRecallState`, `createMemoryRecallState`): lane t5's runtime
   constructor and lane t6's helpers wait on them. Lane t6's wrapped `project_memory.rs` codes
   against `resolve_project_memory_root(&ProjectMemoryRootInput { .. })`: keep the names
   PORTING.md predicts and write the real signatures into STATUS.md.
3. `runtime_task/workflow_blocked_reminder.rs` (`WorkflowBlockedReminderClock`),
   `subagent/persistent_memory.rs` (`projectPersistentAgentMemoryTools`).
4. `tool/search/history.rs` (`compactDiscoveryMetadata`), `tool/search/exposure.rs`.
5. zc-contracts `hooks/workspace_hook_trust.rs`: whatever of the original file is missing
   (`WorkspaceHookBundleSnapshot` exists already).

## Rules and report format

Those of `lanes/t8/BRIEF.md`, unchanged: write in bulk, unchecked files wrapped, one file
unwrapped and checked at a time; after a change in zc-contracts the whole build stays at 0
errors; never rename or change the signature of an existing item; only your files; every build
through `./x` (only what you need); no commit, no push, no rack, no tunnel, no outside network,
no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings.
