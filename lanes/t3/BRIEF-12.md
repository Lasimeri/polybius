# Lane t3, twelfth brief (2026-12-01): checkpoints, /rewind and /fork on the screen; result fields

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/REQUESTS.md` sections R22, R17b, R20 item 8 and the answer to lane t3's request R21 (the
subagent response rows), the top section of `lanes/t3/STATUS.md` (it holds your predecessor's
notes for the result fields), `lanes/t3/API.md` sections 6b and 6c, then this file. Bind the lane
with `./x claim t3` before the first edit.

## State you start from

- Commit 342ff2a on wave/1 is verified (clippy with warnings denied 0 findings, 3,114 tests
  passed, 0 failed, 2 ignored) and ran live on the model: generated titles, saved subagent
  conversations, the per-project start mode.
- Lane t2's store (`crates/polybius/src/chat_store.rs`, verified in commit 48338f3) offers, not
  called by the screen yet: `TurnRecorder::workspace_checkpoint(&result)`, `list_checkpoints`,
  `rewind_status`, `TurnRecorder::rewind(facts, target)`, `fork_from_checkpoint(facts, target)`,
  `snapshot_usage`, `TurnRecorder::subagent_message(..., mid_turn)`, `tool_settled_with` with
  `ToolResultFields`.
- Lane t2's agent writes a design (context compaction) at the same time and changes no code.
- The user has a real session database under the home directory and a running screen. Nothing of
  yours may touch the home directory's `.zcodium`.

## Decisions that bind this work

- A rewind or a fork never overwrites or deletes a file that changed after its checkpoint; the
  store refuses such a file and names it ("Refused <path>: the file changed after the
  checkpoint."). The screen shows that text as the store returns it. No force option.
- Checkpoints are taken only when saving is on (they live beside the session database). With
  `--no-save` there is no `/rewind` and no `/fork`; the commands say so in one line.
- The four result fields travel beside the result in `chat_tools::ToolOutcome` for now, not as
  new fields of `ToolExecutionResult`: lane t2's file builds that struct in 12 literals and may
  not be edited by you. Recorded as a deviation; say so in the module text.

## Work, in this order. Stop and report after part 2.

1. R22: a checkpoint after each settled Write or Edit call of a saved session (the parent's and a
   subagent's, as the original does: pin whose session a child's checkpoint belongs to);
   `/rewind` and `/fork` with the original's names, arguments, lists and answers (bare `/rewind`
   and bare `/fork` print the checkpoint list as a notice, as `/resume` does; no selection panel
   in this stage); `/rewind <id>` as the original's control turn; `/fork <id>` switching the
   screen to the new session; the refusal text shown. With this part also the call for a
   subagent's response (`TurnRecorder::subagent_message`), so that a saved idle response turn
   has its input row. Tests with a scratch database and a scratch workspace beside the test
   executable on the real turn loop with the scripted model: a Write, then `/rewind` restores the
   file; a file edited after the checkpoint is refused and untouched; `/fork` gives a second
   session whose next request carries the copied conversation.
2. R17b and R20 item 8: your handlers fill `serialization` and `read_file_state` as the original's
   do (Read: both; Write and Edit: the read-file state), carried in `ToolOutcome`, passed to
   `tool_settled_with`; on reopen the read-file states are restored with the original's
   staleness check, so that an Edit after a reopen needs no fresh Read when the file is
   unchanged. Pin with a probe where the original's terminal interface gets the diff of a
   restored Write or Edit row from (lane t2 found that only MCP results carry a `display`), and
   restore the diff box if the original does. Bash's `perf` is lane t2's: write that call as a
   request into `lanes/t3/REQUESTS.md`.

## Rules that cost your predecessors time

- Your context is finite; ten predecessors on this lane ran out of it or came close. Read files
  in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at the end of part 1 and report.
- Rewind and fork write and delete project files. Every test works in a scratch workspace and a
  scratch database beside the test executable; no test and no probe touches a real project or
  the home directory. A test that starts threads or processes proves their end.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`) or taken
  from the pinned rows and texts of lane t2.
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
