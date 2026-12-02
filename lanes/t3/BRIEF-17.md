# Lane t3, seventeenth brief (2026-12-01): the Agent tool, stage 4 (custom agent profiles, the child view)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the section of `lanes/t3/STATUS.md` with the Agent design (facts, staged plan: stage 4) and the
sections on stages 1 to 3 as built, `lanes/t3/API.md` section 6c, then this file. Bind the lane
with `./x claim t3` before the first edit.

## State you start from

- Commit a5c9e7a on wave/1 is verified (clippy with warnings denied 0 findings, 3,236 tests
  passed, 0 failed, 3 ignored) and published. Subagents run in the foreground and in the
  background, receive messages (SendMessage) and send them (RespondToCoordinator), are saved as
  child sessions and reopened. Two built-in agent types exist: general-purpose and Explore.
- Not built (stage 4 of the design): agent profiles the user defines in files, a model per
  profile, and the view of a subagent's own transcript (the sidebar lists subagents; their rows
  are not shown anywhere).
- Lane t4 (a new lane, another agent) ports the original's configuration at the same time, in
  its own files (`crates/zc-adapters/src/config/`, `crates/polybius/src/chat_config.rs`). It will
  later ask this lane to start the screen from its loaded configuration; not part of this brief.
  Where a profile names a model, resolve it today as the screen can (the same endpoint, another
  model id) and write into `lanes/t3/REQUESTS.md` what you need from lane t4 to resolve a
  provider-qualified model later.
- The user has real configuration, real agent and skill directories, a real session database and
  a running screen under the home directory. Nothing of yours may read or touch them.

## Work, in this order. Stop and report after part 1; part 2 after the coordinator answers.

1. Custom agent profiles. Pin on the original with a probe (the bootstrap app with a scripted
   model, scratch HOME, preload `lanes/t3/sea_stub.ts`): where profiles are found (every
   directory, user and project, with precedence and shadowing), the file format (front matter
   fields and the body), every field and its effect (description, tools allow and deny lists,
   model, background, permission mode, and whatever else exists), how a broken file is reported,
   how the agent listing and its delta reminder change when profiles appear or disappear between
   turns and between runs, and how the `Agent` tool's definition names them. Then port
   `subagent/profile.rs` to the end (the markdown profiles your predecessor named as not ported),
   load them at session start and at the places the original reloads them, and make them usable:
   a custom agent started in the foreground and in the background with its own tool list and
   prompt. Tests on the real turn loop with the scripted model and scratch directories: a custom
   profile listed and started; its tool filter; a profile shadowing a built-in name as the
   original decides it; a broken profile's notice; the listing delta after a profile is added.
2. The child view: the original's read-only view of a subagent's transcript (the zc-tui files
   `app_subagents.rs`, `app_subagent_transcript.rs`, `app_subagent_view.rs`,
   `app_sidebar_subagents.rs`, `app_subagent_events.rs`): how it is opened and left, what it
   shows while the child runs and after it ended, also for a child reopened from a saved session.

## Rules that cost your predecessors time

- Your context is finite; many predecessors on this lane ran out of it or came close. Read files
  in parts (the chat*.rs files are large: grep and line ranges), never dump a large file or a
  long build log into your context (`./x mine`, `./x test ... 2>&1 | tail`), write
  `lanes/t3/STATUS.md` after every finished piece.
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
