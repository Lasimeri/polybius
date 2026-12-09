# Lane t7, seventh brief (2026-12-08): the built-in tools that are not registered yet

Read first: `lanes/t7/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15), the top of `lanes/t7/STATUS.md` down to the end of its run 10 section
and its section 00 (the list of gated entries), `crates/zc-core/src/tool/handlers/index.rs`
(573 lines: the registration table; 22 of the original's 44 built-in entries are registered,
the rest stand gated with `WAITS ON: <handler file>`), one finished handler as the pattern
(`tool/handlers/deferred_tool_call.rs`, 134 lines, with its entry function), then this file.
Bind the lane with `./x claim t7` before the first edit; builds use `ZC_LANE=t7`.

## State you start from

- The tool executor is complete (commit f06c2ca): `impl ToolExecutor for ToolExecutorImpl`,
  0 gates in `tool/executor/`. What is left in the lane is the registration table.
- 55 handler files under `crates/zc-core/src/tool/handlers/` were one-line skeletons in the
  idle screen lanes; they are YOUR files since this brief (`guard-manifest/lanes/t7.files`,
  117 files). 10,756 lines of the original stand behind them
  (`apps/zcode-cli/packages/core/src/tool/handlers/<name>.ts`). None of them holds screen
  code: each is written whole, one to one.

## Work, in this order. Stop and report at a finished file when your context has grown large.

Write each file whole in one pass (read the original in parts of 300 to 400 lines and write
as you read; do not survey first), wrapped in `#[cfg(any())] mod unverified { ... }` while
unchecked; then compile it, un-gate its entries in `handlers/index.rs`, extend the index
tests, and take the next. Per family the largest file first.

1. The tools without the workflow engine, 13 entries: `cron.ts` (390 lines; four entries),
   `off-peak.ts` (279; two entries), `node-repl.ts` (414) with `node-repl-model-content.ts`
   (41) (`js_tool_entry`, `create_js_tool_entry`), `websearch.ts` (225) with
   `websearch-results.ts` (186) and `websearch-support.ts` (18), `list-models.ts` (190) with
   `model-reference.ts` (295), `submit-result.ts` (186; two gates), `escalate.ts` (171),
   `tool-search.ts` (80).
2. The readers the existing handlers reach: `read-pdf.ts` (383), `bash-read-file-sources.ts`
   (275), `bash-read-file-state.ts` (200), `read-image.ts` (160), `read-video.ts` (88).
3. The workflow tools, 10 entries, in bulk, largest first: `create-workflow.ts` (474) with
   its `-graph-bounds` (366), `-source` (338), `-graph-fold` (136), `-description` (38);
   `amend-workflow.ts` (416) with `-resolve` (300), `-source` (266), `-retune` (263),
   `-description` (20); `fill-workflow-hole.ts` (374) with `-resolve` (331), `-splice` (28),
   `-description` (19); `eval-workflow-snippet.ts` (323); `save-workflow.ts` (320);
   `get-workflow-run.ts` (273) with `-format` (304), `-format-roster` (284), `-summary`
   (187), `-roster-output` (127); `resume-workflow-run.ts` (240); `list-workflow-runs.ts`
   (195); `resolve-workflow-question.ts` (194); `list-saved-workflows.ts` (170); then the
   shared workflow files (`workflow-script-models` 227, `workflow-settings-adjustment` 200,
   `workflow-run-introspection` 152, `workflow-drafts` 147, `workflow-path-source` 113,
   `workflow-script-notes` 86, `workflow-draft-read-state` 69, `workflow-skill-gate` 66,
   `workflow-analysis-display` 46, `workflow-script-path` 32, `workflow-script-analysis` 23).
   The workflow engine itself stays JavaScript under an external child (docs/PORTING.md); a
   handler reaches it through the ports the original names. Where a port or a type of
   another lane is missing, gate the calling function in place with `WAITS ON: <path>` and
   write the request; the file is still written whole.
4. R-T7-5 (the background task waiter) if context remains.

## Rules

Those of `lanes/t7/BRIEF.md`, unchanged. Only your files and `lanes/t7/`; no new file under
`crates/`, no new dependency. `zc-regex` IS a dependency of zc-core (contract in
`docs/FOUNDATIONS.md`): a pattern of the original is a `zc_regex` pattern, never a hand-written
matcher. No tool of this brief contacts the network in a test: a web search or a model list is
tested against the lane's scripted fake only, never an outside address. Every expected value
pinned by running the original today (`./x js <probe>`, HOME and every written path under
`lanes/t7/scratch`). A callee of another lane that does not compile is never a reason to stop.
Unwrap in groups; every edit sequence is brace-balanced and re-read before a build; a build
failure in a file of another lane is retried twice before it is reported. The crate compiles
when you stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

First: how many of the 44 built-in entries are registered (22 at the start) and how many of
the 55 files are done, done except gated items, written and not compiled, not written. Then
every place where one to one could not be kept and why, requests, and the counts of your last
`ZC_LANE=t7 ./x test -p zc-core --lib tool::` run.
