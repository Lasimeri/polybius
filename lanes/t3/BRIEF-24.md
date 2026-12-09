# Lane t3, twenty-fourth brief (2026-12-02): Bash rows show their full output

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md` (with its last section, "How to
work"), `lanes/RESUME-2026-11-30.md`, the top section of `lanes/t3/STATUS.md`,
`lanes/t3/API.md`, then this file. Bind the lane with `./x claim t3` before the first edit.

## The order

The user, 2026-12-02, after using the installed screen: the Bash calls need their full output
displayed. Today a Bash row of the main transcript shows `Tool Bash completed` and the
`command:` line and nothing of what the command printed; only the subagent view copies a
result into the row as `output:` lines.

## Work. Stop and report when it is done and tested.

1. Pin the original first with a probe on its TUI (the technique of
   `lanes/t3/child_view_probe.ts`: the original's `TuiApp` under the test renderer): what a Bash
   row of the MAIN transcript shows of the output while the command runs, when it has ended,
   when it failed, when it printed nothing, when it printed many lines (does the original cut
   it, fold it, offer a key or a click to expand), and for a background command and its
   TaskOutput row. Write the facts into STATUS.md.
2. Build: a Bash row of the main transcript shows the command's FULL output under an `output:`
   line, every line of it, wrapped to the transcript's width, in the row renderer the subagent
   view already uses, live while the command runs where the screen receives the output while
   it runs, and after a reopen from the saved session. The same for the rows of a background
   command's result (TaskOutput) and of a subagent's Bash calls. Where the original shows less
   (a cut, a fold), the user's order wins: the full output is shown by default; name the
   deviation in the module text and in STATUS.md. If the original offers a fold or expand
   control, keep it as a way to FOLD a long output, default unfolded.
   "Full" means what the tool returned to the screen: if the tool itself caps what it keeps
   (the model's copy is capped), say in STATUS.md what cap applies and where the uncut text
   lives (the output file of the call), and show the row's own text for that case as the
   original does.
3. The other tools keep their present rows (do not change Read, Grep, Glob, Write, Edit, MCP
   rows in this brief); list in STATUS.md which of them show their result today and which do
   not, so that the coordinator can ask the user.
4. Tests on the real turn loop with the scripted model, frames compared: a command with a few
   lines, one with 500 lines (every line present in the transcript model, the view scrolls),
   one with no output (the original's text for that), a failing one, a running one, a reopened
   session, a line longer than the width (wrapped, nothing lost).
   The test `configured_start::without_configuration_the_screen_starts_as_before` compares the
   first frame only and stays unchanged.

## Rules

Method: write in bulk, keep unchecked files wrapped where the crate would not compile, check
each file. Scratch HOME and scratch project only, no machine path in a test, a test that starts
processes proves their end, probes run with their working directory under `lanes/t3/scratch`.
Never the original's identifying headers, no agent id in any file, no non-ASCII character in a
Rust file, only your files (`guard-manifest/lanes/t3.files`), every build through `./x` (only
what you need: `-p polybius`, `-p zc-tui`), no commit, no push, no rack, no tunnel, no outside
network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings.
Lanes t5, t7 and t8 write `crates/zc-core` at the same time: if it does not compile for a
moment, wait and retry; do not fix their files.

## Report format

What the original shows (pinned), what the screen shows now, the tests with counts, deviations,
what you did not verify, and what to type on a live model to see it.
