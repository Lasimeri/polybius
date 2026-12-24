//! Port of `apps/zcode-cli/packages/tui/src/app-input-pane.tsx`: the input box: its frame, how the
//! text editor in it follows the draft, and what the editor reports back.
//!
//! Differences: the element tree is an [`InputPaneView`]; the text editor belongs to the host (the
//! original's `TextareaRenderable`) and is the trait [`PromptInputEditor`]; what throws there
//! returns [`StaleEditor`]. The refs and effects are [`InputPane`]. `syncingValueRef` has no field:
//! while [`InputPane::update`] sets the text the pane is borrowed, so a change the editor reports
//! meanwhile cannot reach [`InputPane::content_changed`], and one it reports later is dropped
//! there because the text equals the draft. `setTextareaRef` is the host's: the editor it passes
//! is always the live one.

use zc_i18n::types::TuiCopy;
use zc_term::node::{Border, Node};
use zc_term::wrap::Span;

use crate::app_input_status::{
    InputComposerStatusParts, input_composer_status, input_composer_status_node,
};
use crate::app_terminal_width::word_wrapped_line_count;
use crate::theme::PaletteColor;
use crate::theme::legacy_palette::{background, foreground};

/// `INPUT_DEFAULT_EDITOR_ROWS`.
pub const INPUT_DEFAULT_EDITOR_ROWS: usize = 2;
/// `INPUT_MIN_EDITOR_ROWS`.
pub const INPUT_MIN_EDITOR_ROWS: usize = INPUT_DEFAULT_EDITOR_ROWS;
/// `INPUT_MAX_EDITOR_ROWS`.
pub const INPUT_MAX_EDITOR_ROWS: usize = 6;
const INPUT_FRAME_CHROME_ROWS: usize = 3;
/// `INPUT_PANE_STATUS_ROWS`.
pub const INPUT_PANE_STATUS_ROWS: usize = 1;
const INPUT_CHROME_ROWS: usize = INPUT_FRAME_CHROME_ROWS + INPUT_PANE_STATUS_ROWS;
const INPUT_CONTENT_FALLBACK_WIDTH: f64 = 80.0;
const INPUT_MIN_CONTENT_WIDTH: f64 = 8.0;
const INPUT_PANE_HORIZONTAL_CHROME_WIDTH: f64 = 4.0;

/// `INPUT_PANE_MIN_HEIGHT`.
pub const INPUT_PANE_MIN_HEIGHT: usize = INPUT_MIN_EDITOR_ROWS + INPUT_CHROME_ROWS;
/// `INPUT_PANE_MAX_HEIGHT`.
pub const INPUT_PANE_MAX_HEIGHT: usize = INPUT_MAX_EDITOR_ROWS + INPUT_CHROME_ROWS;
/// `INPUT_PANE_BORDER`.
pub const INPUT_PANE_BORDER: bool = true;
/// `INPUT_PANE_BORDER_STYLE`.
pub const INPUT_PANE_BORDER_STYLE: &str = "rounded";
/// `INPUT_PANE_STATUS_SPACER_STYLE`: `flexGrow` and `minHeight` of the free rows above the status.
pub const INPUT_PANE_STATUS_SPACER_STYLE: (usize, usize) = (1, 0);

/// What a key of the editor does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromptTextareaAction {
    /// `submit`.
    Submit,
    /// `newline`.
    Newline,
}

/// An entry of [`PROMPT_TEXTAREA_KEY_BINDINGS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptTextareaKeyBinding {
    /// The key's name.
    pub name: &'static str,
    /// Shift is held.
    pub shift: bool,
    /// What it does.
    pub action: PromptTextareaAction,
}

const fn key_binding(
    name: &'static str,
    shift: bool,
    action: PromptTextareaAction,
) -> PromptTextareaKeyBinding {
    PromptTextareaKeyBinding {
        name,
        shift,
        action,
    }
}

/// `PROMPT_TEXTAREA_KEY_BINDINGS`: Enter submits, Shift+Enter starts a new line.
pub const PROMPT_TEXTAREA_KEY_BINDINGS: [PromptTextareaKeyBinding; 4] = [
    key_binding("return", false, PromptTextareaAction::Submit),
    key_binding("linefeed", false, PromptTextareaAction::Submit),
    key_binding("return", true, PromptTextareaAction::Newline),
    key_binding("linefeed", true, PromptTextareaAction::Newline),
];

