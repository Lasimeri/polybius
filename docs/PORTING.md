# Porting conventions (binding for every lane)

The TypeScript reference is `/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium` (read-only). This file says how its code becomes Rust. Where a rule here and your instinct disagree, the rule wins: 12 lanes can only fit together if they all translate the same way.

## 1. How a lane works

1. `./x claim <lane>` once, first thing. Your writes are refused until you do.
2. Your files are listed in `/media/1TB-NVMe/zcode-TUI_RustPort/guard-manifest/lanes/<lane>.files` (also given in your brief). You write those files and `lanes/<lane>/` (your notes), nothing else. Use the Write and Edit tools; shell commands cannot change files.
3. Work bottom-up: your brief lists your files in dependency order. Port one file completely, then check it: `ZC_LANE=<lane> ./x mine -p <crate>` prints the diagnostics in your files plus the totals of the whole build. Other lanes work in the same tree at the same time, so the whole build will show their unfinished state; only your own lines are yours to fix.
4. A file is done when it has no `todo!()`, no `unimplemented!()`, no placeholder, your diagnostics for it are zero, and its unit tests pass (`ZC_LANE=<lane> ./x test -p <crate> <module path>`; always wrap test runs in `timeout 300`).
5. Keep `lanes/<lane>/STATUS.md` current: one line per file, `done`, `unverified: <why>` or `not ported: <why>`.
6. When a file you need from another lane is not written yet, do not wait and do not write it yourself: code against what it will be (section 3 makes every name predictable), mark your file `unverified`, and re-check before you finish.
7. No new files, no new dependencies, no manifest edits. Requests go into `lanes/<lane>/REQUESTS.md`.
8. Never: a terminal-UI crate, Python, `/tmp`, `rm`, network access, the GPU rack, git writes.

## 2. One TS file, one Rust file

The ledger (`ledger/port.tsv`, columns `ts_path` and `rust_path`) fixes where every TS file goes. Port the whole file: every exported and internal item, in the same order, with the same doc comments translated to English (most source comments are Chinese; translate them, keep their content).

