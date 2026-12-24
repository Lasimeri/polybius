//! Port of `apps/zcode-cli/packages/tui/src/app-file-mentions.ts`: `@path` in the draft: finding
//! the mention at the cursor, asking for matching workspace paths, choosing one with the keys.
//!
//! Offsets are UTF-16 units, as in the original's strings.
//!
//! Differences: the hook `useFileMentionController` is [`FileMentionController`]. Its effect is
//! [`FileMentionController::update`], called when the host draws; when an input changed it gives
//! a [`FileMentionQuery`], which the host answers on a thread of its own and hands back to
//! [`FileMentionController::settle`]. The setters are the trait [`FileMentionHost`]. The text
//! editor is the trait [`PromptInputEditor`] of `app_input_pane`.

use std::sync::Arc;

use serde::Serialize;
use zc_json::number::is_js_whitespace;
use zc_json::utf16;
use zc_rt::{CancelReason, CancelToken};

use crate::app_input::clamp_index;
pub use crate::app_input_pane::{LogicalCursor, PromptInputEditor, StaleEditor};
use crate::app_model::{DraftAttachment, DraftFileAttachment, SlashSelectionState};
use crate::app_selection_keyboard::TuiKeyEvent;
use crate::types::{
    TuiListWorkspacePathSuggestions, TuiWorkspacePathKind, TuiWorkspacePathSuggestion,
    TuiWorkspacePathSuggestionRequest, TuiWorkspacePathSuggestionResult,
};

/// Rows of the suggestion list.
pub const FILE_MENTION_VISIBLE_COUNT: usize = 8;
const FILE_MENTION_QUERY_LIMIT: usize = 50;
const FILE_MENTION_SIGIL: char = '@';
const FILE_MENTION_ATTACHED_STATUS_PREFIX: &str = "Attached";
const FILE_MENTION_DISMISSED_STATUS: &str = "File suggestions dismissed.";
const FILE_MENTION_EMPTY_STATUS: &str = "No matching workspace path.";

/// `ActiveFileMention`: the mention the cursor stands in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveFileMention {
    /// Where it ends: the cursor.
    pub end_offset: usize,
    /// The text behind the `@`.
    pub token: String,
    /// Where the `@` stands.
    pub trigger_index: usize,
}

/// `FileMentionState`: the open suggestion list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMentionState {
    /// The mention.
    #[serde(flatten)]
    pub mention: ActiveFileMention,
    /// Why the paths could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The matching paths.
    pub items: Vec<TuiWorkspacePathSuggestion>,
    /// An answer is on its way.
    pub loading: bool,
    /// The highlighted path.
    pub selected_index: usize,
    /// There are more matches than asked for.
    pub truncated: bool,
}

/// What [`FileMentionController::update`] reads: the inputs of the effect.
#[derive(Clone, Copy)]
pub struct FileMentionInputs<'a> {
    /// A turn runs.
    pub busy: bool,
    /// The text of the input box.
    pub draft: &'a str,
    /// The editor, once it exists.
    pub editor: Option<&'a dyn PromptInputEditor>,
    /// Finds the paths.
    pub list_workspace_path_suggestions: Option<&'a TuiListWorkspacePathSuggestions>,
}

/// A question for matching paths. The host runs [`FileMentionQuery::ask`] on a thread of its own
/// and gives the answer to [`FileMentionController::settle`].
#[derive(Clone)]
pub struct FileMentionQuery {
    /// What is asked for; its `abort_signal` fires when the answer is no longer wanted.
    pub request: TuiWorkspacePathSuggestionRequest,
    cancel: CancelToken,
    key: String,
    provider: TuiListWorkspacePathSuggestions,
}

impl FileMentionQuery {
    /// Asks the provider; blocks.
    pub fn ask(&self) -> Result<TuiWorkspacePathSuggestionResult, String> {
        (self.provider)(&self.request)
    }
}