/// The editor's view is gone (the original's editor throws then).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaleEditor;

/// A cursor as the editor counts it (`logicalCursor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LogicalCursor {
    /// The line.
    pub row: usize,
    /// The column in it.
    pub col: usize,
}

/// `PromptInputEditor`: the text editor of the input box.
pub trait PromptInputEditor {
    /// `cursorOffset`, in UTF-16 units.
    fn cursor_offset(&self) -> Result<usize, StaleEditor>;
    /// `cursorOffset = offset`.
    fn set_cursor_offset(&mut self, offset: usize) -> Result<(), StaleEditor>;
    /// `logicalCursor`.
    fn logical_cursor(&self) -> Result<LogicalCursor, StaleEditor>;
    /// `deleteRange`.
    fn delete_range(&mut self, start: LogicalCursor, end: LogicalCursor)
    -> Result<(), StaleEditor>;
    /// `insertText`, at the cursor.
    fn insert_text(&mut self, text: &str) -> Result<(), StaleEditor>;
    /// `plainText`.
    fn plain_text(&self) -> Result<String, StaleEditor>;
    /// `setText`.
    fn set_text(&mut self, text: &str) -> Result<(), StaleEditor>;
    /// `gotoBufferEnd`.
    fn goto_buffer_end(&mut self) -> Result<(), StaleEditor>;
    /// `focus`.
    fn focus(&mut self) -> Result<(), StaleEditor>;
    /// `focused`.
    fn focused(&self) -> bool;
}

/// What the box draws, top to bottom: the editor, the free rows, the status row. Its background
/// and the editor's are `panel`, the typed text is `text`, the placeholder `muted`; the editor
/// wraps by words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputPaneView {
    /// The title in the top border.
    pub title: String,
    /// The border's colour.
    pub border: PaletteColor,
    /// The box's height, its border included.
    pub height: usize,
    /// The editor's height.
    pub editor_rows: usize,
    /// The editor has the focus.
    pub focused: bool,
    /// The text of an empty editor.
    pub placeholder: &'static str,
    /// The status row.
    pub status: InputComposerStatusParts,
}

/// What [`input_pane`] draws from.
#[derive(Debug, Clone, Copy)]
pub struct InputPaneProps<'a> {
    /// A turn runs.
    pub busy: bool,
    /// `contentWidth`.
    pub content_width: Option<f64>,
    /// `focused`.
    pub focused: bool,
    /// The mode's name.
    pub mode: Option<&'a str>,
    /// The model.
    pub model: &'a str,
    /// The effort.
    pub thought_level: &'a str,
    /// The draft.
    pub value: &'a str,
}

/// The element of `InputPane`.
pub fn input_pane(props: &InputPaneProps<'_>, copy: &TuiCopy) -> InputPaneView {
    let editor_rows = input_pane_editor_rows(props.value, props.content_width);
    InputPaneView {
        title: input_pane_title(copy, props.mode),
        border: if props.focused {
            PaletteColor::Accent
        } else {
            PaletteColor::Border
        },
        height: input_pane_height(editor_rows as f64),
        editor_rows,
        focused: props.focused,
        placeholder: input_pane_placeholder(copy, props.busy),
        status: input_composer_status(
            input_pane_status_content_width(props.content_width),
            props.model,
            props.thought_level,
        ),
    }
}

/// The element tree of the box around `editor`, the host's text editor
/// ([`input_pane_editor_node`] shows one that is not scrolled).
pub fn input_pane_node(view: &InputPaneView, editor: Node) -> Node {
    let cells = |count: usize| u16::try_from(count).unwrap_or(u16::MAX);
    let content = Node::column(vec![
        editor.h(cells(view.editor_rows)),
        Node::column(Vec::new()).flex(1),
        input_composer_status_node(&view.status),
    ]);
    let border = foreground(view.border.hex());
    Node::boxed(Border::Rounded, content)
        .title(vec![Span::new(view.title.as_str(), border)])
        .border_style(border)
        .fill(background(PaletteColor::Panel.hex()))
        .pad_xy(1, 0)
        .h(cells(view.height))
}

/// The text of an editor that holds `value`, from its first row.
pub fn input_pane_editor_node(view: &InputPaneView, value: &str) -> Node {
    match value.is_empty() {
        true => Node::label(view.placeholder, foreground(PaletteColor::Muted.hex())),
        false => Node::label(value, foreground(PaletteColor::Text.hex())),
    }
}

