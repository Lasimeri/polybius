# Lane t2 requests (files lane t2 does not own)

## 2026-12-01 (third brief)

### R14 (lane t3, chat_agent.rs + chat.rs) deliver background completion notices
Lane t2's side is done and tested at the port (crates/polybius/tests/bash_tool.rs
`completion_notices_are_handed_out_once_in_the_original_form`). When a background command ends,
its `<task-notification>` is queued on the session's port (claimed once in the registry: it is
handed out once, and not at all after a TaskOutput read of the same end, nor for tasks that
Escape or exit stopped). Pinned on the original by `lanes/t2/notice_probe.ts` (ZCodium's
`drainPendingRuntimeCommandsForActiveLoop`, `drainRuntimeCommandQueue`,
`persistBackgroundTaskNotificationBatch`, `buildProviderRequestMessages` with mid-conversation
system messages off, which is the case unless the model has `supportsMidConversationSystem`):
the model reads each notice as a USER message
`<system-reminder>\n[SYSTEM NOTIFICATION - NOT USER INPUT]\n...\n\n<task-notification>...</task-notification>\n</system-reminder>`.
The functions return the body (everything between the tags), already formatted:

1. Mid-turn, in `chat_agent::turn_loop`, at the top of the loop, before `step_reminders` is
   computed, only when at least one request of this turn has been sent (`record.step >= 1`,
   ZCodium: `modelStepCount > 0`) and `continuations == 0` (not while a cut answer continues):
   ```rust
   for body in spec.tools.session().exec.take_background_task_notices() {
       record.apply(
           PartChange::Reminder(ReminderPart { source: "task_notification".to_string(), body }),
           &mut ids,
       );
   }
   ```
   and post each as `NetEvent::Part` like the reminders. Each body is ONE user message
   (`ReminderPart::message()` adds the tags), placed after the step's tool results and before
   the step's other reminders (ZCodium drains notices before it adds reminders; a notice never
   lands between two results of one tool batch). Check: ZCodium's reminder rules see a notice
   as a synthetic, not a real, user message; `record.reminder_entries()` files the part as an
   attachment of source `task_notification`.
2. Idle, in chat.rs: when the session starts, `session.exec.set_background_task_notice_wake(
   Arc::new(move || { let _ = tx.send(NetEvent::<a new wake event>); }))`. On that event, and
   after every turn ends, when no turn runs:
   `if let Some(body) = session.exec.take_background_task_notice_batch()` start a turn whose last
   message is `ReminderPart { source: "task_notification".into(), body }.message()` (all pending
   notices in one message, joined by a blank line; ZCodium starts the turn at once and merges
   what is pending into it). That turn is not a user prompt: no user row, no memory recall of
   the prompt, and reminder history without a real user entry for it.
3. Painted rows (ZCodium's terminal screen): no row for the notice itself (it is model-only;
   reminder parts are not drawn). An idle notice turn shows what any turn shows: the status
   goes to thinking, then the step's thinking row and the model's answer rows.
4. Nothing to do for Escape and exit beyond R10: `cancel_background_tasks()` claims the
   notices of the tasks it stops, so no notice and no wake follows a user's stop. A task the
   model stops with TaskStop does send its notice ("Background command \"...\" was stopped"),
   as in ZCodium.
Then the Bash answer's "You will be notified when it completes" is true.

