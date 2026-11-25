# Lane o4 status (zc-contracts central cycle)

All 21 files are ported (no todo!/unimplemented!/placeholders). None has been type-checked or
tested: zc-shared (lanes o1-o3, mid-file) does not compile, so cargo never reaches zc-contracts
(`ZC_LANE=o4 ./x mine -p zc-contracts`: "no diagnostics in lane o4's files", 57 errors all in
zc-shared). Verified so far: every file parses (`./x fmt-mine` clean); the TS values the Rust
tests pin were checked against the original with `./x js lanes/o4/probe.ts` (all matched, one
key-order fix applied to `ModelUsageSummary`). Clippy not run (same reason).

| file | state |
|---|---|
| events/session_events.rs | unverified: crate not checkable (zc-shared); needs zc_shared::mcp_apps::instance (no lane) |
| events/stream_recovery_events.rs | unverified: crate not checkable |
| hooks/index.rs | unverified: crate not checkable; re-exports hooks/workspace_hook_trust*.rs (no lane) |
| interfaces/permission_port.rs | unverified: crate not checkable |
| interfaces/session_port.rs | unverified: crate not checkable; needs zc_shared::channel_mention (no lane) |
| interfaces/session_store_port.rs | unverified: crate not checkable |
| model/index.rs | unverified: crate not checkable; re-exports model/content_protection.rs (no lane) |
| model/invocation_context.rs | unverified: needs zc_shared verification_policy (no lane), zcode_protocol (o3) |
| model/model.rs | unverified: needs zc_shared::model_config (no lane), model_selection (o1) |
| telemetry/agent_execution.rs | unverified: crate not checkable |
| telemetry/index.rs | unverified: crate not checkable |
| tools/contract.rs | unverified: crate not checkable |
| tools/create_workflow.rs | unverified: crate not checkable |
| tools/get_workflow_run.rs | unverified: needs tools/get_workflow_run_roster.rs (no lane; names predicted, REQUESTS.md) |
| tools/json_schema.rs | unverified: crate not checkable |
| tools/list_workflow_runs.rs | unverified: crate not checkable |
| tools/target.rs | unverified: crate not checkable |
| tools/todo.rs | unverified: crate not checkable |
| tools/tool_result_metadata.rs | unverified: crate not checkable |
| tools/tool_search.rs | unverified: crate not checkable |
| tools/workflow_observation_display.rs | unverified: needs get_workflow_run_roster.rs (no lane) |

Tests left for integration lanes: none of the package's runtime tests target these files' pure
logic beyond what is ported in the `#[cfg(test)]` modules.
