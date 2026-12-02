# Lane t7 status: the tool executor and the hooks, ported one to one

Source: `apps/zcode-cli/packages/core/src/tool/executor/` and `.../hooks/` (42 skeleton files,
6,393 TS lines; `guard-manifest/lanes/t7.files`). Rust: `crates/zc-core/src/tool/executor/`,
`crates/zc-core/src/hooks/`. Read this file top to bottom before the first edit.

## 1. State of the files (2026-12-02, end of run 2)

Legend: `done` = zero diagnostics of mine (`./x mine` + `./x clippy-mine`), `./x fmt-mine`, its
tests pass (`./x test -p zc-core --lib <module>`); `written, wrapped` = whole body inside
`#[cfg(any())] mod unverified { ... }`, not compiled; `skeleton` = one line.

| file | state |
|---|---|
| tool/executor/utils.rs | done (2 tests, batch1 probe) |
| tool/executor/display_text.rs | done (1 test, batch1 probe) |
| tool/executor/workflow_published_artifacts.rs | done (4 tests, batch1 probe) |
| tool/executor/workflow_artifact.rs | done (3 tests, batch1 probe) |
| tool/executor/bash_result_display.rs | done (4 tests: tests/bash-output-display.test.ts + probe) |
| tool/executor/validation.rs | partly done: the key and `get_initial_input_validation_model_content` compile (1 test, lanes/t7/validation_probe.ts); `validateOutput`, `validateRuntimeSchema`, `validateInput`, `validateInitialModelToolInput`, `createInputValidationError` are written in their place inside `#[cfg(any())]`, waiting on `crate::tool::json_schema::validate_json_schema_value`, `crate::tool::input_validation_model_content::create_initial_input_validation_model_content`, `crate::tool::input_normalization::RuntimeInputValidationIssue` (all one-line skeletons) |
| hooks/workspace_hook_trust_types.rs | done (types only) |
| hooks/workspace_hook_policy.rs | done (exercised by the coordinator tests) |
| hooks/workspace_hook_trust_evaluation.rs | done (exercised by the coordinator tests) |
| hooks/workspace_hook_telemetry.rs | done (2 tests, batch1 probe; SHA-256 summary `d51c68a1a7b3` equals the original) |
| hooks/workspace_hook_trust_records.rs | done (1 test, ported from tests/workspace-hook-trust-domain.test.ts) |
| hooks/workspace_hook_trust_coordinator.rs | done (5 tests, ported from tests/workspace-hook-trust-domain.test.ts) |
| hooks/workspace_hook_trust_domain.rs | done (barrel) |
| hooks/workspace_hook_runtime_admission.rs | done (6 tests, ported from tests/workspace-hook-runtime-admission.test.ts; the runner-driven cases wait for configured_runner.rs; the vi.spyOn case has no seam) |
| every other t7 file (28) | skeleton |

Tests: 29 passing in 14 files.

## 2. Probes

Run from `lanes/t7/scratch` by absolute path (a relative path is not found):
`../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/<probe>.ts`.
- `batch1_probe.ts`: utils, display_text, workflow_published_artifacts, workflow_artifact,
  bash_result_display, workspace_hook_telemetry, and ALREADY the values for display_metadata
  (sanitize cases, three descriptors) and configured_runner_input (env overlay, variable
  expansion, skill-dir error, timeouts, four stdin objects and transcripts).
- `validation_probe.ts`: the five branches of `getInitialInputValidationModelContent`.

## 3. Next steps (in this order)

1. display_metadata.rs, configured_runner_input.rs (values already pinned by batch1_probe; the
   temp root of `createCompatibleHookStdin` becomes a parameter, a thin outer function reads
   `std::env::temp_dir()`; tests use a scratch dir beside the test executable). Note for the
   stdin test: compare as `Value` (key-order-insensitive): the probe's key order reflects the
   probe's literal, and `HookInput` serializes its tag first.
