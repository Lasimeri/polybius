# Porting notes from lane f12: where docs/PORTING.md was unclear, silent or awkward

f12 ported real TypeScript for the first time (model-option-map, shared-types, zcode-cua). Each item
says what happened and what would have saved the work; the first five will recur in almost every
later lane.

## 1. JavaScript object key order is not insertion order (silent)

Section 4 says key order matters. A JavaScript object enumerates canonical array-index keys ("0",
"1", ... up to 2^32 - 2) first in ascending order, then the other keys in insertion order
(`Object.entries`, `JSON.stringify`, `for in`). `{'b': 1, '2': 2, '1': 3}` becomes
`{"1":3,"2":2,"b":1}`; `4294967295` is an ordinary key (observed with bun, probe-keys.ts). It shows
even in an error message (which conflicting path is reported first). serde_json with
`preserve_order` keeps insertion order only. This crate has `js_entries` and `js_ordered`
(types.rs, `pub(crate)`). Wanted: the same two functions in `zc_json::value`, and one sentence in
section 4, so that every port that builds or walks a JSON object the way the TypeScript does uses
them.

## 2. Offsets and scanning are in UTF-16 units; lone surrogates cannot be a `String` (awkward)

Section 4 covers `.length` and `.slice`. A tokenizer indexes `source[i]` unit by unit and reports
UTF-16 offsets in messages, so the faithful port scans a `Vec<u16>` (`encode_utf16().collect()`).
Wanted in `zc_json::utf16`: `to_units(&str) -> Vec<u16>` and `from_units_lossy(&[u16]) -> String`
(they are one-liners, but every scanner needs them). Related: `String.fromCharCode(0xD83D)` makes a
lone surrogate that Rust cannot hold; the port turns it into U+FFFD. The rule is stated for
`slice`, not for strings built from `\u` escapes; say so. Consequence nobody should be surprised
by: two different lone surrogates compare equal after conversion.

## 3. `JSON.stringify(x)` in an error message has no helper (silent)

Messages such as `unknown identifier "x"` and `unsupported token "\ud83d"` embed `JSON.stringify`
of a string or of one UTF-16 unit. For a valid string `serde_json::Value::String(s).to_string()` is
byte-identical; a lone surrogate prints as lower-case `\udXXX` and needs hand code. Wanted:
`zc_json::stringify::quote(&str) -> String` and `quote_unit(u16) -> String`.

## 4. JS numbers inside `serde_json::Value` (awkward)

Section 4 says integers are i64/u64 and floats f64. A computation on JS numbers does not know
which it is: `2 + 3 * 4` is 14 and must serialize as `14`, but `json!(14) != json!(14.0)` in
serde_json, `-0` must serialize as `0` yet is distinguishable by `Object.is` (the reference makes
`-0 == 0` false and the port keeps that), and unsafe integers and non-finite results are errors in
this package. Solution here: evaluate with float-form numbers, then one `freeze_json` pass gives
integer-valued numbers within 2^53 - 1 their integer form. Wanted: `zc_json::number::canonical(f64)
-> serde_json::Number` doing exactly that, and a sentence in section 4 about comparing values
produced by arithmetic.

## 5. Recursion limits (silent, and the failure is a process abort)

JavaScript turns runaway recursion into a catchable `RangeError`; Rust aborts the process. A
recursive-descent parser whose input comes from settings or the network needs explicit limits.
Measured in an unoptimised build: the evaluator uses about 1 KiB of stack per tree level (about 4
to 8 KiB before its frames were split into small helpers), the default thread stack is 2 MiB. The
parser here limits tokens (1024) and nesting (128) and reports `expression is nested too deeply` /
`expression is too long` like any other error. Wanted: a rule in section 6 (every recursive
descent over untrusted text has a depth limit and returns an error), and the advice that functions
which only dispatch should hold few locals because unoptimised frames are large.

## 6. Interfaces that carry behaviour, `Object.freeze`, module-level caches (silent)

`interface RestrictedCelProgram { source; evaluate() }` returned from a factory as an object literal
with a closure is not a data struct (section 3 maps interfaces to structs): here a struct holding a
boxed closure, shared as `Arc` so that cache hits are identical (`Arc::ptr_eq`, which the TypeScript
test checks with `toBe`). `Object.freeze` has no counterpart; immutability is ownership or `Arc`.
A module-level `new Map()` cache is `OnceLock<Mutex<HashMap>>` with the lock held only for lookup
and insert (section 5 covers async and threads, not this). One sentence each in sections 3 and 5
would make later lanes converge.

## 7. Unions typed as `string` that the parser fully controls (judgment call)

