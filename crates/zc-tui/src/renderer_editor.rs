//! The fifth piece of the renderer, a file of the port's own: the text editor of the input box. In
//! the original it is the `TextareaRenderable` of the terminal library, which `app-input-pane.tsx`
//! mounts; here it is the text area of `zc-term` behind the trait [`PromptInputEditor`].
//!
//! WHO CALLS IT: `renderer_screen.rs` has the one editor of a terminal, calls
//! [`TuiInputEditor::update`] before each drawing and `app_view.rs` draws its node; `renderer.rs`
//! hands it the keys and the pastes. Nothing in the program calls those until the maker of the
//! renderer, the last piece, is written.
//!
//! WHERE THE TEXT LIVES: in the text area, behind the one lock of [`TuiInputEditor`]. The draft of
//! the application is a second copy, as in the original. The thread of the interface writes it
//! (a key, a paste, a new draft), and so does, through the handle, any thread that changes the
//! state of the application, under the lock of that state.
//!
//! THE LOCK is the last one in the order: the application's state, the renderer's parts, the
//! editor. No call into the application, no send and no paint is made under it: [`TuiInputEditor::edit`]
//! and [`TuiInputEditor::paste`] copy the text out and let it go before they tell the application.
//! A poisoned lock is taken over.
//!
//! WHEN IT EXISTS: while the input area is the composer, as the `ref` of the original. It goes with
//! it, its undo too, and the handle answers [`StaleEditor`] then.
//!
//! WHY `InputPane` IS NOT CALLED HERE: it compares the text with the draft of the last DRAWING, and
//! the keys of one read are all handled before the next one. Of "x, backspace" the draft would keep
//! the x, of "x, Enter" the editor would. This file keeps the last text that it told or was given.
//! Its two helper functions take a `dyn PromptInputEditor`, which the mounted editor is not;
//! `Mounted::follow` does their two steps on the text area.
//!
//! NOT COMPARED WITH THE ORIGINAL, whose library stands in neither source tree:
//! - Enter and a line feed submit, both with Shift make a line: the original's own four bindings.
//!   Every other key is the text area's own, Alt+Enter (a line) and the Ctrl keys among them; Up on
//!   the first row and Down on the last do nothing here.
//! - The column of a [`LogicalCursor`] counts UTF-16 units from the start of its line. Its one user
//!   hands it back to the same editor.
//! - A draft from outside takes the undo with it; a new editor has its cursor at the end; the
//!   colours of a selection are the text area's.
//! - A PASTE HAS NO LIMIT OF SIZE, AND EACH CHANGE COPIES THE WHOLE TEXT. A paste is one step of
//!   undo; its line breaks become `\n`, and control characters other than a tab go.
//!
//! What is typed and pasted is a user's content: the debug text of [`TuiInputEditor`] is its name
//! alone, no other type here has one, and no error, log line or panic text of this file names any
//! of it.

use std::fmt;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zc_json::utf16::{byte_index_to_utf16, utf16_to_byte_index};
use zc_term::event::{KeyCode, KeyEvent, Mods};
use zc_term::node::Node;
use zc_term::widgets::textarea::{Outcome, Pos, TextArea, TextAreaStyles};

use crate::app::TuiApp;
use crate::app_input_pane::{
    InputPaneProps, InputPaneView, LogicalCursor, PromptInputEditor, StaleEditor,
};
use crate::app_keyboard::{KeyEventType, TuiKeyboardKey};
use crate::theme::PaletteColor;
use crate::theme::legacy_palette::{background, foreground};

/// The editor of the input box, there or not. A clone is the same editor.
#[derive(Clone, Default)]
pub struct TuiInputEditor(Arc<Mutex<Option<Mounted>>>);

/// The name alone: the text is a user's, and the lock is not taken for it.
impl fmt::Debug for TuiInputEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TuiInputEditor")
    }
}

/// The editor while the composer is shown.
struct Mounted {
    area: TextArea,
    /// The last text that the application was told or gave.
    told: String,
    /// The last `resetCursorToEndVersion`.
    version: i64,
    /// The last `focused` of the props; the focus itself can be set in between.
    asked_focus: bool,
    focused: bool,
}

/// What a key or a paste did, with the text for the application.
enum Edited {
    Nothing,
    /// The cursor or the selection.
    Moved,
    Changed(String),
    Submitted(String),
}

