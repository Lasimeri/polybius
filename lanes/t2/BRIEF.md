# Lane t2: Bash, TaskOutput, TaskStop as built-in tools of `polybius chat`

Read `lanes/COMMON-RULES-T2-T3.md` first. Your lane name is `t2`.

## Why

The user tried the chat screen with its one tool (Read) and the model could not even list a
directory. In ZCodium's default configuration (embedded search on) listing and searching go through
Bash. The user's order: Bash must be a built-in tool (the model is told by the user's instruction
file to do its terminal work with small C programs run by tcc, so it needs a real shell).

## What exists (written by the coordinator, compiles clean, tests pass)

- `crates/zc-contracts`: `interfaces/execution_port.rs` (ExecutionPort, ExecutionRequest,
  ExecutionResult, ExecutionEvent, ExecutionRunOptions, background shapes) and `tools/bash.rs`
  (BashInput, BashOutput, schemas) are fully ported. Not yours; use them.
- Yours, done: `tool/bash_timeout_policy.rs`, `tool/result_persistence_format.rs`,
  `tool/executor/background_task_output.rs`, `handlers/bash_prompt.rs` (description equal to the
  golden request), `handlers/bash_gh_rate_limit.rs`, `handlers/bash_cwd_policy.rs`,
  `handlers/bash_background_policy.rs`, `handlers/bash_background_lifecycle.rs` (the trait a port
  implements when it can hand a command to the background), `handlers/guarded/word.rs` (no test
  yet: probe it), `handlers/bash_readonly_policy_callbacks.rs` (one function so far),
  `zc-adapters/src/exec/bash_output_policy.rs`.
- Yours, a deliberate interim: `handlers/bash_command_parser.rs` has the analysis types, and
  `analyze_bash_command` reports every command that is not blank as unparseable. That is the
  original's own answer for a command its parser rejects, and every caller treats it as "nothing is
  known" (needs approval, no semantic reading of exit status 1, not silent). Stage 3 replaces it.
- The probe `lanes/coord/bash_core_probe.ts` (run `./x js lanes/coord/bash_core_probe.ts`) prints the
  original's answers for the whole result path: return-code reading, provider-error status, hint
  stripping, silent commands, metadata, `toBashOutput`, `formatBashModelContent` (the text the
  model reads). Rows that depend on the shell parser are in it too; they hold from stage 3 on.

## Contact surface with the screen (already wired by the coordinator)

- `crates/polybius/src/chat_tools_exec.rs` is yours: `entries()` returns the command tools offered
  to the model, `ports()` the execution ports of a new session. The screen calls both. You own no
  other screen file except `crates/polybius/tests/bash_tool.rs`.
- A tool call's `ToolExecutionContext` already carries `execution_port`,
  `bash_background_lifecycle`, `bash_shell_selection` (unset), `set_working_directory` (moves the
  session's current directory, so a `cd` persists), `emit_event` (progress to the tool row),
  `cancel` (Escape).
- Bash is not read-only, so the screen's gate answers Ask. The approval panel is lane t3's. Until it
  lands, a Bash call on the real screen ends with `Permission denied for Bash`. In your tests install
  a prompter that allows (`ChatTools::set_prompter`).
- The tool row and its title are lane t3's (`zc-tui`). What the row gets from you: progress events
  (`tool_call_progress` with the payload of `emitProgressEvent` in bash.ts) and the model content.

## Stages

1. FOREGROUND BASH, end to end on the screen. Core: `handlers/bash_semantics.rs` (at least
   interpretBashReturnCode, isBashProviderErrorStatus, isSemanticNonErrorInterpretation,
   isSilentBashCommand, stripClaudeCodeHintLines, isSedInPlaceBashCommand; the rest when the
   read-only policy exists), `bash_metadata.rs`, `bash_image_output.rs`, `bash_output.rs`,
   `bash_model_content.rs`, `tool_perf.rs`, `bash.rs` (handler and entry; the definition sent to the
   model equal to the golden request). Adapter: the execution port of `zc-adapters/src/exec` for a
   foreground command: shell provider, command construction, startup script, cwd capture, output
   collection (inline limit, artifact file on truncation), progress events, timeout and cancel that
   kill the whole process group, result shape. Build on `zc_rt::child` and `zc_rt::Clock`; read
   `docs/FOUNDATIONS.md` for their contracts. Register in `chat_tools_exec.rs`.
   Test in `tests/bash_tool.rs` with a scripted model and an allowing prompter: output of `echo`, a
   failing command (`Exit code 2` text), a timeout, Escape that kills a running child, `cd` inside
   the workspace persisting to the next call, `cd` outside it being reset with the original's
   stderr line, an output large enough for the persisted-output envelope.
   bash.ts itself raises `ExecutionPort does not support the Bash background lifecycle` for
   `run_in_background` on a port without that ability: a foreground-only port is a legitimate
   first configuration.
   THEN STOP AND REPORT (stage 1 only). The coordinator verifies, tries it live, installs it.
2. Background: `run_in_background`, moving to the background on timeout, the background task
   registry, TaskOutput and TaskStop (definitions equal to the golden request).
3. The shell parser and the read-only policy: port `unbash` 4.0.1
   (`/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/node_modules/unbash/dist`:
   lexer.js 2,321 lines, parser.js 1,094, arithmetic.js 460, word.js, parts.js, chars.js,
   types.d.ts) into `crates/zc-libs/src/bash/` working on UTF-16 code units, so that every position
   equals the JavaScript index. Prove it with a differential table against the real library under
   bun (dump the syntax tree as JSON on both sides, hundreds of inputs). Then make
   `bash_command_parser.rs` real, then the read-only policy files, `bash_git_runtime_safety`,
   `bash_command_permission_policy` and the command registry (extract the JSON of
   `handlers/generated/bash-command-registry.ts` into a data file beside the Rust module and
   `include_str!` it; the gate forbids only `include!`), so that `ls`, `cat`, `grep` and their kind
   run without a prompt exactly where ZCodium lets them (`resolvePermissionCapability`).

## Sizes (TypeScript lines) to plan with

handlers/bash.ts 614, bash-output 175, bash-model-content 206, bash-semantics 329, tool-perf 136,
bash-image-output 92; adapters/exec 24 files 4,487 in total (node-execution-adapter-run 522,
-lifecycle 389, -results 289, -base 280, -process 268; shell-init-snapshot 396; bash-shell-provider
341; execution-command 286; outputEncoding 268; bash-file-output 203; output-collector 181;
bash-startup-script 150; process-tree 122; cwd-capture 105; execution-utils 79;
bash-progress-poller 49); task-output 311 + 163 + 163, task-stop 172,
executor/background-task-registry 289, executor/background-tasks 1,201.