/// The refs and effects of `InputPane`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputPane {
    applied_cursor_to_end_version: i64,
    value: Option<String>,
}

impl InputPane {
    /// The effects after the box was drawn: a draft that changed goes into the editor, a new
    /// version moves the cursor to the end. A new editor starts with the draft of its first draw.
    pub fn update(
        &mut self,
        value: &str,
        reset_cursor_to_end_version: i64,
        mut editor: Option<&mut dyn PromptInputEditor>,
    ) -> Result<(), StaleEditor> {
        if self.value.as_deref() != Some(value) {
            self.value = Some(value.to_string());
            if let Some(editor) = editor.as_deref_mut() {
                sync_textarea_value(editor, value)?;
            }
        }
        if reset_cursor_to_end_version > 0
            && self.applied_cursor_to_end_version != reset_cursor_to_end_version
        {
            self.applied_cursor_to_end_version = reset_cursor_to_end_version;
            if let Some(editor) = editor {
                move_input_cursor_to_end(editor)?;
            }
        }
        Ok(())
    }

    /// `handleContentChange`: the editor's text changed; the text for `onInput`, if it is not the
    /// draft already. The editor can report a text the pane has set: taking that for typing would
    /// end the walk through the history.
    pub fn content_changed(
        &self,
        editor: Option<&dyn PromptInputEditor>,
    ) -> Result<Option<String>, StaleEditor> {
        let Some(editor) = editor else {
            return Ok(None);
        };
        let text = editor.plain_text()?;
        let value = self.value.as_deref().unwrap_or_default();
        Ok(should_emit_textarea_input(value, &text).then_some(text))
    }

    /// `handleSubmit`: the text for `onSubmit`: the editor's, else the draft.
    pub fn submitted_text(
        &self,
        editor: Option<&dyn PromptInputEditor>,
    ) -> Result<String, StaleEditor> {
        match editor {
            Some(editor) => editor.plain_text(),
            None => Ok(self.value.clone().unwrap_or_default()),
        }
    }
}

/// `inputPaneTitle`: the mode with a capital, else the copy's title, between spaces.
pub fn input_pane_title(copy: &TuiCopy, mode: Option<&str>) -> String {
    match mode.filter(|mode| !mode.is_empty()) {
        Some(mode) => format!(" {} ", format_input_mode_label(mode)),
        None => format!(" {} ", copy.input.title),
    }
}

/// `inputPanePlaceholder`.
pub fn input_pane_placeholder(copy: &TuiCopy, busy: bool) -> &'static str {
    if busy {
        copy.input.busy_placeholder
    } else {
        copy.input.placeholder
    }
}

/// `inputPaneEditorRows`: the rows the draft takes, two to six.
pub fn input_pane_editor_rows(value: &str, content_width: Option<f64>) -> usize {
    let width = match content_width {
        Some(width) if width.is_finite() => width.floor().max(INPUT_MIN_CONTENT_WIDTH),
        _ => INPUT_CONTENT_FALLBACK_WIDTH,
    };
    normalize_editor_rows(word_wrapped_line_count(value, width) as f64)
}

/// `inputPaneHeight`.
pub fn input_pane_height(editor_rows: f64) -> usize {
    normalize_editor_rows(editor_rows) + INPUT_CHROME_ROWS
}

/// `syncTextareaValue`: whether the text had to be set.
pub fn sync_textarea_value(
    textarea: &mut dyn PromptInputEditor,
    value: &str,
) -> Result<bool, StaleEditor> {
    if textarea.plain_text()? == value {
        return Ok(false);
    }
    textarea.set_text(value)?;
    move_input_cursor_to_end(textarea)?;
    Ok(true)
}

/// `shouldEmitTextareaInput`.
pub fn should_emit_textarea_input(controlled_value: &str, editor_value: &str) -> bool {
    editor_value != controlled_value
}

/// `moveInputCursorToEnd`: refreshes the cursor and the scrolled view, which a text set from
/// outside can leave where they were.
pub fn move_input_cursor_to_end(input: &mut dyn PromptInputEditor) -> Result<(), StaleEditor> {
    input.goto_buffer_end()
}

