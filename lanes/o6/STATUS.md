# Lane o6 status

Checked 2026-11-25 from the repository root: `ZC_LANE=o6 ./x mine -p <crate>` (0 diagnostics in o6
files, whole build 0 errors 0 warnings), `ZC_LANE=o6 ./x clippy-mine -p <crate>` (0 findings for all
four crates), `ZC_LANE=o6 ./x fmt-mine`, and `ZC_LANE=o6 timeout 300 ./x test -p <crate>`:

| crate | before | after |
|---|---|---|
| zc-schema | 70 lib + 77 golden | 83 lib + 77 golden, all pass |
| zc-net | 255 | 257, all pass |
| zc-term | 325 | 332, all pass |
| zc-testkit | 70 | 70 + 6 (tests/term_screen.rs), all pass |

## Task 1, zod 3 parsing: done

- crates/zc-schema/src/zod3.rs: done. A second interpreter over the `Schema` tree that follows
  zod 3.25.76's `ParseStatus` model (valid, dirty, aborted), issue codes, `issueData` key order,
  full paths and English messages. API in lanes/o6/API.md (`zod3::SchemaError` is its own type:
  `zc_schema::issue::IssueCode` cannot hold zod 3 codes and issue.rs is not an o6 file).
- Observed: `./x js lanes/o6/zod3_probe.mjs` imports the real zod 3.25.76
  (ref/ZCodium-build/apps/zcode-cli/packages/contracts/node_modules/zod, version checked by the
  script) and prints the Rust test table itself: 284 rows over 130 schemas, 9 groups. All pass.
  Every combinator ZCodium's contracts package uses is covered (string min/max/length/trim/regex/
  url/datetime/startsWith/endsWith/includes/toLowerCase/toUpperCase, number int/positive/
  nonnegative/min/max/finite/multipleOf, boolean, enum, literal, object/strict/passthrough/catchall/
  extend, array min/max/nonempty, record, union, discriminatedUnion, optional/nullable/nullish/
  default, describe, refine (string and `{message, path}`), superRefine with `ctx.addIssue`,
  transform, preprocess (the contracts' semanticBoolean / semanticNumber), coerce.date).
- zod 3 behaviour differences that change parse results, all implemented and pinned:
  `.default(v)` validates `v` through the inner schema; `.optional()` around a default returns
  undefined; array length checks report before element issues; refinements run on dirty values
  (failed length check) but not after a type error; `.transform` and `.pipe` stop on any issue; a
  failing union reports the first dirty option's issues instead of `invalid_union`; union issues
  carry full paths (`unionErrors` as `{issues, name: "ZodError"}`); `.int()` is
  `Number.isInteger` (1e300 passes); string lengths count UTF-16 units; `.required()` unwraps
  `optional`; zod 3's own regexes for uuid/email/cuid/ulid/datetime (seconds optional, `+hhmm`
  offsets); missing keys are `Required`; schema-level messages apply only to `invalid_type`,
  undefined input and `invalid_enum_value`.
- parse.rs: `IssueSpec` fields and `SpecKey` are `pub(crate)`; `RefineCtx` keeps the unfinalized
  specs (zod3.rs builds the zod 3 issue from them). No behaviour change for zod 4.
- Deviations (stated in the zod3.rs header): a preprocess closure sees undefined as null, and a
  null returned for an undefined input becomes undefined again; coerce.date yields an ISO string;
  a `catch` callback gets zod 4 issues; zod 3 throws for an unknown addIssue code, here the message
  is `Invalid input`; recursion deeper than 256 containers/lazies stops with a custom issue.

## Task 2, passthrough flag: done

