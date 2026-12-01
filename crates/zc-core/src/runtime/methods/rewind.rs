//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/rewind.ts` (391 lines).
//!
//! The part the original TUI reaches, `/rewind`, `/rewind latest` and `/rewind <checkpoint>`
//! (`executeRewindCommand` status and workspace actions, `formatRewindStatus`,
//! `rewindWorkspaceToCheckpoint`), is built in polybius `chat_store.rs`
//! (`ScreenStore::rewind_status`, `TurnRecorder::rewind`): it needs the session store, which
//! zc-core's runtime port does not have, on top of `runtime::helpers::rewind` and
//! `runtime::methods::workspace_fork` (with the coordinator's D9.3 check). Not ported: the
//! message and cascade-message actions and `finishUnavailableRewind`'s event (the screen has no
//! conversation rewind and no session event log).
