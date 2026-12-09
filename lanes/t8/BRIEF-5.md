# Lane t8, fifth brief (2026-12-08): the last skeletons of the blocker lane

Read first: `lanes/t8/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md`, the first
section of `lanes/t8/STATUS.md` and its section 4 (next for a successor), then this file.
Bind the lane with `./x claim t8` before the first edit; builds use `ZC_LANE=t8`.

## State you start from

Commit 3c2e5b5 = your predecessor's fifth run: the five subagent files, the persistent memory
prompt, the search matchers, the barrels. 0 gates stand in the lane. Seven files of the lane
are still one-line skeletons, one more is in zc-contracts.

## Work, in this order (largest callee of a running lane first)

1. `compact/microcompact.ts` (291 lines): lane t11's `runtime/methods/microcompact.rs` calls
   it and is being unwrapped NOW by an agent beside you. Whole, compiled, tests pinned by a
   probe; path and signatures at the TOP of `lanes/t8/STATUS.md` the moment it compiles.
2. `memory/memory-agent-loop.ts` (298) and `memory/dream.ts` (239).
3. `session-context/topic-resource.ts` (150), `topic-archive.ts` (105), `parts.ts` (104).
4. The contracts file `hooks/workspace-hook-trust.ts` (zc-contracts) that your predecessor
   listed as not done; any change of a public type there is measured on the WHOLE workspace
   (`./x mine` for every crate that uses it, 0 errors) before you leave it.
5. LAST the top-level `index.ts` (196 lines) as `crates/zc-core/src/index.rs`: the barrel,
   every re-export checked against a name that exists.

## Rules

Those of `lanes/t8/BRIEF.md`, unchanged. Only your files and `lanes/t8/`. `zc-regex` IS a
dependency of zc-core: a pattern of the original is a `zc_regex` pattern. Every expected value
pinned by running the original today (`./x js <probe>`, HOME and every written path under
`lanes/t8/scratch`). A callee of another lane that does not compile is gated in place with
`WAITS ON: <path>`, never a reason to stop. Every edit sequence is brace-balanced and re-read
before a build; a build failure in a file of another lane is retried twice before it is
reported. The crate compiles when you stop; every file you leave is formatted
(`./x fmt-mine`).

## Report format

Per file: done, done except gated items, or not done; the count of skeletons left in the
lane; deviations from one to one and why; requests; the counts of your last
`ZC_LANE=t8 ./x test -p zc-core --lib` run.