fn input_pane_status_content_width(content_width: Option<f64>) -> Option<f64> {
    let width = content_width.filter(|width| width.is_finite())?;
    Some((width.floor() - INPUT_PANE_HORIZONTAL_CHROME_WIDTH).max(INPUT_MIN_CONTENT_WIDTH))
}

fn normalize_editor_rows(rows: f64) -> usize {
    (rows.floor().max(0.0) as usize).clamp(INPUT_MIN_EDITOR_ROWS, INPUT_MAX_EDITOR_ROWS)
}

/// The first UTF-16 unit in upper case (a character of two units stays as it is).
fn format_input_mode_label(mode: &str) -> String {
    let mut chars = mode.chars();
    match chars.next() {
        Some(first) if first.len_utf16() == 1 => {
            first.to_uppercase().chain(chars).collect::<String>()
        }
        _ => mode.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_input_status::tests::composer_status_tree;
    use crate::app_locale::default_tui_copy;
    use crate::app_model_suggestion_panel::tests::recorded_width;

    fn key_bindings() -> Vec<Value> {
        PROMPT_TEXTAREA_KEY_BINDINGS
            .iter()
            .map(|binding| match binding.action {
                PromptTextareaAction::Submit => json!({"name": binding.name, "action": "submit"}),
                PromptTextareaAction::Newline => {
                    json!({"name": binding.name, "shift": binding.shift, "action": "newline"})
                }
            })
            .collect()
    }

    #[test]
    fn the_constants_and_heights_are_the_recorded_ones() {
        let (grow, min_height) = INPUT_PANE_STATUS_SPACER_STYLE;
        let constants = json!({
            "INPUT_DEFAULT_EDITOR_ROWS": INPUT_DEFAULT_EDITOR_ROWS,
            "INPUT_MAX_EDITOR_ROWS": INPUT_MAX_EDITOR_ROWS,
            "INPUT_MIN_EDITOR_ROWS": INPUT_MIN_EDITOR_ROWS,
            "INPUT_PANE_BORDER": INPUT_PANE_BORDER,
            "INPUT_PANE_BORDER_STYLE": INPUT_PANE_BORDER_STYLE,
            "INPUT_PANE_MAX_HEIGHT": INPUT_PANE_MAX_HEIGHT,
            "INPUT_PANE_MIN_HEIGHT": INPUT_PANE_MIN_HEIGHT,
            "INPUT_PANE_STATUS_ROWS": INPUT_PANE_STATUS_ROWS,
            "INPUT_PANE_STATUS_SPACER_STYLE": {"flexGrow": grow, "minHeight": min_height},
            "PROMPT_TEXTAREA_KEY_BINDINGS": key_bindings()
        });
        assert_eq!(components_record("paneConstants"), [constants]);
        let rows = components_record("paneRows");
        assert_eq!(rows.len(), 7);
        for row in rows {
            let width = recorded_width(&row["contentWidth"]);
            let found = input_pane_editor_rows(row["value"].as_str().unwrap(), width);
            assert_eq!(json!(found), row["rows"], "{row}");
        }
        let rows = components_record("paneHeight");
        assert_eq!(rows.len(), 5);
        for row in rows {
            let found = input_pane_height(row["rows"].as_f64().unwrap());
            assert_eq!(json!(found), row["height"], "{row}");
        }
    }

    #[test]
    fn the_box_draws_the_recorded_tree() {
        let rows = components_record("pane");
        assert_eq!(rows.len(), 30);
        for row in rows {
            let busy = row["busy"].as_bool().unwrap();
            let props = InputPaneProps {
                busy,
                content_width: recorded_width(&row["contentWidth"]),
                focused: !busy,
                mode: row["mode"].as_str(),
                model: "local/m1",
                thought_level: "high",
                value: "a\nb\nc",
            };
            let view = input_pane(&props, default_tui_copy());
            let (panel, text) = (PaletteColor::Panel.hex(), PaletteColor::Text.hex());
            let editor = json!({
                "focusedBackgroundColor": panel, "focusedTextColor": text,
                "height": view.editor_rows, "maxHeight": INPUT_MAX_EDITOR_ROWS,
                "minHeight": INPUT_MIN_EDITOR_ROWS, "placeholderColor": PaletteColor::Muted.hex(),
                "textColor": text, "width": "100%", "wrapMode": "word"
            });
            let (grow, min_height) = INPUT_PANE_STATUS_SPACER_STYLE;
            let children = json!([
                ["textarea", {
                    "focused": view.focused, "initialValue": props.value,
                    "keyBindings": key_bindings(), "placeholder": view.placeholder, "style": editor
                }, []],
                ["box", {"style": {"flexGrow": grow, "minHeight": min_height}}, []],
                composer_status_tree(&view.status)
            ]);
            let style = json!({
                "backgroundColor": panel, "border": INPUT_PANE_BORDER,
                "borderColor": view.border.hex(), "borderStyle": INPUT_PANE_BORDER_STYLE,
                "flexDirection": "column", "height": view.height,
                "maxHeight": INPUT_PANE_MAX_HEIGHT, "minHeight": INPUT_PANE_MIN_HEIGHT,
                "paddingLeft": 1, "paddingRight": 1
            });
            let tree = json!([["box", {"title": view.title, "style": style}, children]]);
            assert_eq!(tree, row["tree"], "{} {}", row["mode"], row["contentWidth"]);
        }
    }

    #[derive(Default)]
    struct Editor {
        id: u64,
        text: String,
        trace: Vec<Value>,
    }

    impl PromptInputEditor for Editor {
        fn cursor_offset(&self) -> Result<usize, StaleEditor> {
            Err(StaleEditor)
        }
        fn set_cursor_offset(&mut self, _offset: usize) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn logical_cursor(&self) -> Result<LogicalCursor, StaleEditor> {
            Err(StaleEditor)
        }
        fn delete_range(
            &mut self,
            _start: LogicalCursor,
            _end: LogicalCursor,
        ) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn insert_text(&mut self, _text: &str) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn plain_text(&self) -> Result<String, StaleEditor> {
            Ok(self.text.clone())
        }
        fn set_text(&mut self, text: &str) -> Result<(), StaleEditor> {
            self.trace.push(json!(["setText", text]));
            self.text = text.to_string();
            Ok(())
        }
        fn goto_buffer_end(&mut self) -> Result<(), StaleEditor> {
            self.trace.push(json!("end"));
            Ok(())
        }
        fn focus(&mut self) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn focused(&self) -> bool {
            false
        }
    }

    /// Typing, a recalled draft, the editor's echo, versions of the cursor, a new editor, a screen
    /// that goes. The host here makes an editor with the draft when there is none, as React does.
    #[test]
    fn the_editor_follows_the_draft_as_recorded() {
        let rows = components_record("paneScript");
        assert_eq!(rows.len(), 4);
        for row in rows {
            let mut pane = InputPane::default();
            let mut editor: Option<Editor> = None;
            let (mut value, mut version, mut made) = (String::new(), 0, 0);
            for want in row["rows"].as_array().unwrap() {
                let step = &want["step"];
                let mut trace = Vec::new();
                if let Some(typed) = step["typed"].as_str() {
                    editor.as_mut().unwrap().text = typed.to_string();
                }
                let live = editor.as_ref().map(|one| one as &dyn PromptInputEditor);
                if step["typed"].is_string() || step["echo"] == json!(true) {
                    let input = pane.content_changed(live).unwrap();
                    trace.extend(input.map(|text| json!(["input", text])));
                }
                if step["submit"] == json!(true) {
                    trace.push(json!(["submit", pane.submitted_text(live).unwrap()]));
                }
                if let Some(next) = step["value"].as_str() {
                    value = next.to_string();
                }
                version = step["version"].as_i64().unwrap_or(version);
                if step["remount"] == json!(true) {
                    editor = None;
                }
                let gone = step["unmount"] == json!(true);
                let now = editor.get_or_insert_with(|| {
                    made += 1;
                    Editor {
                        id: made,
                        text: value.clone(),
                        trace: Vec::new(),
                    }
                });
                if !gone {
                    pane.update(&value, version, Some(now)).unwrap();
                }
                trace.append(&mut now.trace);
                let id = (!gone).then_some(now.id);
                let found = json!({"step": step, "trace": trace, "text": now.text, "editor": id});
                assert_eq!(found, *want);
            }
        }
        let pane = InputPane {
            value: Some("draft".to_string()),
            ..InputPane::default()
        };
        assert_eq!(pane.submitted_text(None), Ok("draft".to_string()));
        assert_eq!(pane.content_changed(None), Ok(None));
    }
}
