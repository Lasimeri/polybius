# Lane t2, second brief (2026-11-30): the shell parser, the read-only policy, background commands

Read `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`, `lanes/t2/BRIEF.md` (history),
`lanes/t2/STATUS.md`, `lanes/t2/REQUESTS.md`, `lanes/t3/API.md`. Your lane name is `t2`.

## Why

In build mode every Bash command asks, `ls` included; the original lets read-only commands run.
The port reads only simple command lines (bash_command_parser.rs: 287 of 370 probed plain commands,
all equal to the original), so quotes, pipes, lists and redirections count as unreadable, and an
interim rule in guarded mode asks for any unreadable command that holds a dangerous word. The full
parser removes both gaps.

## Block A (then STOP AND REPORT)

1. Port `unbash` 4.0.1 into `crates/zc-libs/src/bash/` (skeleton files exist: types, chars, word,
   parts, lexer, parser, arithmetic). Source:
   `/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/node_modules/unbash/dist`
   (lexer.js 2,321 lines, parser.js 1,094, arithmetic.js 460, word.js, parts.js, chars.js,
   types.d.ts). Work on UTF-16 code units so that every position equals the JavaScript index.
   Proof: a differential table against the real library under bun, the syntax tree dumped as JSON
   on both sides, many hundreds of inputs that cover every node kind, every word part kind,
   here-documents, nested substitutions, arithmetic, parse errors.
2. Make `handlers/bash_command_parser.rs` the real `analyzeBashCommand` on top of it, proven by
   extending the existing differential table (`lanes/t2/parser_subset_probe.ts`) to command lines of
   every kind.
3. The read-only policy (`bash-readonly-policy*.ts`, `bash-git-runtime-safety.ts`, the rest of
   `bash-semantics.ts`), the rule policy (`bash-command-permission-policy.ts`,
   `bash-command-rule-evaluator.ts`) and the command registry (extract the JSON of
   `handlers/generated/bash-command-registry.ts`, one line of 1.9 MB that you never print, into a
   data file beside the Rust module and `include_str!` it). `resolve_bash_permission_capability`
   then answers for read-only commands as the original does.
4. Remove the interim guarded rule (`safety.bash.unread-command`) where the full parser makes it
   unnecessary, and say in the report exactly what guarded mode now does with a command the parser
   rejects (the original runs it without a question; keep asking when such a command holds a
   dangerous word unless the user decides otherwise, and name that as a deviation).
5. Lane t3 calls your capability function at `chat_tools::bash_runtime_capability`. Tell it in
   `lanes/t2/REQUESTS.md` what, if anything, it has to change. Proof on the screen side in
   `crates/polybius/tests/bash_tool.rs`: in build mode `ls -la` and `cat f | grep x` run without the
   panel, `rm x` asks, `ls; rm -rf y` asks.

## Block B (only after the coordinator sends you on)

Background commands: `run_in_background`, moving to the background on timeout, the background task
registry, TaskOutput and TaskStop (definitions equal to the golden request), the bridge for the
background lifecycle in `chat_tools_exec.rs`.