`operator: string` in the AST became enums, which removes the evaluator's `default: throw` for
unsupported operators except for the two it answers earlier. Unclear whether section 2's "port the
whole file" wants the dead branch kept; it was kept for `&&` and `||` only, where the match needs an
arm anyway. A line in section 3 ("a string field with a closed set of values becomes an enum, and
unreachable defaults are dropped unless the match needs the arm") would settle it.

## 8. The `Cancelled` variant in every crate error enum (awkward for pure crates)

Section 6 requires it. A crate without blocking calls (this one) gets a variant that no function
returns, kept only so that callers can convert uniformly. Say "crates whose functions can block".

## 9. Manifests generated from FOUNDATIONS text instead of from imports (blocking)

`zc-option-map` listed `zc-schema` and `zc-regex`, which its TypeScript never uses; while lane f04
did not compile, cargo refused to build the crate at all, so lane f12 built it by hand with rustc
against the lane's own target directory (a harness file, now obsolete) until f04 landed.
`zc-shared-types` lacks `serde_json` although section 4 maps its `JsonValue` to `serde_json::Value`.
Wanted: generate dependency lists from the actual imports of the ported files (plus
`serde_json` wherever `unknown` or `any` appears), and tell lanes that the crate may be compiled
with `rustc --extern` against `target/<lane>/debug/deps` when a dependency lane is broken (needs a
`-L dependency=` flag, `serde` from the same build as `serde_json`, and `${=VAR}` in zsh).

## 10. Node API types in a shared types package (silent)

`RunContext` holds `NodeJS.WriteStream` and `ReadStream` (`write`, `isTTY`). Nothing in the docs
says what the port uses for process streams, and zc-core, zc-cli and zc-tui must agree. Here:
traits `OutputStream: Write + Send` and `InputStream: Read + Send`, each with `is_tty()`, plus
`ProcessStdout/Stderr/Stdin` and `RunContext::process`. Wanted: decide it once (probably in zc-rt)
and tell the lanes; the same applies to `NodeJS.Architecture`, `Platform` and `ProcessVersions`
(strings and a sorted map here).

## 11. Ledger entries that are `.js` with a `.d.ts` (unclear)

`packages/zcode-cua/frame-contract.js` is the ledger source, but its types are in
`frame-contract.d.ts` (and the callers pass an `options` argument that the `.js` ignores). The port
takes behaviour from the `.js` and signatures and shapes from the `.d.ts`. Section 2 should say that
a `.d.ts` beside a ledger `.js` is part of the file. Also: `async function` bodies without `await`
(`preserveOfficialCuaFrameResult`) become plain functions; a bound like `T extends { content?:
unknown }` that the body never uses is dropped.

## 12. Tests: where they are and how they map (awkward)

Section 2 says "package's `tests/` or `src/**/__tests__`"; model-option-map keeps them in
`test/` (singular) as package-level files importing the barrel, not one per source file. They were
distributed to the module of the code they exercise. Helpful to say: `toThrow("text")` is a
substring check (`contains`), `toEqual` ignores key order (serde_json `Map` equality does too, so
compare serialized strings when order matters), `it.each` rows become a table in one test,
`toMatchObject` becomes field-wise asserts. The strongest tests here are tables whose expected
values were printed by the original under bun (`lanes/f12/probe-*.ts`); that method is worth
recommending in section 2.

## 13. Tests that need files or environment variables (silent)

No `/tmp` is allowed, but unit tests sometimes need scratch files: golden.rs tests create
directories next to the test executable (`current_exe().parent()`, inside the build tree), named
with process id and clock so that runs never see each other's files and nothing needs deleting.
`std::env::set_var` is `unsafe` in edition 2024 and `unsafe` is forbidden here, so code that reads
the environment must take the value as a parameter (`check_golden(.., update: bool)` and
`parse_update_flag(Option<&str>)`; only the one-line `assert_golden` reads the variable). Both
rules belong in section 8; a `zc_testkit::scratch_dir(name)` helper would remove the duplication.

## 14. Tooling notes

- `./x mine` runs `cargo check` only: test modules are not compiled by it, and clippy is not run.
  `./x clippy -p <crate>` fails on other lanes' crates; `./x clippy --no-deps -p <crate>
  --all-targets` lints only the named crates. Wanted: `./x clippy-mine`.
- Tables of cases written as `let cases: [(&str, &str); 52] = [...]` break whenever a case is added;
  `let cases = [...]` is enough.
- `zsh` does not split `$VAR` and does not glob it either (`${=VAR}`, `${~VAR}`); several lane
  commands needed it.
- A module-private helper used by two files (`is_js_whitespace`, `json_quote`, `js_entries`) is
  `pub(crate)`; section 3 says so, and it worked, but the generated `mod.rs`/`lib.rs` make every
  file a `pub mod`, so the Rust surface is larger than the TypeScript barrel (index.ts exports no
  parser or evaluator). Acceptable, but say it.