- object.rs: `ObjectDef.passthrough` (set by `.passthrough()` / `loose_object`, cleared by
  strict/strip/catchall, kept by extend/pick/omit/partial/required, taken from merge's argument).
- describe.rs: `UnknownKeys::Passthrough`; json_schema.rs emits `allowedAdditionalProperties`
  (true) for it, `{}` stays for `.catchall(z.unknown())`; the zod 4 native emitter is unchanged.
- tests/zod_golden.rs: the f05 deviation test is replaced by 9 goldens observed with
  `./x js lanes/o6/passthrough_probe.mjs` (both paths: library defaults and toToolJsonSchema);
  describe.rs has one unit test of the derivations.
- fmt-mine also reformatted let-chains in json_schema.rs (formatting only).

## Task 3, ws:// through an HTTP proxy: done

- client.rs: `Route.tunnel` decides once (proxy-agent's rule: TLS target, `ws:`/`wss:` URL, or an
  `Upgrade: websocket` header); the pool key separates tunnelled from absolute-form connections.
- Tests: a real WebSocket origin (f09 `Server` + `ws::accept`), an in-test fake CONNECT proxy that
  relays bytes, f09 `ws::connect` to `ws://origin.invalid:<port>/chat` (an unresolvable name, so the
  round trip only works through the tunnel): CONNECT line and Proxy-Authorization checked, echo
  round trip, clean close; 5 of 5 repeated runs pass. Plus a routing table test (6 cases).

## Task 4, terminal restore on signals: done (suspend/resume included)

- raw.rs: a guard thread (zc_rt::registry) owns one zc_rt::signal pipe per signal; the only code in
  signal context is zc_rt's byte-writing handler. On SIGINT/SIGTERM/SIGHUP it drops its pipe, and
  if the disposition is then the default it restores every active raw mode and re-raises the signal
  (unblocked in its thread): the process dies by that signal. Signals are taken only when their
  disposition is the default at guard start; a later zc_rt subscription by the program wins
  automatically; `RawMode::enter_split_with(.., false)` / `TerminalOptions::restore_on_signals`
  opts out. SIGTSTP: restore, raise with default disposition, then raw mode and modes again
  (mouse level recorded per entry); SIGCONT: repaint request. `raw::suspend()` /
  `Terminal::suspend()` for Ctrl+Z as a key; `raw::resume_count()`; the Terminal turns a resume into
  `Event::Resize` plus a full repaint at the same size.
- The panic hook's `try_lock` now retries for up to 100 ms instead of giving up at once (a
  `panic_hook_restores_active_terminals` failure, 1 of 2 runs in a loop, came from that; 0 of 110
  runs fail afterwards, 50 of them with a second suite running in parallel).
- Tests with a real child process on a zc_rt::pty (the test binary re-run in a child mode):
  SIGTERM, SIGHUP, SIGINT each end the child by that signal with exactly `restore_bytes` after
  `<ready>` and ICANON back on; opt-out control: no restore bytes, ICANON still off; a program that
  subscribes SIGTERM itself keeps control (exit 0, restore only from its own drop); SIGTSTP:
  restore bytes, then enable bytes, then `<resumed>`; SIGCONT: another `<resumed>`. strace showed
  the three child execs of the signal test (20 ms wall time is real, not a skip).
- unverified: the actual stop. The pty child leads its own session, so its process group is orphaned
  and the kernel discards SIGTSTP's stop action; the test checks the restore/re-enter sequence and
  the resume path, not a stopped process. Also unverified on a real emulator.
- Unexplained: one zc-term run (of 6) failed 3 tests after 5.01 s before the try_lock fix; the test
  names were not captured and it did not reproduce in 110 later runs.

## Task 5, crates/zc-testkit/tests/term_screen.rs: done

- 5 tests feed `zc_term::diff` output (TrueColor) into `zc_testkit::pty_driver::Screen` and compare
  every cell (text, width, style) and the cursor with the grid: plain text and clipping, 12 styles,
  wide/flag/ZWJ/combining/Hangul and edge cases, a bordered frame plus a diffed second frame
  (smaller than a full frame), 8 seeds x 12 random diffed frames. All agree. A printed space and an
  erased cell count as the same blank.
- Width tables over all 1,112,064 scalar values: 6923 code points in 420 runs disagree (pinned):
  zc-term 0 / kit 1: 5353 (combining marks of Indic, Arabic, Syriac etc., soft hyphen, format
  characters); 2 / 1: 1325 (Tangut components, Khitan, Yijing hexagrams, Tai Xuan Jing, newer
  emoji); 1 / 2: 205 (unassigned gaps inside the kit's wide ranges); 1 / 0: 30 (U+1AF1..1AFF,
  U+20F1..20FF); 0 / 2: 10 (U+302A..302F, U+3099..309A, U+3164, U+16FE4). Full list:
  `./x test -p zc-testkit --test term_screen -- --nocapture`.
