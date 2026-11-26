# Lane a1 status (zc-dwf, zc-adapters network/ device/ storage/)

Where I am: all 50 files written; 48 done, 2 not ported by design (zc-dwf barrels of JS-only
code). Checks: `./x mine` 0 diagnostics, `./x clippy-mine` 0 findings, `./x fmt-mine` clean,
`./x test -p zc-dwf -p zc-adapters` 67 + 5 passed.

| file | state |
|---|---|
| zc-dwf/src/index.rs | done (journal/run types only; engine stays JS) |
| zc-dwf/src/projections.rs | not ported: re-exports only the JS analyzer projections, no Rust consumer (PORTING 7) |
| zc-dwf/src/runtime/index.rs | not ported: harness and child protocol, both ends JS under bun (PORTING 7) |
| network/http_config.rs | done |
| network/subprocess_env.rs | done |
| network/incoming_response.rs | done (zc_net response instead of Node IncomingMessage) |
| network/proxy_fetch.rs | done; unverified against a live proxy (no network allowed) |
| device/process_probe_shared.rs | done |
| device/process_probe_linux.rs | done (fake /proc + this process sampled) |
| device/process_probe_darwin.rs | done; unverified on macOS (parsing tested on fixtures) |
| device/process_probe_windows.rs | done; unverified on Windows (parsing tested on fixtures) |
| device/process_probe.rs | done |
| device/cli_device_mid.rs | done |
| storage/session_store/errors.rs | done |
| storage/session_store/rows.rs | done (row shapes + node:sqlite layer, see API.md) |
| storage/session_store/json.rs, paths.rs, options.rs | done |
| storage/session_store/migrations/*.rs (4) | done; all 24 checksums equal the reference DB |
| storage/session_store/migration_runner.rs | done (fresh migrate, no-op check, lock timeout tested) |
| storage/session_store/codecs.rs | done |
| storage/session_store/sqlite_session_store.rs | done (tests 1-3) |
| storage/session_store/session_store.rs | done |
| repositories/sessions, debug, messages, session_entries, todos, local_settings, input_history, session_inputs, usage | done (round trips) |
| repositories/permission_full_access.rs | done; no DB round trip of its own (compiles, shares tested helpers) |
| repositories/script_workflow_codecs, script_workflow_runs, script_workflow_activities | done (round trips) |
| repositories/dwf_journal, _codecs, _reads, _pages, _fields, _artifacts, _introspection | done (round trips) |
| storage/session_target.rs | done (round trips) |
| storage/fs_fault_injection.rs | done |
| storage/workspace_hook_trust_store.rs | done (grant/revoke/touch/compact/corrupt/lock tests) |
| storage/index.rs | done (artifact store file round trip) |

TS tests (adapters/tests): ported `session-store-model-selection-codec.test.ts` (all cases, in
codecs.rs). Not ported, covered only by the lane's own round trips above: the node:sqlite-backed
suites `session-store.test.ts` (3,270 lines), `dwf-journal-store.test.ts` (1,998),
`usage-query.test.ts`, the migration suites (`async-migration-startup`, `frozen-migration-startup`,
`migration-crash-recovery`, `official-glm-selection-migration`, `provider-database-migration`,
`session-database-identity-migration`, `session-migration-boundaries`,
`session-model-selection-migration`, `session-reasoning-repair-migration`),
`workspace-hook-trust-store*.test.ts`, `tool-artifact-store.test.ts`, `process-probe.test.ts`.
Pinned values: lanes/a1/pin_values.ts.
