# Lane r1: zc-schema fidelity and zc-regex lookaround (API, rules, behaviour changes)

Probes (all under lanes/r1/): `order_probe.mjs` (zod 3.25.76 + 4.6.5, `./x js`),
`lookaround_probe.mjs` (bun rows; `node ... errors` for V8 messages), `case_probe.mjs`
(the `i` flag; bun and node print the identical 298 rows).

## zc-schema

### Rules established (251 probe rows, both zods)

- Object output order: shape keys in shape order (absent optional keys left out, defaults at
  their shape position), then the unknown keys of passthrough / loose / catchall objects in
  the input's JavaScript enumeration order, then the whole object reordered the JavaScript way
  (integer-like keys first). Strict objects list unrecognized keys in input JS order.
  zc_schema already did this; q2's report 5 ("input order") was not reproduced.
- Differences between the zods: zod 4 returns a `.default(obj)` value as written, zod 3 parses it
  through the inner schema (shape order); a record with enum keys is in enum order in zod 4, input
  order in zod 3; `.default().optional()` on an absent key: zod 4 fills it, zod 3 does not.
- `unknown` / `any` / `custom` values come back in JavaScript key order (a JS object has no other).
- Issue layout: every kind matches (types, sizes, formats, unions, discriminated unions, records,
  refine/superRefine, nested in `errors` / `unionErrors`). A zod 4 union whose options all fail
  passes the issues of the single non-aborted option through unwrapped, otherwise nests them.
- `ctx.addIssue("text")` (string form) creates an issue without `continue`: it aborts.

### API added

- `IssueSpec::from_issue(&Issue) -> IssueSpec`: the `{ ...issue }` spread; a later `.path(p)` /
  `.message(m)` keeps the key's place. `IssueSpec::code_at(pos)`.

### The zc-shared failure (`refinements_match_the_reference`)

The pinned value is right. Real zod (`./x js lanes/o3/protocol_probe.ts`, row "tool result
display") prints
`[{"expected":"string","code":"invalid_type","path":["result","display","output"],"message":"Invalid input: expected string, received number"}]`.
The issue is re-raised by `zcodeToolResultObjectSchema.superRefine` as
`ctx.addIssue({ ...issue, path: ["display", ...issue.path] })`; the spread keeps `expected` before
`code`. No union is involved. The port's `check_tool_result_display`
(crates/zc-shared/src/zcode_protocol/index.rs, lane q2) builds `IssueSpec::new(issue.code)`, which
puts `code` first and cannot know otherwise. Fix for its owner: replace the spec-building loop by
`context.add_issue(IssueSpec::from_issue(&issue).path(path));`. The same construct is pinned in
crates/zc-schema/tests/order.rs (`pasted_spread_issue_keeps_its_layout`, probe cases 204-207).

## zc-regex

### Backtracking matcher (crates/zc-regex/src/backtrack.rs)

`JsRegex::new` compiles with the `regex` crate when `translate` succeeds; when `translate` reports
`lookahead`, `lookbehind` or `backreference`, it compiles with `backtrack::compile`. Same `JsRegex`
API, flags and UTF-16 offsets. Added: `JsRegex::uses_backtracking()`, `try_is_match`,
`try_find_at`, `try_captures_at` (return `RegexError::Engine` when the step budget runs out; the
infallible methods report "no match" then), `backtrack::{compile, Program, Spans,
STEP_BUDGET_BASE, STEP_BUDGET_PER_BYTE}`.

Step budget per search: 10,000,000 steps + 100 per byte of haystack (a step is one instruction or
one popped stack record). Why: about 0.05 s of work on any input, so an exponential pattern ends
quickly with an error, while the per-byte share keeps linear or mildly quadratic scans of long
texts (`.*x(?!y)` over a long line) from being cut off. `^(a+)+\1?$` on 40 `a` + `b` hits it (test
`pathological_backtracking_is_an_error_not_a_hang`, the whole lookaround test binary runs in
0.6 s unoptimised).

Engine choice unchanged for automaton patterns: the 3000-case fuzz of js_regex.rs now fails if
any of its patterns lands on the backtracking matcher, and its bun digest still matches.

### `i` flag (lane q3 item 5)

Rule (ECMAScript `Canonicalize`, 298 bun rows = node rows): with `iu`, simple case folding
(`/k/iu` matches U+212A, `/s/iu` U+017F, `/\w/iu` both, `/ß/iu` matches U+1E9E). With `i`
alone, the uppercase of the character if it is one UTF-16 unit, a non-ASCII character never
canonicalizing to ASCII: `/k/i` does not match U+212A, `/s/i` not U+017F, `/i/i` not U+0131,
`/\w/i` matches neither; `/σ/i` matches U+03C2 and U+03A3; astral characters match only
themselves. A class matches a character when some member has the same canonical form; a negated
class negates after that.

Both engines fixed: the translator writes literals and classes as their equivalence classes
(no `(?i)` without `u`); the backtracking matcher uses the same translation and compares
backreferences with the same rule. Remaining known difference: `\b` / `\B` use the ASCII word set
with `iu` too (JavaScript adds U+017F and U+212A); kept so that engine choice does not change.

## Behaviour changes other lanes will notice

- Patterns with lookahead, lookbehind or backreferences now compile instead of returning
  `RegexError::Unsupported`. Hand-written scans that existed only for that reason (for example
  crates/zc-shared/src/source_server/connection_log.rs, lane o1) can go back to the pattern.
- `i` without `u` no longer matches U+212A for `k`, U+017F for `s`, U+0131 for `i`. Callers who
  spelled out `[Dd][Aa]...` as a workaround can go back to the `i` flag.
- `\k<` followed by a bad name now reports `Invalid capture group name` (V8), not
  `Invalid named reference`.
- zc-schema: `RefineCtx::add_message` issues abort (an enclosing union reports them nested);
  `unknown`/`any`/`custom` outputs put integer-like keys first. Pinned tests that expect the old
  order or the old pass-through could change; none found by grep outside zc-schema.
- zc-shared `zcode_protocol::index::tests::refinements_match_the_reference` passes once q2 uses
  `IssueSpec::from_issue` (see above).
