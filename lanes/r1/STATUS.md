# Lane r1 status (zc-schema fidelity, zc-regex lookaround, `i` flag)

All checks clean on 2026-11-25: `ZC_LANE=r1 ./x mine -p zc-schema -p zc-regex` (0 errors,
0 warnings), `clippy-mine` (no findings), `fmt-mine`, `timeout 300 ./x test -p zc-schema -p
zc-regex`: zc-regex 36 lib (1 ignored) + 10 lookaround; zc-schema 83 lib + 5 order (1 ignored) +
77 golden. Details and rules in lanes/r1/API.md.

- crates/zc-schema/src/parse.rs: done (`IssueSpec::from_issue`, `code_at`, aborting `add_message`)
- crates/zc-schema/src/object.rs, zod3.rs: done (`js_value` for unknown/any/custom)
- crates/zc-schema/tests/order.rs: done (251-row digest vs both zods + pasted tables)
- crates/zc-regex/src/backtrack.rs: done (parser, compiler, explicit-stack machine, budget)
- crates/zc-regex/src/js_regex.rs: done (engine selection, `uses_backtracking`, `try_*`)
- crates/zc-regex/src/translate.rs: done (non-`u` Canonicalize for `i`; V8 `\k<` message)
- crates/zc-regex/tests/lookaround.rs: done (200 exec + 6 lastIndex + 6 split rows from bun,
  15 V8 error rows, 298 `i` rows, engine choice, budget, provider rule)

Open (not this lane's files): zc-shared refinements test needs q2 to call
`IssueSpec::from_issue`. Known remaining difference: `\b` with `iu` uses the ASCII word set.
Unmeasured: compile-time cost of widening `i` classes without `u`.
