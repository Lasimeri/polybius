//! Port of `apps/zcode-cli/packages/tui/src/app-question-panel.tsx`: the panel an AskUserQuestion
//! request shows in place of the approval panel: the current question with its options and
//! "Other", the custom answer being typed, or the review of all answers.
//!
//! Differences: the React component is in two parts, a [`QuestionPanelView`] (title, border
//! colour, the box's fixed height and the text rows with their palette colours) and its element
//! tree, [`question_panel_node`].

use zc_term::node::Node;

use crate::app_approval_panel::ApprovalRowTone;
use crate::app_components::{panel_node, text_node};
use crate::app_model::QuestionPromptState;

/// The fixed height of the question box (`height: 10`: border and padding take four rows).
pub const QUESTION_PANEL_HEIGHT: usize = 10;

/// One text row of the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionPanelRow {
    /// The palette colour.
    pub fg: ApprovalRowTone,
    /// The text.
    pub text: String,
}

/// What the panel draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionPanelView {
    /// The title in the top border (`Question 1/2: Database`, `Review answers`; none for an
    /// empty panel).
    pub title: Option<String>,
    /// The border colour (`palette.warning`).
    pub border: ApprovalRowTone,
    /// The height of the box.
    pub height: usize,
    /// The rows, top to bottom.
    pub rows: Vec<QuestionPanelRow>,
}

/// The element tree of the panel, with the free row under it.
pub fn question_panel_node(view: &QuestionPanelView) -> Node {
    let rows = view.rows.iter();
    let rows = rows.map(|row| text_node(&row.text, row.fg.color()));
    panel_node(
        view.title.as_deref().unwrap_or_default(),
        view.border.color(),
        view.height,
        1,
        rows.collect(),
    )
}

