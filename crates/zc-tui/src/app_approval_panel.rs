//! Port of `apps/zcode-cli/packages/tui/src/app-approval-panel.tsx`: the approval panel that
//! takes the place of the input box while a tool call waits for the user.
//!
//! The React component becomes its content: [`approval_panel`] returns the title, the border
//! colour, the box height (border and one cell of padding all round: four rows, plus the rows)
//! and the rows, each with its colour and the screen rows it takes when word-wrapped to the
//! content width; [`approval_panel_node`] is its element tree. A prompt with a question state (AskUserQuestion) is
//! drawn by the question panel (`app_question_panel::question_panel`) instead: the TypeScript
//! component returns that panel, here the caller picks it, as the two views differ in shape.

use zc_term::node::Node;

use crate::app_approval::{
    ApprovalPermissionScopeKind, approval_decision_label, approval_permission_scopes,
    approval_request_description, decisions_for_approval, is_official_cua_project_approval,
    preview_permission_input,
};
use crate::app_components::{cells, panel_node, text_node};
use crate::app_model::ApprovalPrompt;
use crate::app_terminal_width::{truncate_display, word_wrapped_line_count};
use crate::theme::PaletteColor;

/// Rows of the box around the content: the border and one cell of padding, above and below.
pub const APPROVAL_PANEL_CHROME_ROWS: usize = 4;
const APPROVAL_FALLBACK_CONTENT_WIDTH: usize = 80;
const APPROVAL_MIN_CONTENT_WIDTH: usize = 8;
const APPROVAL_PREVIEW_MAX_CELLS: usize = 120;

/// The palette colour of a row or of the border.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalRowTone {
    /// `palette.warning` (the reason and the border).
    Warning,
    /// `palette.muted` (the input, the scopes, the help).
    Muted,
    /// `palette.accent` (the selected decision).
    Accent,
    /// `palette.text` (the other decisions).
    Text,
}

impl ApprovalRowTone {
    /// The key of the palette.
    pub fn color(self) -> PaletteColor {
        match self {
            ApprovalRowTone::Warning => PaletteColor::Warning,
            ApprovalRowTone::Muted => PaletteColor::Muted,
            ApprovalRowTone::Accent => PaletteColor::Accent,
            ApprovalRowTone::Text => PaletteColor::Text,
        }
    }
}

/// One row of the panel (`ApprovalTextRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalTextRow {
    /// The colour.
    pub fg: ApprovalRowTone,
    /// The screen rows the text takes, word-wrapped to the content width.
    pub height: usize,
    /// The React key (`reason`, `input`, `scope-0`, a decision, `help`).
    pub key: String,
    /// The text.
    pub text: String,
}

/// What the panel draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalPanelView {
    /// The title in the top border: `Approval required: <tool>`.
    pub title: String,
    /// The border colour.
    pub border: ApprovalRowTone,
    /// The height of the box: the chrome rows plus the rows' heights.
    pub height: usize,
    /// The rows, top to bottom.
    pub rows: Vec<ApprovalTextRow>,
}

/// The panel of the first approval of the queue, laid out for `content_width` columns of text
/// (`None` or a non-finite width: 80; at least 8).
pub fn approval_panel(approval: &ApprovalPrompt, content_width: Option<f64>) -> ApprovalPanelView {
    let row_content_width = normalize_approval_content_width(content_width);
    let rows = approval_rows(approval, row_content_width);
    let panel_height =
        APPROVAL_PANEL_CHROME_ROWS + rows.iter().map(|row| row.height).sum::<usize>();
    ApprovalPanelView {
        title: format!("Approval required: {}", approval.request.tool_name),
        border: ApprovalRowTone::Warning,
        height: panel_height,
        rows,
    }
}

/// The element tree of the panel, with the free row under it.
pub fn approval_panel_node(view: &ApprovalPanelView) -> Node {
    let rows = view.rows.iter();
    let rows = rows.map(|row| text_node(&row.text, row.fg.color()).h(cells(row.height)));
    panel_node(
        &view.title,
        view.border.color(),
        view.height,
        1,
        rows.collect(),
    )
}