/// What choosing a path reads and writes (the options of the original's controller).
pub trait FileMentionHost {
    /// `draft`.
    fn draft(&self) -> String;
    /// `editorRef.current`.
    fn editor(&mut self) -> Option<&mut dyn PromptInputEditor>;
    /// `nextAttachmentIdRef.current++`.
    fn next_attachment_id(&mut self) -> u64;
    /// The attachments of the draft.
    fn draft_attachments(&self) -> Vec<DraftAttachment>;
    /// `setDraftAttachments`.
    fn set_draft_attachments(&mut self, attachments: Vec<DraftAttachment>);
    /// `setDraftValue`.
    fn set_draft_value(&mut self, value: &str);
    /// `setSlashSelection`.
    fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>);
    /// `setStatus`.
    fn set_status(&mut self, status: &str);
}

/// The inputs the effect ran with last.
struct SeenInputs {
    busy: bool,
    draft: String,
    provider: Option<TuiListWorkspacePathSuggestions>,
}

/// `useFileMentionController`: the state of the suggestion list.
#[derive(Default)]
pub struct FileMentionController {
    /// The open list; none while the cursor is in no mention, or the list was dismissed.
    pub state: Option<FileMentionState>,
    dismissed_key: Option<String>,
    seen: Option<SeenInputs>,
    running: Option<CancelToken>,
}

impl FileMentionController {
    /// The host draws with these inputs. When one of them changed, the question before is
    /// aborted, and a mention at the cursor opens the list (rows it already shows for the same
    /// mention stay) and asks for its paths. The list closes while a turn runs, without a
    /// provider, without a mention, and for the mention Escape dismissed.
    pub fn update(&mut self, inputs: &FileMentionInputs<'_>) -> Option<FileMentionQuery> {
        let same = self.seen.as_ref().is_some_and(|seen| {
            let provider = match (&seen.provider, inputs.list_workspace_path_suggestions) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            provider && seen.busy == inputs.busy && seen.draft == inputs.draft
        });
        if same {
            return None;
        }
        self.stop();
        self.seen = Some(SeenInputs {
            busy: inputs.busy,
            draft: inputs.draft.to_string(),
            provider: inputs.list_workspace_path_suggestions.cloned(),
        });
        let cursor_offset = prompt_editor_cursor_offset(inputs.editor, utf16::len(inputs.draft));
        let active = resolve_active_file_mention(inputs.draft, Some(cursor_offset as f64));
        let (Some(provider), Some(active), false) =
            (inputs.list_workspace_path_suggestions, active, inputs.busy)
        else {
            self.state = None;
            return None;
        };
        let key = file_mention_key(&active);
        if self.dismissed_key.as_ref() == Some(&key) {
            self.state = None;
            return None;
        }
        let token = active.token.clone();
        self.state = Some(match self.state.take() {
            Some(current) if file_mention_key(&current.mention) == key => FileMentionState {
                mention: active,
                error: None,
                loading: true,
                ..current
            },
            _ => FileMentionState {
                mention: active,
                error: None,
                items: Vec::new(),
                loading: true,
                selected_index: 0,
                truncated: false,
            },
        });
        let cancel = CancelToken::new();
        self.running = Some(cancel.clone());
        Some(FileMentionQuery {
            request: TuiWorkspacePathSuggestionRequest {
                abort_signal: Some(cancel.clone()),
                limit: Some(FILE_MENTION_QUERY_LIMIT),
                token,
            },
            cancel,
            key,
            provider: provider.clone(),
        })
    }

    /// The answer to `query`: it fills the list, or says why it cannot; an answer to an aborted
    /// question, or for a mention the list no longer shows, changes nothing.
    pub fn settle(
        &mut self,
        query: &FileMentionQuery,
        answer: Result<TuiWorkspacePathSuggestionResult, String>,
    ) {
        if query.cancel.is_cancelled() {
            return;
        }
        let Some(state) = self
            .state
            .as_mut()
            .filter(|state| file_mention_key(&state.mention) == query.key)
        else {
            return;
        };
        state.loading = false;
        match answer {
            Ok(result) => {
                state.error = None;
                state.selected_index = clamp_index(state.selected_index as i64, result.items.len());
                state.items = result.items;
                state.truncated = result.truncated;
            }
            Err(message) => {
                state.error = Some(message);
                state.items = Vec::new();
                state.selected_index = 0;
                state.truncated = false;
            }
        }
    }

