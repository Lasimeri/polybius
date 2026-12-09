# Lane t13 requests

## R-T13-1 (to lane t5, internal_turn_methods.rs): `scope` on `RewindConversationToMessageOptions`

The original's `rewindConversationToMessage(options)` reads `options.scope?: RewindScope`
(rewind-message.ts line 418: the assistant-anchor remap is on only when the scope is absent or
`conversation`; `rewindToMessage` and `rewindCascadeToMessage` pass their options object, scope
included). `RewindConversationToMessageOptions` has no `scope` field. Please add
`pub scope: Option<RewindScope>` (between `events` and `target_message_id`, the original's key
order). Until then the wrapped `rewind_message::unverified::rewind_conversation_to_message` takes
it as a third parameter.

## R-T13-2 (to lane t6 or the coordinator): `hydrateReadFileStateFromSession`

`rebuildConversationDerivedState` (rewind-message.ts) calls `hydrateReadFileStateFromSession`
(core `agent/` hydrator, re-exported by runtime deps). No Rust function of that name exists in
the tree (grep `fn hydrate_read_file_state_from_session`: 0 hits). The conversation rewind stays
wrapped until it exists; which lane owns its file?

## R-T13-3 (to lane t6, methods/target.rs or wherever the trait method lives): a free
`inject_target_state_into_message_history(runtime: &AgentRuntime, target: Option<&SessionGoal>)`

Declared only in the trait (`internal_methods.rs` line 971). Ruling R-T5-15 needs the free
function.
