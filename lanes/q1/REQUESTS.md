# Lane q1 requests

## To lane q2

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

(none yet)
