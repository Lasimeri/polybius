# Lane a1: public surface and decisions (zc-dwf, zc-adapters storage / network / device)

## zc-dwf (`crates/zc-dwf/src/index.rs`)

Only the journal and run vocabulary of `@zcode/dynamic-workflow` (the engine stays JavaScript):
`InstanceRef`, `ActorRef`, `PersonaSpec`, `Violation`, `Caps`, `ProviderStopDetails`,
`WorkflowErrorCode` (known codes + `Other(String)`), `WorkflowErrorJson` (+ `extra`),
`AskStats`, `AskProgress`, `NodeKind`, `WorldReadInput`, `NodeOutcome`, `RunStatus`,
`RunStopReason`, `RunEvent` (JSON object newtype, producer key order kept, `type_()`),
`RunRecord`, `ActorRecord`, `NodeRecordStatus`, `NodeRecord`, `StoredEvent`,
`RunSettlementRecord`, `JournalStoreError { name, message }`, `trait JournalStorePort`
(blocking, `Send + Sync`), `ListFilter<T> { All, Only(Vec<T>) }` (reads/writes `"all"` or an
array), `ReportItems { All, Limit(n) }`, `ListNodesOptions`, `GetNodeOptions`,
`ListActorsOptions`, `ListEventsOptions`, `ALL_EVENTS`, `NODE_KINDS`, `NON_REPORT_NODE_KINDS`.
`result?: unknown` fields are `Option<Value>`; `Some(Value::Null)` is a present `null`.
`projections.rs` and `runtime/index.rs` are not ported (JS analyzer / harness only).

## The node:sqlite layer (`storage/session_store/rows.rs`)

- `SqliteDb` = `DatabaseSync`: `open(path, timeout_ms, read_only)`, `exec`, `get`, `all`, `run`
  (returns `RunResult { changes, last_insert_rowid }`, discards returned rows),
  `is_transaction`, `immediate(|| ..)` (the `begin immediate` / `commit` / `rollback` block),
  `recover_error` (restores an SQLite error that crossed `zc_shared`'s `SqliteConnection`).
  Implements `zc_shared::sqlite_migrations::contract::SqliteConnection`.
- Open flags `READ_WRITE | CREATE` (no URI), `busy_timeout` = the `timeout` option, foreign keys
  on, double-quoted strings off for DDL and DML (the `DatabaseSync` defaults).
- `SharedDb` (`Arc`): the one connection of a store behind a mutex, taken for each operation and
  for whole transactions; shared with the dwf journal store. `close()` / `is_open()`; use after
  close is the Error "database is not open".
- `Row`: columns in statement order; `text`, `opt_text`, `int`, `opt_int`, `num`, `opt_num`,
  `json`; a missing column or wrong type is a `TypeError`.
- Parameters: `sql_params![..]` over `IntoSql` (`&str`, `String`, `i64`, `f64`, `Option<_>`,
  `SqlValue`). Value mapping:
  - INTEGER <-> `i64` (all 64 bits; node:sqlite throws beyond 2^53). `int()` also accepts an
    integer-valued REAL (both are a JS number).
  - Numbers are bound as INTEGER when integral, REAL otherwise (node binds every number as a
    double; all numeric columns written have INTEGER affinity, so the stored values are equal).
  - NULL <-> `None` / `SqlValue::Null`; `undefined` never reaches SQLite (the TS maps it to null).
  - BLOB <-> `Vec<u8>`. Booleans are written as 0 / 1 as in the TS.
  - JSON text columns: written with `zc_json::stringify` (byte-identical to `JSON.stringify`, key
    order kept), read with `serde_json` (`preserve_order`). `encodeJson` = `json::encode_json`
    (null/undefined -> SQL NULL), `decodeJson` = `json::decode_json` ("" and NULL -> absent).
- Errors: `StorageError { Cancelled, Sqlite(SqliteError{message, errcode, errstr}),
  Migration(SqliteSessionMigrationError), Error{name, message} }`, `From` into `PortError`,
  `JournalStoreError`, `SharedError`.

## Store (`storage/session_store/sqlite_session_store.rs`)

`SqliteSessionStore::open(&SqliteSessionStoreOptions, Option<&AsyncSqliteMigrationOptions>)`,
`open_startup`, `create_sqlite_session_store`, `open_startup_sqlite_session_store`,
`get_default_session_db_path`. Implements `SessionStorePort` (every optional method,
`implements()` = true), `InputHistoryStorePort`, `LocalSettingStorePort`,
`ScriptWorkflowStorePort`, `UsageStorePort`; inherent methods for the TS-only extras
(`workflow_journal_store() -> Arc<SqliteDwfJournalStore>`, `debug_migration_ids`,
`debug_counts`, `get_database_path`, `close`, `migration_result`).
`SqliteSessionStoreOptions.clock` (Rust only) drives every `Date.now()`.
`SqliteDwfJournalStore` implements `zc_dwf::JournalStorePort` and
`DwfRunIntrospectionQueries`, plus `list_non_terminal_runs`, `list_runs_by_parent_session`.

Startup policy kept exactly: `pragma busy_timeout = 25` during migration, WAL switch, migration
kind inspection, `begin immediate` with exponential backoff 10 ms .. 200 ms up to the deadline
(default 1 h, `startupLockTimeoutMs` 5 s when opened with defaults), `pragma busy_timeout = 5000`
afterwards; checksum mismatch / lock timeout / classified failures as
`SqliteSessionMigrationError` with the TS messages; backups in `<dataRoot>/backup`.

## Verified on disk

- Schema of a fresh database == reference (`sqlite_master` rows as text, ledger ids, checksums,
  app versions, order).
- Reference database: opens with no migration applied, schema and ledger unchanged, every row
  decodes; parts, entries and the assistant message re-save byte for byte; the two user messages
  differ in key order only (REQUESTS.md 1).

## Network / device

`network::http_config` (proxy / NO_PROXY / CA resolution), `network::subprocess_env`
(`apply_network_egress_env` over `EnvRecord`), `network::incoming_response`
(`IncomingResponse`, `UnsupportedHttpStatusError`), `network::proxy_fetch`
(`NetworkFetch` = blocking closure over `zc_net::fetch`; one client per proxy URL).
`device::process_probe` (`create_process_probe` -> `ProcessProbe`), platform readers,
`device::cli_device_mid::ensure_cli_device_mid`.
