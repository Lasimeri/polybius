# Lane t2, fourteenth brief (2026-12-01): two directories must never share a project's settings

Read first: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`, then this file. Bind the
lane with `./x claim t2` before the first edit. This is a small, sharp repair in
`crates/polybius/src/chat_store.rs`; do not start anything else.

## The defect (found by the coordinator's clean verification of commit c507686)

`project_setting` and `save_project_setting` identify a project by
`project_id_from_directory(directory)`: `proj_` plus the first 80 UTF-16 units of
`slugify(directory)`, as the original does. Two different directories whose slugs agree in their
first 80 units therefore share every stored project setting: the mode, the "always allow in this
project" rules, the auto-compact setting and the trusted workspace MCP servers. The test
`compaction::the_setting_is_stored_for_the_project_and_loaded_at_start` in
`crates/polybius/tests/agent_loop.rs` (lane t3's) shows it: in the verification tree its two
scratch directories are longer than 80 units up to their last component, and the "other"
directory read 80 where 95 was expected. With shorter paths the test passes, which is why it
passed in the lanes' own runs. For the stored grants this is a safety defect: a grant given in
one deep directory silently applies in a sibling.

## The repair

- The identity used for every project SETTING (all rows of `local_setting` with scope `project`
  that this file reads or writes: mode, rules, auto-compact, MCP trust, and any other) becomes
  collision-free: when the slug is at most 80 units long, the id is the original's, unchanged
  (so rows a real ZCodium wrote or reads still match); when the slug is longer, the id is the
  original's first 63 slug units, an underscore, and the first 16 hex digits of the SHA-256 of
  the full directory string (`ring` is in the dependency set of the workspace; if polybius cannot
  reach it without a manifest change, say so and use the digest function this crate already uses
  for the MCP declaration digest). Put it in ONE function, used by every settings read and write.
- The session rows keep `project_id_from_directory` as it is (the original's row shape); only
  settings change.
- Rows already stored under the truncated id for a long path are not migrated: they are left
  where they are and no longer read for that directory (the screen asks again, which is the safe
  direction). Say so in the module text.
- Pin with a probe what the original does for two such directories (it shares the settings:
  record that as the original's behaviour and this as a deliberate deviation).
- Tests on a scratch database: two directories with a common prefix longer than 80 slug units
  keep separate mode, rules, auto-compact setting and MCP trust; a short directory keeps the
  original's id byte for byte; the session row's projectID is unchanged.
- Check every caller in your files (`chat_mcp.rs`, `chat_store.rs`) that builds a project id for
  a setting by another route, and name any caller in lane t3's files that does so in
  `lanes/t2/REQUESTS.md` (do not edit lane t3's files).

## Rules

No test or probe opens the real data directory or database; scratch only; no machine path in a
test. Never write an agent id, a session id or a request id into a file. Only your files. No
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no new dependency, no manifest change, no change to build settings. Keep your
context small; write `lanes/t2/STATUS.md`; report with measured numbers when it is done.