    /// The screen goes, or the inputs changed (the effect's cleanup): aborts the question.
    pub fn stop(&mut self) {
        if let Some(cancel) = self.running.take() {
            cancel.cancel(CancelReason::User);
        }
    }

    /// `handleKey`: a key while the list is open: Escape dismisses it for this mention, Up and
    /// Down move, Tab and Enter choose. Returns whether the key was used.
    pub fn handle_key(&mut self, key: &TuiKeyEvent, host: &mut dyn FileMentionHost) -> bool {
        let Some(state) = &mut self.state else {
            return false;
        };
        match key.name.as_str() {
            "escape" => {
                self.dismissed_key = Some(file_mention_key(&state.mention));
                self.state = None;
                host.set_status(FILE_MENTION_DISMISSED_STATUS);
                true
            }
            "up" | "down" => {
                let delta = if key.name == "up" { -1 } else { 1 };
                state.selected_index =
                    clamp_index(state.selected_index as i64 + delta, state.items.len());
                true
            }
            "tab" | "return" => {
                complete_file_mention(state, host);
                true
            }
            _ => false,
        }
    }
}

/// `promptEditorCursorOffset`: the editor's cursor, or `fallback_offset` without an editor. A
/// stale editor view (after the input box was built anew) gives the fallback too: the draft's
/// length keeps the detection of mentions working.
pub fn prompt_editor_cursor_offset(
    editor: Option<&dyn PromptInputEditor>,
    fallback_offset: usize,
) -> usize {
    editor
        .and_then(|editor| editor.cursor_offset().ok())
        .unwrap_or(fallback_offset)
}

/// `resolveActiveFileMention`: the mention that ends at the cursor (`None`: the end of the text):
/// the last `@` before it, at the start of the text or after a blank, with no blank between.
pub fn resolve_active_file_mention(
    text: &str,
    cursor_offset: Option<f64>,
) -> Option<ActiveFileMention> {
    let units: Vec<u16> = utf16::code_units(text).collect();
    let end_offset = clamp_offset(cursor_offset.unwrap_or(units.len() as f64), units.len());
    let before_cursor = &units[..end_offset];
    let trigger_index = before_cursor
        .iter()
        .rposition(|unit| *unit == FILE_MENTION_SIGIL as u16)?;
    if trigger_index > 0 && is_blank(units[trigger_index - 1]) != Some(true) {
        return None;
    }
    let token = &before_cursor[trigger_index + 1..];
    if token.iter().any(|unit| is_blank(*unit) == Some(true)) {
        return None;
    }
    Some(ActiveFileMention {
        end_offset,
        token: utf16::from_code_units(token),
        trigger_index,
    })
}

/// `/\s/u` on one UTF-16 unit; `None` for half of a surrogate pair, which is no blank.
fn is_blank(unit: u16) -> Option<bool> {
    char::from_u32(u32::from(unit)).map(is_js_whitespace)
}

/// The rows of the list that are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileMentionWindow<'a> {
    /// The paths.
    pub items: &'a [TuiWorkspacePathSuggestion],
    /// The highlighted one among them.
    pub selected_index: usize,
    /// How many paths stand above them.
    pub start_index: usize,
}

/// `visibleFileMentionWindow`: at most `max_visible` rows, the highlighted one among them.
pub fn visible_file_mention_window(
    items: &[TuiWorkspacePathSuggestion],
    selected_index: i64,
    max_visible: i64,
) -> FileMentionWindow<'_> {
    if items.is_empty() || max_visible <= 0 {
        return FileMentionWindow {
            items: &[],
            selected_index: 0,
            start_index: 0,
        };
    }
    let selected = clamp_index(selected_index, items.len());
    let visible_count =
        usize::try_from(max_visible).map_or(items.len(), |max| max.min(items.len()));
    let start_index = (selected + 1)
        .saturating_sub(visible_count)
        .min(items.len() - visible_count);
    FileMentionWindow {
        items: &items[start_index..start_index + visible_count],
        selected_index: selected - start_index,
        start_index,
    }
}