### R13 (coordinator; zc-contracts tools/task_output.rs, owner lanes s02/q1/q3) absent `block`
`task_output_input_schema().parse(&json!({"task_id": "a"}))` fails with "Invalid input: expected
boolean, received null" at `block`; the original parses it to `{"task_id":"a","block":true,
"timeout":30000}` (lanes/t2/task_tools_probe.ts line `parse.defaults`). Cause: the file's
private `semantic_boolean` wraps `boolean().default_(true)` in `preprocess`, and the preprocess
hands the absent value on as `null`, so the default never applies. Effect on the screen: a
TaskOutput call that leaves `block` out is refused with an InputValidationError (the provider
schema marks `block` required, so a model rarely does). Fix in that file (or in zc_schema's
`preprocess`, if an absent value should stay absent there): leave an absent value absent.

### R12 (lane t3 or coordinator, later) context fields for the runtime task services
ZCodium passes `runtimeTaskRegistry` and `backgroundTaskControlPort` on `ToolExecutionContext`
(tool/types.rs, lane t3) and the registry on `ToolInputValidationContext`. Lane t2 bridged it
without touching those files: `zc_core::tool::handlers::bash_background_lifecycle::
runtime_task_ports(context)` reads `RuntimeTaskPorts { registry, background_task_control,
tracker }` from `context.bash_background_lifecycle` (the screen's LazyExecutionAdapter supplies
them). Nothing is needed now. If the fields are ever added, lane t2 switches `runtime_task_ports`
to read them (one function) and TaskOutput's `validateInput` then checks unknown ids before the
permission step, as the original does.

### R11 (lane t3 or coordinator, low priority) workflow-notification-copy.ts
`crates/zc-core/src/runtime_task/workflow_notification_copy.rs` (lane t3's list, a skeleton)
holds `formatWorkflowProviderStopError`, which `runtime_task::notification` calls for a workflow
run stopped by a provider (`failure.providerStop`), plus three functions notification.ts
re-exports. Until it is ported, lane t2's notification writes the plain `<error>` line for such a
run. When it exists, lane t2 adds the call (one branch) and the re-exports. No workflow runs on
the chat screen, so nothing visible waits on this.

## 2026-12-01 (Block B)

### R10 (lane t3, chat.rs / chat_session.rs) Escape and exit stop the background tasks
The coordinator's order: Escape and the screen's exit kill every background process group the
screen started. Lane t2's API: `session.exec.cancel_background_tasks() -> Vec<String>`
(`polybius::chat_tools_exec::ExecPorts`; stops every running background task: SIGTERM to its
process group and descendants, SIGKILL 1.5 s later; returns the task ids). Needed calls:
1. On Escape (where the turn's cancel token is cancelled): also call
   `session.exec.cancel_background_tasks()`. A turn's cancel token alone does not reach tasks
   that are already in the background (the original detaches them from the turn on purpose).
2. On the screen's exit: `session.exec.cancel_background_tasks()`, then
   `session.exec.execution.as_ref().map(|port| port.close())` (close also stops and joins
   everything that still runs). Proof on lane t2's side: crates/polybius/tests/bash_tool.rs
   `background_commands_run_on_and_the_stop_of_the_screen_kills_their_process_groups` (pids from
   /proc, every member of both process groups gone within 4 s).
Nothing else changes for t3: `chat_tools.rs` already hands `exec.bash_background` to the Bash
context, which is now set (`chat_tools_exec::ports()`).

## 2026-11-30 (Block B)

### R9 (coordinator) the runtime task registry files for Block B
TaskOutput (task-output.ts) and the background tracking (background-tasks.ts,
background-task-registry.ts) read and write `RuntimeTaskRegistry`
(`core/src/runtime-task/registry.ts`, 314 lines) and format completions with
`formatTaskNotification` (`core/src/runtime-task/notification.ts`, 417 lines, plus
notification-policy.ts, 18 lines). Their Rust files are one-line skeletons owned by lanes t1/t3:
`crates/zc-core/src/runtime_task/registry.rs`, `notification.rs`, `notification_policy.rs`.
Request: move these three to guard-manifest/lanes/t2.files (lane t2 ports them whole), or tell
me who ports them and when. No `tool/types.rs` change is needed: TaskOutput/TaskStop entries
are built with the registry captured in their handlers (a documented seam), as Bash already
gets its lifecycle port from `ExecPorts`.

## 2026-11-30 (second brief, Block A)

### R5b (for lane t3, chat_tools.rs) nothing to change in code; doc text is stale
`chat_tools::bash_runtime_capability` already passes mode, working directory and workspace
root. `resolve_bash_permission_capability` now also answers in every mode with the read-only
capability (`read_only: Some(true)`, `needs_approval: Some(false)`, `destructive: Some(false)`,
risk low, scope none) for a read-only line; the permission service then allows it in build mode
(`mode.build.readOnly`). Proven on the screen side in crates/polybius/tests/bash_tool.rs
(`read_only_commands_run_without_the_panel_and_the_rest_asks`). Only the doc comments of
`SessionGate` ("Not ported yet (lane t2): read-only Bash commands ...") and of
`bash_runtime_capability` are out of date. `safety.bash.unread-command` now means: the shell
parser rejects the line (parse error, or the parser stopped early) and it holds a dangerous word.

### R8 (for lane t3, optional) the Bash rule policy
`zc_core::tool::handlers::bash_command_permission_policy::resolve_bash_permission_rule_policy(
&call.input, Some(&context)) -> Option<BashPermissionRulePolicy>` implements
`ToolPermissionRulePolicy`; `PermissionService::check_permission`'s `rule_policy` parameter
takes it (`Some(&policy)`). The screen passes `None` today, so saved rules apply to Bash as
whole-tool rules only, which matches the user's tool-wide "always allow" decision; hook it up
only if prefix rules (`npm run build:*`) should ever be offered or honoured.

### R6 (coordinator) crates/zc-libs/src/bash/mod.rs module text
It says "NOT YET PORTED: every module below is empty." Proposed text: "`zc_libs::bash`: a
parser for Bash command lines, a port of the `unbash` npm package (4.0.1) that the command
analysis of ZCodium calls (printer.js not ported: unused)."

### R7 (coordinator) the command registry data (1.9 MB) as a file beside its module
Create `crates/zc-core/src/tool/handlers/generated/bash_command_registry.json` from line 9 of
`Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/tool/handlers/generated/bash-command-registry.ts`
(the object literal after `= ` up to the final `;`; it is valid JSON), and add the path to
guard-manifest/lanes/t2.files. Then lane t2 replaces `BASH_COMMAND_REGISTRY_JSON = "{}"` with
`include_str!("bash_command_registry.json")` (the parser for its shape is written and tested)
and pins the registry rows of the rule policy and of tool_perf's command category against the
original. Until then: no stable prefix for executables outside the policy's own overrides, and
tool_perf names every executable "other". The screen does not use either today.

## R5 (for lane t3, chat_tools.rs gate) guarded mode: the Bash call to make
For a call of the tool named `Bash`, before the permission service decides, compute the runtime
capability with

```rust
use zc_core::tool::handlers::bash::resolve_bash_permission_capability;
use zc_core::tool::types::ToolRuntimePermissionCapabilityContext;

