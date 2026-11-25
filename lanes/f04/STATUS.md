# Lane f04 status (zc-schema, validation half)

Checked on 2026-11-25 with `ZC_LANE=f04 ./x mine -p zc-schema` (0 diagnostics in these files, whole
build 0 errors and 0 warnings), `ZC_LANE=f04 timeout 300 ./x test -p zc-schema --lib` (70 passed, 0
failed; the crate total includes f05's tests) and `clippy --lib --tests` with lints capped (0
diagnostics in these files). Every expected value in the tests was printed by zod 4.6.5 through
`./x js lanes/f04/probe1.mjs` .. `probe4.mjs`.

- crates/zc-schema/src/schema.rs: done (982 lines, 4 tests; Schema, Node, Kind, Check, constructors, optin/optout/values, wrappers)
- crates/zc-schema/src/issue.rs: done (706 lines, 5 tests; Issue with zod key order, IssueCode, SchemaError, English messages)
- crates/zc-schema/src/parse.rs: done (1522 lines, 13 tests; run loop, checks, refine/superRefine/transform contexts, about 100 pinned zod vectors)
- crates/zc-schema/src/string.rs: done (1121 lines, 7 tests; length, trim/case, regex, substring, formats, WHATWG url parser)
- crates/zc-schema/src/number.rs: done (343 lines, 4 tests; gt/lt/int/multipleOf with zod's issues)
- crates/zc-schema/src/object.rs: done (1086 lines, 10 tests; array, tuple, object, record, pick/omit/extend/merge/partial/required)
- crates/zc-schema/src/union.rs: done (521 lines, 5 tests; union, discriminated union, intersection)

Unverified: nothing is hand-waved, but these were checked only by reading the zod source, not by a
differential vector: `url` host handling for non-ASCII hosts (no IDNA mapping), tuples with rest
and optional tails beyond the pinned cases, intersections of strict objects with records.

Not covered (zod features without a JSON counterpart or not used by ZCodium): async parsing, codecs,
map, set, file, bigint, symbol, function, promise, template literal, `z.coerce` except date, `xor`,
`unionFallback`, `.safeExtend`, `.exactOptional`, `.brand`, `.meta`, `.normalize`, `.emoji`, `.duration`,
`.jwt`, `.mac`, `.cidrv4/v6`, hash and credit-card formats, `abortEarly`, custom locales.