/// The highlighted path takes the mention's place: a directory stays a mention (the list opens on
/// what is in it), a file becomes an attachment (once per path) with a blank behind it.
fn complete_file_mention(state: &FileMentionState, host: &mut dyn FileMentionHost) {
    let chosen = clamp_index(state.selected_index as i64, state.items.len());
    let Some(item) = state.items.get(chosen) else {
        host.set_status(FILE_MENTION_EMPTY_STATUS);
        return;
    };
    host.set_slash_selection(None);
    let placeholder = format!("{FILE_MENTION_SIGIL}{}", item.path);
    if item.kind == TuiWorkspacePathKind::Directory {
        replace_mention_text(host, &state.mention, &placeholder);
        return;
    }
    let mut attachments = host.draft_attachments();
    let attached = attachments
        .iter()
        .any(|one| matches!(one, DraftAttachment::File(file) if file.placeholder == placeholder));
    if !attached {
        attachments.push(DraftAttachment::File(DraftFileAttachment {
            id: host.next_attachment_id(),
            path: item.path.clone(),
            placeholder: placeholder.clone(),
        }));
    }
    host.set_draft_attachments(attachments);
    replace_mention_text(host, &state.mention, &format!("{placeholder} "));
    host.set_status(&format!(
        "{FILE_MENTION_ATTACHED_STATUS_PREFIX} {placeholder}."
    ));
}

fn replace_mention_text(
    host: &mut dyn FileMentionHost,
    mention: &ActiveFileMention,
    replacement: &str,
) {
    let draft = host.draft();
    if let Some(editor) = host.editor()
        && let Ok(text) = replace_in_editor(editor, mention, replacement)
    {
        // The original sets the draft before the focus, inside the same guard: a focus that
        // fails then sets the draft a second time, from the text before the edit.
        host.set_draft_value(&text);
        if host.editor().is_none_or(|editor| editor.focus().is_ok()) {
            return;
        }
    }
    let end = i64::try_from(mention.end_offset).unwrap_or(i64::MAX);
    let start = i64::try_from(mention.trigger_index).unwrap_or(i64::MAX);
    let value = format!(
        "{}{replacement}{}",
        utf16::slice(&draft, 0, start),
        utf16::slice_from(&draft, end)
    );
    host.set_draft_value(&value);
}

/// The text from the `@` to the cursor becomes `replacement`; gives the editor's text after it.
fn replace_in_editor(
    editor: &mut dyn PromptInputEditor,
    mention: &ActiveFileMention,
    replacement: &str,
) -> Result<String, StaleEditor> {
    let end_offset = editor.cursor_offset()?;
    editor.set_cursor_offset(mention.trigger_index)?;
    let start_cursor = editor.logical_cursor()?;
    editor.set_cursor_offset(end_offset)?;
    let end_cursor = editor.logical_cursor()?;
    editor.delete_range(start_cursor, end_cursor)?;
    editor.insert_text(replacement)?;
    editor.plain_text()
}

fn file_mention_key(mention: &ActiveFileMention) -> String {
    format!(
        "{}:{}:{}",
        mention.trigger_index, mention.end_offset, mention.token
    )
}