fn approval_rows(approval: &ApprovalPrompt, content_width: usize) -> Vec<ApprovalTextRow> {
    let request = &approval.request;
    let mut rows = vec![
        approval_text_row(
            "reason",
            approval_request_description(request),
            ApprovalRowTone::Warning,
            content_width,
        ),
        approval_text_row(
            "input",
            truncate_display(
                &preview_permission_input(&request.input),
                APPROVAL_PREVIEW_MAX_CELLS,
            ),
            ApprovalRowTone::Muted,
            content_width,
        ),
    ];
    for (index, scope) in approval_permission_scopes(request).into_iter().enumerate() {
        let label = match scope.kind {
            ApprovalPermissionScopeKind::Prefix => "Command prefix",
            ApprovalPermissionScopeKind::Exact => "Exact command only",
        };
        rows.push(approval_text_row(
            &format!("scope-{index}"),
            format!("{label}: {}", scope.text),
            ApprovalRowTone::Muted,
            content_width,
        ));
    }
    if is_official_cua_project_approval(request) {
        rows.push(approval_text_row(
            "computer-use-scope",
            "Do not ask again for official Computer Use actions in this project".to_string(),
            ApprovalRowTone::Muted,
            content_width,
        ));
    }
    for decision in decisions_for_approval(request) {
        let selected = approval.selected_decision == decision;
        rows.push(approval_text_row(
            decision.as_str(),
            format!(
                "{} {}",
                if selected { ">" } else { " " },
                approval_decision_label(decision, Some(request))
            ),
            if selected {
                ApprovalRowTone::Accent
            } else {
                ApprovalRowTone::Text
            },
            content_width,
        ));
    }
    rows.push(approval_text_row(
        "help",
        "Up/Down choose, Enter confirms, Esc denies".to_string(),
        ApprovalRowTone::Muted,
        content_width,
    ));
    rows
}

fn approval_text_row(
    key: &str,
    text: String,
    fg: ApprovalRowTone,
    content_width: usize,
) -> ApprovalTextRow {
    ApprovalTextRow {
        fg,
        height: word_wrapped_line_count(&text, content_width as f64),
        key: key.to_string(),
        text,
    }
}

