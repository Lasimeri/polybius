# Lane a1 requests

1. zc-contracts (owner of `interfaces/session_store_port.rs`): user messages do not re-save in the
   key order of the database. Measured on the reference database
   (ref/home/.zcodium/cli/db/db.sqlite, test
   `storage::session_store::sqlite_session_store::reference_tests::reference_database_reads_back_without_changes`):
   the TypeScript writers put the keys of the two user messages in two different orders
   (`role,time,agent,contextSnapshot,semantics,anchor,tools,...` and
   `role,time,agent,metadata,semantics,anchor,source,synthetic,tools,visibility,...`), while
   `UserMessageInfo` serializes in declaration order (`...,agent,modelSelection,system,tools,
   contextSnapshot,synthetic,source,visibility,semantics,anchor,metadata`). Values are equal;
   the bytes of `message.data` after a read-modify-write differ from what the TypeScript would
   write. The assistant message, all parts and all entries re-save byte for byte. No single
   struct order can match both writers; keeping the producer order would need the message types
   to carry their original key order (for example an order-preserving raw object next to the
   typed view). No action is possible inside lane a1's files.

2. zc-libs (`fsx.rs`): please make the private `is_process_alive(pid)` (`kill(pid, 0)`) public.
   `storage/workspace_hook_trust_store.rs` and `device/cli_device_mid.rs` need `process.kill(pid,
   0)` and may not use `unsafe`; they check `/proc/<pid>` instead (Linux only, and blind to
   `hidepid` mounts).
