# Lane t3: approval, Write, Edit and the other missing tools of `polybius chat`; repairs

Read `lanes/COMMON-RULES-T2-T3.md` first. Your lane name is `t3`.

## Why

`polybius chat` runs ZCodium's agent loop with ONE tool, Read. The original offers 17: Agent,
AskUserQuestion, Bash, Edit, EnterPlanMode, ExitPlanMode, Read, ReadSessionContext, ReplyToChannel,
SendMessage, Skill, TaskOutput, TaskStop, TodoRead, TodoWrite, WebFetch, Write. Lane t2 does Bash,
TaskOutput, TaskStop. Everything else, the approval of tool calls, and the repairs below are yours.
You own the screen (`crates/polybius/src/chat*.rs` except `chat_tools_exec.rs`), `zc-tui`, the
tool core outside the Bash family, the permission code, the file-system adapter.

## Stages

1. THE APPROVAL PANEL, generic for any tool. The default permission mode must behave exactly as
   ZCodium's: reads run, writes, edits and commands ask. Implement an `ApprovalPrompter` and the
   panel in place of the input box (seams: `lanes/t1/API.md` sections 4 to 6), ported from
   `packages/tui/src/app-approval.ts` (181 lines), `app-approval-panel.tsx` (161),
   `app-permission.ts` (112): what the panel shows for a call, its choices (allow once, allow
   always for the session, deny, deny with a text for the model), its keys, Escape. The texts the
   model reads on a denial are the original's. Lane t2's Bash needs this panel to be usable: do it
   FIRST. Test in `crates/polybius/tests/approval.rs` with a scripted model.
2. WRITE AND EDIT: `tool/diff.ts` (46), `handlers/write.ts` (377), `handlers/edit.ts` (656;
   `tool/edit_matchers.rs` is ported and tested, probe `lanes/coord/edit_matchers_probe.ts`). The
   write side of the file-system adapter exists (`write_text_file`, `create_directory`,
   `remove_file` in `zc-adapters/src/fs/index.rs`; check it against the original). Edit's diff in
   the tool row (`ToolPartPatch.result_display`). Definitions equal to the golden request. Test in
   `crates/polybius/tests/file_tools.rs`.
   THEN STOP AND REPORT (stages 1 and 2). The coordinator verifies, tries it live, installs it.
3. The permission core behind the panel: `permission/service.ts` (775), `broker.ts` (173),
   `rule-matching.ts` (22), `plan-mode-policy.ts` (43) and the executor's permission files, so that
   the interim `ReadOnlyGate` is replaced by the original's decision; the permission mode in the
   input box where it says `direct`.
4. TodoWrite and TodoRead (`handlers/todo.ts`, 201) with the todos in the sidebar; AskUserQuestion
   with the question panel (`app-question-state.ts` 356, `app-question-panel.tsx` 113);
   EnterPlanMode and ExitPlanMode (`handlers/plan-mode.ts` 333); WebFetch (`webfetch*.ts`; network
   through `zc-net`, tests against a local server only).
5. ReadSessionContext, Skill, SendMessage, ReplyToChannel, Agent, in this order, as far as it goes.

## Repairs (small; do them between the stages, the first three before stage 1)

- `chat_agent::progress_sink` reads `outputPreview` as a string. In the contract it is an object
  (`text`, `fullText`, `totalLines`, `totalBytes`, `linesEstimated`): read its `text`, then fall back
  to the tails. Lane t2's Bash sends exactly the payload of `emitProgressEvent` in bash.ts.
- Tool rows: `zc-tui` must title every tool the way `packages/tui/src/app-tool-transcript.ts` does
  (Bash shows its command or description, Write and Edit their path, and so on), not only Read.
- Tests that read `../../../ref` (the reference tree beside the repository) panic on a public
  clone, which has no such tree. In your files (`polybius/src/chat_tools.rs`,
  `polybius/tests/agent_loop.rs`, `zc-core/src/context/builder.rs`): skip with a note on stderr when
  the file is absent, but FAIL when the environment variable `ZC_REF_REQUIRED` is set (the
  coordinator sets it locally, so a missing reference can never pass silently here).
- The user saw this on the live screen: asked to read a folder, the model called Read on a
  directory and got `Cannot read directory as text file: <path>`. Probe what the original Read
  answers for a directory and make text and behaviour equal. (Listing itself comes with Bash.)
- The usage text (`polybius chat` with a wrong argument) and the sidebar still call `~/CLAUDE.md`
  "the system prompt"; since the agent loop it travels as the user's default instructions beside the
  ported system prompt. The version line still says "interim chat screen".
- The session has a moving directory now: `ChatSession::current_directory()` (Bash `cd` moves it
  through `working_directory_setter`). Decide from the original what the environment block of the
  system prompt shows (start directory or current one) and follow it.

## Cross-lane

`crates/polybius/src/chat_tools_exec.rs` and `crates/polybius/tests/bash_tool.rs` belong to lane t2.
`ChatTools::new` already chains `chat_tools_exec::entries()`, and `ChatSession` already holds
`chat_tools_exec::ports()`. Keep those two calls.
