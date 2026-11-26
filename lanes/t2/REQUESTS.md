# Lane t2 requests (files lane t2 does not own)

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
- Read-only commands (`ls`, `cat`, ... need no approval in build mode in the original) are NOT
  answered yet (stage 3: `isRuntimeReadOnlyBashCommand`); the function returns `None` for them.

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