/// The panel for `state`.
pub fn question_panel(state: &QuestionPromptState) -> QuestionPanelView {
    let view = |title: Option<String>, rows: Vec<QuestionPanelRow>| QuestionPanelView {
        title,
        border: ApprovalRowTone::Warning,
        height: QUESTION_PANEL_HEIGHT,
        rows,
    };
    let row = |fg: ApprovalRowTone, text: String| QuestionPanelRow { fg, text };
    if state.reviewing {
        let mut rows: Vec<QuestionPanelRow> = state
            .input
            .questions
            .iter()
            .map(|question| {
                let answer = state
                    .answers
                    .get(&question.question)
                    .map_or("(not answered)", String::as_str);
                row(
                    ApprovalRowTone::Text,
                    format!("{}: {answer}", question.header),
                )
            })
            .collect();
        rows.push(row(
            ApprovalRowTone::Muted,
            "Enter submits, Tab edits, Esc declines".to_string(),
        ));
        return view(Some("Review answers".to_string()), rows);
    }
    let Some(question) = state.input.questions.get(state.current_question_index) else {
        return view(None, Vec::new());
    };
    let title = format!(
        "Question {}/{}: {}",
        state.current_question_index + 1,
        state.input.questions.len(),
        question.header
    );
    if state.editing_other {
        return view(
            Some(title),
            vec![
                row(ApprovalRowTone::Text, question.question.clone()),
                row(
                    ApprovalRowTone::Accent,
                    format!("Other: {}", state.other_buffer),
                ),
                row(
                    ApprovalRowTone::Muted,
                    "Type custom answer. Enter accepts, Esc cancels.".to_string(),
                ),
            ],
        );
    }
    let other_index = question.options.len();
    let other_value = state
        .other_text
        .get(&question.question)
        .filter(|text| !text.is_empty());
    let selected_labels = state
        .multi_selections
        .get(&question.question)
        .cloned()
        .unwrap_or_default();
    let is_selected = |label: &str| selected_labels.iter().any(|selected| selected == label);
    let mut choices: Vec<(String, String, bool)> = question
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let selected = if question.multi_select {
                is_selected(&option.label)
            } else {
                state.selected_option_index == index
            };
            (option.label.clone(), option.description.clone(), selected)
        })
        .collect();
    choices.push((
        "Other".to_string(),
        other_value
            .map_or("Type a custom answer", String::as_str)
            .to_string(),
        if question.multi_select {
            other_value.is_some() && is_selected("Other")
        } else {
            state.selected_option_index == other_index
        },
    ));
    let mut rows = vec![row(ApprovalRowTone::Text, question.question.clone())];
    for (index, (label, description, selected)) in choices.into_iter().enumerate() {
        let focused = state.selected_option_index == index;
        let mark = match (question.multi_select, selected) {
            (true, true) => "[x]",
            (true, false) => "[ ]",
            (false, true) => "(*)",
            (false, false) => "( )",
        };
        rows.push(row(
            if focused {
                ApprovalRowTone::Accent
            } else {
                ApprovalRowTone::Text
            },
            format!(
                "{} {mark} {label} - {description}",
                if focused { ">" } else { " " }
            ),
        ));
    }
    rows.push(row(
        ApprovalRowTone::Muted,
        if question.multi_select {
            "Space toggles, Enter reviews, s skips, o edits Other, Esc declines"
        } else {
            "Enter answers, s skips, o edits Other, Esc declines"
        }
        .to_string(),
    ));
    view(Some(title), rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_components::tests::{panel_frames, unequal_panel_rows};
    use crate::app_question_state::create_question_prompt_state;
    use serde_json::json;

    fn state() -> QuestionPromptState {
        create_question_prompt_state(
            serde_json::from_value(json!({"questions": [
                {"question": "Which database should we use?", "header": "Database", "multiSelect": false, "options": [{"label": "SQLite (Recommended)", "description": "One file, no server"}, {"label": "Postgres", "description": "A server", "preview": "docker run postgres"}]},
                {"question": "Which features do you want?", "header": "Features", "multiSelect": true, "options": [{"label": "Search", "description": "Full text"}, {"label": "Export", "description": "CSV files"}]}
            ]}))
            .unwrap(),
        )
    }

    /// The `question` panels of lanes/t18/panel_frames_probe.out, every row.
    #[test]
    fn the_panel_is_drawn_as_recorded() {
        let frames = panel_frames("panel", "question");
        assert_eq!(frames.len(), 15);
        let mut other = Vec::new();
        for frame in &frames {
            let given = &frame["props"]["approval"]["questionState"];
            let input = serde_json::from_value(given["input"].clone()).unwrap();
            let mut state = create_question_prompt_state(input);
            let index = |name: &str| given[name].as_u64().unwrap() as usize;
            state.current_question_index = index("currentQuestionIndex");
            state.selected_option_index = index("selectedOptionIndex");
            state.editing_other = given["editingOther"] == true;
            state.reviewing = given["reviewing"] == true;
            state.other_buffer = given["otherBuffer"].as_str().unwrap().to_string();
            for (question, text) in given["otherText"].as_object().unwrap() {
                let text = text.as_str().unwrap().to_string();
                state.other_text.insert(question, text);
            }
            for (question, text) in given["answers"].as_object().unwrap() {
                let text = text.as_str().unwrap().to_string();
                state.answers.insert(question, text);
            }
            for (question, labels) in given["multiSelections"].as_object().unwrap() {
                let labels: Vec<String> = serde_json::from_value(labels.clone()).unwrap();
                state.multi_selections.insert(question, labels);
            }
            let node = question_panel_node(&question_panel(&state));
            for row in unequal_panel_rows(node, frame) {
                other.push(format!("{} {row}", frame["width"]));
            }
        }
        assert!(other.is_empty(), "{}", other.join("\n"));
    }

    fn rows(view: &QuestionPanelView) -> Vec<(ApprovalRowTone, &str)> {
        view.rows
            .iter()
            .map(|row| (row.fg, row.text.as_str()))
            .collect()
    }

    /// The four panels of lanes/t3/block_a_probe.ts (`panel` lines): titles, colours, height
    /// and rows as the original renders them.
    #[test]
    fn the_panels_are_the_originals() {
        use ApprovalRowTone::{Accent, Muted, Text};
        let first = question_panel(&state());
        assert_eq!(first.title.as_deref(), Some("Question 1/2: Database"));
        assert_eq!((first.border, first.height), (ApprovalRowTone::Warning, 10));
        assert_eq!(
            rows(&first),
            [
                (Text, "Which database should we use?"),
                (Accent, "> (*) SQLite (Recommended) - One file, no server"),
                (Text, "  ( ) Postgres - A server"),
                (Text, "  ( ) Other - Type a custom answer"),
                (Muted, "Enter answers, s skips, o edits Other, Esc declines")
            ]
        );
        let mut second = state();
        second.current_question_index = 1;
        second.selected_option_index = 1;
        second.multi_selections.insert(
            "Which features do you want?",
            vec!["Search".to_string(), "Other".to_string()],
        );
        second
            .other_text
            .insert("Which features do you want?", "Audit log".to_string());
        let second = question_panel(&second);
        assert_eq!(second.title.as_deref(), Some("Question 2/2: Features"));
        assert_eq!(
            rows(&second),
            [
                (Text, "Which features do you want?"),
                (Text, "  [x] Search - Full text"),
                (Accent, "> [ ] Export - CSV files"),
                (Text, "  [x] Other - Audit log"),
                (
                    Muted,
                    "Space toggles, Enter reviews, s skips, o edits Other, Esc declines"
                )
            ]
        );
        let mut editing = state();
        editing.editing_other = true;
        editing.other_buffer = "mine".to_string();
        assert_eq!(
            rows(&question_panel(&editing)),
            [
                (Text, "Which database should we use?"),
                (Accent, "Other: mine"),
                (Muted, "Type custom answer. Enter accepts, Esc cancels.")
            ]
        );
        let mut review = state();
        review.reviewing = true;
        review
            .answers
            .insert("Which database should we use?", "Postgres".to_string());
        let review = question_panel(&review);
        assert_eq!(review.title.as_deref(), Some("Review answers"));
        assert_eq!(
            rows(&review),
            [
                (Text, "Database: Postgres"),
                (Text, "Features: (not answered)"),
                (Muted, "Enter submits, Tab edits, Esc declines")
            ]
        );
    }
}
