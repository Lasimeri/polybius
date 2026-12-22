# Lane t17 STATUS (run 1, 2026-12-21)

Method note: files were written whole and compiled directly (no `#[cfg(any())] mod unverified`
wrapper stage); every file compiled with 0 diagnostics after at most four fixes.

## Files (28 in guard-manifest/lanes/t17.files)
- model_config.rs: done
- runtime_platform_headers.rs: done (platform facts are an input; `RuntimePlatformFacts::current`)
- model_factory.rs: done (its gate opened after lane t15 landed runner.rs in 5df6cc0)
- app/provider_registry_selection.rs: done (2 tests)
- app/provider_registry_model_runtime.rs: done (gates opened; `ApiProviderModelAdapter` is
  implemented for `AiSdkModelAdapter`)
- app/cli_default_selection.rs: done
- app/runtime_config.rs: done (test pinned by runtime_config_probe.ts, 3 inputs)
- app/prompt_input.rs: done (2 tests)
- app/input_facade.rs: done (test pinned by input_facade_probe.ts: submit, send while a turn
  runs, steer, cancel)
- app/types.rs: partial: the types of the files above written whole (ZCodeAppOptions subset,
  SubmitPromptOptions, PromptBoundaryOptions, PrepareUserExecutionBoundary, SteerTurnOptions,
  SendInputOptions, UserPromptInput, PromptInput, SendInputResult, ResumeOptions); the header
  lists the original line ranges not written (ZCodeApp interface 321 to 828 and others)
- app/create_app.rs: partial: runtime construction only (`CreateAgentRuntimeInput`,
  `assemble_agent_runtime_deps`, `create_agent_runtime`); header lists lines not ported
  (1 to 559, 571 to 739, 794 to 1300). Test: config, registry, model adapter, model factory
  (refuses before start, creates personal:a/m1 after) and `AgentRuntime::new` succeed together.
- app/paths.rs: done (needed by runtime_config)
- app/embedded_search_backend.rs: done (needed by runtime_config)
- mcp_config.rs: partial: omit/inject/trusted CUA names written; `listMcpServerStatuses` and its
  two status helpers (lines 64 to 93, 199 to 218) not written
- not written (skeletons, not this run): plugins.rs, session_transcript.rs,
  app/node_repl_browser_broker.rs, app/bundled_plugins.rs, app/official_plugin_definitions.rs,
  app/official_plugin_cache_fs.rs, app/official_plugin_runtime.rs, app/official_plugin_seed_lock.rs,
  app/workspace_hook_review_controller.rs, _types.rs, _request.rs, _telemetry.rs, _supervisor.rs,
  _revoke.rs

## WAITS ON gates
- None left (`cfg(any())`): the runner.rs gates were opened in this run. The dep fields below
  that stay `None` carry WAITS ON comments naming skeleton files.

## Runtime dep fields (create_app.rs)
Filled from inputs/options: app_version, event_store (options or InMemorySessionEventStore),
session_store, session_mailbox_port (input, None today), model_factory, resolve_effective_model_selection,
model_io_dir, provider_runtime_headers_port, permission_service, permission_broker,
workspace_hook_admission/snapshot, execution_port, browser_control_port, file_system_port,
http_client_port, image_processor_port, pdf_document_port, skill_port (options or NodeSkillAdapter
when skills are enabled), mcp_port, artifact_store, automation_port, context_source_port
(options only), event_sink, logger, trace_context, is_remote_workspace.
None: model_request_admission (WAITS ON app/workflow_concurrency_governor.rs), workflow_port
(app/script_workflow_runtime.rs), dynamic_workflow_run_port (app/dynamic_workflow_run_service.rs),
dynamic_workflow_snippet_port (app/dynamic_workflow_snippet_service.rs), model_catalog_port
(app/model_catalog_port.rs), off_peak_port and on_off_peak_lifecycle_event (section 7),
context_source_port fallback (no production createNodeContextSourceAdapter), topic_resource_port
(the original passes none here); the runtime builds tool registry/executor/scheduler, hook
runner, task registry and subagent port itself.
Missing adapters (no production implementation): session mailbox, image processor, PDF document,
context source, logger factory, model catalog.

## Section 7 places
- app/provider_registry_model_runtime.rs: requestAuth forwarding for zhipu-account
  off-peak/highspeed providers not ported (no request auth source is forwarded).
- app/types.rs: onOffPeakLifecycleEvent, offPeakPort, telemetryOwner, onToolExecResource left out.
- app/create_app.rs: off_peak_port, on_off_peak_lifecycle_event None.

## Deviations
- mcp_config.rs: object identity `configuredServers[name] === config` is value equality.
- runtime_config.rs: plugin hooks walked in HookEventMatchers order; modelAnomalyGuard key order
  is the zc-contracts struct order (REQUESTS 2); McpServerConfig converted through JSON (REQUESTS 3).
- input_facade.rs: admission options do not carry onEvent (the original spreads it in; the
  runtime ignores it); the completion of a started turn with a subscription is forwarded through
  a registered thread that unsubscribes when the turn completes (not covered by a test yet).
- prompt_input.rs: SHA-256 copied from zc-core (REQUESTS 1).
- cli_default_selection.rs: Date.now() is a clock given to `new`.

## Probes (lanes/t17, run with HOME=lanes/t17/scratch/home)
- runtime_config_probe.ts: 3 lines pinned in runtime_config.rs tests.
- input_facade_probe.ts: 4 lines pinned in input_facade.rs tests.
