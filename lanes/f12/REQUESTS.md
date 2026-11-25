# Requests from lane f12 (manifest changes are the coordinator's)

## 1. crates/zc-option-map/Cargo.toml: drop `zc-schema` and `zc-regex`

The TypeScript package `model-option-map` uses neither zod nor a regular expression; the port
(tokenizer, parser, evaluator, compiler, merge patch) is self-contained. `zc-json` is used by one
test (it cross-checks `zc_json::merge::merge_patch`), `zc-rt` supplies `CancelReason`, `serde` and
`serde_json` are used. The two unused dependencies cost nothing at run time, but they made the
crate impossible to build while lane f04 was unfinished (cargo refuses to build a crate whose
dependency does not compile), and they put a layer-0 leaf behind the whole schema stack.

Wanted dependencies after the change: `zc-rt`, `zc-json`, `serde`, `serde_json`.
Not urgent now that zc-schema compiles.

## 2. crates/zc-shared-types/Cargo.toml: add `serde_json.workspace = true`

`JsonValue` of `shared-types/src/index.ts` is `serde_json::Value` in the port (docs/PORTING.md
section 4), and `zc-core` (`output.ts`) and `zc-cli` re-export it. Without the dependency the crate
cannot name the type, so `index.rs` leaves it out and says so in its header; that is the one open
item of the lane.

After the manifest change, add this line to `crates/zc-shared-types/src/index.rs` below the `use`
lines and delete the corresponding sentence of the header:

    pub use serde_json::Value as JsonValue;

With the dependency the crate tests can also round-trip `GlobalOptions` and `RuntimeInfo` through
JSON, which they cannot do now.

## 3. crates/zc-testkit/Cargo.toml: optional, a dev-dependency on `zc-term`

`Screen` is meant to read back what `zc-term` draws. zc-testkit cannot depend on zc-term in
normal dependencies (zc-term's tests will want to depend on zc-testkit), but a
`[dev-dependencies] zc-term` would let one test of zc-testkit feed `zc_term::diff` output into
`Screen` and compare `zc_term::width` with `pty_driver::char_width` over the whole code point
range. Alternatively that test lives in zc-term (as a dev-dependency on zc-testkit); then no
manifest change is needed here.
