# Lane a1 status (zc-dwf, zc-adapters network/ device/ storage/)

Where I am: storage session store complete and verified against the reference DB (tests 1-3
green, 45 storage tests); next session_store.rs barrel, storage/index.rs,
workspace_hook_trust_store.rs, then network/ and device/.

| file | state |
|---|---|
| zc-dwf/src/index.rs | done (journal/run types only; engine stays JS) |
| zc-dwf/src/projections.rs | not ported: re-exports only the JS analyzer projections, no Rust consumer (PORTING 7) |
| zc-dwf/src/runtime/index.rs | not ported: harness and child protocol, both ends JS under bun (PORTING 7) |
| storage/session_store/errors.rs | done |
| storage/session_store/rows.rs | done (row shapes + node:sqlite layer, see API.md) |
| storage/session_store/json.rs | done |
| storage/session_store/paths.rs | done |
| storage/session_store/options.rs | done (+ Rust-only `clock`) |
| storage/session_store/migrations/*.rs (4) | done; all 24 checksums equal the reference DB |
| storage/session_store/migration_runner.rs | done (fresh migrate, no-op check, lock timeout tested) |
| storage/session_store/codecs.rs | done |
| storage/session_store/sqlite_session_store.rs | done (tests 1-3 live here) |
| repositories/sessions.rs, debug.rs, messages.rs, session_entries.rs, todos.rs, local_settings.rs, input_history.rs, session_inputs.rs, permission_full_access.rs, usage.rs | done (round trips) |
| repositories/script_workflow_codecs.rs, script_workflow_runs.rs, script_workflow_activities.rs | done (round trips) |
| repositories/dwf_journal*.rs (7) | done (round trips incl. report stripping, paging, fields) |
| storage/session_target.rs | done (round trips) |
| storage/fs_fault_injection.rs | done |
| permission_full_access.rs | done; no dedicated round trip (covered by compile + shared helpers) |
