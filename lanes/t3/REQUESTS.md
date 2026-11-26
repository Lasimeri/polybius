# Lane t3 requests (files lane t3 does not own)

1. lanes/t1/API.md, sections 4 and 5 (coordinator): the permission seam changed in stage 1.
   `ToolPermissionAnswer::Ask(PermissionAsk)` (reason, rule_id, risk_level, side_effect_scope,
   approval_mode) replaces the unit `Ask`; `ApprovalPrompter::ask(&self, request, ask, cancel)`;
   `DefaultModeGate` (ZCodium build mode, project allow rules) replaces `ReadOnlyGate`; the
   screen's prompter is `chat_approval::ScreenPrompter`, the panel `chat_approval::bottom_panel`,
   and `chat_view::BottomPanel` rows are `PanelRow { text, role, height }` with a `status` text.
2. Lane t2: when `tool/executor/bash_result_display.rs` is ported, the Bash branch of
   `tool/executor/result_display.rs::create_tool_result_display` (lane t3) should call it; until
   then it answers `None` for Bash (the terminal UI draws only file diffs, so the screen does not
   change).
