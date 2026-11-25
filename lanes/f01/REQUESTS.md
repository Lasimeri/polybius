# Requests from lane f01 (zc-rt, second half)

## lib.rs re-exports (coordinator only: lib.rs is a guard file)

docs/PORTING.md section 5 tells every lane to write `zc_rt::Ctx` (the `ctx: &Ctx` parameter), but
`crates/zc-rt/src/lib.rs` does not re-export it. Requested lines, next to the existing `pub use`
lines:

```rust
pub use ctx::Ctx;
pub use latch::{Deferred, Latch, Resolver, deferred};
```

`par` and `registry` are called by module path in PORTING.md (`zc_rt::par::par_map`,
`zc_rt::registry::spawn`), so they need no re-export.

## Observation for lane f02 (not a request to the coordinator)

`poll::tests::closed_descriptor_is_invalid_and_negative_is_ignored` failed in 1 of 15 whole-crate
`./x test -p zc-rt` runs (the other 14 passed 75 of 75). The test closes a pipe and then polls the
stale descriptor number, so any test running in parallel in the same process that opens a pipe or
socket can be given the same number in between, and the poll then sees a valid descriptor. The four
f01 files open no descriptors, so they are not the cause. Suggested fix, unverified: poll a
descriptor number far above the process limit (for example 1_000_000_000), which is never open and
cannot be reused, instead of a number that was just closed.
