# Lane s08 status

Files (16, zc-shared). One line per file: done / unverified: why / not ported.

| file | state |
|---|---|
| hooks.rs | in progress |
| conversation_share_tool_presentation.rs | in progress |
| workspace_session_restore.rs | in progress |
| background_task_notifications.rs | in progress |
| zcode_persisted_message_merge.rs | in progress |
| zcode_api_retry_status.rs | in progress |
| zcode_network_debug_status.rs | in progress |
| tool_plan_adapter.rs | in progress |
| task_realtime.rs | in progress |
| automation_types.rs | in progress |
| off_peak_types.rs | in progress (zai? file) |
| feedback.rs | in progress |
| desktop_menu.rs | in progress |
| zcode_task_types.rs | in progress |
| git.rs | in progress |
| permission_request_preview.rs | in progress |

## Method

zc-shared does not compile as a whole while other lanes are mid-work (175 errors at the start,
none in s08 files). Every s08 file is checked with `sh lanes/s08/harness/run.sh` (entry
`lanes/s08/harness/s08_harness.rs`): the real s08 files plus real foreign files that compile on
their own, and stand-ins (`stub.rs`) for the rest. See the harness header for the list.