impl TuiInputEditor {
    /// A key that the application did not use up, on the thread of the interface. True where the
    /// screen is to be drawn although the application was told nothing.
    pub fn edit(&self, key: &TuiKeyboardKey, app: &TuiApp) -> bool {
        let Some(event) = event_of(key) else {
            return false;
        };
        let edited = self.with_focus(|area| area.handle(&event));
        tell(edited, app)
    }

    /// A pasted text, on the thread of the interface; dropped without the focus.
    pub fn paste(&self, text: &str, app: &TuiApp) {
        let edited = self.with_focus(|area| area.handle_paste(text));
        tell(edited, app);
    }

    /// Before each drawing: the props of the input box and its `resetCursorToEndVersion`, none
    /// while the composer is not shown. Gives whether the editor is there, where that changed.
    pub fn update(&self, shown: Option<(&InputPaneProps<'_>, i64)>) -> Option<bool> {
        let mut held = self.lock();
        let Some((props, version)) = shown else {
            return held.take().map(|_| false);
        };
        if let Some(mounted) = held.as_mut() {
            mounted.follow(props, version);
            return None;
        }
        *held = Some(Mounted {
            area: TextArea::with_text(props.value),
            told: props.value.to_string(),
            version,
            asked_focus: props.focused,
            focused: props.focused,
        });
        Some(true)
    }

    /// The element of the editor in its box; none while it is not there. It stays in the thread
    /// that asked for it.
    pub fn node(&self, view: &InputPaneView) -> Option<Node> {
        let panel = background(PaletteColor::Panel.hex());
        let styles = TextAreaStyles {
            text: foreground(PaletteColor::Text.hex()).patch(panel),
            placeholder: foreground(PaletteColor::Muted.hex()).patch(panel),
            ..TextAreaStyles::default()
        };
        let rows = u16::try_from(view.editor_rows).unwrap_or(u16::MAX);
        let mut held = self.lock();
        let mounted = held.as_mut()?;
        mounted.area = mem::take(&mut mounted.area)
            .with_styles(styles)
            .with_placeholder(view.placeholder);
        // In a column of its own: the layout takes the flexible width of the text area for a weight
        // on both axes, and in the column of the box it would get a part of the free row.
        Some(Node::column(vec![mounted.area.node(rows, mounted.focused)]))
    }

    /// The editor as the application holds it.
    pub fn handle(&self) -> Box<dyn PromptInputEditor + Send> {
        Box::new(self.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Option<Mounted>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets the text area work, where it has the focus. The lock is let go at the return.
    fn with_focus(&self, work: impl FnOnce(&mut TextArea) -> Outcome) -> Edited {
        match self.lock().as_mut() {
            Some(mounted) if mounted.focused => {
                let outcome = work(&mut mounted.area);
                mounted.edited(outcome)
            }
            _ => Edited::Nothing,
        }
    }

    /// Works on the editor that is there. The lock is let go at the return.
    fn live<R>(&self, work: impl FnOnce(&mut Mounted) -> R) -> Result<R, StaleEditor> {
        self.lock().as_mut().map(work).ok_or(StaleEditor)
    }
}

/// Tells the application, with no lock of this file held.
fn tell(edited: Edited, app: &TuiApp) -> bool {
    match edited {
        Edited::Nothing => return false,
        Edited::Moved => return true,
        Edited::Changed(text) => app.set_draft_value(&text),
        Edited::Submitted(text) => app.submit_value(&text, None),
    }
    false
}

impl Mounted {
    fn edited(&mut self, outcome: Outcome) -> Edited {
        match outcome {
            Outcome::Changed => {
                self.told = self.area.text();
                Edited::Changed(self.told.clone())
            }
            Outcome::Submit => {
                self.told = self.area.text();
                Edited::Submitted(self.told.clone())
            }
            Outcome::Handled => Edited::Moved,
            Outcome::Ignored | Outcome::HistoryPrev | Outcome::HistoryNext => Edited::Nothing,
        }
    }

    /// The effects of the original's `InputPane`: another draft goes into the editor, a new
    /// version moves the cursor to the end.
    fn follow(&mut self, props: &InputPaneProps<'_>, version: i64) {
        if self.told != props.value {
            self.told = props.value.to_string();
            if self.area.text() != props.value {
                // The cursor goes to the end with it.
                self.area.set_text(props.value);
            }
        }
        if version > 0 && self.version != version {
            self.version = version;
            self.area.move_buffer_end(false);
        }
        if self.asked_focus != props.focused {
            self.asked_focus = props.focused;
            self.focused = props.focused;
        }
    }

    /// The place of `cursor`, the nearest one where the text has none.
    fn place(&self, cursor: LogicalCursor) -> Pos {
        let lines = self.area.lines();
        let line = cursor.row.min(lines.len().saturating_sub(1));
        let text = lines.get(line).map_or("", String::as_str);
        Pos {
            line,
            col: utf16_to_byte_index(text, cursor.col),
        }
    }

    /// Deletes by the text area's own moves, so that undo brings it back.
    fn delete_range(&mut self, start: LogicalCursor, end: LogicalCursor) {
        let (start, end) = (self.place(start), self.place(end));
        self.area.set_cursor(start);
        while self.area.cursor() < end {
            let before = self.area.cursor();
            self.area.move_right(true);
            if self.area.cursor() == before {
                break;
            }
        }
        if self.area.has_selection() {
            self.area.delete_backward();
        }
    }
}

/// The handle of the application. It calls this under the lock of its state, from any thread.
impl PromptInputEditor for TuiInputEditor {
    fn cursor_offset(&self) -> Result<usize, StaleEditor> {
        self.live(|one| byte_index_to_utf16(&one.area.text(), one.area.cursor_offset()))
    }
    fn set_cursor_offset(&mut self, offset: usize) -> Result<(), StaleEditor> {
        self.live(|one| {
            let offset = utf16_to_byte_index(&one.area.text(), offset);
            one.area.set_cursor_offset(offset);
        })
    }
    fn logical_cursor(&self) -> Result<LogicalCursor, StaleEditor> {
        self.live(|one| {
            let Pos { line, col } = one.area.cursor();
            let text = one.area.lines().get(line).map_or("", String::as_str);
            LogicalCursor {
                row: line,
                col: byte_index_to_utf16(text, col),
            }
        })
    }
    fn delete_range(
        &mut self,
        start: LogicalCursor,
        end: LogicalCursor,
    ) -> Result<(), StaleEditor> {
        self.live(|one| one.delete_range(start, end))
    }
    fn insert_text(&mut self, text: &str) -> Result<(), StaleEditor> {
        self.live(|one| {
            one.area.insert_str(text);
        })
    }
    fn plain_text(&self) -> Result<String, StaleEditor> {
        self.live(|one| one.area.text())
    }
    fn set_text(&mut self, text: &str) -> Result<(), StaleEditor> {
        self.live(|one| one.area.set_text(text))
    }
    fn goto_buffer_end(&mut self) -> Result<(), StaleEditor> {
        self.live(|one| one.area.move_buffer_end(false))
    }
    fn focus(&mut self) -> Result<(), StaleEditor> {
        self.live(|one| one.focused = true)
    }
    fn focused(&self) -> bool {
        self.live(|one| one.focused).unwrap_or(false)
    }
}

/// The key table of `renderer_input.rs` backwards: a key of the interface as the text area knows
/// it. None for a key that is let go and for one that the text area has no use for.
fn event_of(key: &TuiKeyboardKey) -> Option<KeyEvent> {
    if key.event_type == KeyEventType::Release {
        return None;
    }
    let (alt, pressed) = (key.key.meta || key.option, &key.key);
    let mut mods = Mods::NONE;
    for (held, one) in [
        (pressed.shift, Mods::SHIFT),
        (alt, Mods::ALT),
        (pressed.ctrl, Mods::CTRL),
    ] {
        if held {
            mods |= one;
        }
    }
    let code = match pressed.name.as_str() {
        "return" | "linefeed" => KeyCode::Enter,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "escape" => KeyCode::Esc,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "space" => KeyCode::Char(' '),
        // What was typed has its capitals and what is beyond ASCII; with Ctrl or Alt the name
        // is the letter.
        name if pressed.ctrl || alt => KeyCode::Char(only_char(name)?),
        _ => KeyCode::Char(only_char(&pressed.sequence).filter(|typed| !typed.is_control())?),
    };
    Some(KeyEvent::new(code, mods))
}

fn only_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io;
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::Duration;

    use zc_rt::CancelToken;
    use zc_term::event::{KeyCode, Mods};

    use super::*;
    use crate::app::TuiAppHost;
    use crate::app_copy::SelectionCopyResult;
    use crate::app_input_pane::input_pane;
    use crate::app_selection_keyboard::TuiKeyEvent;
    use crate::renderer_input::{TuiInput, TuiRead, read_input};
    use crate::renderer_screen::paint_screen;
    use crate::tui::TuiRendererEvent;
    use crate::types::tests::tui_options;

    /// No passing run waits this long.
    const WATCHDOG: Duration = Duration::from_secs(5);
    /// A letter outside the first plane: one character, two UTF-16 units, four bytes.
    const LETTER: char = '\u{10400}';

    /// An application that is never drawn; what it would run on a thread is dropped.
    fn app_with(redraw: impl Fn() + Send + Sync + 'static) -> TuiApp {
        let host = TuiAppHost {
            copy_selection: Arc::new(|| -> SelectionCopyResult {
                unreachable!("nothing is copied in these tests")
            }),
            has_copyable_selection: Arc::new(|| false),
            on_exit: Arc::new(|_| {}),
            spawn: Arc::new(drop),
            redraw: Arc::new(redraw),
            now_ms: Arc::new(|| 0),
        };
        TuiApp::new(&Arc::new(tui_options()), host, 100.0)
    }

    fn draft(app: &TuiApp) -> String {
        app.view(|props| props.draft.to_string())
    }

    fn props(value: &str, focused: bool) -> InputPaneProps<'_> {
        InputPaneProps {
            busy: false,
            content_width: None,
            focused,
            mode: None,
            model: "m",
            thought_level: "high",
            value,
        }
    }

    /// An editor that was shown with this draft and the focus.
    fn shown(value: &str) -> TuiInputEditor {
        let editor = TuiInputEditor::default();
        assert!(editor.update(Some((&props(value, true), 0))) == Some(true));
        editor
    }

    fn text(editor: &TuiInputEditor) -> Option<String> {
        editor.handle().plain_text().ok()
    }

    fn key(name: &str, ctrl: bool, shift: bool, sequence: &str) -> TuiKeyboardKey {
        TuiKeyboardKey {
            key: TuiKeyEvent {
                name: name.to_string(),
                ctrl,
                shift,
                sequence: sequence.to_string(),
                ..TuiKeyEvent::default()
            },
            ..TuiKeyboardKey::default()
        }
    }

    fn typed(letter: &str) -> TuiKeyboardKey {
        key(letter, false, false, letter)
    }

    fn undo() -> TuiKeyboardKey {
        key("z", true, false, "\u{1a}")
    }

    fn app() -> TuiApp {
        app_with(|| {})
    }

    #[test]
    fn the_editor_is_free_while_the_application_is_told() {
        let editor = shown("");
        let answers = Arc::new(Mutex::new(Vec::new()));
        let (seen, told) = (editor.clone(), Arc::clone(&answers));
        // The application calls this inside the call that tells it, on the interface's thread.
        let app = app_with(move || {
            let (sender, answer) = channel();
            let seen = seen.clone();
            thread::spawn(move || sender.send(text(&seen).is_some()));
            let answered = answer.recv_timeout(WATCHDOG) == Ok(true);
            told.lock().expect("the answers").push(answered);
        });
        let calls: [(&str, &dyn Fn()); 3] = [
            ("a key", &|| {
                editor.edit(&typed("x"), &app);
            }),
            ("a paste", &|| editor.paste("one", &app)),
            ("a submission", &|| {
                editor.edit(&key("return", false, false, "\r"), &app);
            }),
        ];
        for (what, call) in calls {
            call();
            let answered = std::mem::take(&mut *answers.lock().expect("the answers"));
            assert!(answered.first() == Some(&true), "{what}");
            assert!(answered.iter().all(|answered| *answered), "{what}");
        }
    }

    #[test]
    fn keys_between_two_drawings_leave_the_editor_and_the_draft_equal() {
        let (editor, app) = (shown(""), app());
        editor.edit(&typed("x"), &app);
        assert!(draft(&app) == "x", "the x is told");
        editor.edit(&key("backspace", false, false, ""), &app);
        assert!(draft(&app).is_empty(), "the backspace is told");
        editor.edit(&typed("x"), &app);
        editor.edit(&key("return", false, false, "\r"), &app);
        assert!(draft(&app).is_empty(), "the x is submitted");
        assert!(editor.update(Some((&props("", true), 0))).is_none());
        assert!(
            text(&editor).as_deref() == Some(""),
            "the editor is emptied"
        );
    }

    #[test]
    fn offsets_and_columns_count_utf16_units() {
        let editor = shown(&format!("{LETTER}b\nc"));
        let mut handle = editor.handle();
        assert!(handle.cursor_offset() == Ok(5), "the end");
        for (offset, row, col) in [(0, 0, 0), (2, 0, 2), (3, 0, 3), (4, 1, 0), (5, 1, 1)] {
            assert!(handle.set_cursor_offset(offset).is_ok());
            assert!(handle.cursor_offset() == Ok(offset), "offset {offset}");
            let cursor = handle.logical_cursor();
            assert!(cursor == Ok(LogicalCursor { row, col }), "cursor {offset}");
        }
    }

    #[test]
    fn a_range_is_deleted_and_comes_back_with_undo() {
        let whole = format!("a {LETTER}b\nc d");
        let (editor, app) = (shown(&whole), app());
        let mut handle = editor.handle();
        let start = LogicalCursor { row: 0, col: 2 };
        let end = LogicalCursor { row: 1, col: 1 };
        assert!(handle.delete_range(start, end).is_ok());
        assert!(
            text(&editor).as_deref() == Some("a  d"),
            "the range is gone"
        );
        assert!(
            handle.cursor_offset() == Ok(2),
            "the cursor is at its start"
        );
        assert!(handle.delete_range(start, start).is_ok());
        assert!(text(&editor).as_deref() == Some("a  d"), "an empty range");
        editor.edit(&undo(), &app);
        assert!(text(&editor) == Some(whole), "undo");
    }

    /// Bytes of a terminal, read once.
    struct Bytes(Option<Vec<u8>>);

    impl TuiInput for Bytes {
        fn read(&mut self, _: Option<Duration>, bytes: &mut Vec<u8>) -> io::Result<TuiRead> {
            Ok(self.0.take().map_or(TuiRead::Woken, |sent| {
                *bytes = sent;
                TuiRead::Bytes
            }))
        }
        fn waker(&self) -> Box<dyn FnOnce() + Send> {
            Box::new(|| ())
        }
    }

    #[test]
    fn what_a_terminal_sends_reaches_the_text_area_as_its_key() {
        let letter = LETTER.to_string();
        let rows: Vec<(&str, KeyCode, Mods)> = vec![
            ("\r", KeyCode::Enter, Mods::NONE),
            ("\n", KeyCode::Enter, Mods::NONE),
            ("\u{1b}[13;2u", KeyCode::Enter, Mods::SHIFT),
            ("\u{1b}[A", KeyCode::Up, Mods::NONE),
            ("\u{1b}[B", KeyCode::Down, Mods::NONE),
            ("\u{1b}[C", KeyCode::Right, Mods::NONE),
            ("\u{1b}[D", KeyCode::Left, Mods::NONE),
            ("\u{1b}[H", KeyCode::Home, Mods::NONE),
            ("\u{1b}[F", KeyCode::End, Mods::NONE),
            ("\u{1b}[5~", KeyCode::PageUp, Mods::NONE),
            ("\u{1b}[6~", KeyCode::PageDown, Mods::NONE),
            ("\u{1b}[3~", KeyCode::Delete, Mods::NONE),
            ("\u{7f}", KeyCode::Backspace, Mods::NONE),
            ("\u{1b}[1;2D", KeyCode::Left, Mods::SHIFT),
            ("\u{1b}[1;5C", KeyCode::Right, Mods::CTRL),
            ("a", KeyCode::Char('a'), Mods::NONE),
            ("A", KeyCode::Char('A'), Mods::SHIFT),
            (" ", KeyCode::Char(' '), Mods::NONE),
            ("<", KeyCode::Char('<'), Mods::NONE),
            ("\u{1}", KeyCode::Char('a'), Mods::CTRL),
            ("\u{1b}b", KeyCode::Char('b'), Mods::ALT),
            (&letter, KeyCode::Char(LETTER), Mods::NONE),
        ];
        let mut failed = Vec::new();
        for (row, (sent, code, mods)) in rows.into_iter().enumerate() {
            let keys = RefCell::new(Vec::new());
            let tell = |event| {
                if let TuiRendererEvent::Key(key) = event {
                    keys.borrow_mut().push(event_of(&key));
                }
            };
            let mut bytes = Bytes(Some(sent.as_bytes().to_vec()));
            let life = CancelToken::new();
            assert!(read_input(&mut bytes, &life, &tell, &drop, &|_| (), &|| ()).is_ok());
            if keys.into_inner() != [Some(KeyEvent::new(code, mods))] {
                failed.push(row);
            }
        }
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    #[test]
    fn the_debug_text_holds_nothing_of_the_text() {
        let editor = shown("marked");
        assert!(text(&editor).is_some_and(|text| text == "marked"));
        assert!(format!("{editor:?}") == "TuiInputEditor", "its name alone");
    }

    #[test]
    fn enter_submits_and_with_shift_it_makes_a_line() {
        for name in ["return", "linefeed"] {
            let (editor, app) = (shown(""), app());
            editor.edit(&typed("x"), &app);
            editor.edit(&key(name, false, true, ""), &app);
            assert!(draft(&app) == "x\n", "{name} with shift");
            editor.edit(&key(name, false, false, ""), &app);
            assert!(draft(&app).is_empty(), "{name}");
        }
    }

    #[test]
    fn a_paste_is_one_step_and_needs_the_focus() {
        let (editor, app) = (shown("ab"), app());
        editor.paste("one\r\ntwo", &app);
        assert!(draft(&app) == "abone\ntwo", "the paste");
        editor.edit(&undo(), &app);
        assert!(draft(&app) == "ab", "one step of undo");
        assert!(editor.update(Some((&props("ab", false), 0))).is_none());
        editor.paste("one", &app);
        assert!(!editor.edit(&typed("x"), &app), "a key without the focus");
        assert!(text(&editor).as_deref() == Some("ab"), "without the focus");
        assert!(editor.handle().focus().is_ok() && editor.handle().focused());
        assert!(editor.update(Some((&props("ab", false), 0))).is_none());
        assert!(
            editor.handle().focused(),
            "the focus stays until the draw changes its word"
        );
    }

    #[test]
    fn a_draft_from_outside_moves_the_cursor_and_the_same_one_does_not() {
        let editor = shown("a");
        let mut handle = editor.handle();
        let steps = [
            ("word", 0, 4, "a new draft"),
            ("word", 0, 0, "the same draft"),
            ("word", 1, 4, "a new version"),
            ("word", 1, 0, "the same version"),
            ("a\r\nb", 1, 3, "a draft with another line break"),
            ("a\r\nb", 1, 0, "that draft again"),
        ];
        for (value, version, cursor, what) in steps {
            assert!(handle.set_cursor_offset(0).is_ok());
            assert!(
                editor
                    .update(Some((&props(value, true), version)))
                    .is_none()
            );
            assert!(handle.cursor_offset() == Ok(cursor), "{what}");
        }
    }

    #[test]
    fn the_editor_goes_with_the_composer() {
        let (editor, app) = (shown("a"), app());
        let mut handle = editor.handle();
        assert!(handle.focused() && handle.plain_text().is_ok());
        assert!(editor.update(None) == Some(false), "it goes");
        assert!(editor.update(None).is_none(), "it goes once");
        assert!(handle.plain_text().is_err() && handle.focus().is_err());
        assert!(!handle.focused() && !editor.edit(&typed("x"), &app));
        assert!(editor.update(Some((&props("b", true), 0))) == Some(true));
        assert!(handle.plain_text().is_ok_and(|text| text == "b"));
    }

    #[test]
    fn the_node_shows_the_text_or_the_placeholder() {
        let editor = shown("one two");
        let first_line = || {
            let mut view = app().view(|app| input_pane(&props("", true), app.copy));
            view.placeholder = "type here";
            let node = editor.node(&view)?;
            let grid = paint_screen(node, (20, 2), "#102030").grid;
            grid.text_lines()
                .first()
                .map(|line| line.trim_end().to_string())
        };
        assert!(first_line().as_deref() == Some("one two"), "the text");
        assert!(editor.handle().set_text("").is_ok());
        assert!(
            first_line().as_deref() == Some("type here"),
            "the placeholder"
        );
    }
}
