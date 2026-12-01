# Lane t3, second brief (2026-11-30): the next tools on the screen

Read `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`, `lanes/t3/BRIEF.md` (history),
`lanes/t3/STATUS.md`, `lanes/t3/REQUESTS.md`, `lanes/t3/API.md`, `lanes/t2/REQUESTS.md`. Your lane
name is `t3`. You own the screen (`crates/polybius/src/chat*.rs` except `chat_tools_exec.rs` and
`chat_memory.rs`), `zc-tui`, the tool core outside the Bash family, the permission code.

## Block A (then STOP AND REPORT)

Each tool: handler and entry ported from the original, definition equal to the golden request
(`/path/to/polybius-dev/ref/golden/req-001.json`), every text the model reads pinned by
a probe, registered on the screen, drawn as the original's terminal interface draws it, a test with
the scripted model.

1. TodoWrite and TodoRead (`handlers/todo.ts`, 201 lines) with the todo list in the sidebar, as
   `packages/tui` shows it.
2. AskUserQuestion with the question panel (`packages/tui/src/app-question-state.ts` 356,
   `app-question-panel.tsx` 113): the turn parks while the user answers, exactly as it parks for
   the approval panel.
3. EnterPlanMode and ExitPlanMode (`handlers/plan-mode.ts` 333, `plan_mode_prompts`), tied to the
   plan mode the screen already has (mode switch, what the model is told, the approval of a plan).
4. What is left of the permission core: `permission/broker.ts` and the executor's permission flow
   files, as far as these three tools need them.

In the report: the tool list the model is offered, in order, and how the order compares with the
original's provider order.

## Block B (only after the coordinator sends you on)

WebFetch (`webfetch*.ts`; network through `zc-net`; tests against a local server only), then
ReadSessionContext, Skill, SendMessage, ReplyToChannel, Agent, in this order.

## Cross-lane

Lane t2 ports the full shell parser and the read-only policy now. Its capability function is
called at `chat_tools::bash_runtime_capability`; when lane t2 asks for a change there in
`lanes/t2/REQUESTS.md`, make it.