fn clamp_offset(offset: f64, length: usize) -> usize {
    if !offset.is_finite() {
        return length;
    }
    offset.trunc().clamp(0.0, length as f64) as usize
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_sidebar::tests::record;

    #[test]
    fn the_mention_at_the_cursor_is_the_recorded_one() {
        let rows = record("activeMention");
        assert_eq!(rows.len(), 16);
        for row in rows {
            let cursor = if row["cursor"] == "NaN" {
                Some(f64::NAN)
            } else {
                row["cursor"].as_f64()
            };
            let active = resolve_active_file_mention(row["text"].as_str().unwrap(), cursor);
            assert_eq!(json!(active), row["active"], "{row}");
        }
    }

    #[test]
    fn the_window_follows_the_highlighted_path_as_recorded() {
        for row in record("mentionWindow") {
            let count = row["count"].as_u64().unwrap();
            let items: Vec<TuiWorkspacePathSuggestion> = (0..count)
                .map(|index| TuiWorkspacePathSuggestion {
                    kind: if index % 3 == 0 {
                        TuiWorkspacePathKind::Directory
                    } else {
                        TuiWorkspacePathKind::File
                    },
                    path: format!("p{index}"),
                })
                .collect();
            let window = visible_file_mention_window(
                &items,
                row["selected"].as_i64().unwrap(),
                row["max"].as_i64().unwrap(),
            );
            let shown = json!({
                "items": window.items,
                "selectedIndex": window.selected_index,
                "startIndex": window.start_index,
            });
            assert_eq!(shown, row["window"], "{row}");
        }
    }

    /// A one-line editor, or one whose view is gone.
    #[derive(Default)]
    struct Editor {
        text: String,
        cursor: usize,
        focused: bool,
        stale: bool,
        unfocusable: bool,
    }

    impl Editor {
        fn live<T>(&self, value: T) -> Result<T, StaleEditor> {
            if self.stale {
                Err(StaleEditor)
            } else {
                Ok(value)
            }
        }
    }

    impl PromptInputEditor for Editor {
        fn cursor_offset(&self) -> Result<usize, StaleEditor> {
            self.live(self.cursor)
        }
        fn set_cursor_offset(&mut self, offset: usize) -> Result<(), StaleEditor> {
            self.cursor = self.live(offset)?;
            Ok(())
        }
        fn logical_cursor(&self) -> Result<LogicalCursor, StaleEditor> {
            self.live(LogicalCursor {
                row: 0,
                col: self.cursor,
            })
        }
        fn delete_range(
            &mut self,
            start: LogicalCursor,
            end: LogicalCursor,
        ) -> Result<(), StaleEditor> {
            self.text.replace_range(start.col..end.col, "");
            self.cursor = start.col;
            Ok(())
        }
        fn insert_text(&mut self, text: &str) -> Result<(), StaleEditor> {
            self.text.insert_str(self.cursor, text);
            self.cursor += text.len();
            Ok(())
        }
        fn plain_text(&self) -> Result<String, StaleEditor> {
            self.live(self.text.clone())
        }
        fn set_text(&mut self, text: &str) -> Result<(), StaleEditor> {
            self.text = text.to_string();
            Ok(())
        }
        fn goto_buffer_end(&mut self) -> Result<(), StaleEditor> {
            self.cursor = self.text.len();
            Ok(())
        }
        fn focus(&mut self) -> Result<(), StaleEditor> {
            self.focused = self.live(!self.unfocusable)?;
            if self.unfocusable {
                Err(StaleEditor)
            } else {
                Ok(())
            }
        }
        fn focused(&self) -> bool {
            self.focused
        }
    }

    #[derive(Default)]
    struct Host {
        draft: String,
        editor: Option<Editor>,
        attachments: Vec<DraftAttachment>,
        next_id: u64,
        trace: Vec<Value>,
    }

    impl FileMentionHost for Host {
        fn draft(&self) -> String {
            self.draft.clone()
        }
        fn editor(&mut self) -> Option<&mut dyn PromptInputEditor> {
            self.editor
                .as_mut()
                .map(|editor| editor as &mut dyn PromptInputEditor)
        }
        fn next_attachment_id(&mut self) -> u64 {
            self.next_id += 1;
            self.next_id - 1
        }
        fn draft_attachments(&self) -> Vec<DraftAttachment> {
            self.attachments.clone()
        }
        fn set_draft_attachments(&mut self, attachments: Vec<DraftAttachment>) {
            self.trace.push(json!(["attachments", attachments]));
            self.attachments = attachments;
        }
        fn set_draft_value(&mut self, value: &str) {
            self.trace.push(json!(["draft", value]));
            self.draft = value.to_string();
        }
        fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>) {
            assert!(selection.is_none());
            self.trace.push(json!(["slash", null]));
        }
        fn set_status(&mut self, status: &str) {
            self.trace.push(json!(["status", status]));
        }
    }

    /// Seven scripts of drafts, keys and answers without an editor: the state after each step,
    /// which questions were aborted, and every call in its order.
    #[test]
    fn the_controller_steps_are_the_recorded_ones() {
        let rows = record("mentionController");
        assert_eq!(rows.len(), 7);
        for row in rows {
            let provider: TuiListWorkspacePathSuggestions =
                Arc::new(|_| Err("the test answers itself".to_string()));
            let mut offered = Some(&provider);
            let mut busy = false;
            let mut host = Host {
                next_id: 4,
                ..Host::default()
            };
            let mut controller = FileMentionController::default();
            let mut asks: Vec<FileMentionQuery> = Vec::new();
            let steps = row["steps"].as_array().unwrap();
            for (step, expected) in steps.iter().zip(row["states"].as_array().unwrap()) {
                if let Some(draft) = step["draft"].as_str() {
                    host.draft = draft.to_string();
                }
                busy = step["busy"].as_bool().unwrap_or(busy);
                if step["provider"] == json!(false) {
                    offered = None;
                }
                let ask = |part: &Value| asks[part["ask"].as_u64().unwrap() as usize].clone();
                if step["answer"].is_object() {
                    let result = TuiWorkspacePathSuggestionResult {
                        items: serde_json::from_value(step["answer"]["items"].clone()).unwrap(),
                        truncated: step["answer"]["truncated"].as_bool().unwrap_or(false),
                    };
                    controller.settle(&ask(&step["answer"]), Ok(result));
                }
                if step["fail"].is_object() {
                    let fail = &step["fail"];
                    let message = fail["text"].as_str().or(fail["message"].as_str()).unwrap();
                    controller.settle(&ask(fail), Err(message.to_string()));
                }
                let handled = step["key"]
                    .as_str()
                    .map(|name| controller.handle_key(&TuiKeyEvent::named(name), &mut host));
                let draft = host.draft.clone();
                let query = controller.update(&FileMentionInputs {
                    busy,
                    draft: &draft,
                    editor: None,
                    list_workspace_path_suggestions: offered,
                });
                if let Some(query) = query {
                    let request = &query.request;
                    host.trace
                        .push(json!(["ask", request.token, request.limit]));
                    asks.push(query);
                }
                let aborted: Vec<bool> = asks
                    .iter()
                    .map(|ask| ask.request.abort_signal.as_ref().unwrap().is_cancelled())
                    .collect();
                assert_eq!(
                    json!({
                        "handled": handled, "draft": host.draft, "state": controller.state,
                        "aborted": aborted,
                    }),
                    *expected,
                    "{}, {step}",
                    row["label"]
                );
            }
            assert_eq!(json!(host.trace), row["trace"], "{}", row["label"]);
        }
    }

    /// The cursor's fallback is recorded; the replacement in an editor is read from the original
    /// (the record has no editor).
    #[test]
    fn an_editor_gives_the_cursor_and_takes_the_replacement() {
        let at = |cursor: usize, stale: bool| Editor {
            cursor,
            stale,
            ..Editor::default()
        };
        assert_eq!(
            json!([
                prompt_editor_cursor_offset(None, 7),
                prompt_editor_cursor_offset(Some(&at(3, false)), 7),
                prompt_editor_cursor_offset(Some(&at(3, true)), 7),
                FILE_MENTION_VISIBLE_COUNT,
            ]),
            record("cursorOffset")[0]
        );
        for (stale, unfocusable, sets) in [(false, false, 1), (true, false, 1), (false, true, 2)] {
            let mut host = Host {
                draft: "see @s, please".to_string(),
                editor: Some(Editor {
                    text: "see @s, please".to_string(),
                    cursor: 6,
                    focused: false,
                    stale,
                    unfocusable,
                }),
                ..Host::default()
            };
            let mention = ActiveFileMention {
                end_offset: 6,
                token: "s".to_string(),
                trigger_index: 4,
            };
            replace_mention_text(&mut host, &mention, "@src/a.ts ");
            assert_eq!(
                host.trace,
                vec![json!(["draft", "see @src/a.ts , please"]); sets]
            );
            let editor = host.editor.unwrap();
            assert_eq!(editor.focused(), !stale && !unfocusable);
            assert_eq!(editor.cursor, if stale { 6 } else { 14 });
        }
    }
}
