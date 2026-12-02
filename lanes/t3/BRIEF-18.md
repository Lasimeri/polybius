# Lane t3, eighteenth brief (2026-12-01): the child view

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the sections of `lanes/t3/STATUS.md` on the Agent stages 1 to 4 as built (the last one: custom
agent profiles), `lanes/t3/API.md` section 6c, `lanes/t3/BRIEF-17.md` (its rules bind you), then
this file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Custom agent profiles are accepted (commit 93a7612: verified with 3,247 tests passed, 0
  failed, 3 ignored; run on a live model: a user profile and a project profile were listed,
  started with their own prompt and tool list, and saved as child sessions; the broken-file
  notice appeared at start).
- Not covered by any test yet, as your predecessor reported: a profile with `background: true`
  started from the screen's turn loop; a project profile whose `permissionMode:
  bypassPermissions` is stripped and whose child therefore asks on the approval panel.
- The sidebar lists subagents; their rows are shown nowhere. That is this brief.
- Lane t4 (another agent) writes `crates/polybius/src/chat_config.rs` and its zc-bootstrap files
  at the same time. Polybius depends on zc-bootstrap since commit 8b48719. Not your files.

## Work, in this order. Stop and report after part 2, or earlier at a finished piece.

1. The two missing tests on the real turn loop with the scripted model and scratch
   directories: the `background: true` profile (launch, completion notice, its end proven), and
   the project profile's stripped bypass (the child's command asks; a user profile with the same
   field does not). Expected values pinned by `lanes/t3/profile_probe.ts`.
2. The child view: the original's read-only view of a subagent's transcript (the zc-tui files
   `app_subagents.rs`, `app_subagent_transcript.rs`, `app_subagent_view.rs`,
   `app_sidebar_subagents.rs`, `app_subagent_events.rs`). Pin on the original first: how the
   view is opened and left (keys, mouse, commands), what it shows while the child runs and after
   it ended, what the header and the hints say, what happens to input typed while it is open,
   how an approval of the child appears, and the same for a child reopened from a saved session.
   Then build it on the screen: rows of the child rendered by the screen's own row renderers,
   live while the child runs, from the saved child session after a reopen. Tests on the real
   turn loop: open and leave; rows grow while the child runs; a finished child; a reopened one.

## Rules that cost your predecessors time

- Your context is finite; many predecessors on this lane ran out of it or came close. Read files
  in parts (the chat*.rs files are large: grep and line ranges), never dump a large file or a
  long build log into your context (`./x mine`, `./x test ... 2>&1 | tail`), write
  `lanes/t3/STATUS.md` after every finished piece.
- Run every build through `./x` (never a plain `cargo`).
- No test or probe reads a real agent, skill or configuration directory: scratch HOME and
  scratch project only. No machine path in a test. A test that starts threads or processes
  proves their end.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); lanes t2 and t4 own theirs. No commit, no
  push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI
  crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
