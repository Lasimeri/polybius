# Lane q1 requests

## Open clean-ups in former q2 files (now owned by q1; not blocking: the crate builds, clippy and
## tests are clean with the explicit re-exports in index.rs)

1. `validation.rs`: `ProcessResourceCliLane` is defined a second time there (the
   `crate::wire_string_enum!` at the `process_resource_cli_lane_schema` block). TypeScript has one
   type, exported by `processResourceSample.ts`; please `use crate::process_resource_sample::{
   PROCESS_RESOURCE_CLI_LANES, ProcessResourceCliLane};` and build the schema from it
   (`enum_(&PROCESS_RESOURCE_CLI_LANES.map(ProcessResourceCliLane::as_str))`). Until then
   `index.rs` resolves the glob clash with an explicit `pub use` of the
   `process_resource_sample` type.
2. `zcode_task_types_core.rs` (literal tags `ZCodeSeparatorDisplay`, `ZCodeGoalVerificationTimelineType`)
   and `zcode_protocol_legacy_types.rs` (enums of the same names) both export these Rust-only
   names through the crate-root globs. `index.rs` now re-exports the legacy-types ones
   explicitly; renaming one pair (for example the literal tags to `...Type`) would remove the
   clash at the source.

## To the coordinator

1. A safe free-space helper in zc-libs (for example
   `zc_libs::fsx::available_space(path: &Path) -> io::Result<u64>` over `libc::statvfs`,
   `f_bavail * f_frsize`). `sqlite_migrations/backup.rs` needs it for the `statfs` pre-check of
   `backup.ts` (skip a volume whose free space is below the size estimate); zc-shared may not
   use `unsafe`. Without it the port relies on `ENOSPC` while writing, which reaches the same
   fallback.
2. Optional: `rusqlite` as a dev-dependency of zc-shared, so the TS tests of
   `src/sqlite-migrations/contract.test.ts` (real SQLite) can run against a test implementation
   of `sqlite_migrations::contract::SqliteConnection` inside the crate.
