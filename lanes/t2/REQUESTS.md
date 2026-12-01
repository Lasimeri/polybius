# Lane t2 requests (files lane t2 does not own)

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
