# Lane t3 requests (files lane t3 does not own)

1. DONE by lanes/t3/API.md (coordinator: lanes/t1/API.md sections 4 to 6 may point there). The
   permission seam changed in stage 1: `ToolPermissionAnswer::Ask(PermissionAsk)`,
   `ApprovalPrompter::ask(&self, request, ask, cancel)`, the screen's prompter
   `chat_approval::ScreenPrompter`, `chat_view::BottomPanel` rows `PanelRow { text, role, height }`.
2. Lane t2: when `tool/executor/bash_result_display.rs` is ported, the Bash branch of
   `tool/executor/result_display.rs::create_tool_result_display` (lane t3) should call it; until
   then it answers `None` for Bash (the terminal UI draws only file diffs, so the screen does not
   change).
3. Coordinator, `crates/polybius/src/main.rs` (repair 5 of lane t3's brief): the version line
   still reads `polybius X (Rust port of ZCodium: foundations and the interim chat screen)` and the
   module text calls `polybius chat` "the interim chat screen, a direct conversation with one
   model". Proposed: `polybius X (Rust port of ZCodium: the chat screen with ZCodium's agent loop
   and tools)` and "the chat screen: ZCodium's agent loop and tools over the OpenAI
   chat-completions wire format (see `chat.rs`)". The usage text, `/system`, `--check`, the empty
   screen and the sidebar are fixed in lane t3's files (the home file is "instructions", sent as
   the user's default instructions; `--system` is the custom system prompt).
5. Lane t2 (2026-11-30): two zc-core tests of lane t2's files fail against lane t2's own newer
   parser, which now reads `rm -fr ~` / `cd x && rm -rf y` as the original does:
   `tool::handlers::bash::tests::guarded_mode_asks_for_dangerous_commands` (expects
   `safety.bash.unread-command`, gets `safety.bash.remove-critical-path`) and
   `tool::handlers::guarded::command::tests::commands_beyond_the_simple_subset_are_unsupported_for_now`
   (expects `Unsupported`, gets `Matched remove-critical-path 0..14`). Lane t3 updated its own
   expectation in `chat_tools::tests::the_four_modes_decide_as_the_original` to the original's
   rule.
4. Lane t2's R1 and R2 (lanes/t2/REQUESTS.md) are done in `chat_tools.rs`: a handler result that
   arrives after the cancel is the entry's cancellation message (error result); `is_error_output`
   has the original's Bash branch (probe lanes/t3/tool_result_error_probe.ts, 15 rows). R3 was
   done in the first block (`outputPreview.text`).
6. Coordinator (2026-12-01, optional), `crates/zc-contracts/src/skills/index.rs`: in
   `SkillMetadata` declare `plugin_id` before `plugin_name`. The original's adapter builds the
   object as `...(root.pluginId ? { pluginId } : {}), pluginName, qualifiedName`, so its JSON
   carries `pluginId` first (lanes/t3/skill_probe.ts, `plugin namespaced` line); the port's
   serialization puts `pluginName` first. Only key order; no model-visible text uses it. The test
   `skills::index::tests::a_plugin_root_is_named_as_the_original_names_it` compares that case by
   value until then.
7. Coordinator (2026-12-01, optional): four copies of an ICU `localeCompare` approximation exist.
   zc-shared plugin_store_ordering.rs already has the same punctuation order as the pinned
   table (lanes/t3/skill_order_probe.ts); runtime_env.rs knows only `_`, which is complete for
   environment variable names; lane t3's zc-adapters skills/index.rs and zc-core
   context/sections/skills.rs now carry the pinned 95-character table (they ordered punctuation
   by code point before: `a-b` before `a_b`, `a.b` before `a:b`, both opposite to ICU). One
   shared helper in zc-shared would replace the copies; no behaviour depends on it.
8. Coordinator (2026-12-01, optional), `crates/zc-bootstrap/src/zcode_protocol/interaction_broker.rs`
   (not lane t3's): the plan approval of the protocol broker (`createExitPlanModeApprovalQuestion`,
   `planApprovalResponseToBrokerResult`, `normalizePlanApprovalAnswer`, `normalizeAnswerValue`)
   is ported in `polybius::chat_approval` for the screen's plan review. When the broker file is
   ported, these four belong there and the screen should call them; the pinned cases are in
   `chat_approval::tests::the_plan_review_answers_as_the_original_broker`
   (lanes/t3/plan_review_probe.ts).
