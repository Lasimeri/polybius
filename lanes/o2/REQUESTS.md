# Lane o2 requests

## 1. Files o2 imports that no wave-1 lane owns

These are `todo` in the ledger and in no `guard-manifest/lanes/*.files`. Until they exist zc-shared
cannot compile with o2's files (an unresolved import stops the crate before type checking). o2
codes against the names PORTING.md section 3 predicts; the exact items used are:

| file without an owner | items o2 uses |
|---|---|
| zcode_protocol_v4/workflow_runs_unlisted.rs | `WorkflowRunUnlistedDelta`, `add_to_unlisted_bucket`, `with_unlisted_buckets` (full port offered: `lanes/o2/harness/stub_workflow_runs_unlisted.rs`) |
| conversation_share_tool_presentation.rs | `ShareToolPresentationPayload`, `share_tool_presentation_payload_schema()` |
| command_types.rs | `CommandAgentSource` with variant `ZcodeAgent` (`"zcodeAgent"`) |
| workspace_purpose.rs | `WorkspacePurpose` |
| zcode_protocol/trace.rs | `ZCodeProtocolTrace`, `zcode_protocol_trace_schema()` |
| channel_mention.rs | `ChannelContentPart`, `channel_content_parts_schema()` |
| execution_output_preview.rs | `ExecutionOutputPreview`, `execution_output_preview_schema()` |
| zcode_protocol_v4/workflow_row_meta.rs | `BackgroundResultOriginMeta`, `WorkflowBlockedMeta`, `WorkflowLaunchMeta`, `WorkflowNotificationMeta`, `WorkflowSettingsAmendMeta` and their `*_schema()` |
| zcode_protocol_v4/shared_context_import.rs | `SharedContextImportState`, `shared_context_import_state_schema()` |
| zcode_protocol_v4/session_config.rs | `SessionConfigState`, `SessionModelTransition`, `session_config_state_schema()`, `session_model_transition_schema()` |
| mcp_apps/instance.rs | `McpAppInstance`, `mcp_app_instance_schema()` |
| zcode_protocol_v4/workflow_runs_entries.rs | none (workflow_runs_holes.rs keeps private copies of `nonEmptyString` / `boundedPhaseName`) |

Request: assign `workflow_runs_unlisted.rs` to lane o2 (or copy the offered port), so its interface
stays the one o2 uses:

```rust
pub struct WorkflowRunUnlistedDelta { pub actors: Option<i64>, pub actors_settled: Option<i64>,
    pub actors_failed: Option<i64>, pub settled: Option<i64> }            // Default, Copy
pub fn add_to_unlisted_bucket(buckets: Option<&[WorkflowRunUnlistedPhase]>, phase_name: Option<&str>,
    delta: &WorkflowRunUnlistedDelta, max_phases: usize) -> Option<Vec<WorkflowRunUnlistedPhase>>;
pub fn with_unlisted_buckets(run: WorkflowRunState, buckets: Option<Vec<WorkflowRunUnlistedPhase>>)
    -> WorkflowRunState;
```

## 2. Lane o1 items o2 imports from files not written yet (predicted names)

- `zcode_protocol_v4::workflow_artifacts::{WorkflowRunArtifactSummary, workflow_run_artifact_summary_schema}`
- `zcode_protocol_v4::core::{timestamp_schema, StreamablePath, streamable_path_schema}`
- `zcode_protocol_v4::attachment_ref::{AttachmentRef, attachment_ref_schema}`
- `zcode_protocol_v4::tool_display::{ToolCallDisplay, ToolOutput, ToolProgress, tool_call_display_schema, tool_output_schema, tool_progress_schema}`
- `zcode_protocol_v4::workspace_hook_review::{WorkspaceHookReviewRequestPayload, workspace_hook_review_request_payload_schema}` (o2's `PendingInteractionPayload` dispatches on its `kind`; the struct must write its own `kind`)
- `zcode_protocol_legacy_types::{ZCodeContextUsageBreakdownItem, ZCodeInteractionRequestOrigin, ZCodePermissionResponse, ZCodeSessionActiveTurnKind, ZCodeSessionContextCacheUsage}` and `zcode_{context_usage_breakdown, interaction_request_origin, permission_response, session_context_cache_usage}_schema()`
- `background_task_controls::ZCodeBackgroundTaskControlItem`, `highspeed::{HighspeedMessageMeta, highspeed_message_meta_schema}`
- `official_platform_policy`: not imported (`Partial<OfficialServiceSwitches>` is o2's `PartialOfficialServiceSwitches`)
- `model_provider_family::ProviderFamilyDomain`, `source_server::contracts::{ConnectionProfile, SourceServerRecord, SourceServerWorkspaceHistoryEntry}`, `source_server::release::RemoteRuntimeAssetSettings`

## 3. Harness file name

`lanes/o2/harness/lib.rs` (the first harness entry) trips a repository guard; it is superseded by
`lanes/o2/harness/o2_harness.rs` and can be deleted by the coordinator (lanes cannot delete files).
