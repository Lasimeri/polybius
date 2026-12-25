# WHICH "NOT PORTED" SENTENCES ARE STILL TRUE (lane t25, runs 9 and 10, partial: wound down)

Of 248 rows: 170 have a verdict by a read; 45 by the tool with the names the sentence itself calls missing (lanes/t25/truth-subjects.tsv);
33 rest on the RAW rule and are NOT to be acted on; 0 have no verdict (not reached).
The two lists below hold ONLY rows whose verdict rests on a read or on the subject rule.

Written by lanes/t25/truth-page.awk from lanes/t25/OPEN-TRUTH.tsv (lanes/t25/truth.c), state of crates/ at HEAD 12d1c39 plus the working tree.
A module path with two colons is written with a slash in its place. A header sentence is quoted as the register holds it, cut at 400 characters.

## Sums by verdict and source

| verdict | read | subject | raw | open | all |
|---|---|---|---|---|---|
| STILL_TRUE | 84 | 32 | 32 | 0 | 148 |
| STALE | 40 | 0 | 0 | 0 | 40 |
| PARTLY | 33 | 0 | 0 | 0 | 33 |
| NO_CLAIM | 11 | 13 | 0 | 0 | 24 |
| UNSETTLED | 2 | 0 | 0 | 0 | 2 |
| GONE | 0 | 0 | 1 | 0 | 1 |
| OPEN | 0 | 0 | 0 | 0 | 0 |