fn normalize_approval_content_width(content_width: Option<f64>) -> usize {
    match content_width {
        Some(width) if width.is_finite() => {
            (width.floor().max(0.0) as usize).max(APPROVAL_MIN_CONTENT_WIDTH)
        }
        _ => APPROVAL_FALLBACK_CONTENT_WIDTH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_components::tests::{panel_frames, unequal_panel_rows};
    use crate::app_model::{APPROVAL_DECISIONS, ApprovalDecision};
    use serde_json::{Value, json};
    use zc_contracts::interfaces::permission_port::{
        PermissionApprovalMode, PermissionBrokerRequest, PermissionRuleBehavior,
        PermissionRuleValue, PermissionUpdate, PermissionUpdateType,
    };
    use zc_contracts::interfaces::session_port::{CollaborationMode, RiskLevel};
    use zc_contracts::tools::contract::ToolSideEffectScope;
    use zc_shared::zcode_protocol_legacy_types::OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME;

    fn request(
        tool_name: &str,
        input: Value,
        rule: Option<(&str, &str)>,
    ) -> PermissionBrokerRequest {
        PermissionBrokerRequest {
            approval_mode: None,
            request_id: "perm_1".to_string(),
            session_id: "s".to_string(),
            turn_id: Some("u".to_string()),
            trace_id: "t".to_string(),
            tool_call_id: "call_1".to_string(),
            tool_name: tool_name.to_string(),
            input,
            mode: CollaborationMode::Build,
            rule_id: "mode.build.sideEffect".to_string(),
            reason: "Tool has side effects and requires approval".to_string(),
            risk_level: RiskLevel::Medium,
            side_effect_scope: Some(ToolSideEffectScope::Workspace),
            suggested_permission_updates: rule.map(|(tool, content)| {
                vec![PermissionUpdate {
                    type_: PermissionUpdateType::AddRules,
                    behavior: PermissionRuleBehavior::Allow,
                    rules: vec![PermissionRuleValue {
                        tool_name: tool.to_string(),
                        rule_content: (!content.is_empty()).then(|| content.to_string()),
                    }],
                }]
            }),
            options_policy: None,
            requested_at: 0,
            origin: None,
        }
    }

    fn view(
        request: &PermissionBrokerRequest,
        selected: ApprovalDecision,
        width: Option<f64>,
    ) -> Value {
        let (resolver, _deferred) = zc_rt::deferred();
        let panel = approval_panel(
            &ApprovalPrompt {
                question_state: None,
                plan_review: None,
                request: request.clone(),
                resolve: resolver,
                selected_decision: selected,
            },
            width,
        );
        let tone = |tone: ApprovalRowTone| match tone {
            ApprovalRowTone::Warning => "warning",
            ApprovalRowTone::Muted => "muted",
            ApprovalRowTone::Accent => "accent",
            ApprovalRowTone::Text => "text",
        };
        json!({
            "title": panel.title,
            "height": panel.height,
            "border": tone(panel.border),
            "rows": panel.rows.iter().map(|row| json!([row.key, tone(row.fg), row.height, row.text])).collect::<Vec<_>>(),
        })
    }

    /// The `approval` panels of lanes/t18/panel_frames_probe.out, every row.
    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let frames = panel_frames("panel", "approval");
        assert_eq!(frames.len(), 9);
        for frame in &frames {
            let given = &frame["props"]["approval"];
            let request: PermissionBrokerRequest =
                serde_json::from_value(given["request"].clone()).unwrap();
            let selected = APPROVAL_DECISIONS
                .into_iter()
                .find(|one| given["selectedDecision"] == one.as_str())
                .unwrap();
            let approval = ApprovalPrompt {
                question_state: None,
                plan_review: None,
                request,
                resolve: zc_rt::deferred().0,
                selected_decision: selected,
            };
            let view = approval_panel(&approval, frame["contentWidth"].as_f64());
            let unequal = unequal_panel_rows(approval_panel_node(&view), frame);
            assert!(unequal.is_empty(), "{} {unequal:#?}", frame["width"]);
        }
    }

    /// The titles, heights, colours and rows the original component produced
    /// (lanes/t3/approval_probe.ts, `panel` lines).
    #[test]
    fn the_panel_is_the_originals() {
        use ApprovalDecision::{AllowOnce, Deny};
        let write = request(
            "Write",
            json!({"file_path": "/w/a.txt", "content": "x"}),
            Some(("Write", "/w/a.txt")),
        );
        let write_rows = |reason: usize,
                          input: usize,
                          once: usize,
                          project: usize,
                          help: usize,
                          selected: ApprovalDecision| {
            let (once_text, once_tone, deny_text, deny_tone) = if selected == Deny {
                ("  Allow once", "text", "> Deny", "accent")
            } else {
                ("> Allow once", "accent", "  Deny", "text")
            };
            json!([
                [
                    "reason",
                    "warning",
                    reason,
                    "Tool has side effects and requires approval"
                ],
                [
                    "input",
                    "muted",
                    input,
                    "{\"file_path\":\"/w/a.txt\",\"content\":\"x\"}"
                ],
                ["allow_once", once_tone, once, once_text],
                [
                    "allow_project",
                    "text",
                    project,
                    "  Always allow in this project"
                ],
                ["deny", deny_tone, 1, deny_text],
                [
                    "help",
                    "muted",
                    help,
                    "Up/Down choose, Enter confirms, Esc denies"
                ]
            ])
        };
        for selected in [Deny, AllowOnce] {
            assert_eq!(
                view(&write, selected, None),
                json!({"title": "Approval required: Write", "height": 10, "border": "warning", "rows": write_rows(1, 1, 1, 1, 1, selected)})
            );
            assert_eq!(
                view(&write, selected, Some(40.0)),
                json!({"title": "Approval required: Write", "height": 12, "border": "warning", "rows": write_rows(2, 1, 1, 1, 2, selected)})
            );
            assert_eq!(
                view(&write, selected, Some(3.0)),
                json!({"title": "Approval required: Write", "height": 28, "border": "warning", "rows": write_rows(6, 5, 2, 4, 6, selected)})
            );
        }

        let bash = request(
            "Bash",
            json!({"command": "make test", "description": "Run the tests"}),
            Some(("Bash", "make test")),
        );
        assert_eq!(
            view(&bash, Deny, Some(40.0)),
            json!({"title": "Approval required: Bash", "height": 12, "border": "warning", "rows": [
                ["reason", "warning", 1, "Run the tests"],
                ["input", "muted", 1, "make test"],
                ["scope-0", "muted", 1, "Exact command only: make test"],
                ["allow_once", "text", 1, "  Allow once"],
                ["allow_project", "text", 1, "  Always allow in this project"],
                ["deny", "accent", 1, "> Deny"],
                ["help", "muted", 2, "Up/Down choose, Enter confirms, Esc denies"]
            ]})
        );
        let prefix = request(
            "Bash",
            json!({"command": "git status"}),
            Some(("Bash", "git status:*")),
        );
        assert_eq!(
            view(&prefix, Deny, Some(40.0))["rows"][2],
            json!(["scope-0", "muted", 1, "Command prefix: git status \u{2026}"])
        );
        let mut once = request("Bash", json!({"command": "rm -rf build"}), None);
        once.approval_mode = Some(PermissionApprovalMode::UserOnce);
        once.suggested_permission_updates = Some(Vec::new());
        assert_eq!(
            view(&once, Deny, None),
            json!({"title": "Approval required: Bash", "height": 10, "border": "warning", "rows": [
                ["reason", "warning", 1, "Tool has side effects and requires approval"],
                ["input", "muted", 1, "rm -rf build"],
                ["scope-0", "muted", 1, "Exact command only: rm -rf build"],
                ["allow_once", "text", 1, "  Allow once"],
                ["deny", "accent", 1, "> Deny"],
                ["help", "muted", 1, "Up/Down choose, Enter confirms, Esc denies"]
            ]})
        );
        let cua = request(
            "mcp__computer_use__click",
            json!({"x": 1}),
            Some((OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME, "")),
        );
        assert_eq!(
            view(&cua, Deny, Some(40.0)),
            json!({"title": "Approval required: mcp__computer_use__click", "height": 15, "border": "warning", "rows": [
                ["reason", "warning", 2, "Tool has side effects and requires approval"],
                ["input", "muted", 1, "{\"x\":1}"],
                ["computer-use-scope", "muted", 2, "Do not ask again for official Computer Use actions in this project"],
                ["allow_once", "text", 1, "  Allow once"],
                ["allow_project", "text", 2, "  Always allow Computer Use in this project"],
                ["deny", "accent", 1, "> Deny"],
                ["help", "muted", 2, "Up/Down choose, Enter confirms, Esc denies"]
            ]})
        );
        // A long multi-line command (lanes/t3/approval_long_command_probe.ts, `longMulti`): the
        // input row is cut at 120 cells with `...`, the scope row carries the whole command.
        let lines: Vec<String> = (0..8)
            .map(|n| format!("line {}: printf 'value %d\\n' {n} >> out.txt", n + 1))
            .collect();
        let command = lines.join("\n");
        let mut multi = request(
            "Bash",
            json!({"command": command}),
            Some(("Bash", &command)),
        );
        multi.reason = "High risk tools require explicit approval".to_string();
        let multi_view = view(&multi, Deny, Some(56.0));
        assert_eq!(multi_view["height"], 21);
        assert_eq!(
            multi_view["rows"][1],
            json!([
                "input",
                "muted",
                3,
                format!(
                    "{}\n{}\nline 3: printf 'value %d\\n' 2 >> out....",
                    lines[0], lines[1]
                )
            ])
        );
        assert_eq!(
            multi_view["rows"][2],
            json!([
                "scope-0",
                "muted",
                9,
                format!("Exact command only: {command}")
            ])
        );

        let x130 = "x".repeat(130);
        let long = request(
            "Bash",
            json!({"command": x130, "description": "a description that is long enough to wrap over more than one row of forty cells"}),
            Some(("Bash", &x130)),
        );
        let long_view = view(&long, Deny, Some(40.0));
        assert_eq!(long_view["height"], 20);
        let heights: Vec<&Value> = long_view["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row[2])
            .collect();
        assert_eq!(heights, [3, 3, 5, 1, 1, 1, 2]);
        assert_eq!(long_view["rows"][1][3], format!("{}...", "x".repeat(117)));
        assert_eq!(
            long_view["rows"][2][3],
            format!("Exact command only: {x130}")
        );
    }
}