let runtime = resolve_bash_permission_capability(
    &call.input,
    Some(&ToolRuntimePermissionCapabilityContext {
        mode: Some(session_mode),                  // CollaborationMode::Guarded in guarded mode
        bash_shell_selection: None,                // the screen has no selection yet: POSIX is assumed
        runtime_scope: None,
        working_directory: Some(current_directory),
        workspace_root: Some(workspace_root),
    }),
);
let capability = resolve_runtime_permission_capability(entry, runtime.as_ref());
```

and hand `capability` to the permission service (`zc_core::permission::service`), whose guarded
branch already turns `user_approval_rule: Some(rule)` into the single-use question
("Dangerous command requires your approval for this execution", approval mode `user-once`).

What it returns:
- `Some(ToolRuntimePermissionCapability { user_approval_rule: Some("safety.bash.<rule>"), .. })`
  for a dangerous command in guarded mode: `remove-critical-path` (rm of a tree, of several
  targets or of a glob), `git-reset-hard`, `git-clean-force`, `git-push-force`,
  `git-discard-tree`, `git-stash-clear`, `git-worktree-force-remove`, `find-delete`,
  `system-storage` (dd, mount with arguments, umount, mkfs), `rsync-delete`; also behind
  `sudo`, `env`, `time`.
- `Some(... user_approval_rule: Some("safety.bash.unread-command") ..)` (interim, not a rule of
  the original) in guarded mode for a command this port cannot read yet (anything beyond one
  command of plain words) whose text could hold a dangerous command (after quote and backslash
  removal a word `rm`, `find`, `dd`, `mount`, `umount`, `mkfs`, `mkfs.<type>`, `rsync`,
  `robocopy`, or `git` with `reset|clean|push|checkout|restore|stash|worktree`). Example:
  `rm -rf "build"`, `cd x && rm -rf y`. Treat it exactly like the other rules (single-use ask).
- `None` for everything else: any mode other than guarded; a harmless command; an unreadable
  command without such a word (`ls | wc -l`, `cat "a b"`); a legacy shell selection. The
  original's own rule for a command its matcher cannot read is `None` too (guarded then runs it
  without a question, `mode.yolo`); the interim rule above only exists because this port reads
  fewer commands than the original until the full parser lands.
- (Superseded 2026-11-30 by R5b: read-only commands are answered now, and the interim rule
  applies only to lines the full parser rejects.)

The faithful matcher itself, if the gate wants the range for a highlight:
`zc_core::tool::handlers::guarded::command::match_dangerous_command(command, dialect) ->
DangerousCommandResult::{Matched { rule_id, start, end }, NotMatched, Unsupported}` (start/end
are UTF-16 offsets in the command).

## R1 (with lane t3) chat_tools.rs `execute`: Escape during a handler
Unchanged, see the stage 1 report: an `Ok` after `cancel.is_cancelled()` should become the entry's
`cancellation.user_visible_message`, as ZCodium's `executeWithTimeout` does.

## R2 (with lane t3) chat_tools.rs `is_error_output`: the Bash branch
Unchanged: `if tool == "Bash" && output.interrupted is bool` then
`is_bash_output_provider_error(output) || interrupted`
(`zc_core::tool::handlers::bash_model_content::is_bash_output_provider_error`).

## R4 (coordinator decision taken) background lifecycle bridge
Bridge in crates/polybius/src/chat_tools_exec.rs (mine), stage 2.
