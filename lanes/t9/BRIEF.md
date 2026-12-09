# Lane t9 (2026-12-02): one sweep: the missing fields of seven structs of `tool/types.rs`

UPDATE 2026-12-07 (coordinator): the two exceptions named below are LIFTED. No lane t5 agent holds
`crates/zc-core/src/tool/executor/errors.rs` and `events.rs` during the sweep: both are in your
list now (43 files) and you update their literals like all the others.

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (with its last
section, "How to work"), the entry R-T8-1 of `lanes/t8/REQUESTS.md` (the full list of fields
with their Rust types and their place in the original's order), the entry R-T7-2 in section 5
of `lanes/t7/STATUS.md` (which of those fields the executor waits on), the entry R-T5-8 of
`lanes/t5/REQUESTS.md`, then this file. Bind the lane with `./x claim t9` before the first
edit; builds use `ZC_LANE=t9`.

## What and why

`crates/zc-core/src/tool/types.rs` has every ITEM of the original's `tool/types.ts`, but seven
of its structs lack FIELDS the original has: `ToolEntry`, `ToolExecutionResult`,
`ExecutableToolCall`, `ToolMetadata`, `ToolExecutionContext`, `ToolExecutionError`,
`ToolInputValidationContext`. A new field breaks every struct literal of the type, and those
literals stand in files of five lanes (about 114 sites in 43 files). The one-to-one port of the
tool executor and of the runtime constructor waits on these fields. This lane exists for this
one sweep; its file list (`guard-manifest/lanes/t9.files`, 41 files) is `tool/types.rs` plus
every file that holds such a literal, except two.

The two exceptions: `crates/zc-core/src/tool/executor/errors.rs` and
`crates/zc-core/src/tool/executor/events.rs` belong to lane t5, whose agent is writing in that
lane right now. Do not edit them. Add the fields in an order of work that lets you see what
those two files need, and write the exact lines they need into `lanes/t9/STATUS.md`; if the
build cannot be at 0 errors without them, stop at that point, say so, and the coordinator
has lane t5 apply them.

## Work. Stop and report when the whole workspace builds and every test passes.

1. Add to the seven structs every field of the original that is missing, in the original's
   order, with the types R-T8-1 names (each an `Option`, so behaviour does not change), and
   the new small types those fields need that are not there yet.
2. Update every struct literal and every constructor (`new`, builders, test helpers) of these
   types in your 41 files: each gains the new fields as `None` (or the value the surrounding
   code already has, where the original passes one there: check the TypeScript at that site).
   Wrapped files (`#[cfg(any())] mod unverified`) of other lanes that hold such literals are in
   your list too: update the text inside them as well, without unwrapping.
3. R-T5-8: put the fields of `ToolExecutionError` into the original's order, if and only if
   every test stays green; where a pinned value of another lane's test depends on the present
   order, leave the order, and report the test.
4. Nothing else changes: no behaviour, no renamed item, no new logic that reads the new fields
   (that is the work of lanes t5 and t7).

Method: this is a mechanical change over many files. Generate it (sed, awk or a small tcc C
program that inserts the lines at each literal), do not type 114 edits by hand; then compile
the whole workspace and fix what the generator missed:
`ZC_LANE=t9 ./x mine -p zc-core -p zc-adapters -p zc-tui -p polybius` must reach 0 errors and
0 warnings, `./x clippy-mine` 0 findings, `./x fmt-mine`, then the tests of the crates you
touched (`./x test -p zc-core --lib`, `./x test -p polybius`): the same counts as before your
change, 0 failed. Keep the tree compiling between steps as far as possible: other agents build
it (if you must break it for a while, do the whole change in one batch and fix at once).

## Rules

Only the files of `guard-manifest/lanes/t9.files` and `lanes/t9/`; no new file, no new
dependency, no manifest change; no agent id in any file; no non-ASCII character in a Rust
file; scratch only, nothing under the user's home; every build through `./x`; no commit, no
push, no rack, no tunnel, no outside network, no contact with the local model on port 8201, no
`/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings. Write
`lanes/t9/STATUS.md`: the fields added per struct, the count of sites changed per file, what
lane t5's two files need, and the test counts before and after.

## Report format

Fields added per struct, sites changed per file, the build and test counts before and after,
what was left and why, what you did not verify. Exact numbers.
