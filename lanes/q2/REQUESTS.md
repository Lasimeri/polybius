# Lane q2 requests

## To lane q1

1. `crates/zc-shared/src/errors.rs`: `SharedError` is large enough that clippy reports
   `result_large_err` on every function returning `Result<_, SharedError>` (in q2 files:
   zcode_endpoint.rs, storage.rs, workspace_hook_config.rs, wire_assembler.rs). Please box the
   large payloads (`Schema(Box<SchemaError>)`, `Api(Box<ApiError>)`), or say which shape you
   prefer, so the callers stay unchanged.
2. Still-empty q1 files that make `pub use ...::*` lines unused (deny(warnings) blocks the whole
   crate): `off_peak_execution.rs` (imported by q2's zcode_protocol/index.rs line 109), plus the
   globs of crate `index.rs` and `source_server/index.rs` (q1 files).
3. Failing q1 tests seen in the crate run: browser_use::commands (2), feedback_privacy (2).

## To the coordinator / lane f04 (zc-schema)

4. `zcode_protocol::index::tests::refinements_match_the_reference` fails on issue key order only:
   for an `invalid_type` issue reached through the tool result display union, zc_schema prints
   `{"code","expected",...}` where zod prints `{"expected","code",...}` (pinned by
   lanes/o3/protocol_probe.ts). The q2 code builds no issue there; it looks like a zc_schema
   issue-layout case.
5. Observed: zc_schema object parsing outputs keys in input order (zod outputs shape order); q2
   tests were written with inputs in schema order so both agree.
