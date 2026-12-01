# Lane t3, fourth brief (2026-12-01): plan review, prompt speed rows, the message tools

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t3/STATUS.md` (top sections: they hold your predecessor's research on the plan review),
`lanes/t3/API.md`, then this file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Snapshot commit af8cb24 on wave/1 holds everything reported so far. The screen offers:
  AskUserQuestion, Bash, Edit, EnterPlanMode, ExitPlanMode, Glob, Grep, Read, Skill, TodoRead,
  TodoWrite, WebFetch, Write, ReadSessionContext, then the memory tools. Background commands
  exist; Escape and screen exit stop them.
- Decisions of the user that bind you: the yolo switch is the original's guarded mode; in it a
  command line the parser cannot read runs without a question, a dangerous command the parser
  reads asks once; "always allow in this project" grants the whole tool for the run of the screen.
- Lane t2 writes at the same time (the task registry, TaskOutput, TaskStop). Its half-written
  files can break the build for minutes: wait and retry.

## Work, in this order. Stop and report after part 2, and again after part 3.

1. The plan review for ExitPlanMode. Seen live: the approval panel prints the plan as two cut
   lines of raw JSON and offers a standing grant. Your predecessor found that the original's
   terminal interface does exactly that, and that the original's real plan review lives in its
   protocol broker (`bootstrap/src/zcode-protocol/interaction-broker.ts`): one question "Review
   this implementation plan." with the header "Plan", one choice "Approve", typed text counts as
   feedback (the call is denied with `plan_approval_feedback`; core's
   `tool/executor/turn-control.ts` gives the model a fixed denial text and sends the feedback as
   a follow-up user message), anything else is a decline (the turn stops after the result). No
   standing grant. Build that on the screen: the plan as readable wrapped text that scrolls when
   it does not fit, Approve, a text field for feedback, Esc declines. Pin with a probe that runs
   the original: both message texts, the broker's options for ExitPlanMode, what the turn does
   after feedback and after a decline. This is a deliberate use of the original's desktop path in
   the terminal interface; say so in STATUS.md.
2. The prompt speed numbers. The sidebar row `prompt speed` and the status line `prompt ~N tok/s`
   show the rate of the last request only; a request with 59 new tokens reads 52 tok/s while the
   same server does 564.72 tok/s on an 8,848-token prompt, because each request has about 1.1 s
   of fixed cost. Change: when fewer than 512 new prompt tokens were processed, show the count
   and the time (for example `prompt 136 new in 2.4 s`) and no rate; from 512 on, the rate as
   now. The server's own timings stay the source where it gives them. Tests on the painted rows
   for both cases. This is the coordinator's decision for this screen, not a port.
3. SendMessage and ReplyToChannel. If either cannot do anything real on the screen yet (no
   channel, no second agent), port definition, schema and the original's refusal or error path
   exactly, say so plainly, and do not build a mock that pretends to deliver.

## Rules that cost your predecessors time

- Your context is finite; two predecessors on this lane ran out of it. Read files in parts,
  never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece, and report
  at the two stops named above instead of going on.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- A test never reads real user directories and never names a machine path.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