PARTLY: one part of the sentence is still true and one is stale; such a row stands in both lists.
NO_CLAIM: the sentence names no unported item (the register's rule took it wrongly, or it is a pointer or a recorded difference).

## Sums by crate and verdict (all sources, raw included)

| crate | STILL_TRUE | STALE | PARTLY | NO_CLAIM | UNSETTLED | GONE | OPEN |
|---|---|---|---|---|---|---|---|
| zc-adapters | 45 | 1 | 1 | 3 | 0 | 0 | 0 |
| zc-bootstrap | 12 | 1 | 4 | 0 | 0 | 1 | 0 |
| zc-cli | 4 | 0 | 0 | 1 | 1 | 0 | 0 |
| zc-contracts | 2 | 3 | 0 | 1 | 0 | 0 | 0 |
| zc-core | 75 | 35 | 27 | 16 | 1 | 0 | 0 |
| zc-cua | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| zc-dwf | 2 | 0 | 0 | 0 | 0 | 0 | 0 |
| zc-shared | 5 | 0 | 1 | 2 | 0 | 0 | 0 |
| zc-tui | 3 | 0 | 0 | 0 | 0 | 0 | 0 |

## STILL NOT PORTED, by crate (read or subject rule only)

### zc-adapters

- `crates/zc-adapters/src/browser/index.rs:5` [R31, STILL_TRUE, subject, list t18]: WHAT IS MISSING: the default of the option `loadPlaywright`, `loadPlaywrightChromium` of `executable.rs`, which is not ported yet; here the load is always handed in.
  - fact: rule nowhere, names: loadPlaywrightChromium=d0/u0,own:d0/u0
- `crates/zc-adapters/src/exec/bash_file_output.rs:14` [R91, STILL_TRUE, read, list none]: NOT PORTED: `diagnoseLostBashOutput` (it needs `statfs`, a libc call that the unsafe-code rule keeps out of this crate); it reports nothing.
  - fact: crates/zc-adapters/src/exec/bash_file_output.rs:321. diagnose_lost_bash_output is a stub that always returns None
- `crates/zc-adapters/src/exec/bash_resource_telemetry.rs:5` [R93, STILL_TRUE, read, list none]: NOT PORTED, by design: the port has no telemetry (docs/PORTING.md section 7), and the adapter option that would receive the samples (`onToolExecResource`) is not part of `NodeExecutionAdapterOptions`.
  - fact: resource telemetry: the adapter options hold no such member (execution_adapter_types header)
- `crates/zc-adapters/src/exec/execution_adapter_types.rs:8` [R100, STILL_TRUE, read, list none]: `onToolExecResource` (resource telemetry) is not ported (docs/PORTING.md section 7).
  - fact: the header of the adapter types still lists onToolExecResource as not ported
- `crates/zc-adapters/src/fs/index.rs:20` [R143, STILL_TRUE, read, list t23]: The storage fault injection hook of the TypeScript is a test seam of the storage lane and is not carried.
  - fact: crates/zc-adapters/src/fs/index.rs:20. no fault hook in the file outside the header (grep)
- `crates/zc-adapters/src/mcp/index.rs:26` [R164, STILL_TRUE, read, list t23]: Differences: phase 2 runs only when [`McpRemoteOptions`] has `open_authorization_url` or `on_authorization_required` (without either nobody could show the URL; the server is `failed` with the authentication error and `oauth_authorization_failed`); the connect blocks the caller's thread for the transaction (300 s at most, or until the cancel token fires): the caller wait budget `oauthAuthorizationT
  - fact: crates/zc-adapters/src/mcp/index.rs:31. no authorization timeout budget and no tool-call recovery in the mcp directory (grep)
- `crates/zc-adapters/src/mcp/index.rs:36` [R165, PARTLY, read, list t23]: Official MCP auth, elicitation, resources and their subscriptions, MCP Apps connections, telemetry and logging are not ported.
  - fact: crates/zc-adapters/src/mcp/telemetry.rs:39. mcp/telemetry.rs is written (693 lines) and index.rs does not use it; no resource calls in the mcp directory; official_auth.rs is a 3-line skeleton; elicitation and logging not seen
- `crates/zc-adapters/src/mcp/index.rs:1079` [B2, STILL_TRUE, read, list t23]: /// The official authentication branch is not ported (decision of the project).
  - fact: crates/zc-adapters/src/mcp/official_auth.rs:1. official_auth.rs is a skeleton: account service, banned
- `crates/zc-adapters/src/mcp/process_tree.rs:20` [R219, STILL_TRUE, subject, list none]: The options of the TypeScript (injected `kill`, `execFile`, `sleep`, `now`, `platform`) are not ported; the tests use real processes.
  - fact: not in this file; defined at crates/zc-adapters/src/device/process_probe.rs:62 (execFile)
- `crates/zc-adapters/src/model/endpoint_routing_edition/index.rs:6` [R239, STILL_TRUE, read, list none]: That file is a vendor account feature (docs/PORTING.md section 7) and is not ported, so the port here never reroutes: every decision is `{ routed: false, url }`, the same decision the static port gives for every other URL.
  - fact: the port returns routed false and the request url
- `crates/zc-adapters/src/model/model_execution.rs:24` [R261, STILL_TRUE, read, list none]: Account features (docs/PORTING.md section 7) are not ported: for a `zhipu-account` access `applyModelRequestAuth` does not strip the static authentication headers and no `apiKeyId` reaches the endpoint routing fetch; the request goes on with the configured headers and key, overlaid by the request auth when one is given.
  - fact: apply_model_request_auth sets key and headers only, strips nothing
- `crates/zc-adapters/src/model/model_execution.rs:523` [B8, STILL_TRUE, read, list none]: // apiKeyId belongs to the zhipu-account access only (not ported, docs/PORTING.md section 7): no id reaches the routing fetch.
  - fact: create_model passes no apiKeyId to the routing fetch; account feature
- `crates/zc-adapters/src/model/model_execution.rs:777` [B9, STILL_TRUE, read, list none]: // stripping of static authentication headers is an account feature (not ported): the static headers stay.
  - fact: apply_model_request_auth keeps the static headers
- `crates/zc-adapters/src/model/runner_debug.rs:6` [R277, STILL_TRUE, read, list t23]: The original falls back to `~/.zcodium/cli/debug` or `~/.zcodium/cli/rollout` when none is given; that fallback is not ported (no file under the home directory is written by the adapter): without a directory nothing is written.
  - fact: header lines 6 to 9 and no rollout name in any code line
- `crates/zc-adapters/src/model/runner_generate.rs:13` [R290, STILL_TRUE, subject, list none]: Account features (docs/PORTING.md section 7) are not ported: `AccountRequestRetry` never claims a failure (no project-token refresh, no extra attempts), there is no off-peak decision (`resolveOffPeakFailureDecision`), `RuntimeHeadersRefreshError` never arises, and the `ModelRequestAuthMissing` pass-through has no source (only the account request auth raises it).
  - fact: rule nowhere, names: resolveOffPeakFailureDecision=d0/u0,own:d0/u0
- `crates/zc-adapters/src/model/runner_generate.rs:267` [B13, STILL_TRUE, read, list none]: // The account request retry is not ported: it never adds attempts.
  - fact: auth_extra_attempts is 0
- `crates/zc-adapters/src/model/runner_generate.rs:696` [B14, STILL_TRUE, read, list none]: // account request auth, which is not ported; no such value reaches here.
  - fact: no account request auth in attempt_catch
- `crates/zc-adapters/src/model/runner_generate.rs:700` [B15, STILL_TRUE, read, list none]: // features, which are not ported: the classification stands as it is.
  - fact: classify_model_failure with no account branch
- `crates/zc-adapters/src/model/runner_generate.rs:732` [B16, STILL_TRUE, read, list none]: // The account request retry is not ported: it never claims a failure.
  - fact: can_retry has no account retry
- `crates/zc-adapters/src/model/runner_options.rs:8` [R298, STILL_TRUE, read, list none]: `shouldIncludeStreamResponseBody` reads the account access mode `start-plan`, an account feature (docs/PORTING.md section 7, `accountAccess` is not ported): it is always false, so the response body is included only when model IO is recorded.
  - fact: should_include_stream_response_body returns false
- `crates/zc-adapters/src/model/runner_options.rs:37` [B17, STILL_TRUE, read, list none]: /// (not ported), so it never holds.
  - fact: should_include_stream_response_body returns false
- `crates/zc-adapters/src/model/runner.rs:9` [R270, STILL_TRUE, subject, list t23]: The account request auth refresh (`refreshRuntimeHeadersBeforeAttempt`, the off-peak and highspeed request auth, `assertSameBoundModel`, `hasRequestAuth`) is not ported (docs/PORTING.md section 7): every attempt uses the configured headers and key.
  - fact: not in this file; defined at crates/zc-contracts/src/model/invocation_context.rs:65 (refreshRuntimeHeadersBeforeAttempt)
- `crates/zc-adapters/src/model/runner.rs:115` [B10, STILL_TRUE, read, list t23]: /// `requestDependencies` (only the account request auth reads it; not ported).
  - fact: request_dependencies is a field only
- `crates/zc-adapters/src/model/runner.rs:255` [B11, STILL_TRUE, read, list t23]: // An account access is not carried: the account features are not ported.
  - fact: the resolved model is built with no account access
- `crates/zc-adapters/src/model/runner_runtime_headers.rs:4` [R308, STILL_TRUE, subject, list none]: The per-attempt refresh of runtime headers (`refreshRuntimeHeadersBeforeAttempt`) serves only account models (docs/PORTING.md section 7) and is not ported: every attempt uses the bound model, so `waitForHeaders` and the refresh branch of `resolveModelForAttempt` have no Rust form.
  - fact: rule nowhere, names: waitForHeaders=d0/u0,own:d0/u0
- `crates/zc-adapters/src/model/runner_runtime.rs:9` [R307, STILL_TRUE, read, list none]: Account features (docs/PORTING.md section 7) are not ported: `accountAccess` of `ResolvedAiSdkModel` and `refreshRuntimeHeadersBeforeAttempt` of the request do not exist; every attempt uses the bound model with the configured headers and key.
  - fact: ResolvedAiSdkModel holds resolved and properties only
- `crates/zc-adapters/src/model/runner_stream.rs:15` [R318, STILL_TRUE, read, list none]: Account features (docs/PORTING.md section 7) are not ported: `AccountRequestRetry` never claims a failure (no project-token refresh, no extra attempts), there is no off-peak queue decision, and `RuntimeHeadersRefreshError` never arises; every attempt uses the configured headers and key.
  - fact: the stream runner has no account retry (lines 482, 1249, 1556)
- `crates/zc-adapters/src/model/runner_stream.rs:482` [B18, STILL_TRUE, read, list none]: // The account request retry is not ported: it never adds attempts.
  - fact: auth_extra_attempts is 0
- `crates/zc-adapters/src/model/runner_stream.rs:1208` [B19, STILL_TRUE, read, list none]: // account request auth refresh, which is not ported; no such value reaches here.
  - fact: no account auth refresh in the stream catch
- `crates/zc-adapters/src/model/runner_stream.rs:1218` [B20, STILL_TRUE, read, list none]: // features, which are not ported: the classification stands as it is.
  - fact: classify_model_failure with no account branch
- `crates/zc-adapters/src/model/runner_stream.rs:1249` [B21, STILL_TRUE, read, list none]: // The account request retry is not ported: it never claims a failure.
  - fact: can_retry set by history repair only
- `crates/zc-adapters/src/model/runner_stream.rs:1556` [B22, STILL_TRUE, read, list none]: // The account project-token recovery is not ported: it never claims an error.
  - fact: only the rejection check and history repair follow
- `crates/zc-adapters/src/model/runner_stream.rs:1572` [B23, STILL_TRUE, read, list none]: // The off-peak decision belongs to the account features, which are not ported.
  - fact: classify_model_failure with no off-peak branch
- `crates/zc-adapters/src/model/tool_transform.rs:12` [R331, STILL_TRUE, subject, list none]: `experimental_context` is not carried by `zc_aisdk/tools/ToolExecutionOptions`; the TypeScript passes `undefined` there whenever the caller sets no context (ZCodium sets none), so the metadata key is absent in both.
  - fact: rule nowhere, names: experimental_context=d0/u0,own:d0/u0

### zc-bootstrap

- `crates/zc-bootstrap/src/app/create_app.rs:38` [R417, PARTLY, read, list t23]: Not ported yet (original line ranges of `createZCodeApp`): 359 to 559 (ports, the model adapter), 571 to 739 (the workflow bridges), 794 to 1289 (startup completion and the app object), 1291 (the disposal of the model runtime).
  - fact: crates/zc-bootstrap/src/app/create_app.rs:736. lines 359 to 447 of createZCodeApp stand as ZCodeAppPorts; the workflow bridges are still not wired (:1106-1119 set None); the other ranges were not judged
- `crates/zc-bootstrap/src/app/create_app.rs:954` [B24, STILL_TRUE, subject, list t23]: /// 1. `providerModelRuntime?.dispose()` (line 1291): NOT PORTED, it comes with lines 541 to 570.
  - fact: rule nowhere, names: providerModelRuntime=d0/u0,own:d0/u0
- `crates/zc-bootstrap/src/app/create_app.rs:1115` [B31, PARTLY, read, list t23]: // WAITS ON: crates/zc-bootstrap/src/app/model_catalog_port.rs (createModelCatalogPort); without it model names in workflow runs are not resolved.
  - fact: crates/zc-bootstrap/src/app/create_app.rs:1131. app/model_catalog_port.rs is written, so the wait on the file is over; model_catalog_port is still None, so names are still not resolved
- `crates/zc-bootstrap/src/app/create_app.rs:1118` [B27, STILL_TRUE, read, list t23]: // docs/PORTING.md section 7: the off-peak lifecycle callback is not ported.
  - fact: crates/zc-bootstrap/src/app/create_app.rs:1110. on_off_peak_lifecycle_event is None
- `crates/zc-bootstrap/src/app/create_app.rs:1118` [B32, STILL_TRUE, read, list t23]: // docs/PORTING.md section 7: the off-peak port is an account feature, not ported.
  - fact: crates/zc-bootstrap/src/app/create_app.rs:1112. off_peak_port is None (seen in the same slice as B27)
- `crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:7` [R448, PARTLY, read, list t23]: The standalone account (Z.ai / Zhipu / BigModel login: `createSharedZCodeCredentialStore`, `AccountProviderService`, `readStandaloneAccountProviderConfigSnapshot`, `createStandaloneProviderRuntimeHeadersPort`, the credential subscription and the built-in recovery check) is not ported: the account source is always the mutable source the registry initializes fail-closed (the original's path without 
  - fact: crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:22. this file wires no account source (imports, lines 20-43); AccountProviderService (zc-provider account_provider_service.rs:122) and create_shared_zcode_credential_store (zc-adapters auth/shared_credentials.rs:116) stand elsewhere in the port
- `crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:15` [R450, STILL_TRUE, read, list t23]: The built-in refresh callbacks of `options.standalone` are not taken: no remote refresh is configured in this build (the original's de-Zhipu CLI has none either).
  - fact: crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:47. the standalone options hold the legacy file path and home only, no refresh callback
- `crates/zc-bootstrap/src/app/provider_registry_model_runtime.rs:14` [R459, STILL_TRUE, read, list none]: docs/PORTING.md section 7: the branch that forwards `requestDependencies.requestAuth` for a `zhipu-account` provider in `off-peak` or `highspeed` mode is not ported; without it no request auth source is forwarded for any provider.
  - fact: the registry model factory passes request_dependencies None
- `crates/zc-bootstrap/src/app/provider_registry_model_runtime.rs:188` [B33, STILL_TRUE, read, list none]: // docs/PORTING.md section 7: requestDependencies (off-peak, highspeed) are not ported.
  - fact: request_dependencies is dropped and None is passed on
- `crates/zc-bootstrap/src/app/session_facade.rs:14` [R472, PARTLY, read, list t23]: MISSING: the resource `browser_session` of the close: `AgentRuntime/close_browser_session` is compiled out until the node REPL is ported.
  - fact: crates/zc-core/src/runtime/agent_runtime.rs:480. close_browser_session is still compiled out; dispose_node_repl_session (tool/handlers/node_repl.rs:318) and node_repl_session.rs (91 lines) it waited for now stand

### zc-cli

- `crates/zc-cli/src/bootstrap_loader.rs:84` [B34, STILL_TRUE, read, list t23]: /// A logger that keeps nothing (the original logs to its log file; not ported here).
  - fact: QuietLogger drops every message

### zc-contracts

- `crates/zc-contracts/src/interfaces/off_peak_port.rs:10` [R721, STILL_TRUE, subject, list none]: The two type-guard predicates `isOffPeakQuotaFailure` and `isOffPeakEligibilityFailure` are behaviour and are left out; a caller matches on [`OffPeakCreateOutcome/Failed`] and its `error_category`.
  - fact: rule nowhere, names: isOffPeakQuotaFailure=d0/u0,own:d0/u0 isOffPeakEligibilityFailure=d0/u0,own:d0/u0

### zc-core

- `crates/zc-core/src/browser_client/manifest.rs:8` [R890, STILL_TRUE, read, list t18]: It belongs to the `js` child (`repl/node_repl_session.rs`), which is not ported.
  - fact: node_repl_session.rs holds data types only, no session
- `crates/zc-core/src/hooks/workspace_hook_runtime_admission.rs:633` [B38, STILL_TRUE, read, list none]: // SessionStart guard cases) are not ported: the configured callback writes its stdin transcript under the system temporary directory, which tests here must not touch.
  - fact: the test comment names the cases left out and why
- `crates/zc-core/src/hooks/workspace_hook_runtime_admission.rs:785` [B39, STILL_TRUE, read, list none]: /// here never reach it; the cases that do run a hook are not ported, because the configured callback writes its stdin transcript under the system temporary directory.
  - fact: the recording port is never reached by the ported cases
- `crates/zc-core/src/index.rs:67` [B41, PARTLY, read, list none]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (skeleton)
  - fact: crates/zc-core/src/repl/node_repl_session.rs:1. the session is still missing; the word skeleton is stale (91 lines of types)
- `crates/zc-core/src/mcp/index.rs:8` [R958, PARTLY, read, list none]: The official CUA projection (`officialCuaServerNames`, the `computer-use` names and aliases, `permissionCapabilityGroup`, `modelContentProtection`, the `title` field of `get_app_state`), the host node_repl budget and scope, plugin UI presentation (`pluginId`, `ui`) and provider visibility of app-only tools are not ported: stage 1 has only stdio servers the user declared, no plugins and no MCP Apps
  - fact: crates/zc-core/src/mcp/index.rs:118. officialCuaServerNames, the permission group and the app-only tools are ported on the register_mcp_tools path; the screen path and the CUA title field are not
- `crates/zc-core/src/mcp/index.rs:15` [R959, PARTLY, read, list none]: The executor's timeout race (tool/executor/timeout.ts, not ported) runs inside the handler: the call's token is cancelled after the entry's timeout with the reason `Error: Tool execution timed out after <ms>ms` (what the server receives in `notifications/cancelled`), and the call fails with `Tool execution timed out after <ms>ms`, the text the original's model reads.
  - fact: crates/zc-core/src/tool/executor/timeout.rs:1. not ported is stale: timeout.ts is ported there; mcp/index.rs does not use executor/timeout (grep), so the race still runs inside its handler
- `crates/zc-core/src/mcp/index.rs:23` [R961, PARTLY, read, list none]: The result budget (result-serialization.ts, not ported) is applied by [`serialize_mcp_tool_result`], which the entry's model formatter uses: the entry's `truncate` budget of 50,000 model bytes, head kept, the original's suffix.
  - fact: crates/zc-core/src/tool/executor/result_serialization.rs:1. not ported is stale: result-serialization.ts is ported there; mcp/index.rs does not use it (grep), so its own serialize_mcp_tool_result still applies the budget
- `crates/zc-core/src/mcp/index.rs:72` [B42, STILL_TRUE, read, list none]: /// `RegisterMcpToolsOptions` (the official CUA and plugin fields are not ported).
  - fact: RegisterMcpToolsOptions holds allowed and disallowed names only
- `crates/zc-core/src/permission/broker.rs:13` [R1011, STILL_TRUE, read, list none]: A thrown `CoreError` is `PortError/Failed` with the error's `type` as `name` (`configuration_error`, `invalid_state_transition`, `permission_timeout`; every CoreError is of class `Error`, the type is what tells them apart) and the same message; its `context` is not carried (`PortError` has no field for it).
  - fact: crates/zc-contracts/src/interfaces/session_port.rs:49. PortError Failed has name and message only, no context field
- `crates/zc-core/src/repl/executors.rs:45` [R1020, STILL_TRUE, read, list t18]: OPEN, NOT BUILT: a child that loops after the host's end lives on; that needs the death signal.
  - fact: crates/zc-core/src/repl/executors.rs:45. no parent death signal anywhere in crates (grep)
- `crates/zc-core/src/repl/node_repl_session.rs:4` [R1021, STILL_TRUE, read, list t18]: NOT HERE YET: `NodeReplWriteSink` (it holds a function), `NodeReplSessionOptions`, `NodeReplSession`.
  - fact: node_repl_session.rs holds data types only
- `crates/zc-core/src/runtime/agent_runtime.rs:15` [R1024, PARTLY, read, list t23]: `close_browser_session`: `dispose_node_repl_session` (tool/handlers/node_repl.rs), itself gated on crates/zc-core/src/repl/node_repl_session.rs (a one-line skeleton).
  - fact: crates/zc-core/src/repl/node_repl_session.rs:1. close_browser_session is still gated; skeleton is stale (91 lines of types, no session)
- `crates/zc-core/src/runtime/agent_runtime.rs:45` [R1027, STILL_TRUE, read, list t23]: Not ported (PORTING.md section 7): `agentTelemetry` (`RuntimeTelemetryFacade`, telemetry); `configureOffPeakRuntime` / `controlOffPeakExecution` (off-peak, a Z.ai account feature: `controlOffPeakExecution` answers that off-peak execution is not available, and the constructor keeps `deps.onOffPeakLifecycleEvent` unused).
  - fact: control_off_peak_execution answers not available; telemetry and off-peak by rule
- `crates/zc-core/src/runtime/agent_runtime.rs:478` [B46, PARTLY, read, list t23]: /// `closeBrowserSession()`. WAITS ON `dispose_node_repl_session`
  - fact: crates/zc-core/src/tool/handlers/node_repl.rs:318. still gated on dispose_node_repl_session, which is itself gated; skeleton is stale (the file is written)
- `crates/zc-core/src/runtime/deps.rs:14` [R1035, PARTLY, read, list none]: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.rs, hooks/runner.rs, lane t7); `createToolExecutor` (tool/executor/impl_.rs, lane t7), `registerBuiltInTools` (tool/index.rs); `maybeLocalMicrocompactMessages`, `buildDefaultMicrocompactThreshold`, `LocalMicrocompactPolicyConfig` (compact/m
  - fact: crates/zc-core/src/tool/executor/impl_.rs:372. create_tool_executor, register_built_in_tools (tool/handlers/index.rs:186) and the local microcompact items (compact/microcompact.rs:57, 261, 277) exist; deps.rs (lines 14-27) still does not re-export them
- `crates/zc-core/src/runtime/helpers/compact.rs:5` [R1036, PARTLY, read, list none]: Differences: the functions are generic over [`CompactRuntimeEntry`](super/compact_selection/CompactRuntimeEntry) (the runtime history is not ported).
  - fact: crates/zc-core/src/agent/message_history.rs:289. not ported is stale: the runtime history is written; the functions of this file are still generic over CompactRuntimeEntry
- `crates/zc-core/src/runtime/helpers/compact_selection.rs:14` [R1043, STILL_TRUE, read, list none]: The logger of the truncation retry is not ported (no logging in the port's screen).
  - fact: crates/zc-core/src/runtime/helpers/compact_selection.rs:475. the retry module imports no logger (grep of the file: no logger outside comments)
- `crates/zc-core/src/runtime/helpers/compact_selection.rs:475` [B47, STILL_TRUE, read, list none]: /// truncation retry's logger is not ported (PORTING section 7, telemetry).
  - fact: crates/zc-core/src/runtime/helpers/compact_selection.rs:475. the retry module imports no logger (same slice as R1043)
- `crates/zc-core/src/runtime/helpers/project_memory_agent.rs:8` [R1061, STILL_TRUE, read, list t18]: `causation` stays `None`: the runtime's agent telemetry is not ported (PORTING.md section 7, telemetry).
  - fact: crates/zc-core/src/runtime/helpers/project_memory_agent.rs:164. causation is None
- `crates/zc-core/src/runtime/helpers/project_memory_dream.rs:5` [R1065, STILL_TRUE, read, list none]: Deviations: `source: "dream"` is the one-variant enum `ProjectMemoryUpdateSource`; the telemetry wrapper of `executeProjectMemoryDream` is not ported (PORTING.md section 7); `run_project_memory_dream` returns `Result` (the original's synchronous throw of the capture rejects its promise); the memory agent's tool call is handed to `collect_dream_touched_paths` as a `ModelToolCall` built from the exe
  - fact: crates/zc-core/src/runtime/helpers/project_memory_dream.rs:209. execute_project_memory_dream stands without the telemetry wrapper
- `crates/zc-core/src/runtime/helpers/project_memory_dream.rs:210` [B48, STILL_TRUE, subject, list none]: // its `setResultType` / `finishCompleted` / `finishFailed` calls are not ported.
  - fact: not in this file; defined at crates/zc-contracts/src/telemetry/agent_execution.rs:894 (setResultType)
- `crates/zc-core/src/runtime/helpers/project_memory_extraction.rs:13` [R1069, STILL_TRUE, subject, list none]: The agent telemetry wrapper of `executeProjectMemoryExtraction` is not ported (PORTING.md section 7, telemetry).
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/helpers/project_memory_recall.rs:16` [R1074, STILL_TRUE, subject, list none]: The agent telemetry wrapper (`agentTelemetry.detached(..).run`) is not ported (PORTING.md section 7, telemetry).
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/helpers/project_memory_recall.rs:17` [R1075, STILL_TRUE, subject, list none]: The Rust callees (`getMemoryRecallManifest`, `runMemorySelector`, `readRecalledMemories`) do not fail (a failure selects or reads nothing), so the original's `catch` branch and `isAbortError` have no input and are not carried.
  - fact: not in this file; defined at crates/zc-core/src/runtime/helpers/project_memory_extraction.rs:294 (isAbortError)
- `crates/zc-core/src/runtime/helpers/runtime_reminders.rs:5` [R1086, PARTLY, read, list none]: Differences: the runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not ported yet, so the rules read a [`ReminderHistoryEntry`]: what they look at of an entry (attachment or message, its role, its metadata source, the names of its tool calls).
  - fact: crates/zc-core/src/agent/message_history.rs:289. not ported yet is stale: RuntimeMessageEntry is written; this file still reads ReminderHistoryEntry
- `crates/zc-core/src/runtime/helpers/runtime_tools.rs:21` [R1092, STILL_TRUE, read, list t23]: `agentTelemetry` / `agentTelemetryActorKind` are `None` (PORTING.md section 7: telemetry is not ported; `AgentRuntimeInternal` holds no facade).
  - fact: crates/zc-core/src/runtime/helpers/runtime_tools.rs:476. agent_telemetry and actor kind are None
- `crates/zc-core/src/runtime/helpers/runtime_tools.rs:475` [B49, STILL_TRUE, read, list t23]: // PORTING.md section 7: telemetry is not ported.
  - fact: crates/zc-core/src/runtime/helpers/runtime_tools.rs:476. agent_telemetry is None (same slice as R1092)
- `crates/zc-core/src/runtime/internal.rs:14` [R1107, STILL_TRUE, subject, list none]: Not ported (PORTING.md section 7, telemetry): `agentTelemetry` (`RuntimeTelemetryFacade`).
  - fact: rule nowhere, names: RuntimeTelemetryFacade=d0/u0,own:d0/u0
- `crates/zc-core/src/runtime/methods/browser_turn_screenshot.rs:38` [B50, STILL_TRUE, read, list t23]: /// the constant out of `crate/mcp/image_normalization` (its header: "not ported"), so the original's value stands here, beside its only runtime use.
  - fact: crates/zc-core/src/mcp/image_normalization.rs:9. the module header still lists the size constants as not ported (the tool's STALE was wrong)
- `crates/zc-core/src/runtime/methods/compact_active.rs:13` [R1114, PARTLY, read, list none]: Not ported, because the port's screen has none of them: MCP initialisation, tool search and deferred tools (the tool announcement and discovered tools; `preCompactDiscoveredTools` is always empty), media projection and the media-too-large retry (the screen sends no media), output-token continuation entries, session events, logging and telemetry.
  - fact: crates/zc-core/src/runtime/methods/compact_active.rs:756. media projection for the retry is wired (project_compact_media_for_retry); preCompactDiscoveredTools is still empty (:498); the other parts were not judged
- `crates/zc-core/src/runtime/methods/compact_active.rs:703` [B51, STILL_TRUE, subject, list none]: /// The `agentTelemetry.compaction` wrapper is not ported (PORTING section 7: no telemetry), so the exported function calls the implementation directly.
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/methods/compact_summary_model_request.rs:11` [R1119, PARTLY, read, list none]: Logical call ids, invocation context, status sink and the fallback's log line are not ported (no telemetry in the port).
  - fact: crates/zc-core/src/runtime/methods/compact_summary_model_request.rs:524. logical call ids, invocation context and a status sink (:285) stand in the runtime module of the same file; the fallback log line was not looked for
- `crates/zc-core/src/runtime/methods/goal_summary_title.rs:9` [R1151, STILL_TRUE, subject, list none]: Not ported (PORTING.md section 7, telemetry): `this.agentTelemetry.captureCausation()`.
  - fact: not in this file; defined at crates/zc-contracts/src/telemetry/agent_execution.rs:287 (captureCausation)
- `crates/zc-core/src/runtime/methods/model.rs:10` [R1161, STILL_TRUE, subject, list none]: `modelCall.actorKind` comes from `this.agentTelemetry`, which is not ported (PORTING section 7): the field is left out.
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/methods/session_fork.rs:96` [B58, STILL_TRUE, read, list none]: /// `isHighspeedProviderId(providerId)` of `@zcode/shared` (not ported in zc-shared): true for one of the `HIGHSPEED_PROVIDER_IDS` values.
  - fact: crates/zc-core/src/runtime/methods/session_fork.rs:98. the predicate is a private fn here; zc-shared has none
- `crates/zc-core/src/runtime/methods/session_title.rs:10` [R1195, STILL_TRUE, subject, list none]: Not ported (PORTING.md section 7, telemetry): `this.agentTelemetry.captureCausation()`.
  - fact: not in this file; defined at crates/zc-contracts/src/telemetry/agent_execution.rs:287 (captureCausation)
- `crates/zc-core/src/runtime/methods/subagent.rs:15` [R1220, PARTLY, read, list t18]: Not ported here (named): the child runtime itself (`createDefaultSubagentPort`, `runExploreAgent`: the chat screen runs a child as one more run of its turn loop, `polybius/chat_subagent`), the MCP access of a child (the screen borrows the parent's MCP tools by name), the computer-use validation and the official computer-use skills' exclusion from the filtered skill port (no computer use on the scr
  - fact: crates/zc-core/src/runtime/methods/subagent.rs:560. run_explore_agent is written in this file; the other items of the list were not checked
- `crates/zc-core/src/runtime/methods/subagent.rs:567` [B59, STILL_TRUE, read, list t18]: // Off-peak branch (child binding, its model override, its release) not ported: R-T5-21.
  - fact: run_explore_agent calls the child body with no off-peak branch
- `crates/zc-core/src/runtime/methods/subagent.rs:572` [B60, STILL_TRUE, read, list t18]: /// binding, an off-peak feature: not ported, R-T5-21).
  - fact: no child binding release
- `crates/zc-core/src/runtime/methods/subagent.rs:880` [B61, STILL_TRUE, read, list t18]: // Telemetry is not ported (agentTelemetry, its causation and causation mode).
  - fact: crates/zc-core/src/runtime/methods/subagent.rs:880. no telemetry at the place
- `crates/zc-core/src/runtime/methods/subagent.rs:1007` [B62, STILL_TRUE, read, list t18]: // Telemetry is not ported (agentTelemetry, agentTelemetryCausation, agentTelemetryCausationMode).
  - fact: crates/zc-core/src/runtime/methods/subagent.rs:1009. the three telemetry members are None
- `crates/zc-core/src/runtime/methods/subagent.rs:1162` [B63, STILL_TRUE, read, list t18]: // The off-peak child binding's temporary selection is not ported: R-T5-21.
  - fact: crates/zc-core/src/runtime/methods/subagent.rs:1163. previous_selection starts None; no child binding selection
- `crates/zc-core/src/runtime/methods/subagent.rs:1389` [B64, STILL_TRUE, read, list t18]: // The off-peak model binding's wrapper is not ported: R-T5-21.
  - fact: crates/zc-core/src/runtime/methods/subagent.rs:1390. the model is returned without a wrapper
- `crates/zc-core/src/runtime/methods/target_completion_verification_telemetry.rs:3` [R1224, STILL_TRUE, subject, list none]: Not ported (PORTING.md section 7, no telemetry): the caller, `target_completion_verification/verify_active_target_completion_for_continuation`, runs the verification directly.
  - fact: rule own-absent, names: runTargetCompletionVerificationWithTelemetry=d0/u0,own:d0/u0
- `crates/zc-core/src/runtime/methods/title_generation_sidecar.rs:11` [R1228, STILL_TRUE, subject, list none]: Not ported (PORTING.md section 7, telemetry): `agentTelemetry.detached(..)` around the request in `generateTitleCandidate` (span, result type, finish); the request itself and its events are ported.
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/methods/title_generation_sidecar.rs:406` [B65, STILL_TRUE, read, list none]: // Ruling R-T5-21: the off-peak branch of the original is not ported.
  - fact: crates/zc-core/src/runtime/methods/title_generation_sidecar.rs:407. the off-peak id is discarded and binding is None
- `crates/zc-core/src/runtime/methods/title_generation_sidecar.rs:423` [B66, STILL_TRUE, read, list none]: /// The options of `generateTitleCandidate` (`causation` not ported, module text).
  - fact: crates/zc-core/src/runtime/methods/title_generation_sidecar.rs:425. GenerateTitleCandidateOptions has no causation field (grep of the file)
- `crates/zc-core/src/runtime/methods/turn_loop.rs:176` [B71, PARTLY, read, list none]: // `refreshOffPeakTurnAfterTakeover(this, state)` is not ported (ruling R-T5-21).
  - fact: crates/zc-core/src/runtime/off_peak/turn.rs:21. refresh_off_peak_turn_after_takeover is written with a body; turn_loop.rs still does not call it
- `crates/zc-core/src/runtime/methods/turn_model_step.rs:9` [R1260, STILL_TRUE, subject, list none]: `this.agentTelemetry.step(...)` is not ported (PORTING.md section 7, telemetry): `run_model_backed_turn_step` keeps the original's try/catch shape and the classification of the result (`step_finish_reason_of`), without a telemetry sink.
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/methods/turn_model_step.rs:1091` [B73, STILL_TRUE, read, list none]: // The off-peak takeover branch of the original is not ported (ruling R-T5-21).
  - fact: crates/zc-core/src/runtime/methods/turn_model_step.rs:1091. no takeover branch at the place (the function it would call stands at off_peak/turn.rs:21)
- `crates/zc-core/src/runtime/methods/turn.rs:20` [R1243, STILL_TRUE, read, list t23]: Not ported (project decisions): `prepareOffPeakTurn` / `offPeakTurn.release`, the `agentTelemetry` turn wrapper, `runWithContextAsync` (the body runs directly).
  - fact: crates/zc-core/src/runtime/off_peak/runtime.rs:83. prepare_off_peak_turn is a pass-through with a release that does nothing; no telemetry wrapper at turn.rs:664
- `crates/zc-core/src/runtime/methods/turn.rs:546` [B67, STILL_TRUE, read, list t23]: // `prepareOffPeakTurn(options)`: off-peak is not ported (project decision); the options pass through unchanged.
  - fact: crates/zc-core/src/runtime/methods/turn.rs:546. the options pass through; off_peak/runtime.rs:83 is a pass-through stand-in
- `crates/zc-core/src/runtime/methods/turn.rs:664` [B68, STILL_TRUE, read, list t23]: // `agentTelemetry.turn(...)` and its `run` / `finish*` calls: telemetry is not ported.
  - fact: crates/zc-core/src/runtime/methods/turn.rs:664. no telemetry call at the place
- `crates/zc-core/src/runtime/methods/turn.rs:721` [B69, STILL_TRUE, read, list t23]: // `offPeakTurn.release(outcome)`: off-peak is not ported (project decision).
  - fact: crates/zc-core/src/runtime/off_peak/runtime.rs:90. the release of the prepared turn does nothing
- `crates/zc-core/src/runtime/methods/workspace_generate_text.rs:3` [R1284, STILL_TRUE, subject, list none]: Not ported: the operation telemetry of `generateWorkspaceText` (`this.agentTelemetry.detached` with its `setResultType` / `finishCompleted` / `finishCancelled` / `finishFailed` calls): docs/PORTING.md section 7, no telemetry.
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/methods/workspace_generate_text.rs:257` [B76, STILL_TRUE, subject, list none]: /// `generateWorkspaceText(input, options?)` (the operation telemetry is not ported; see the file comment).
  - fact: not in this file; defined at crates/zc-bootstrap/src/app/create_app.rs:1080 (agentTelemetry)
- `crates/zc-core/src/runtime/off_peak/lifecycle.rs:4` [R1285, STILL_TRUE, read, list none]: Off-peak execution is a Z.ai account feature (docs/PORTING.md section 7): its types are kept as plain data, its behaviour is not ported.
  - fact: crates/zc-core/src/runtime/off_peak/lifecycle.rs:38. OffPeakLifecycle holds state and three accessors only
- `crates/zc-core/src/runtime/off_peak/lifecycle.rs:7` [R1286, STILL_TRUE, subject, list none]: Not ported: `OffPeakLifecycleError`, `TicketWaiter`, the constructor's dependencies and every transition (`retainIdleModelRound`, `mainEnded`, `workChanged`, `ticketExpired`, `replaceTicket`, `waitForTicket`, `takeOver`, `cancel` and the private helpers); nothing in the port creates a lifecycle, so no `OffPeakLifecycle` value exists at run time.
  - fact: rule nowhere, names: OffPeakLifecycleError=d0/u0,own:d0/u0 TicketWaiter=d0/u0,own:d0/u0 retainIdleModelRound=d0/u0,own:d0/u0 mainEnded=d0/u0,own:d0/u0 workChanged=d0/u0,own:d0/u0 ticketExpired=d0/u0,own:d0/u0 waitForTicket=d0/u0,own:d0/u0 takeOver=d0/u0,own:d0/u0
- `crates/zc-core/src/runtime/off_peak/lifecycle.rs:31` [B77, STILL_TRUE, read, list none]: /// Agent. The state only (behaviour not ported, see the module text).
  - fact: crates/zc-core/src/runtime/off_peak/lifecycle.rs:38. OffPeakLifecycle holds state and three accessors only
- `crates/zc-core/src/runtime/off_peak/model_binding.rs:6` [R1287, PARTLY, read, list none]: The original's module `WeakMap` of bindings is filled only by `OffPeakTicketAuthority`, which is not ported (dynamic credentials, ticket renewal, the per-request ticket record), so the map is always empty and the lookup always answers `None`.
  - fact: crates/zc-core/src/runtime/off_peak/model_binding.rs:30. OffPeakTicketAuthority stands as plain data (ticket id, provider id, error code); dynamic credentials and ticket record are not held; no code that fills a binding map was seen
- `crates/zc-core/src/runtime/off_peak/runtime.rs:14` [R1288, STILL_TRUE, subject, list none]: The class's methods (`refreshWork`, `cancel`, `replaceTicket`, the registry subscription) are not ported.
  - fact: rule own-absent, names: refreshWork=d0/u0,own:d0/u0 replaceTicket=d0/u1,own:d0/u0
- `crates/zc-core/src/runtime_task/notification.rs:8` [R1294, PARTLY, read, list none]: the re-exports `formatWorkflowEscalationNotification`, `formatWorkflowProviderStopError`, `formatWorkflowStallNotification` and their input types;
  - fact: crates/zc-core/src/runtime_task/workflow_notification_copy.rs:256. no re-export in notification.rs, but the stated reason is stale: the file is written, not a skeleton
- `crates/zc-core/src/runtime_task/notification.rs:10` [R1295, PARTLY, read, list none]: the table-driven `<error>` block of a workflow run stopped by a provider: when `failure.providerStop` is present the original writes `formatWorkflowProviderStopError`'s block (only `<>&` escaped); here [`format_task_notification`] writes `input.error` as for every other run.
  - fact: crates/zc-core/src/runtime_task/workflow_notification_copy.rs:48. format_task_notification still writes the plain error line; the reason skeleton is stale
- `crates/zc-core/src/runtime_task/notification.rs:295` [B79, STILL_TRUE, read, list none]: // The provider-stop block is not ported (module text): the plain error line for every run.
  - fact: the code writes input.error for every run
- `crates/zc-core/src/subagent/listing.rs:6` [R1329, PARTLY, read, list none]: Difference: the history is the runtime's message entries in the original (`RuntimeMessageEntry`, agent/message-history.ts, not ported); here the caller hands the deltas of the history's `agent_listing_delta` attachments in their order, which is all the original reads of the entries.
  - fact: crates/zc-core/src/agent/message_history.rs:289. not ported is stale: RuntimeMessageEntry is written; the caller of listing.rs still hands deltas
- `crates/zc-core/src/tool/executor/background_task_registry.rs:9` [R1355, STILL_TRUE, read, list none]: The other snapshot kinds of the original (a subagent's, a workflow's, a workflow run's) are not ported with it: their tools are not ported; their fields (`description`, `name`, `output`) are therefore never present here.
  - fact: crates/zc-core/src/tool/executor/background_task_registry.rs:10. no subagent or workflow snapshot kind in the registry; the reason given (their tools not ported) was not judged
- `crates/zc-core/src/tool/executor/background_task_registry.rs:13` [R1356, PARTLY, read, list none]: NOT PORTED: `runtimeTaskResultText` (a workflow run's serialized product via `serializeWorkflowArtifact`, `executor/workflow_artifact.rs`, an unported file of another lane): no workflow run is tracked here, so the entry's `resultText` is left as it is.
  - fact: crates/zc-shared/src/zcode_protocol_v4/workflow_artifact.rs:35. serialize_workflow_artifact and executor/workflow_artifact.rs (240 lines) are written; runtimeTaskResultText has no fn anywhere (grep)
- `crates/zc-core/src/tool/executor/background_tasks.rs:15` [R1360, STILL_TRUE, read, list none]: The dependencies are [`BackgroundTaskTrackerDeps`] (the original's `ToolExecutorDeps`, of which the tracker reads these fields); the logger calls are not ported (no logger port).
  - fact: crates/zc-core/src/tool/executor/background_tasks.rs:16. no logger call in the tracker (grep of the file: the header only)
- `crates/zc-core/src/tool/executor/background_tasks.rs:17` [R1361, PARTLY, read, list none]: NOT PORTED (their tools and ports are not ported): the subagent branch (Agent and Task calls with `async_launched`, `subagentPort` snapshots, the already-notified agent check), the workflow branches (legacy `Workflow` and the workflow run dispatch names: their snapshots, waiters, cancel, the superseded-run suppression, `formatWorkflowTaskNotification` and its origin meta, which need `workflow_arti
  - fact: crates/zc-core/src/tool/executor/background_tasks.rs:554. Agent, Task, Workflow and run dispatch calls are still not tracked; workflow_artifact.rs (240 lines) and workflow_published_artifacts.rs (516 lines), named as needed, are written
- `crates/zc-core/src/tool/executor/permission_input.rs:6` [R1392, PARTLY, read, list none]: `normalizeToolExecutionInput` (tool/input-normalization.ts) and the executor's JSON Schema check (executor/validation.ts) are not ported yet: the input is normalized and checked by the tool's runtime schema (the zod schema the JSON Schema is generated from), and a top-level JSON string is not decoded first.
  - fact: crates/zc-core/src/tool/input_normalization.rs:90. not ported yet is stale: normalize_tool_execution_input stands there (called in executor/call_runner.rs:749) and the schema check at executor/validation.rs:113; permission_input.rs itself calls neither (grep of the executor directory)
- `crates/zc-core/src/tool/executor/result_content_projection.rs:6` [R1404, STILL_TRUE, subject, list t23]: Not ported (no tool of the port produces what they handle, and the screen runs no hooks): `projectToolReferenceContent` (ToolSearch's `tool_reference` blocks), the official CUA frame projection (`projectOfficialCuaStructuredContent`, `OfficialCuaFrameContractError`), and the hook appenders (`appendHookToStringContent`, `appendHookToPersistedArtifactPreview`, `appendHookWithoutReorderingStructuredC
  - fact: rule nowhere, names: projectToolReferenceContent=d0/u0,own:d0/u0 projectOfficialCuaStructuredContent=d0/u0,own:d0/u0 OfficialCuaFrameContractError=d0/u0,own:d0/u0 appendHookToStringContent=d0/u0,own:d0/u0
- `crates/zc-core/src/tool/executor/result_display.rs:6` [R1405, PARTLY, read, list none]: Not ported yet, so [`create_tool_result_display`] answers `None` for them: Bash (`createBashResultDisplay`, bash-result-display.ts of the command lane), the computer-use, node REPL, workflow, MCP, SendMessage, TaskStop, TaskOutput and RespondToCoordinator displays.
  - fact: crates/zc-core/src/tool/executor/bash_result_display.rs:19. createBashResultDisplay is written; the dispatcher still returns None for Bash; the other displays were not checked
- `crates/zc-core/src/tool/executor/result_serialization.rs:12` [R1408, PARTLY, read, list none]: Not ported (see result_content_projection.rs): the `tool_reference` projection and the official CUA frame protection (no ported tool produces either), `appendHookAdditionalContexts` (no hooks run in the port).
  - fact: crates/zc-core/src/tool/executor/result_serialization.rs:345. append_hook_additional_contexts is written; no tool_reference projection or official CUA branch (module note :268)
- `crates/zc-core/src/tool/executor/result_serialization.rs:269` [B81, STILL_TRUE, read, list none]: /// are not ported for the same reason as above (no ported tool produces them), and an artifact preview cannot occur because no artifact is written.
  - fact: crates/zc-core/src/tool/executor/result_serialization.rs:268. no official CUA image branch or tool_reference projection in the module
- `crates/zc-core/src/tool/executor/telemetry.rs:4` [R1410, STILL_TRUE, read, list none]: Not ported by rule (PORTING.md section 7, no telemetry): the types stay (`ToolExecutionSpanWriter` of the contracts, `deps.agent_telemetry`), the behaviour does not.
  - fact: crates/zc-core/src/tool/executor/telemetry.rs:29. deps, tool_call and options are discarded; execute runs without a span
- `crates/zc-core/src/tool/executor/telemetry.rs:28` [B82, STILL_TRUE, read, list none]: // cancel/failure finish read these; telemetry is not ported.
  - fact: crates/zc-core/src/tool/executor/telemetry.rs:29. no span (same slice as R1410)
- `crates/zc-core/src/tool/handlers/bash.rs:7` [R1434, STILL_TRUE, subject, list none]: No command telemetry (docs/PORTING.md section 7): `context.telemetry` has no Rust field, so `startBashCommandTelemetry`, `finishBashCommandTelemetry`, `commandCategory` and `commandShellKind` (which exist only to feed it) are not ported.
  - fact: rule nowhere, names: startBashCommandTelemetry=d0/u0,own:d0/u0 finishBashCommandTelemetry=d0/u0,own:d0/u0
- `crates/zc-core/src/tool/handlers/edit.rs:12` [R1471, STILL_TRUE, subject, list none]: Not carried: `stampMemoryOriginSessionId` (memory files under the session's memory root, which the chat screen does not set), the execution telemetry (a non-enumerable `perf` that no model text or display reads).
  - fact: not in this file; defined at crates/zc-core/src/memory/origin_session.rs:72 (stampMemoryOriginSessionId)
- `crates/zc-core/src/tool/handlers/index.rs:166` [B84, STILL_TRUE, read, list none]: /// `includeOffPeak`. `Some(true)` adds nothing: the two off-peak entries are not ported
  - fact: crates/zc-core/src/tool/handlers/index.rs:238. OffPeakCreate and OffPeakList are skipped unless include_off_peak, and no entry is built
- `crates/zc-core/src/tool/handlers/node_repl.rs:7` [R1512, STILL_TRUE, read, list t18]: WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession`, `run`, `merge_response_meta`, `record_browser_screenshot`, `dispose`) and crates/zc-core/src/browser_client/index.rs (`setup_browser_runtime`).
  - fact: NodeReplSession and its methods stand nowhere; browser_client/index.rs is one line
- `crates/zc-core/src/tool/handlers/node_repl.rs:37` [B85, STILL_TRUE, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession`). While absent no
  - fact: the maps need NodeReplSession, which is missing
- `crates/zc-core/src/tool/handlers/node_repl.rs:60` [B86, STILL_TRUE, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (only `build_injected_globals` calls it). While absent it is not compiled.
  - fact: build_injected_globals is gated; NodeReplSession is missing
- `crates/zc-core/src/tool/handlers/node_repl.rs:107` [B87, STILL_TRUE, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (only `build_injected_globals` calls it). While absent it is not compiled.
  - fact: same gate as above
- `crates/zc-core/src/tool/handlers/node_repl.rs:268` [B89, STILL_TRUE, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession/new`, `NodeReplSessionOptions`). While absent no session is created.
  - fact: NodeReplSession new and NodeReplSessionOptions are missing
- `crates/zc-core/src/tool/handlers/node_repl.rs:315` [B90, STILL_TRUE, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`dispose`). While absent there is no
  - fact: there is no session to dispose
- `crates/zc-core/src/tool/handlers/node_repl.rs:399` [B92, PARTLY, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (only `persist_browser_screenshot_paths` calls it). While absent it is not compiled.
  - fact: crates/zc-core/src/repl/node_repl_session.rs:64. its only caller waits on NodeReplRunResult, which is written; the session is still missing
- `crates/zc-core/src/tool/handlers/node_repl.rs:420` [B93, STILL_TRUE, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession/run`, `NodeReplRunOptions`). While absent `js_handler_unavailable` stands in for it.
  - fact: NodeReplSession run is missing
- `crates/zc-core/src/tool/handlers/read.rs:4` [R1514, PARTLY, read, list none]: Not ported yet (lanes/t1/STATUS.md): images, videos and PDF documents (`read-image.ts`, `read-video.ts`, `read-pdf.ts` and the image processor port).
  - fact: crates/zc-core/src/tool/handlers/read.rs:152. the Read handler still refuses media files; read_image.rs (408 lines), read_pdf.rs (642) and read_video.rs (318) are written
- `crates/zc-core/src/tool/handlers/read_session_context.rs:10` [R1521, PARTLY, read, list none]: Not ported yet, with the reason: what follows a session the store has.
  - fact: crates/zc-core/src/session_context/topic_archive.rs:58. read_topic_archive stands; the handler does not call it; no transcript cleaning or model extraction was found (grep)
- `crates/zc-core/src/tool/handlers/read_session_context.rs:48` [B94, PARTLY, read, list none]: /// The error of a session the store has: the transcript and topic readers are not ported.
  - fact: crates/zc-core/src/session_context/topic_archive.rs:58. the handler still returns the not-readable error (read_session_context.rs:49); the topic reader is written
- `crates/zc-core/src/tool/handlers/skill.rs:7` [R1543, STILL_TRUE, read, list none]: Not carried: `recordSkillTelemetryMetadata` (the port has no telemetry).
  - fact: crates/zc-core/src/tool/handlers/skill.rs:7. no skill telemetry call in the handler (grep)
- `crates/zc-core/src/tool/handlers/task_output.rs:12` [R1549, PARTLY, read, list none]: NOT PORTED: `formatPersistedModelContent` (`ToolEntry` has no field for it; the screen does not persist large results) and the entry's `outputSchema` beyond the declaration.
  - fact: crates/zc-core/src/tool/handlers/task_output.rs:208. format_persisted_model_content is None (:215, still true); runtime_output_schema is set on the entry (:208)
- `crates/zc-core/src/tool/handlers/webfetch_content.rs:6` [R1566, STILL_TRUE, subject, list none]: `maybePersistRawContent` is not ported: the tool context has no artifact store port yet, so a large page is never stored and `artifactUri` / `artifactPath` stay absent.
  - fact: rule nowhere, names: maybePersistRawContent=d0/u0,own:d0/u0
- `crates/zc-core/src/tool/handlers/webfetch_processing.rs:5` [R1568, STILL_TRUE, subject, list none]: Differences: the model call goes through the context's `ToolModelPort` (one user message, no tools, the output limit `min(4096, max)`; the lowest reasoning level of `auxiliaryModelOptions` is the port's business); the model invocation metadata (`runWithModelInvocationContext`: query source `web_fetch_processing`) is not carried, the port has no telemetry.
  - fact: rule nowhere, names: runWithModelInvocationContext=d0/u0,own:d0/u0
- `crates/zc-core/src/tool/handlers/write.rs:9` [R1584, STILL_TRUE, subject, list none]: Not carried: `stampMemoryOriginSessionId` (it changes a memory file's frontmatter, and only under the session's memory root, which the chat screen does not set: content is written as given), the execution telemetry (`attachToolExecutionTelemetry` adds a non-enumerable `perf` that no model text or display reads).
  - fact: not in this file; defined at crates/zc-core/src/memory/origin_session.rs:72 (stampMemoryOriginSessionId)

### zc-dwf

- `crates/zc-dwf/src/runtime/index.rs:4` [R1668, STILL_TRUE, subject, list none]: Not ported, by docs/PORTING.md section 7: the barrel re-exports the harness entry (`runWorkflowScript`), the child process entry (`childMain`, `renderChildEntry`), the entry file writer (`writeChildEntryFile`, `workflowRunsDir`) and the parent/child wire protocol types (`ChildMessage`, `ParentMessage`, ...).
  - fact: rule nowhere, names: childMain=d0/u0,own:d0/u0 renderChildEntry=d0/u0,own:d0/u0 writeChildEntryFile=d0/u0,own:d0/u0 workflowRunsDir=d0/u0,own:d0/u0

### zc-shared

- `crates/zc-shared/src/highspeed.rs:4` [R1877, PARTLY, read, list none]: docs/PORTING.md section 7 and the lane brief keep no behaviour of Z.ai account features: the constants, the wire schemas and the types other files or the message data need are here; the provider id helpers (`resolveHighspeedProviderId`, `isHighspeedProviderId`, `resolveHighspeedDrawProviderId`) and the private lookup map behind them are not ported.
  - fact: crates/zc-core/src/runtime/methods/session_fork.rs:98. is_highspeed_provider_id stands as a private fn outside zc-shared; resolve_highspeed_provider_id and resolve_highspeed_draw_provider_id found nowhere (grep of crates)
- `crates/zc-shared/src/node/subagent_markdown_migration.rs:263` [B95, STILL_TRUE, read, list t23]: // mocked file system and are not ported).
  - fact: crates/zc-shared/src/node/subagent_markdown_migration.rs:263. the fault-injection tests are not in the test module
- `crates/zc-shared/src/sqlite_migrations/backup.rs:5` [R1982, STILL_TRUE, subject, list t23]: The free-space check before writing (`statfs`, then skipping a volume whose free space is below the size estimate) is not ported: there is no safe free-space API in the dependency set, and zc-shared may not call libc directly.
  - fact: rule nowhere, names: statfs=d0/u0,own:d0/u0
- `crates/zc-shared/src/zcode_protocol_v4/workflow_runs_reducer.rs:1026` [B97, STILL_TRUE, read, list none]: /// describe block ("per-event reduction", 17 cases); the other blocks are listed as not ported in lanes/q1/STATUS.md.
  - fact: crates/zc-shared/src/zcode_protocol_v4/workflow_runs_reducer.rs:1026. the test module holds 15 #[test] functions of the first block; no other block seen (counted by awk)

### zc-tui

- `crates/zc-tui/src/app_shiki_diff_view.rs:4` [R2213, STILL_TRUE, read, list t18]: NOT HERE: the colours themselves come from `app_shiki_highlighter`, whose tokenizer the host has to supply; without one every line stays in the text colour, as after a failure of the original's library.
  - fact: crates/zc-tui/src/app_shiki_highlighter.rs:120. the only non-test ShikiLibrary is NoShikiLibrary: the host still has to supply a tokenizer
- `crates/zc-tui/src/app_shiki_highlighter.rs:4` [R2215, STILL_TRUE, read, list t18]: NOT HERE: the tokenizer.
  - fact: crates/zc-tui/src/app_shiki_highlighter.rs:4. no tokenizer: the library is a trait, default NoShikiLibrary
- `crates/zc-tui/src/index.rs:4` [R2235, STILL_TRUE, read, list t18]: NOT WRITTEN: the re-export of `run_tui` (line 1 of index.ts, `export { runTui } from "./tui.js"`).
  - fact: crates/zc-tui/src/index.rs:9. index.rs re-exports types only; run_tui stands in the module beside it and is not re-exported

## HEADER AND COMMENT LINES TO CORRECT, by lane list (read or subject rule only)

### lane t23

- `crates/zc-adapters/src/mcp/index.rs:36` [R165, PARTLY, read, list t23]: Official MCP auth, elicitation, resources and their subscriptions, MCP Apps connections, telemetry and logging are not ported.
  - fact: crates/zc-adapters/src/mcp/telemetry.rs:39. mcp/telemetry.rs is written (693 lines) and index.rs does not use it; no resource calls in the mcp directory; official_auth.rs is a 3-line skeleton; elicitation and logging not seen
- `crates/zc-bootstrap/src/app/create_app.rs:38` [R417, PARTLY, read, list t23]: Not ported yet (original line ranges of `createZCodeApp`): 359 to 559 (ports, the model adapter), 571 to 739 (the workflow bridges), 794 to 1289 (startup completion and the app object), 1291 (the disposal of the model runtime).
  - fact: crates/zc-bootstrap/src/app/create_app.rs:736. lines 359 to 447 of createZCodeApp stand as ZCodeAppPorts; the workflow bridges are still not wired (:1106-1119 set None); the other ranges were not judged
- `crates/zc-bootstrap/src/app/create_app.rs:1040` [B25, STALE, read, list t23]: /// caller: skill_command_overrides.rs and app/bundled_skills.rs are not ported.
  - fact: crates/zc-bootstrap/src/skill_command_overrides.rs:7. collect_disabled_paths is written; app/bundled_skills.rs is imported at create_app.rs:101
- `crates/zc-bootstrap/src/app/create_app.rs:1115` [B31, PARTLY, read, list t23]: // WAITS ON: crates/zc-bootstrap/src/app/model_catalog_port.rs (createModelCatalogPort); without it model names in workflow runs are not resolved.
  - fact: crates/zc-bootstrap/src/app/create_app.rs:1131. app/model_catalog_port.rs is written, so the wait on the file is over; model_catalog_port is still None, so names are still not resolved
- `crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:7` [R448, PARTLY, read, list t23]: The standalone account (Z.ai / Zhipu / BigModel login: `createSharedZCodeCredentialStore`, `AccountProviderService`, `readStandaloneAccountProviderConfigSnapshot`, `createStandaloneProviderRuntimeHeadersPort`, the credential subscription and the built-in recovery check) is not ported: the account source is always the mutable source the registry initializes fail-closed (the original's path without 
  - fact: crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:22. this file wires no account source (imports, lines 20-43); AccountProviderService (zc-provider account_provider_service.rs:122) and create_shared_zcode_credential_store (zc-adapters auth/shared_credentials.rs:116) stand elsewhere in the port
- `crates/zc-bootstrap/src/app/session_facade.rs:14` [R472, PARTLY, read, list t23]: MISSING: the resource `browser_session` of the close: `AgentRuntime/close_browser_session` is compiled out until the node REPL is ported.
  - fact: crates/zc-core/src/runtime/agent_runtime.rs:480. close_browser_session is still compiled out; dispose_node_repl_session (tool/handlers/node_repl.rs:318) and node_repl_session.rs (91 lines) it waited for now stand
- `crates/zc-core/src/runtime/agent_runtime.rs:15` [R1024, PARTLY, read, list t23]: `close_browser_session`: `dispose_node_repl_session` (tool/handlers/node_repl.rs), itself gated on crates/zc-core/src/repl/node_repl_session.rs (a one-line skeleton).
  - fact: crates/zc-core/src/repl/node_repl_session.rs:1. close_browser_session is still gated; skeleton is stale (91 lines of types, no session)
- `crates/zc-core/src/runtime/agent_runtime.rs:194` [B45, STALE, read, list t23]: /// throws (a context builder given in `deps` whose `build()` fails). WAITS ON (module
  - fact: crates/zc-core/src/runtime/agent_runtime.rs:442. the createWorkflowBlockedReminder statement the module text calls gated stands as a call under no gate (seen by grep; module text lines 10-12 read)
- `crates/zc-core/src/runtime/agent_runtime.rs:478` [B46, PARTLY, read, list t23]: /// `closeBrowserSession()`. WAITS ON `dispose_node_repl_session`
  - fact: crates/zc-core/src/tool/handlers/node_repl.rs:318. still gated on dispose_node_repl_session, which is itself gated; skeleton is stale (the file is written)
- `crates/zc-core/src/runtime/methods/config.rs:4` [R1120, STALE, read, list t23]: The runtime the original's functions take as `this` (`AgentRuntimeInternal`, `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.rs` are skeletons).
  - fact: crates/zc-core/src/runtime/internal.rs:84. AgentRuntimeInternal is written
- `crates/zc-core/src/runtime/methods/config.rs:24` [R1128, STALE, read, list t23]: The rest of the file has no logic of its own: plain members of the runtime (`getToolRegistry`, `getToolExecutor`, `getSessionEventStore`, `getSessionId`, `getProjection` = `rebuildProjection`, `subscribeEvents` = add to the sink set and return its removal, `setWorkingDirectory`, `getSessionModelSelection` / `setSessionModelSelection` = a clone of the stored selection, clearing allowed) and one-lin
  - fact: crates/zc-core/src/runtime/internal_methods.rs:810. the sentence says these members wait for internal.rs; getToolRegistry and its siblings stand in internal_methods.rs
- `crates/zc-core/src/runtime/methods/events.rs:7` [R1146, STALE, read, list t23]: Gated in place, each with its `WAITS ON:` line: `append_event` and its aggregate log (WAITS ON `record_tool_usage_from_event`, methods/usage_observability.rs, lane t5 part 5, skeleton; and `persist_durable_session_event`); `persist_durable_session_event` and its helpers (WAITS ON `persist_workspace_checkpoint_entry`, `persist_workspace_file_rewind_entry`, methods/workspace_checkpoint_persistence.r
  - fact: crates/zc-core/src/runtime/methods/events.rs:215. append_event calls persist_durable_session_event (:250) and record_tool_usage_from_event (:253); no gate or todo below the header
- `crates/zc-core/src/session_context/read_session_context.rs:6` [R1315, STALE, read, list t23]: It needs the session's active messages (`activeSessionMessages` of agent/session-history-hydrator.ts with `compactActiveSessionMessages` of agent/compact-session.ts, not ported) and the part formatting of session-context/parts.ts (not ported).
  - fact: crates/zc-core/src/agent/session_history_hydrator.rs:406. active_session_messages is written; compact_active_session_messages (agent/compact_session.rs:15) and session_context/parts.rs (251 lines) stand (grep, wc)
- `crates/zc-core/src/subagent/profile.rs:31` [R1339, STALE, read, list t23]: Plugin agents (`loadPluginAgentTemplates`, `resolvePluginAgentProfiles`) are not ported: the screen has no plugins.
  - fact: crates/zc-bootstrap/src/subagents.rs:184. load_plugin_agent_templates and resolve_plugin_agent_profiles are written whole there
- `crates/zc-core/src/subagent/runner.rs:7` [R1341, STALE, read, list t23]: Not ported here: the runner itself (the port's launch, run, start, task lookups, stop, the delivery to a running agent, the resume of an ended one, the background completion and its files, the watchdog).
  - fact: crates/zc-core/src/subagent/runner.rs:463. the runner stands in this file: launch_inner :463, run_inner :515, resume_terminal_agent_in_background :1884, run_agent_to_completion :2109 (file 4022 lines)

### lane t18

- `crates/zc-core/src/runtime/methods/subagent.rs:15` [R1220, PARTLY, read, list t18]: Not ported here (named): the child runtime itself (`createDefaultSubagentPort`, `runExploreAgent`: the chat screen runs a child as one more run of its turn loop, `polybius/chat_subagent`), the MCP access of a child (the screen borrows the parent's MCP tools by name), the computer-use validation and the official computer-use skills' exclusion from the filtered skill port (no computer use on the scr
  - fact: crates/zc-core/src/runtime/methods/subagent.rs:560. run_explore_agent is written in this file; the other items of the list were not checked
- `crates/zc-core/src/tool/handlers/node_repl.rs:335` [B91, STALE, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplRunResult`). While absent no
  - fact: crates/zc-core/src/repl/node_repl_session.rs:64. NodeReplRunResult is written
- `crates/zc-core/src/tool/handlers/node_repl.rs:399` [B92, PARTLY, read, list t18]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (only `persist_browser_screenshot_paths` calls it). While absent it is not compiled.
  - fact: crates/zc-core/src/repl/node_repl_session.rs:64. its only caller waits on NodeReplRunResult, which is written; the session is still missing

### no lane

- `crates/zc-adapters/src/mcp/oauth_credentials.rs:6` [R180, STALE, read, list none]: The original takes `SharedZCodeCredentialStore` (`auth/shared-credentials.ts`, lane t1/t3, not ported when this file was written).
  - fact: crates/zc-adapters/src/auth/shared_credentials.rs:92. SharedZCodeCredentialStore is written
- `crates/zc-contracts/src/events/in_memory_session_event_store.rs:13` [R652, STALE, read, list none]: `SessionEvent` is lane o4's (`events/session_events.rs`, not written yet): the field names used here (`session_id`, `sequence_number`, `turn_id`, `type_`) are unverified.
  - fact: crates/zc-contracts/src/events/session_events.rs:192. SessionEvent is written
- `crates/zc-contracts/src/events/session_event_retention.rs:11` [R657, STALE, read, list none]: `SessionEvent` and `SessionEventType` are lane o4's (`events/session_events.rs`, not written yet): the field names used here (`type_`, `payload`) are unverified.
  - fact: crates/zc-contracts/src/events/session_events.rs:192. SessionEvent is written (SessionEventType at :226)
- `crates/zc-contracts/src/interfaces/mcp_port.rs:19` [R719, STALE, read, list none]: The shared types come from `zc_shared` (`zcode_protocol`, `official_mcp_auth`, `mcp_apps`; lanes o1-o3, `official_mcp_auth.rs` not ported yet: unverified).
  - fact: crates/zc-shared/src/official_mcp_auth.rs:1. official_mcp_auth.rs is written
- `crates/zc-core/src/agent/read_file_state_hydrator.rs:8` [R885, STALE, read, list none]: The caller selects the active messages (`activeSessionMessages(.., { includeCompactPreservedSegment: false })`: after the last compaction boundary, without its preserved segment, on the active branch) and hands in each assistant message's tool parts as [`HistoricalToolPart`]s in saved order; `session-history-hydrator.ts` is not ported.
  - fact: crates/zc-core/src/agent/session_history_hydrator.rs:1. session-history-hydrator.ts is ported whole there (931 lines, ActiveSessionMessagesOptions)
- `crates/zc-core/src/index.rs:67` [B41, PARTLY, read, list none]: // WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (skeleton)
  - fact: crates/zc-core/src/repl/node_repl_session.rs:1. the session is still missing; the word skeleton is stale (91 lines of types)
- `crates/zc-core/src/mcp/index.rs:8` [R958, PARTLY, read, list none]: The official CUA projection (`officialCuaServerNames`, the `computer-use` names and aliases, `permissionCapabilityGroup`, `modelContentProtection`, the `title` field of `get_app_state`), the host node_repl budget and scope, plugin UI presentation (`pluginId`, `ui`) and provider visibility of app-only tools are not ported: stage 1 has only stdio servers the user declared, no plugins and no MCP Apps
  - fact: crates/zc-core/src/mcp/index.rs:118. officialCuaServerNames, the permission group and the app-only tools are ported on the register_mcp_tools path; the screen path and the CUA title field are not
- `crates/zc-core/src/mcp/index.rs:15` [R959, PARTLY, read, list none]: The executor's timeout race (tool/executor/timeout.ts, not ported) runs inside the handler: the call's token is cancelled after the entry's timeout with the reason `Error: Tool execution timed out after <ms>ms` (what the server receives in `notifications/cancelled`), and the call fails with `Tool execution timed out after <ms>ms`, the text the original's model reads.
  - fact: crates/zc-core/src/tool/executor/timeout.rs:1. not ported is stale: timeout.ts is ported there; mcp/index.rs does not use executor/timeout (grep), so the race still runs inside its handler
- `crates/zc-core/src/mcp/index.rs:23` [R961, PARTLY, read, list none]: The result budget (result-serialization.ts, not ported) is applied by [`serialize_mcp_tool_result`], which the entry's model formatter uses: the entry's `truncate` budget of 50,000 model bytes, head kept, the original's suffix.
  - fact: crates/zc-core/src/tool/executor/result_serialization.rs:1. not ported is stale: result-serialization.ts is ported there; mcp/index.rs does not use it (grep), so its own serialize_mcp_tool_result still applies the budget
- `crates/zc-core/src/memory/recall/index.rs:4` [R994, STALE, read, list none]: Difference: the re-export of `runMemorySelector` waits with it (`memory/recall/selector.rs`: `auxiliaryModelOptions` of `model/auxiliary_model_options.rs`, lanes t1/t3, is a one-line skeleton; request R-T8-5).
  - fact: crates/zc-core/src/memory/recall/index.rs:18. the re-export of run_memory_selector stands in the same file
- `crates/zc-core/src/runtime/deps.rs:14` [R1035, PARTLY, read, list none]: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.rs, hooks/runner.rs, lane t7); `createToolExecutor` (tool/executor/impl_.rs, lane t7), `registerBuiltInTools` (tool/index.rs); `maybeLocalMicrocompactMessages`, `buildDefaultMicrocompactThreshold`, `LocalMicrocompactPolicyConfig` (compact/m
  - fact: crates/zc-core/src/tool/executor/impl_.rs:372. create_tool_executor, register_built_in_tools (tool/handlers/index.rs:186) and the local microcompact items (compact/microcompact.rs:57, 261, 277) exist; deps.rs (lines 14-27) still does not re-export them
- `crates/zc-core/src/runtime/helpers/compact_preservation.rs:7` [R1039, STALE, read, list none]: `SYSTEM_REMINDER_PERSISTED_SOURCES` (system-reminder/source.ts, not ported) is copied here.
  - fact: crates/zc-core/src/system_reminder/source.rs:95. source.rs is ported and defines SYSTEM_REMINDER_PERSISTED_SOURCES; whether compact_preservation.rs still keeps its own copy was not judged
- `crates/zc-core/src/runtime/helpers/compact.rs:5` [R1036, PARTLY, read, list none]: Differences: the functions are generic over [`CompactRuntimeEntry`](super/compact_selection/CompactRuntimeEntry) (the runtime history is not ported).
  - fact: crates/zc-core/src/agent/message_history.rs:289. not ported is stale: the runtime history is written; the functions of this file are still generic over CompactRuntimeEntry
- `crates/zc-core/src/runtime/helpers/compact_selection.rs:7` [R1041, STALE, read, list none]: The runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not ported.
  - fact: crates/zc-core/src/agent/message_history.rs:289. RuntimeMessageEntry is written
- `crates/zc-core/src/runtime/helpers/rewind.rs:7` [R1084, STALE, read, list none]: Not ported (the screen has no conversation rewind and no compaction, so nothing reaches them): `selectCheckpointForMessage`, `selectCheckpointsForMessages`, `selectCheckpointForMessages`, `activeSuffixMessageIdsForRewind`, `buildMessageRewindEvaluationItems`, `buildRewindEvaluationItems`, `formatConversationRewindNoticeBody`, `formatWorkspaceForkAtMessageNoticeBody`, `formatConversationForkNoticeB
  - fact: crates/zc-core/src/runtime/helpers/rewind.rs:307. the named select, suffix, evaluation and notice functions stand in this file (grep, lines 129 to 539)
- `crates/zc-core/src/runtime/helpers/runtime_reminders.rs:5` [R1086, PARTLY, read, list none]: Differences: the runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not ported yet, so the rules read a [`ReminderHistoryEntry`]: what they look at of an entry (attachment or message, its role, its metadata source, the names of its tool calls).
  - fact: crates/zc-core/src/agent/message_history.rs:289. not ported yet is stale: RuntimeMessageEntry is written; this file still reads ReminderHistoryEntry
- `crates/zc-core/src/runtime/methods/compact_active_helpers.rs:5` [R1115, STALE, read, list none]: Differences: `persistCompactTimelineEvent` and `buildCompactSummaryRequestMessages` belong to the runtime and the provider-request builder, which are not ported; the caller of [`super/compact_active/compact_active_conversation`] persists the timeline and builds the request messages.
  - fact: crates/zc-core/src/runtime/methods/compact_active_helpers.rs:177. persist_compact_timeline_event and build_compact_summary_request_messages (:206) are written
- `crates/zc-core/src/runtime/methods/compact_active_helpers.rs:8` [R1116, STALE, read, list none]: `createModelContextExceededFinishError` (model-errors.ts, not ported and not lane t2's) is here.
  - fact: crates/zc-core/src/runtime/helpers/model_errors.rs:67. model-errors.ts is ported and has create_model_context_exceeded_finish_error
- `crates/zc-core/src/runtime/methods/compact_active.rs:13` [R1114, PARTLY, read, list none]: Not ported, because the port's screen has none of them: MCP initialisation, tool search and deferred tools (the tool announcement and discovered tools; `preCompactDiscoveredTools` is always empty), media projection and the media-too-large retry (the screen sends no media), output-token continuation entries, session events, logging and telemetry.
  - fact: crates/zc-core/src/runtime/methods/compact_active.rs:756. media projection for the retry is wired (project_compact_media_for_retry); preCompactDiscoveredTools is still empty (:498); the other parts were not judged
- `crates/zc-core/src/runtime/methods/compact_summary_model_request.rs:11` [R1119, PARTLY, read, list none]: Logical call ids, invocation context, status sink and the fallback's log line are not ported (no telemetry in the port).
  - fact: crates/zc-core/src/runtime/methods/compact_summary_model_request.rs:524. logical call ids, invocation context and a status sink (:285) stand in the runtime module of the same file; the fallback log line was not looked for
- `crates/zc-core/src/runtime/methods/compact_summary_model_request.rs:172` [B52, STALE, read, list none]: /// `isModelContextExceededMarker` (model-errors.ts; that file is not ported and not lane t2's, so the rule is here).
  - fact: crates/zc-core/src/runtime/helpers/model_errors.rs:67. model-errors.ts is ported and has is_model_context_exceeded_marker (:482, grep)
- `crates/zc-core/src/runtime/methods/hooks.rs:307` [B54, STALE, read, list none]: // Tests of the runtime functions (run_*_hooks, inject_*): WAITS ON: AgentRuntime/new.
  - fact: crates/zc-core/src/runtime/agent_runtime.rs:196. AgentRuntime new is written and not gated
- `crates/zc-core/src/runtime/methods/runtime_command_active_loop.rs:29` [B55, STALE, read, list none]: // WAITS ON: persist_subagent_message_command (lane t12), see the arm below.
  - fact: crates/zc-core/src/runtime/methods/subagent_messages.rs:179. persist_subagent_message_command is written; the use line stays gated
- `crates/zc-core/src/runtime/methods/runtime_command_active_loop.rs:63` [B56, STALE, read, list none]: // WHILE GATED (R-T10-12): the `SubagentMessage` arm below WAITS ON subagent_messages/on_runtime/persist_subagent_message_command; until it lands a subagent reply is not removed here and stays queued for the outer drain. This
  - fact: crates/zc-core/src/runtime/methods/subagent_messages.rs:179. persist_subagent_message_command is written; the arm stays gated
- `crates/zc-core/src/runtime/methods/runtime_command_active_loop.rs:96` [B57, STALE, read, list none]: // WAITS ON: crate/runtime/methods/subagent_messages/on_runtime/ persist_subagent_message_command (lane t12). Absent: a subagent reply never
  - fact: crates/zc-core/src/runtime/methods/subagent_messages.rs:179. persist_subagent_message_command is written; the arm stays gated
- `crates/zc-core/src/runtime/methods/subagent_messages.rs:4` [R1222, STALE, read, list none]: Not ported here: `enqueueSubagentMessage` (the runtime command `subagent-message` with its branch generation and priority `next`) and `persistSubagentMessageCommand` (the synthetic user notice of source `subagent_message`).
  - fact: crates/zc-core/src/runtime/methods/subagent_messages.rs:179. persist_subagent_message_command and enqueue_subagent_message (:87) are written
- `crates/zc-core/src/runtime/methods/turn_execution_fallback.rs:497` [B70, STALE, read, list none]: // Test of `apply_execution_selection_fallback`: WAITS ON: AgentRuntime/new.
  - fact: crates/zc-core/src/runtime/agent_runtime.rs:196. AgentRuntime new is written and not gated
- `crates/zc-core/src/runtime/methods/turn_loop.rs:176` [B71, PARTLY, read, list none]: // `refreshOffPeakTurnAfterTakeover(this, state)` is not ported (ruling R-T5-21).
  - fact: crates/zc-core/src/runtime/off_peak/turn.rs:21. refresh_off_peak_turn_after_takeover is written with a body; turn_loop.rs still does not call it
- `crates/zc-core/src/runtime/methods/turn_model_step.rs:962` [B72, STALE, read, list none]: // (WAITS ON: crate/runtime/methods/compact/reactive_compact_after_context_exceeded).
  - fact: crates/zc-core/src/runtime/methods/turn_model_step.rs:1393. the recovery calls reactive_compact_after_context_exceeded (compact.rs:603); no cfg(any()) stands in the file, so the line 961-962 wait is over
- `crates/zc-core/src/runtime/methods/turn_output_token_continuation.rs:6` [R1268, STALE, read, list none]: Not ported yet: the functions over the runtime's request entries and message history (`appendTurnRequestEntries`, `commitAssistantToTurnRequest` and the rest), which need the agent runtime; the chat screen's loop keeps its history as reply parts and appends the continuation prompt itself.
  - fact: crates/zc-core/src/runtime/methods/turn_output_token_continuation.rs:163. append_turn_request_entries and commit_assistant_to_turn_request are written
- `crates/zc-core/src/runtime/methods/turn_step_finish.rs:73` [B74, STALE, read, list none]: // Test of `persist_tool_model_step_finish`: WAITS ON: AgentRuntime/new (over the runtime; the original is two pass-through persists with no value of its own to pin beyond the part shape above).
  - fact: crates/zc-core/src/runtime/agent_runtime.rs:196. AgentRuntime new is written and not gated
- `crates/zc-core/src/runtime/methods/usage_observability.rs:6` [R1281, STALE, read, list none]: Not written yet: `recordModelUsageFact` and `modelUsageId`.
  - fact: crates/zc-core/src/runtime/methods/usage_observability.rs:502. record_model_usage_fact is written; model_usage_id at :650 (grep)
- `crates/zc-core/src/runtime/methods/workspace_checkpoint_persistence.rs:485` [B75, STALE, read, list none]: /// WAITS ON: AgentRuntime/new (agent_runtime.rs, gated; fixture `test_support/test_runtime`).
  - fact: crates/zc-core/src/runtime/agent_runtime.rs:196. AgentRuntime new is written and not gated
- `crates/zc-core/src/runtime/methods/workspace_fork.rs:14` [R1283, STALE, read, list none]: Not ported: `forkWorkspaceAtMessage` (fork at a message, reached only by the protocol server's edit-and-retry, not by the TUI's `/fork <checkpoint>`); the fork itself is the store's (polybius `chat_store.rs`, it needs the session store).
  - fact: crates/zc-core/src/runtime/methods/workspace_fork.rs:294. fork_workspace_at_message is written
- `crates/zc-core/src/runtime/off_peak/model_binding.rs:6` [R1287, PARTLY, read, list none]: The original's module `WeakMap` of bindings is filled only by `OffPeakTicketAuthority`, which is not ported (dynamic credentials, ticket renewal, the per-request ticket record), so the map is always empty and the lookup always answers `None`.
  - fact: crates/zc-core/src/runtime/off_peak/model_binding.rs:30. OffPeakTicketAuthority stands as plain data (ticket id, provider id, error code); dynamic credentials and ticket record are not held; no code that fills a binding map was seen
- `crates/zc-core/src/runtime_task/notification.rs:8` [R1294, PARTLY, read, list none]: the re-exports `formatWorkflowEscalationNotification`, `formatWorkflowProviderStopError`, `formatWorkflowStallNotification` and their input types;
  - fact: crates/zc-core/src/runtime_task/workflow_notification_copy.rs:256. no re-export in notification.rs, but the stated reason is stale: the file is written, not a skeleton
- `crates/zc-core/src/runtime_task/notification.rs:10` [R1295, PARTLY, read, list none]: the table-driven `<error>` block of a workflow run stopped by a provider: when `failure.providerStop` is present the original writes `formatWorkflowProviderStopError`'s block (only `<>&` escaped); here [`format_task_notification`] writes `input.error` as for every other run.
  - fact: crates/zc-core/src/runtime_task/workflow_notification_copy.rs:48. format_task_notification still writes the plain error line; the reason skeleton is stale
- `crates/zc-core/src/subagent/coordinator_response.rs:9` [R1326, STALE, read, list none]: `EnqueueSubagentMessageInput` lives in the original's runtime/types.ts; the runtime is not ported, so the type is defined here.
  - fact: crates/zc-core/src/runtime/types.rs:611. the runtime's types.rs defines EnqueueSubagentMessageInput
- `crates/zc-core/src/subagent/listing.rs:6` [R1329, PARTLY, read, list none]: Difference: the history is the runtime's message entries in the original (`RuntimeMessageEntry`, agent/message-history.ts, not ported); here the caller hands the deltas of the history's `agent_listing_delta` attachments in their order, which is all the original reads of the entries.
  - fact: crates/zc-core/src/agent/message_history.rs:289. not ported is stale: RuntimeMessageEntry is written; the caller of listing.rs still hands deltas
- `crates/zc-core/src/tool/executor/background_task_registry.rs:13` [R1356, PARTLY, read, list none]: NOT PORTED: `runtimeTaskResultText` (a workflow run's serialized product via `serializeWorkflowArtifact`, `executor/workflow_artifact.rs`, an unported file of another lane): no workflow run is tracked here, so the entry's `resultText` is left as it is.
  - fact: crates/zc-shared/src/zcode_protocol_v4/workflow_artifact.rs:35. serialize_workflow_artifact and executor/workflow_artifact.rs (240 lines) are written; runtimeTaskResultText has no fn anywhere (grep)
- `crates/zc-core/src/tool/executor/background_tasks.rs:17` [R1361, PARTLY, read, list none]: NOT PORTED (their tools and ports are not ported): the subagent branch (Agent and Task calls with `async_launched`, `subagentPort` snapshots, the already-notified agent check), the workflow branches (legacy `Workflow` and the workflow run dispatch names: their snapshots, waiters, cancel, the superseded-run suppression, `formatWorkflowTaskNotification` and its origin meta, which need `workflow_arti
  - fact: crates/zc-core/src/tool/executor/background_tasks.rs:554. Agent, Task, Workflow and run dispatch calls are still not tracked; workflow_artifact.rs (240 lines) and workflow_published_artifacts.rs (516 lines), named as needed, are written
- `crates/zc-core/src/tool/executor/permission_capability.rs:8` [R1386, STALE, read, list none]: `resolveToolCallCapabilityFlags` and `resolveRuntimePermissionContext` need the executor's dependencies (not ported); the chat screen builds the context itself.
  - fact: crates/zc-core/src/tool/executor/permission_capability.rs:103. both functions are written over ToolExecutorDeps
- `crates/zc-core/src/tool/executor/permission_input.rs:6` [R1392, PARTLY, read, list none]: `normalizeToolExecutionInput` (tool/input-normalization.ts) and the executor's JSON Schema check (executor/validation.ts) are not ported yet: the input is normalized and checked by the tool's runtime schema (the zod schema the JSON Schema is generated from), and a top-level JSON string is not decoded first.
  - fact: crates/zc-core/src/tool/input_normalization.rs:90. not ported yet is stale: normalize_tool_execution_input stands there (called in executor/call_runner.rs:749) and the schema check at executor/validation.rs:113; permission_input.rs itself calls neither (grep of the executor directory)
- `crates/zc-core/src/tool/executor/permission_response.rs:4` [R1401, STALE, read, list none]: Differences: the failed result of a denial (`createPermissionErrorResult` / `createErrorResult`, executor/errors.ts, not ported yet) is carried as the `CoreError` it is made from ([`PermissionFlowResult/Denied`]); the caller turns it into the call's failure.
  - fact: crates/zc-core/src/tool/executor/errors.rs:170. create_permission_error_result is written
- `crates/zc-core/src/tool/executor/permission_response.rs:6` [R1402, STALE, read, list none]: The responder outcome (`PermissionResponderRaceOutcome` of permission-responder-race.ts, not ported: hooks do not run on the screen) is [`PermissionResponderOutcome`].
  - fact: crates/zc-core/src/tool/executor/permission_responder_race.rs:67. PermissionResponderRaceOutcome is written
- `crates/zc-core/src/tool/executor/result_display.rs:6` [R1405, PARTLY, read, list none]: Not ported yet, so [`create_tool_result_display`] answers `None` for them: Bash (`createBashResultDisplay`, bash-result-display.ts of the command lane), the computer-use, node REPL, workflow, MCP, SendMessage, TaskStop, TaskOutput and RespondToCoordinator displays.
  - fact: crates/zc-core/src/tool/executor/bash_result_display.rs:19. createBashResultDisplay is written; the dispatcher still returns None for Bash; the other displays were not checked
- `crates/zc-core/src/tool/executor/result_display.rs:30` [B80, STALE, read, list none]: // createBashResultDisplay: not ported yet (see the module text).
  - fact: crates/zc-core/src/tool/executor/bash_result_display.rs:19. the function is written; only its call in the dispatcher is missing
- `crates/zc-core/src/tool/executor/result_serialization.rs:12` [R1408, PARTLY, read, list none]: Not ported (see result_content_projection.rs): the `tool_reference` projection and the official CUA frame protection (no ported tool produces either), `appendHookAdditionalContexts` (no hooks run in the port).
  - fact: crates/zc-core/src/tool/executor/result_serialization.rs:345. append_hook_additional_contexts is written; no tool_reference projection or official CUA branch (module note :268)
- `crates/zc-core/src/tool/handlers/bash.rs:18` [R1437, STALE, read, list none]: NOT YET PORTED: `applyBashReadFileStateEffects` (`bash-read-file-state.ts`, outside this brief).
  - fact: crates/zc-core/src/tool/handlers/bash_read_file_state.rs:83. apply_bash_read_file_state_effects is written; no call of it was seen (grep of zc-core)
- `crates/zc-core/src/tool/handlers/create_workflow_source.rs:9` [R1466, STALE, read, list none]: The resolver of the `saved` and `path` sources (`resolveCreateWorkflowInput`, `resolvePathSource`, `describeResolveFailure`, `describeAvailableWorkflows`) calls `resolveSavedWorkflow`, `validateWorkflowArgs` and `listSavedWorkflows` of `saved-workflows/index.ts` (not ported) and `readWorkflowScriptFile` (gated on the same file): gated (lanes/t14/REQUESTS.md R2).
  - fact: crates/zc-core/src/tool/handlers/saved_workflows/index.rs:9. the barrel re-exports resolve_saved_workflow, list_saved_workflows and validate_workflow_args; read_workflow_script_file stands at handlers/workflow_path_source.rs:88 (grep)
- `crates/zc-core/src/tool/handlers/read.rs:4` [R1514, PARTLY, read, list none]: Not ported yet (lanes/t1/STATUS.md): images, videos and PDF documents (`read-image.ts`, `read-video.ts`, `read-pdf.ts` and the image processor port).
  - fact: crates/zc-core/src/tool/handlers/read.rs:152. the Read handler still refuses media files; read_image.rs (408 lines), read_pdf.rs (642) and read_video.rs (318) are written
- `crates/zc-core/src/tool/handlers/read_session_context.rs:10` [R1521, PARTLY, read, list none]: Not ported yet, with the reason: what follows a session the store has.
  - fact: crates/zc-core/src/session_context/topic_archive.rs:58. read_topic_archive stands; the handler does not call it; no transcript cleaning or model extraction was found (grep)
- `crates/zc-core/src/tool/handlers/read_session_context.rs:48` [B94, PARTLY, read, list none]: /// The error of a session the store has: the transcript and topic readers are not ported.
  - fact: crates/zc-core/src/session_context/topic_archive.rs:58. the handler still returns the not-readable error (read_session_context.rs:49); the topic reader is written
- `crates/zc-core/src/tool/handlers/task_output.rs:12` [R1549, PARTLY, read, list none]: NOT PORTED: `formatPersistedModelContent` (`ToolEntry` has no field for it; the screen does not persist large results) and the entry's `outputSchema` beyond the declaration.
  - fact: crates/zc-core/src/tool/handlers/task_output.rs:208. format_persisted_model_content is None (:215, still true); runtime_output_schema is set on the entry (:208)
- `crates/zc-shared/src/highspeed.rs:4` [R1877, PARTLY, read, list none]: docs/PORTING.md section 7 and the lane brief keep no behaviour of Z.ai account features: the constants, the wire schemas and the types other files or the message data need are here; the provider id helpers (`resolveHighspeedProviderId`, `isHighspeedProviderId`, `resolveHighspeedDrawProviderId`) and the private lookup map behind them are not ported.
  - fact: crates/zc-core/src/runtime/methods/session_fork.rs:98. is_highspeed_provider_id stands as a private fn outside zc-shared; resolve_highspeed_provider_id and resolve_highspeed_draw_provider_id found nowhere (grep of crates)

## UNSETTLED after a read

- `crates/zc-cli/src/cli_types.rs:14` [R567, UNSETTLED, read, list t23]: PARTIAL: the members of the commands that are not ported yet.
  - fact: the file holds types of the ported commands; which members are missing needs a member by member comparison with the original, not done
- `crates/zc-core/src/mcp/index.rs:38` [R964, UNSETTLED, read, list none]: Still not carried on that path: the CUA `title` input field, the CUA and host node_repl result budgets, the node_repl `system` scope.
  - fact: header lines 38 and 39 are the newest statement; no name of the three items can be searched and the code was read only at lines 110 to 159

## NOT REACHED: no verdict (row ids, in the order of importers then file)

