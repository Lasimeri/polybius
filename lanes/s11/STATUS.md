# Lane s11 status

44 files of `zc-shared` (3,743 TS lines). State per file (`done`, `unverified: why`, `not ported: why`).
Started: 2026-11-25. Nothing finished yet.

Design decision recorded early: `sqlite-migrations/*` runs on `DatabaseSync` (`node:sqlite`); zc-shared
has no SQLite dependency and no Cargo.toml edit is allowed, so the port is written against two small
traits (`SqliteConnection`, `SqliteOpener`) in `sqlite_migrations/contract.rs`; the crate that owns
`rusqlite` implements them (see lanes/s11/REQUESTS.md).

| file | state |
|---|---|
| request_security_edition/policy.rs | pending |
| zcode_protocol/trace.rs | pending |
| zcode_protocol_v4/fork.rs | pending |
| zcode_protocol_v4/workflow_command_rejections.rs | pending |
| sqlite_migrations/backup_volumes.rs | pending |
| zcode_protocol_v4/workflow_artifact.rs | pending |
| web_remote_relay/domain/retry.rs | pending |
| zcode_protocol_v4/shared_context_import.rs | pending |
| request_security_edition/verification_policy.rs | pending |
| zcode_protocol_v4/attachment_faults.rs | pending |
| zcode_protocol_v4/workspace_config.rs | pending |
| sqlite_migrations/contract.rs | pending |
| sqlite_migrations/legacy.rs | pending |
| zcode_protocol_v4/workflow_workspace.rs | pending |
| web_remote_relay/contract.rs | pending |
| zcode_protocol_v4/create_session_config.rs | pending |
| zcode_protocol_v4/session_config.rs | pending |
| web_remote_relay/adapters/heartbeat.rs | pending |
| sqlite_migrations/table_snapshot.rs | pending |
| source_server/connection_errors.rs | pending |
| source_server/compatibility.rs | pending |
| web_remote_relay/index.rs | pending |
| zcode_protocol_v4/cua_permission.rs | pending |
| sqlite_migrations/backup.rs | pending |
| sqlite_migrations/restore.rs | pending |
| sqlite_migrations/runner.rs | pending |
| zcode_protocol_v4/workflow_runs_artifacts.rs | pending |
| zcode_protocol_v4/wire_reassembly.rs | pending |
| zcode_protocol_v4/wire_codec.rs | pending |
| source_server/index.rs | pending |
| zcode_protocol_v4/workflow_runs_lineage.rs | pending |
| sqlite_migrations/index.rs | pending |
| zcode_protocol_v4/workflow_run_settings_command.rs | pending |
| zcode_protocol_v4/workflow_runs_tables.rs | pending |
| zcode_protocol_v4/workflow_runs_actor_status.rs | pending |
| zcode_protocol_v4/workflow_runs_entries.rs | pending |
| zcode_protocol_v4/workflow_runs_unlisted.rs | pending |
| zcode_protocol_v4/workflow_runs_node_progress.rs | pending |
| zcode_protocol_v4/workflow_runs_concurrency.rs | pending |
| zcode_protocol_v4/workflow_row_meta.rs | pending |
| zcode_protocol_v4/wire_assembler.rs | pending |
| zcode_protocol_v4/workflow_runs_actor_session.rs | pending |
| zcode_protocol_v4/workflow_runs_phases.rs | pending |
| zcode_protocol_v4/telemetry.rs | pending |