2. workspace_hook_review_flow.rs (read and designed: registry state in an `Arc<Mutex<..>>` shared
   with the timer closure scheduled on an `Arc<dyn Clock>`; the public flow is a handle with
   `request()`, `state()` (live copy) and `result(cancel)` (a Latch plus the outcome); outcome
   action = the decision's action or `no_change`; tests: tests/workspace-hook-review-flow.test.ts).
3. Executor, needs only existing items: create_workflow_display, workflow_observation_display
   (build the payload as a JSON object in the TypeScript's key order, then
   `from_value::<ToolResultDisplayPayload>`), timeout (`ToolDeadline` over `Arc<dyn Clock>`; the
   handler runs on a `zc_rt::registry` thread, first settle wins through a `Resolver`; tool
   timeout aborts the child token with `CancelReason::Timeout`), permission_responder_race (both
   sides on registry threads, generic error type, losers aborted and not awaited; tests:
   tests/permission-responder-race.test.ts first nine cases, a test proves each thread's end).
4. hooks that need lane t5's hooks/types.rs (now written): output, session_mailbox,
   runner_helpers, runner, configured_runner_callback, configured_runner (its options type is
   still inside t5's `#[cfg(any())]`, waiting on this lane's admission port, now done), index.
5. Blocked, write and leave wrapped with the missing item named in the header:
   memory_file_permission (`crate::memory::memory_file_path`), model_status_sink
   (`crate::runtime::methods::runtime_model`), every file that needs lane t5's
   `tool/executor/types.rs`, `errors.rs`, `events.rs` (approval_gate, telemetry, hook_flow,
   permission_*, call_runner, batch_runner, impl_, executor), impl_ also `permission/broker.rs`.

## 4. For lane t5

- `WorkspaceHookRuntimeAdmissionPort` exists now (hooks/workspace_hook_runtime_admission.rs):
  `activate(&self, source, signal: Option<&CancelToken>) -> Result<(), CancelReason>`,
  `evaluate_dispatch(&self, &WorkspaceHookDispatchInput) -> Result<WorkspaceHookDispatchDecision,
  ContractsError>`, `get_current_snapshot(&self) -> WorkspaceHookBundleSnapshot`,
  `replace_snapshot(&self, WorkspaceHookBundleSnapshot) -> Result<(), ContractsError>`,
  `invalidate(&self, WorkspaceHookReasonCode)`. `WorkspaceHookBundleSnapshot` IS ported:
  `zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot` (re-export of
  `zc_shared::workspace_hook_digest::WorkspaceHookBundleSnapshotData`). hooks/types.rs's
  `ConfiguredHookRunnerOptions` can leave its `#[cfg(any())]`.
- `crate::tool::executor::utils::summarize_input(&Value) -> Map<String, Value>` and
  `crate::tool::executor::validation::get_initial_input_validation_model_content(&(dyn Error +
  'static)) -> Option<String>` are done.

## 5. Requests

- R-T7-1: a general `sha256_hex(&[u8]) -> String` reachable from zc-core (zc-core has no `ring`
  dependency); workspace_hook_telemetry.rs reaches SHA-256 through
  `zc_shared::project_access_token::project_access_token_fingerprint` (same computation, name
  meant for another purpose).

## 6. Deviations from one to one

- utils.rs: `previewHookValue`'s `catch` has no counterpart (JSON cannot be circular or BigInt).
- workflow_published_artifacts.rs, workflow_artifact.rs: anonymous TS return shapes are named
  structs; `primary?: true` is a `bool`; untrusted numbers are `f64` printed with `to_js_string`;
  the manifest `version` serializes through `session_events::js_number` (1.0 prints `1`).
- bash_result_display.rs: the streaming `TextDecoder` cut is the longest char-boundary prefix of
  the first 150,000 bytes (the probe confirms 149,998 bytes for the multibyte case).
- validation.rs: `isSafeParseSchema` is the `Option<Schema>`; `error: Error` is
  `&(dyn Error + 'static)` and `isCoreError` a downcast.
- workspace hook files: object parameters are input structs (`...Input<'a>`); `evaluateSnapshot`
  takes the snapshot itself; throws are `ContractsError` (shared's zod 4 trust record schema
  reports as `ContractsError::Failed`); `getPolicy` returns `Result` (it may throw); listener
  identity is `Arc::ptr_eq`; JS `Map`/`Set` whose order is invisible are `HashMap`/`HashSet`.
- workspace_hook_runtime_admission.rs: one mutex, one critical section per stretch between
  awaits; logger and `onAdmissionStateChanged` run after the lock as collected effects, in the
  TypeScript's order; `ready` is a blocking closure `Fn(&CancelToken) -> Result<(), String>`;
  `activate` fails only with the abort reason; `evaluateDispatch`/`replaceSnapshot` return
  `Result`; `getCurrentSnapshot` returns a clone.
- The coordinator calls the policy provider's `get_policy` inside its critical section (a
  provider must not call back into the coordinator from it).

## 7. Incident

2026-12-02: the volume filled during the first test build (os error 28 in target/t7); after it
was freed the five files formatted just before were checked for truncation: all intact.
