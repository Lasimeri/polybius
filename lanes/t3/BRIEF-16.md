# Lane t3, sixteenth brief (2026-12-01): yolo mode asks nothing about MCP servers either

Read first: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`, the top section of
`lanes/t3/STATUS.md` (MCP on the screen as built), then this file. Bind the lane with
`./x claim t3` before the first edit. A small task; do it and report.

## The user's decision

The user settled the open question about servers declared in a project file by pointing at the
earlier decision on yolo mode: yolo mode has no questions. So:

- In build, edit and plan mode nothing changes: a server declared in a WORKSPACE file waits
  behind the question (start once, always start in this project, do not start).
- With the yolo switch on (the original's guarded mode) and in Unrestricted (the original's
  yolo), such a server starts without the question, as "start once": nothing is stored. A dim
  notice row says what was started and where it is declared, for example
  `MCP server local started from <file> (yolo: not asked)`, so that it never happens unseen.
- Switching to one of those two modes while a question is waiting answers it the same way.
- Switching back to build does not stop a server that was started; a server not yet seen in this
  run asks again in build mode.
- A stored "always" and a stored "do not start" for the run keep their meaning in every mode: a
  server the user refused in this run is not started by switching to yolo.
- Starting the screen with `--yolo` or `--mode guarded|yolo`, or in a project whose stored mode
  is one of those, counts the same.
- MCP tool calls are already unasked in those modes; nothing to change there.

## Work

Make it so in your files (the decision of whether to ask sits where the question panel is
raised; lane t2's `chat_mcp.rs` decision function is not yours: if it needs a parameter, write
the request into `lanes/t3/REQUESTS.md` and build the screen side against what exists). Tests in
`approval.rs` `mod mcp` with the stand-in server, scratch HOME and files, each ending with 0
server processes: build mode asks; yolo at start starts without the panel and paints the notice;
switching to yolo while the panel waits starts it; a server refused in build mode stays refused
after switching to yolo; nothing is stored by a yolo start (a second session object in build
mode asks). Update `/help` or the yolo line only if it promises a question that no longer comes.

## Rules

No test reads real configuration or starts a real MCP server; scratch only; no machine path in a
test; a test that starts processes proves their end. Never write an agent id, a session id or a
request id into a file. Only your files. No commit, no push, no rack, no tunnel, no outside
network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings. Lane
t4 (a new lane for the configuration) and its agent work at the same time on an inventory and
change no code of yours. Report with measured counts.
