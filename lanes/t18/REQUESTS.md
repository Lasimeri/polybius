# Lane t18 requests to other lanes

## R-T18-1 (lane t2, `crates/polybius/src/chat_store.rs`)

`ScreenStore` keeps its `Arc<SqliteSessionStore>` private (`store: Arc<SqliteSessionStore>`,
chat_store.rs line 670). The runtime path needs the same connection as its `session_store`
(`CreateAgentRuntimeInput::session_store: Option<Arc<dyn SessionStorePort>>`) so that runtime
turns are saved in the database the screen opened, without a second connection to the same
file. Request: a read-only accessor on `ScreenStore`, for example
`pub fn sqlite(&self) -> Arc<SqliteSessionStore> { self.store.clone() }`, with no other change.
Until then `chat_runtime` passes `None` and runtime turns are not saved.

## R-T18-2 (lane t16, `crates/zc-tui`)

`SessionEventApplierInput::copy(&self) -> &'static TuiCopy` names a type of `zc-i18n`, which
polybius has no dependency edge to (and lanes may not edit manifests). Request: a re-export in
zc-tui, for example `pub use zc_i18n::types::TuiCopy;` in `app_locale.rs`, so that a host crate
can implement `SessionEventApplierInput` and run `SessionEventApplier::apply_event` (with
`setLastEvent`). Until then `chat_runtime_events::RuntimeView::apply` runs the same pipeline
from the public pieces (`is_main_session_event`, `remember_session_event`,
`apply_session_event_to_state` with the default copy) and has no `setLastEvent`.
