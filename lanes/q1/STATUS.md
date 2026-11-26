# Lane q1 status (integration lane of wave 1: zc-shared, zc-provider, zc-provider-node, zc-contracts, zc-i18n)

Where I am: step 3 proof passes: `./x clippy --all-targets` over the five crates zero findings;
`./x test --no-fail-fast` zc-shared 831, zc-contracts 313, zc-provider 53, zc-provider-node 31,
zc-i18n 10, 0 failed. Ported TS tests: zcodeProtocolV4Telemetry (1 test, command.rs),
zcodeProtocolV4CommandQuery (3 tests: command.rs, input_intent.rs, snapshot.rs),
zcodeProtocolV4Command (38 tests, command.rs `typescript_command_tests`),
zcodeProtocolV4WorkflowRunsReducer first describe block (15 tests / 16 cases, TS lines 65-317,
workflow_runs_reducer.rs `typescript_reducer_tests`). Final proof: clippy 0 findings; tests
zc-shared 846, zc-contracts 313, zc-provider 53, zc-provider-node 31, zc-i18n 10, 0 failed.

NOT DONE: zcodeProtocolV4WorkflowRunsReducer.test.ts from line 318 on (lineage block onward,
123 `it` / `it.each` blocks) is not ported; next session continues in
`typescript_reducer_tests` with the same helpers (ProgressLog, reduce_all, step, as_json).

## Other crates (this session)

- zc-contracts: clippy fixed (ExecutionEvent::Completed.result and SessionGoal snapshot target
  boxed; Copy clone; next_back; needless borrow; test type alias); four structs back to
  `#[derive(Debug)]` (ModelToolExecutionContext, ModelRequest, RefreshRuntimeHeadersInput,
  ModelRequestAuthSourceInput; the `cancel_state` helper is gone); model/image_media.rs back to
  the TypeScript pattern with the `i` flag (r1 fixed zc-regex; tests incl. KELVIN SIGN green).
- zc-shared source_server/connection_log.rs back to the TypeScript patterns (secret token
  lookbehind/lookahead, quoted header lookahead); tests green.
- zc-provider, zc-provider-node, zc-i18n: clippy clean, tests green, no change needed.

TS source: /path/to/polybius-dev/Source_Examples/ZCodium.

## zc-shared, q1 half: all 100 header files ported (complete, with tests, all passing)

Ported in the last two sessions, beyond the earlier list: remote_workspace_identity,
help_app_config, force_update, background_task_notifications, automation_types, off_peak_types,
feedback, desktop_menu, git, permission_request_preview, conversation_share, channels.

Deviations (docs/PORTING.md conventions otherwise followed):
- endpoint_hostname.rs rewritten over zc_net::url::Url (hand-written parser removed).
- sqlite_migrations/* written against the `SqliteConnection` trait; backup.rs has no statfs
  free-space pre-check (REQUESTS.md).
- rewards_bridge: installRewardsPageBridge (browser main-world JS) not ported.
- localeCompare: ICU root order approximations pinned (pin_compat.ts, pin_locale.ts);
  force_update uses the same approximation for prerelease identifiers (not pinned).
- automation_types / off_peak_types reuse the protocol module's enums of the same name and
  literals (ZCodeAutomationIntervalUnit, ZCodeAutomationLifecycleStatus,
  ZCodeAutomationMonthlyMode, ZCodeOffPeakTaskStatus) so the crate root globs stay unambiguous.
- channels.rs: name objects are enums (pinned, pin_channels.ts, 302 rows); per-entry Chinese
  comments of ServiceChannels / PlatformChannels / HostMessageTypes / HostResponseTypes are not
  carried; PlatformChannelMap (type-level only) is PLATFORM_CHANNEL_MAP of TS type text (122
  rows, generated from the source).
- desktop_menu.rs tables generated from the TS (U+200C as escapes), pinned by pin_menu.ts.
- help_app_config: the reader blocks; concurrent reads of one URL share the request via a
  condvar slot; untested against a live fetch (only the audited no-fetch path and merge rules).

## Fixes in files of other lanes (zc-shared)

- errors.rs: `SharedError::Schema(Box<SchemaError>)`, `SharedError::Api(Box<ApiError>)`
  (q2 request 1; clippy result_large_err).
- feedback_privacy.rs: str slice at a non-char boundary (panic on CJK text) -> byte compare.
- browser_use/commands.rs: f64 fields serialized as `0.0` -> js_number / js_number_opt (36
  fields); test row "a//b.webm" moved from rejected to accepted: the TypeScript accepts it
  (`split(/[\\/]+/u)` merges separators; pinned by lanes/q1/pin_recording_path.ts); rows
  "a/./b.webm" and "a/b/" (pinned rejected) added.
- zcode_protocol/index.rs: check_tool_result_display re-adds issues with
  `IssueSpec::from_issue(&issue).path(path)` (the `{...issue, path}` spread; r1's fix);
  `refinements_match_the_reference` passes.
- clippy, 21 findings fixed, no `#[allow]`: large variants boxed (Box<T> serializes as T, wire
  shape unchanged; Option<T> fields became Option<Box<T>>): assistant_presentation ToolCall,
  bots/bridge Delivery, node_repl_broker Execute + Success, highspeed execution, marketing_touch
  Banner + Popup, update Available.release_notes, web_remote_control SaveMcpToUserDirectory,
  legacy_types Timeline, snapshot PendingInteractionPayload (all three), wire Complete +
  Fragment, zcode_task_types TaskListChanged; type aliases in sqlite_migrations/contract.rs;
  is_multiple_of (oauth, mcp_apps/sampling); collapsed if (mcp); constant assertion as const
  (verification_policy); `== "ready"` (rewards_bridge); needless borrow (conversation_share).

## Notes for later

- zc-contracts model/image_media.rs spells a case-insensitive pattern as `[Dd][Aa]...` (zc-regex
  defect, fixed by r1); reverting to the flag is step 2.
