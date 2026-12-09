# Lane t6, third brief (2026-12-07): the seven helpers the turn loop calls, then turn_errors

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole: bulk, wrapping, unwrap in groups), `lanes/RUNTIME-CYCLE-2026-12-07.md`
whole (the last section is the ruling: a runtime method is called as the callee file's free
function with the runtime as first argument), `lanes/t6/BRIEF.md` (what this lane is; its
rules bind you), `lanes/t6/STATUS.md` (the top section, the run 4 table), the top section of
`lanes/t5/STATUS.md` (the free functions that compile), then this file. Bind the lane with
`./x claim t6` before the first edit; builds use `ZC_LANE=t6`.

## State you start from

- Commit 60c78f2 (your predecessor's run 4): the alias `ProjectMemoryExtractionScheduler` and
  its snapshot compile; `initialize_runtime_tooling` calls free functions and stays gated on
  ten callees of lanes t5 and t7 (listed in the file's header and at the top of STATUS.md);
  `streaming_tool_ledger.rs` is done except the emitters that wait on `append_event`.
  123 tests of `runtime::helpers::` passed.
- Not written (one-line skeletons): `conversation`, `media_budget`, `media_observability`,
  `provider_entry_origins`, `provider_mid_conversation_system`, `provider_request_messages`,
  `runtime_provider_request_messages`, `turn_errors`. Their former blockers
  (`agent/message_history.rs`, `errors/error_payload.rs`, `tool/search/exposure.rs`,
  `system_reminder/prompt_attachment.rs`) compile now. Still wrapped: `gen_ui_output`,
  `permission_grant_resume`.
- Running beside you: lane t5 (the runtime's methods: `append_event` first, then the
  configuration getters; it owns `methods/config.rs` now) and lane t7 (`create_tool_executor`).

## The coordinator's answer to R-T6-3 (`turn_errors`)

1. Granted: lane t5 adds `pub turn_fault: bool` to `ThrownError` (`runtime/types.rs`); watch
   the top of `lanes/t5/STATUS.md` for the line that says it compiles.
2. Granted: the coordinator adds the variant `CancelReason::Fault { code: String, message:
   String }` to `zc_rt` (the original's fault error as `AbortSignal.reason`). Code against that
   exact shape; until it lands, the lines that read it stay gated in place with
   `WAITS ON: zc_rt::CancelReason::Fault`.
3. The projection of a `RuntimeError` to JSON for `project_execution_error_payload` and
   `is_model_context_exceeded_error`: write it as a private helper in `turn_errors.rs`, pinned
   by a probe (the original's fields `name`, `message`, `code`, `type`, `context`, `cause`).
   Say in your report that it exists, so that a second user moves it to `runtime/types.rs`.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. The seven skeletons, written in bulk and wrapped, then unwrapped one at a time (a large
   file in groups), leaves first: `media_budget`, `media_observability`,
   `provider_entry_origins`, `provider_mid_conversation_system`, `conversation`,
   `provider_request_messages`, `runtime_provider_request_messages`. Every pure function gets
   its test pinned by a probe; a function that takes the runtime calls free functions and is
   gated in place where a callee does not compile yet.
2. `turn_errors.rs` under the answer above: everything that needs neither `turn_fault` nor
   `CancelReason::Fault` compiles; the rest gated in place.
3. `gen_ui_output` and `permission_grant_resume`: unwrap as far as their callees allow; the
   re-exports of `index.rs` for everything that compiles.
4. With what is left of the run: re-read the top of `lanes/t5/STATUS.md` and
   `lanes/t7/STATUS.md` and un-gate what has become possible (`streaming_tool_ledger`'s
   emitters after `append_event`; the callees of `initialize_runtime_tooling`; the gated
   project memory functions).

## Rules

Those of `lanes/t6/BRIEF.md`, unchanged: only your files (`guard-manifest/lanes/t6.files`) and
`lanes/t6/`; no new file, no new dependency, no manifest change; no `todo!()` or placeholder in
a done file; every expected value pinned by the original (`./x js <probe>`, run from
`lanes/t6/scratch`); scratch only, no machine path in a test, nothing under the user's home; no
agent id, session id or request id in any file; no non-ASCII character in a Rust file; every
build through `./x`; never dump a large file or a long build log into your context; a wrapped
file is formatted (`./x fmt-mine`); every edit sequence is brace-balanced before a build; no
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings. Write `lanes/t6/STATUS.md` after every finished
file. The crate compiles when you stop.

## Report format

Per file: done with its test count, done except gated items (each with its `WAITS ON`), written
and still wrapped, or not written. Every place where one to one could not be kept and why,
requests. Exact numbers.
