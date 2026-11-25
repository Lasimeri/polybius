# Lane f01 status (zc-rt, second half)

Checked 2026-11-24 with `ZC_LANE=f01 ./x mine -p zc-rt` (0 diagnostics in f01 files, whole build 0 errors 0 warnings) and `ZC_LANE=f01 timeout 300 ./x test -p zc-rt <module>::`.

- crates/zc-rt/src/latch.rs: done (Latch, Deferred, Resolver, deferred; 14 tests pass; 589 lines)
- crates/zc-rt/src/par.rs: done (par_map, par_try_map; 13 tests pass; 314 lines)
- crates/zc-rt/src/registry.rs: done (spawn, shutdown, live, Handle, plus Registry type; 11 tests pass; 534 lines)
- crates/zc-rt/src/ctx.rs: done (Ctx; 11 tests pass; 367 lines)

Measured: the four modules together, 49 tests, 40 of 40 repeated runs passed. Whole crate (all lanes, 75 tests) 14 of 15 runs passed; the one failure was f02's `poll::tests::closed_descriptor_is_invalid_and_negative_is_ignored` (fd-number reuse race, see REQUESTS.md). One earlier flake in an f01 test (`finished_threads_are_reaped_by_the_next_spawn`, wrong timing premise) was fixed in the test.

Deviations from docs/FOUNDATIONS.md f01 (all additive or a choice the contract left open):
- `Resolver::resolve(&self, T)` takes `&self` and `Resolver` is `Clone`; first resolve wins, `try_resolve` returns the value when late. `Err(Closed)` arrives when the last clone is dropped.
- `par_try_map` returns the error of the lowest input index among the items that ran; `limit` 0 is treated as 1; the calling thread is one of the workers.
- `registry` adds a public `Registry` type (the module functions use `Registry::global()`), `try_spawn`, `Handle::{name, is_finished}`.
- Additions: `Latch::{try_set, wait_timeout}`, `Deferred::{wait_timeout, is_resolved}`, `Resolver::try_resolve`, `Ctx::{with_trace_id, with_session_id, with_deadline, check, sleep}`.
- `Ctx::trace_id` is a UUID v4 (the TS `createTraceId()` is `crypto.randomUUID()`), from libc `getrandom` (one `unsafe` call with a SAFETY comment) with a time-and-counter fallback when that call fails.

Unverified: nothing runs on non-Linux targets; `shutdown` and `Handle::join` have no cancel token (documented, same contract as `std::thread::JoinHandle::join`).
Not ported from TypeScript: none (no TS file; lane has no ported files).
