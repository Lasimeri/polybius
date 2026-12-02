# Lane t8, first brief (2026-12-02): the items the runtime object waits on

Read first, in this order: `docs/PORTING.md`, `docs/FOUNDATIONS.md`,
`lanes/COMMON-RULES-T2-T3.md` (above all its last section, "How to work"), `lanes/t5/BRIEF.md`
(what one to one means), section 0 and the blocker table of `lanes/t5/STATUS.md`, the entries
R-T5-4 to R-T5-7 of `lanes/t5/REQUESTS.md`, R-T6-1 of `lanes/t6/REQUESTS.md`, then this file.
Bind the lane with `./x claim t8` before the first edit; builds use `ZC_LANE=t8`.

## What this lane is

Three lanes port the original's runtime object one to one (t5 the runtime struct and the turn
loop, t6 its helpers, t7 the tool executor and the hooks). All three are stopped by the same
few missing items in files none of them owns. Those 22 files are yours
(`guard-manifest/lanes/t8.files`); about 3,900 TypeScript lines. Lane t5 has already written
its blocked files and left them wrapped, coded against the names PORTING.md predicts (R-T5-4
item 2 lists the shapes it assumed): keep exactly those names.

One to one: every exported and internal item of a TypeScript file becomes an item of the same
name in the Rust file the ledger names, same order, same control flow, same texts. Five of your
files already hold code (`system_reminder/source.rs` and `tool/registry.rs` in part,
`tool/types.rs`, and in zc-contracts `hooks/workspace_hook_trust.rs` and
`interfaces/permission_port.rs`): COMPLETE them (add what is missing); never rename or change
the signature of an item that exists, other lanes and the chat screen compile against it.

## Work, in this order (the order in which the waiting lanes need it). Stop and report when all
## 22 files are done, or earlier at a finished file when your context has grown large.

1. `system_reminder/source.rs` (`SystemReminderSource` as the union of the prefix, persisted
   and per-request source lists, `SYSTEM_REMINDER_SOURCES`, `getSystemReminderDescriptor`,
   `wrapSystemReminderForSource`, and whatever else of the file is missing), then
   `system_reminder/prompt_attachment.rs` whole.
2. `tool/types.rs`: `BackgroundTaskControlPort`, `ToolBatchEvent`, `ToolEntry`,
   `ToolResultSerialization` and every other item of the file that is missing;
   `tool/registry.rs`: `ToolRegistry`, `createToolRegistry`.
3. `errors/error_payload.rs`, `tool/json_schema.rs`, `tool/input_normalization.rs`,
   `tool/input_validation_model_content.rs`.
4. zc-contracts `interfaces/permission_port.rs`: the optional-method form the other ports of
   the contracts already use for `PermissionBrokerPort` (`implements`, `resolve_permission`,
   `list_pending_requests`, with defaults so that every existing implementor keeps compiling);
   then `permission/broker.rs` whole (`createDenyPermissionBroker` and the rest).
5. `memory/project_root.rs`, `memory/memory_file_path.rs`, `memory/recall/` (types, content,
   manifest, selector, index: `MemoryRecallState`, `createMemoryRecallState`).
6. `runtime_task/workflow_blocked_reminder.rs` (`WorkflowBlockedReminderClock`),
   `subagent/persistent_memory.rs` (`projectPersistentAgentMemoryTools`).
7. `tool/search/history.rs` (`compactDiscoveryMetadata`), `tool/search/exposure.rs`.
8. zc-contracts `hooks/workspace_hook_trust.rs`: `WorkspaceHookBundleSnapshot` and whatever
   else of the original file is missing.

Method (the user's order): write the files of a step in bulk, each unchecked file wrapped in
`#[cfg(any())] mod unverified { ... }`; then unwrap ONE file at a time and bring it to zero
diagnostics, clippy, fmt and passing tests. For a file that already holds code, write the
additions into the file inside such a wrapped module first, then move them into place and
check. After a change in zc-contracts check the crates that use it too
(`./x mine -p zc-contracts -p zc-core -p zc-adapters -p polybius`): the whole build must stay
at 0 errors. Tests: the original's pure-logic tests of a file ported into it; where there are
none, input and output pairs pinned by a probe (`./x js <probe>`, probes under `lanes/t8/`,
run with their working directory under `lanes/t8/scratch` and the probe named by its absolute
path). Write `lanes/t8/STATUS.md` after every finished file: the waiting lanes read it.

## Rules

Only your files and `lanes/t8/`; no new file, no new dependency, no manifest change (requests
into `lanes/t8/REQUESTS.md`); no `todo!()` or placeholder in a done file; no stand-in for a
type another lane owns; scratch only, no machine path in a test, nothing under the user's home;
no agent id in any file; no non-ASCII character in a Rust file; every build through `./x`
(build only what you need, never `--all-targets` of the workspace; disk space is short); no
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings. Other agents write the same crate: if a file of
theirs does not compile, wait a minute and retry; read your diagnostics by file path.

## Report format

Per file: done with its test count, written and still wrapped, or not written with the exact
missing item. Every place where one to one could not be kept and why, requests. Exact numbers.
