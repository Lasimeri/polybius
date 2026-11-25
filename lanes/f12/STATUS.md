lane f12 (small ported crates and the test kit), state at the end of the lane

All commands run on this machine (Linux 7.3.1, rustc 1.99.1) from the repository root. `ZC_LANE=f12 ./x mine -p <crate>` shows no diagnostics in the lane files and 0 errors, 0 warnings in the whole build; `ZC_LANE=f12 ./x clippy --no-deps -p zc-option-map -p zc-shared-types -p zc-cua -p zc-testkit --all-targets` is clean; `ZC_LANE=f12 ./x fmt-mine` was run last. Test commands (`timeout 300 ./x test -p <crate>`), results:

- zc-option-map: 73 passed, 0 failed
- zc-shared-types: 7 passed, 0 failed
- zc-cua: 7 passed, 0 failed
- zc-testkit: 70 passed, 0 failed (five consecutive runs, 0.07 s each)

Part A: ports (lines after rustfmt; tests = unit tests in the file)

crates/zc-option-map/src/types.rs (485 lines, 8 tests): done
crates/zc-option-map/src/tokenizer.rs (580 lines, 10 tests): done
crates/zc-option-map/src/parser.rs (955 lines, 12 tests): done
crates/zc-option-map/src/evaluator.rs (789 lines, 11 tests): done
crates/zc-option-map/src/compiler.rs (448 lines, 15 tests): done
crates/zc-option-map/src/merge_patch.rs (365 lines, 9 tests): done (one test cross-checks `zc_json::merge::merge_patch`)
crates/zc-option-map/src/option_maps.rs (277 lines, 8 tests): done
crates/zc-option-map/src/index.rs (11 lines, no tests): done
crates/zc-shared-types/src/index.rs (442 lines, 7 tests): done except `JsonValue`, which is not ported: the manifest of the crate has no `serde_json` (request 2 in REQUESTS.md; the one line to add afterwards is written there). Serialization of `GlobalOptions` and `RuntimeInfo` is not tested for the same reason (the tests check the serde attributes of the enums through serde's own value deserializers).
crates/zc-cua/src/frame_contract.rs (167 lines, 4 tests): done (a placeholder in the original too: every predicate false, every finder `None`)
crates/zc-cua/src/request_access_contract.rs (167 lines, 3 tests): done (the schema rejects every input, as in the original)

How the option-map port was verified against the original: the TypeScript was run under bun (`./x js lanes/f12/probe-cel.ts`, `probe-keys.ts`, `probe-extra.ts`: about 350 expression cases and 20 merge and map cases) and its outputs, error messages and offsets are pinned in the Rust tests. All 16 test definitions (with their `it.each` rows) of `packages/model-option-map/test/json-merge-patch.test.ts` and `restricted-cel.test.ts` are ported (the `Object.isFrozen` assertion has no Rust counterpart). `packages/zcode-cua/test/availability.test.ts` tests `index.js`, which is not in the ledger for this lane.

Part B: test kit

crates/zc-testkit/src/pty_driver.rs (2813 lines, 52 tests): done. `Screen` (terminal model) is tested with byte fixtures (cursor addressing, SGR in `;` and `:` forms, erase, edit, scroll regions, alternate screen, modes, OSC, wide and combining characters, UTF-8 in any chunking, replies to terminal queries, resize, golden rendering, a full-screen frame); `PtyDriver` is tested against real `/bin/sh`, `cat`, `stty`, `head` and `od` on a pseudo-terminal (drawing, typing, alternate screen round trip, resize reaching the child, DSR answered, timeout, eof, cancel, settle, kill).
crates/zc-testkit/src/golden.rs (720 lines, 18 tests): done. `assert_golden` compares with `tests/golden/<name>.txt`, `ZC_UPDATE_GOLDEN=1` writes; the diff renderer and every failure path are tested; one test pins a rendered `Screen` as a golden file.

Verified: everything above ran on the target machine. Not verified:
- `Screen` reading back real zc-term output: zc-testkit does not depend on zc-term (manifest), so no test feeds `zc_term::diff` output into `Screen`. A test in a crate that depends on both can do it.
- `char_width` (the width table in pty_driver.rs) is an approximation and was not compared with the `unicode-width` based table of zc-term over the whole range; a mismatch would show as a misaligned golden file.
- macOS: nothing here was run there (`Pty` itself is Unix-only and macOS-unverified, see lane f02).
- Character sets (`ESC ( 0` line drawing), reflow on resize and sixel are not modelled (module documentation says so).

Deviations from docs/FOUNDATIONS.md section f12 (none removes anything it lists): `PtyDriver::wait_for` returns `Result<(), DriverError>` (a timeout carries the screen at that moment) instead of a bare bool; `PtyDriver::spawn` returns `RtResult`; `Screen` also answers terminal queries and `PtyDriver` types the answers back. Added items: `PtyDriver::{spawn_spec, send_str, pump, settle, wait_for_text, wait_for_with, wait_exit, resize, kill, transcript}`, `Screen::{render_styled, render_full, find, contains, scrollback, take_replies, modes}`, `char_width`, `diff_lines`, `render_diff`, `check_golden`.

Deviations of zc-option-map from the TypeScript (all in the file headers): strings are scanned as UTF-16 units so that offsets and messages are identical; JavaScript key order is reproduced for integer-like keys; the parser has two limits (1024 tokens, nesting 128) where JavaScript would throw a catchable stack overflow; a lone surrogate produced by a `\uD83D` escape becomes U+FFFD; `ModelOptionValues.reasoning_level` is an `Option` because the TypeScript checks it against `undefined`.

Leftovers in lanes/f12 that a lane cannot delete: `harness/option_map_lib.rs` (obsolete rustc harness, now only a comment).