- `foo/index.ts` is `foo/index.rs`; the generated `foo/mod.rs` re-exports it (`pub use index::*`). A TS barrel line `export * from "./x.js"` becomes `pub use super::x::*;`, a named re-export becomes a named `pub use`.
- A TS file beside a directory of the same name (`tool.ts` next to `tool/`) is `tool/tool.rs`, re-exported by `tool/mod.rs`.
- `lib.rs` and `mod.rs` are generated and are not yours.
- Unit tests go in the same file under `#[cfg(test)] mod tests`. Port the pure-logic TS tests of your file (find them in the package's `tests/` or `src/**/__tests__`); tests that need a whole runtime are left for the integration lanes and listed in your STATUS.

## 3. Names (mechanical, so that unwritten code is predictable)

| TypeScript | Rust |
|---|---|
| module path `@zcode/shared/foo-bar` or `./fooBar.js` | `zc_shared::foo_bar` / `super::foo_bar` (path segments in snake_case) |
| `type` / `interface` / `class` / `enum` `FooBar` | `FooBar` (unchanged) |
| function, method, variable, field `fooBar` | `foo_bar` |
| `const FOO_BAR` | `FOO_BAR` |
| zod schema `fooBarSchema` / `FooBarSchema` | `fn foo_bar_schema() -> zc_schema::Schema` |
| the type inferred from it (`z.infer<typeof FooBarSchema>`) | struct or enum `FooBar` |
| a name that is a Rust keyword (`type`, `match`, `ref`, `move`, `self`) | the same with a trailing underscore (`type_`), `#[serde(rename = "type")]` on fields |
| acronyms `parseURL`, `toJSONSchema`, `mcpServerID` | each run is one word: `parse_url`, `to_json_schema`, `mcp_server_id` |
| default export | the item named after the file |
| overloads, optional parameters | one function with `Option<T>` parameters, or an options struct `FooBarOptions` when TS takes an object |

Visibility: everything TS exports is `pub`; internal items are private unless another file of the crate uses them (`pub(crate)`).

## 4. Data types and JSON

- Objects that cross JSON (wire, database, config) are structs with `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]` and `#[serde(rename_all = "camelCase")]` (or explicit renames when the TS keys are not camelCase). Field order equals the TS declaration order: key order is visible in prompts and hashes.
- `x?: T` and `T | undefined` is `Option<T>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`. `T | null` that must round-trip as `null` is `Option<T>` without the skip. A field that distinguishes absent from null uses `zc_json::Maybe<T>`.
- String-literal unions are enums with `#[serde(rename = "...")]` per variant. Discriminated unions are `#[serde(tag = "kind")]` enums (use the real discriminator key).
- `.passthrough()` objects and records of unknown keys keep the rest: `#[serde(flatten)] extra: serde_json::Map<String, Value>`.
- `unknown` / `any` / arbitrary JSON is `serde_json::Value` (built with key order preserved). Numbers: `number` that is always an integer is `i64` or `u64` by its range; otherwise `f64`. Printing a number for the model or the wire uses `zc_json::number::to_js_string`.
- String lengths, slices and truncation that mirror JS `.length` / `.slice` use `zc_json::utf16` (JS counts UTF-16 units, Rust counts bytes).
- Timestamps are `i64` milliseconds since the epoch; ISO strings are produced and parsed by `zc_json::date`.
- Validation and tool JSON Schemas: a zod schema becomes a `zc_schema` schema built with the same combinators in the same order (`object`, `strict`, `optional`, `min`, ...). Parsing external input is `schema.parse(&value)?` followed by `zc_schema::typed::from_value::<T>`; never hand-write a second validator or a second JSON Schema.

## 5. Concurrency: threads, not async

There is no async runtime. Every `async` function becomes a blocking function; concurrency is OS threads plus the primitives of `zc_rt`. Use only these patterns.

| TypeScript | Rust |
|---|---|
| `signal?: AbortSignal` parameter | `cancel: &zc_rt::CancelToken` (always present; pass `&CancelToken::new()` for "never") |
| `new AbortController()`, `.abort(reason)` | `CancelToken::new()`, `.cancel(CancelReason::..)` |
| `signal.addEventListener("abort", f)` | `let _guard = cancel.on_cancel(f);` |
| `AbortSignal.any`, `AbortSignal.timeout`, linked child controllers | `CancelToken::any`, `.with_deadline(clock, d)`, `.child()` |
| `signal.throwIfAborted()` | `cancel.check()?` at every loop boundary and before every blocking step |
| `setTimeout` / `setInterval` / `Date.now()` / `sleep` | the `Arc<dyn zc_rt::Clock>` you were given: `schedule`, `now_ms`, `wall_ms`, `sleep(d, cancel)` |
| `await` on several sources, `Promise.race`, event emitters | one `zc_rt::Mailbox<Event>`; every source posts into it from its own thread |
| `Promise.all` over independent work | `zc_rt::par::par_map` |
| `AsyncIterable<T>` / async generator | a struct with `fn next(&mut self, cancel: &CancelToken) -> Result<Option<T>, E>`; a generator's return value is `fn finish(self) -> R` |
| `AsyncLocalStorage`, ambient context | an explicit `ctx: &Ctx` parameter (`zc_rt::Ctx`: trace ids, cancel token, clock) |
| child processes | `zc_rt::child::run_child` / `spawn_child` only |
| `EventEmitter` listeners | a `Vec<Box<dyn Fn(&Event) + Send + Sync>>` behind a mutex, or a mailbox sender |

Rules that keep threads safe:

- State that TS mutates between awaits belongs to one owner thread; other threads send it commands through a mailbox. Do not share mutable state behind a mutex across subsystems.
- Never hold a lock while doing I/O, calling a callback or sending to a mailbox.
- Lock with `.lock().unwrap_or_else(|p| p.into_inner())`; a poisoned lock is not an error path.
- Every thread is spawned through `zc_rt::registry` (named, joined at shutdown). No detached anonymous threads.
- Blocking calls take a cancel token and return promptly after it fires.

## 6. Errors

- A TS function that throws returns `Result<T, E>`. Each crate has one error enum in its `error.rs` (or the file the TS errors live in), with a variant `Cancelled(zc_rt::CancelReason)` that is never logged or shown as a failure, and `From` conversions from the errors below it.
- TS error classes keep their names as variants or structs, with the same message text (messages reach the model and the user).
- `try { } catch { }` that swallows becomes an explicit `if let Err(..)` with the same handling. No `unwrap()` or `expect()` on anything that can fail at run time; `expect` only for invariants, with a message that states the invariant.
- No panics for control flow.

## 7. What is deliberately different from the TS code

- Z.ai / Zhipu account features (login, coding plans, off-peak, highspeed): no behaviour and no network code. Types that the wire protocol or the database still needs are kept as plain data.
- No telemetry.
- Dynamic workflows, the `js` tool and JS plugin servers stay JavaScript and run under `bun`; Rust holds their types and the host side.
- The React UI is not ported file by file; its features are terminal screens in `zc-tui`.

## 8. Style

- Whole, deliberate files: a header comment (`//!`) stating which TS file this ports and anything that differs; no dead code, no commented-out code, no "fixed later" notes.
- Zero diagnostics: warnings are errors. No `#[allow(...)]` to silence a real warning; `#[allow(dead_code)]` is acceptable only on an item whose user is another lane's unported file, with that file named in a comment.
- `rustfmt` defaults (`ZC_LANE=<lane> ./x fmt-mine`), lines up to 100 columns.
- No `unsafe` outside `zc-rt`, `zc-term`, `zc-net` and `zc-libs`, and there only around libc calls, each with a `// SAFETY:` comment.
- No em-dash or en-dash characters and no emojis anywhere.

## 9. Rules learned from the first ports (wave F)

- **JavaScript key order.** A JS object enumerates canonical array-index keys (`"0"`, `"17"`) first, in numeric order, then the rest in insertion order. Where the TypeScript builds or walks an object and the order is visible afterwards (JSON output, messages, hashes), use `zc_json::stringify::js_entries` / `js_ordered`. `zc_json::stringify::to_string` already prints in that order.
- **Scanning by UTF-16 unit.** A tokenizer that indexes `source[i]` and reports offsets works on `zc_json::utf16::code_units(s).collect::<Vec<u16>>()`. A lone surrogate cannot live in a Rust `String`: it becomes U+FFFD, and `zc_json::stringify::quote_unit` prints one the way `JSON.stringify` does.
- **`JSON.stringify(x)` inside a message** is `zc_json::stringify::quote` (strings) or `to_string` (values).
- **Numbers from arithmetic.** `json!(14) != json!(14.0)`. A value computed as `f64` goes into JSON through `zc_json::number::canonical`, which gives integer-valued results their integer form.
- **Recursion over untrusted text has a depth limit** and returns an ordinary error (JavaScript throws a catchable `RangeError`; Rust would abort the process). Keep dispatch functions light on locals: unoptimised frames are large.
- **Interfaces with behaviour** (an object literal with closures returned by a factory) are a struct holding boxed closures or a trait object, shared as `Arc` where the TypeScript relies on identity. `Object.freeze` is ownership. A module-level `new Map()` cache is `OnceLock<Mutex<HashMap<..>>>`, locked only for lookup and insert.
- **A `string` field with a closed set of values becomes an enum;** a `default: throw` that can no longer be reached is dropped unless the `match` needs the arm.
- **`Cancelled` in the crate error enum** is required only in crates whose functions can block.
- **A `.d.ts` beside a ledger `.js` is part of that file:** behaviour from the `.js`, signatures and shapes from the `.d.ts`. An `async` function without `await` becomes a plain function.
- **Process streams and platform facts** use the types of `zc_shared_types` (`OutputStream`, `InputStream`, `RunContext::process`); do not invent parallel ones.
- **Tests.** Package-level test files (`test/`, `tests/`, `__tests__`) are distributed to the module whose code they exercise. `toThrow("text")` is a substring check; `toEqual` ignores key order (compare serialized strings when order matters); `it.each` rows become one table; `toMatchObject` becomes field-wise asserts. The strongest tests pin values printed by the original under `./x js`: prefer that to values worked out by hand. Declare case tables as `let cases = [...]` without a length.
- **Tests and the environment.** Scratch files go in a directory beside the test executable (`std::env::current_exe()`), named with the process id, never `/tmp`. `std::env::set_var` is `unsafe` in this edition: code under test takes the value as a parameter and only a thin outer function reads the environment.
- **Checking.** `ZC_LANE=<lane> ./x mine` compiles tests too; `ZC_LANE=<lane> ./x clippy-mine -p <crate>` shows clippy findings in your files only. Both must be empty before a file is done.
- **Shell.** The shell is zsh: `$VAR` is not split into words. Do not build multi-argument commands from a variable.
