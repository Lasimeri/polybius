crates/zc-schema/src/json_schema.rs: done (zero diagnostics; 10 unit tests plus the golden tests; clippy not run, see below)
crates/zc-schema/src/typed.rs: done (4 unit tests)
crates/zc-schema/src/describe.rs: done (8 unit tests)
crates/zc-schema/tests/zod_golden.rs: done (77 tests: 46 real tool input schemas, 31 probes of the library, the tool path and zod 4; all match)
unverified: `./x clippy -p zc-schema` cannot build, because lints in crates/zc-regex/src/translate.rs and crates/zc-json/src/maybe.rs (other lanes) stop it before zc-schema; `./x mine` and `./x test` are clean.
unverified: byte identity of the serialised text (the goldens compare serde_json strings of parsed values, so key order is checked, JSON.stringify escaping is f03's zc_json::stringify).
not ported: zod-to-json-schema options errorMessages, applyRegexFlags, target openAi, and the map/set/bigint/promise/branded/nativeEnum parsers (the tree has none; ZCodium uses none).
deviation: `.passthrough()` is emitted as `{}` like `.catchall(unknown())` (f04 stores both the same way), see REQUESTS.md item 1.
