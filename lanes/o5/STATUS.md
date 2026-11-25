# Lane o5 status (zc-contracts hub files)

Build state at the end of the session: zc-contracts cannot be compiled because zc-shared (lanes
o1-o3) still has errors (`./x mine` reports 54 errors, none in lane o5 files, but the crate is
never reached). No test of this lane has run. `rustfmt` parses and formats every file. Every
file below is therefore `unverified: crate does not build yet`, plus the extra reasons given.
Names predicted from other lanes and checked to exist now: `zc_schema::zod3::{parse, safe_parse,
parse_opt, SafeParse}`, `zc_shared::uuid::create_uuid`, `events::session_events::{SessionEvent
(fields), SessionEventType (variants), iso_date, iso_date_opt, js_number, js_number_opt}`,
`interfaces::session_port::{PortError, SessionEventStorePort, SessionEventStoreStats,
CollaborationMode, RiskLevel}`, `hooks::index::{HookPluginContext, HookEventMatchers, HookShell,
HooksRuntimeConfig(Patch), HookEventName}`, `tools::contract::*`, `tools::json_schema::
to_tool_json_schema`, `model::{index::*, model::*, invocation_context::ModelRequestDependencies}`,
`zc_shared::mcp_apps::contract::*`, `zc_shared::zcode_protocol::index::McpServerFailureKind`.

| file | state |
|---|---|
| time/local_date.rs | unverified: crate does not build yet |
| interfaces/runtime_input_presentation.rs | unverified: crate does not build yet |
| interfaces/model_catalog_port.rs | unverified: crate does not build yet |
| interfaces/shared.rs | unverified: crate does not build yet |
| network/public_egress_ip.rs | unverified: crate does not build yet; edge rows pinned from Node 26 (`lanes/o5/probe-ip.ts`) |
| model/image_media.rs | unverified: crate does not build yet; rows pinned from Node 26 and Bun |
| tools/workflow_settings.rs | unverified: crate does not build yet |
| tools/performance.rs | unverified: crate does not build yet |
| tools/saved_workflow.rs | unverified: crate does not build yet |
| errors/index.rs | unverified: crate does not build yet |
| path/index.rs | unverified: re-exports path/git_bash.rs, which no lane ports in wave 1 |
| interfaces/session_mailbox_port.rs | unverified: crate does not build yet |
| interfaces/input_history_port.rs | unverified: crate does not build yet |
| logging/logger.rs | unverified: crate does not build yet |
| compact/index.rs | unverified: crate does not build yet |
| tracing/tracer.rs | unverified: crate does not build yet |
| rewind/index.rs | unverified: crate does not build yet |
| workflow/index.rs | unverified: crate does not build yet; re-exports workflow/script.rs (no lane in wave 1) |
| interfaces/coordinator_response_port.rs | unverified: crate does not build yet |
| interfaces/provider_endpoint_routing_port.rs | unverified: crate does not build yet |
| interfaces/pdf_document_port.rs | unverified: crate does not build yet |
| interfaces/dynamic_workflow_snippet_port.rs | unverified: crate does not build yet |
| interfaces/workflow_submit_port.rs | unverified: crate does not build yet |
| interfaces/workflow_escalate_port.rs | unverified: crate does not build yet |
| interfaces/image_processor_port.rs | unverified: crate does not build yet |
| interfaces/http_client_port.rs | unverified: crate does not build yet |
| interfaces/context_source_port.rs | unverified: crate does not build yet |
| skills/index.rs | unverified: crate does not build yet |
| interfaces/tool_artifact_store_port.rs | unverified: crate does not build yet |
| interfaces/file_system_port.rs | unverified: crate does not build yet |
| interfaces/browser_control_port.rs | unverified: crate does not build yet |
| interfaces/topic_resource_port.rs | unverified: uses zc_shared::channel_mention::{ChannelReplyRequest, ChannelReplyResult} (not ported yet) |
| interfaces/execution_port.rs | unverified: uses zc_shared::background_bash_output::BackgroundBashOutputResult (not ported yet) |
| model/media_policy.rs | unverified: uses `supports_image/pdf/video: Option<bool>` of zc_shared::model_config::ModelInputFormatData (not ported yet) |
| tools/off_peak.rs | unverified: crate does not build yet (zai? file: schemas and types only, it has no other behaviour) |
| events/session_event_retention.rs | unverified: crate does not build yet |
| tools/agent.rs | unverified: crate does not build yet; input and output JSON Schemas pinned |
| tools/websearch.rs | unverified: crate does not build yet; input and output JSON Schemas pinned |
| tools/edit.rs | unverified: crate does not build yet; input and output JSON Schemas pinned |
| tools/automation.rs | unverified: crate does not build yet; 4 input + 4 output JSON Schemas pinned |
| commands/index.rs | unverified: crate does not build yet; edge rows pinned from Bun (`lanes/o5/probe-commands.ts`) |
| interfaces/mcp_port.rs | unverified: uses zc_shared::official_mcp_auth::OfficialMcpAuthPortFailureReason (not ported yet; assumed `Copy`) |
| interfaces/workflow_port.rs | unverified: WorkflowInput / WorkflowOutput held as JSON (tools/workflow.rs has no lane in wave 1) |
| interfaces/automation_port.rs | unverified: crate does not build yet |
| interfaces/off_peak_port.rs | unverified: crate does not build yet (zai? file: types only; the two type-guard predicates left out) |
| interfaces/subagent_port.rs | unverified: crate does not build yet |
| events/in_memory_session_event_store.rs | unverified: crate does not build yet |
| plugins/index.rs | unverified: crate does not build yet |
| tools/index.rs | unverified: 29 re-exported tool files have no lane in wave 1 (each line carries `allow(unused_imports)`); the explicit `DiffHunk`/`GitDiff` re-export from write.rs waits for write.rs; `ambiguous_glob_reexports` between ported files not checked |
| interfaces/dynamic_workflow_run_workspace_port.rs | unverified: the two `error` fields hold DynamicWorkflowRunError as JSON until dynamic_workflow_run_port.rs is ported |
| config/index.rs | unverified: crate does not build yet |
| events/event_reducer.rs | not ported: 587 lines whose handlers depend on ~25 payload types of events/session_events.rs (written only at the end of this session) and on events/event-reducer-helpers.ts, which no lane of wave 1 ports |
| interfaces/dynamic_workflow_run_port.rs | not ported: 1147 lines; imports and re-exports dynamic-workflow-run-{roster,retune,hole}.port.ts, which no lane of wave 1 ports; out of session budget |
