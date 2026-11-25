# Lane o4 requests

1. **zc-rt: a public UUID v4 function** (or zc-libs as a dependency of zc-contracts). TS
   `crypto.randomUUID()` is used by `createSessionEvent` and `resolveModelApiCallObservation`;
   `events/session_events.rs::random_uuid` currently takes it from `zc_rt::Ctx::new(..).trace_id`,
   the only public UUID generator among zc-contracts' dependencies.

2. **Unported files my files depend on (no lane in wave 1):**
   - `tools/get_workflow_run_roster.rs` (get_workflow_run.rs, workflow_observation_display.rs use):
     `GET_WORKFLOW_RUN_ROSTER_LIMITS` as a `pub const` struct with `usize` fields `max_phases`,
     `max_phase_name_length`, `max_subagents`, `max_actor_name_length`,
     `max_instructions_head_length` (+ the other two); `get_workflow_run_phase_schema`,
     `get_workflow_run_subagent_schema`, `get_workflow_run_subagent_last_tool_schema`,
     `get_workflow_run_health_schema`; types `GetWorkflowRunPhase`, `GetWorkflowRunSubagent`,
     `GetWorkflowRunSubagentLastTool`, `GetWorkflowRunHealth` (Debug, Clone, PartialEq, serde).
   - `model/content_protection.rs`, `hooks/workspace_hook_trust.rs`,
     `hooks/workspace_hook_trust_store.rs` (glob re-exported by my index files).
   - zc-shared: `channel_mention` (`ChannelContentPart`), `model_config` (`ModelInputFormatData`,
     `ModelOutputFormatData`, `EnumOptionSpecData`, `LimitOptionSpecData`, `ModelOptionSpecsData`,
     `ModelPropertiesData`), `request_security_edition::verification_policy`
     (`RequestVerificationReason`), `mcp_apps::instance` (`McpAppInstance`).

3. **Lane o1, `zc_shared::model_selection::ModelSelection`:** please no
   `#[serde(deny_unknown_fields)]` on the struct; `TimelineModelSelection` flattens it next to
   `label` (strictness is the schema's job).
