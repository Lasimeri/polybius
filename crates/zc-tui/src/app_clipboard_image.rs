//! Port of `apps/zcode-cli/packages/tui/src/app-clipboard-image.ts`: an image from the clipboard
//! becomes an attachment of the draft, with a placeholder in the text.
//!
//! Differences: the callback of `useClipboardImagePaste` is cut where it awaits:
//! [`begin_clipboard_image_paste`] gives a [`ClipboardImageRead`], which the host runs on a thread
//! of its own, and [`finish_clipboard_image_paste`] takes what it read. The refs and setters are
//! the trait [`ClipboardImageHost`]. An editor that is gone fails the paste with the text the
//! original's editor throws (read in the library, not probed). This file reaches no clipboard: the
//! reader is the option `readClipboardImage`.

use zc_json::number::is_js_whitespace;
use zc_rt::CancelToken;

use crate::app_file_mentions::{PromptInputEditor, StaleEditor};
use crate::app_input::is_valid_clipboard_image;
use crate::app_model::{DraftAttachment, DraftImageAttachment};
use crate::types::{TuiClipboardImage, TuiReadClipboardImage};

const EDITOR_GONE_MESSAGE: &str = "EditorView is destroyed";

/// The draft and the status line (the refs and setters of `UseClipboardImagePasteOptions`).
pub trait ClipboardImageHost {
    /// `getDraftValue`.
    fn draft_value(&self) -> String;
    /// `inputEditorRef.current`.
    fn input_editor(&mut self) -> Option<&mut dyn PromptInputEditor>;
    /// `nextAttachmentIdRef.current`.
    fn next_attachment_id(&mut self) -> &mut u64;
    /// `setDraftAttachments((current) => [...current, attachment])`.
    fn add_draft_attachment(&mut self, attachment: DraftAttachment);
    /// `setDraftValue`.
    fn set_draft_value(&mut self, value: &str);
    /// `setStatus`.
    fn set_status(&mut self, status: &str);
    /// `setStatusDetails`.
    fn set_status_details(&mut self, details: Vec<String>);
}

/// A reading of the clipboard that is to be made.
#[derive(Clone)]
pub struct ClipboardImageRead {
    read_clipboard_image: TuiReadClipboardImage,
    abort_signal: CancelToken,
}

impl ClipboardImageRead {
    /// Reads the clipboard (blocks).
    pub fn read(&self) -> Result<Option<TuiClipboardImage>, String> {
        (self.read_clipboard_image)(&self.abort_signal)
    }
}

/// The callback of `useClipboardImagePaste` up to the reading. None when a turn runs or the
/// terminal has no reader; the status says so. `abort_signal` is the signal of
/// `abortControllerRef.current`, a fresh token when there is none.
pub fn begin_clipboard_image_paste(
    busy: bool,
    read_clipboard_image: Option<&TuiReadClipboardImage>,
    abort_signal: CancelToken,
    host: &mut dyn ClipboardImageHost,
) -> Option<ClipboardImageRead> {
    if busy {
        host.set_status("Image paste is available when the prompt is idle.");
        return None;
    }
    let Some(read_clipboard_image) = read_clipboard_image else {
        host.set_status("Image paste is not available in this terminal.");
        return None;
    };
    host.set_status("Reading image from clipboard...");
    Some(ClipboardImageRead {
        read_clipboard_image: read_clipboard_image.clone(),
        abort_signal,
    })
}

/// The callback of `useClipboardImagePaste` from the answer on.
pub fn finish_clipboard_image_paste(
    answer: Result<Option<TuiClipboardImage>, String>,
    host: &mut dyn ClipboardImageHost,
) {
    let attached = answer.and_then(|image| attach_clipboard_image(image, host));
    if let Err(message) = attached {
        host.set_status("Could not read image from clipboard.");
        host.set_status_details(vec![message]);
    }
}

fn attach_clipboard_image(
    image: Option<TuiClipboardImage>,
    host: &mut dyn ClipboardImageHost,
) -> Result<(), String> {
    let Some(image) = image else {
        host.set_status("No image found in clipboard.");
        return Ok(());
    };
    if !is_valid_clipboard_image(&image) {
        host.set_status("Clipboard image is not a supported image format.");
        return Ok(());
    }
    let next_attachment_id = host.next_attachment_id();
    let id = *next_attachment_id;
    *next_attachment_id += 1;
    let placeholder = format!("[image #{id}]");
    host.add_draft_attachment(DraftAttachment::Image(DraftImageAttachment {
        data_url: image.data_url,
        id,
        media_type: image.media_type,
        placeholder: placeholder.clone(),
        size_bytes: image.size_bytes,
    }));
    let inserted = insert_placeholder_into_editor(host.input_editor(), &placeholder)
        .map_err(|StaleEditor| EDITOR_GONE_MESSAGE.to_string())?;
    if !inserted {
        let value = appended_image_placeholder(&host.draft_value(), &placeholder);
        host.set_draft_value(&value);
    }
    host.set_status(&format!("Attached {placeholder}."));
    Ok(())
}

fn appended_image_placeholder(draft: &str, placeholder: &str) -> String {
    let trimmed = draft.trim_end_matches(is_js_whitespace);
    if trimmed.is_empty() {
        placeholder.to_string()
    } else {
        format!("{trimmed} {placeholder}")
    }
}

fn insert_placeholder_into_editor(
    editor: Option<&mut dyn PromptInputEditor>,
    placeholder: &str,
) -> Result<bool, StaleEditor> {
    let Some(editor) = editor else {
        return Ok(false);
    };
    let text = appended_image_placeholder(&editor.plain_text()?, placeholder);
    editor.set_text(&text)?;
    editor.goto_buffer_end()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_file_mentions::LogicalCursor;

    type Trace = Arc<Mutex<Vec<Value>>>;

    struct Editor {
        text: String,
        gone: bool,
        trace: Trace,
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
            if self.gone {
                return Err(StaleEditor);
            }
            Ok(self.text.clone())
        }
        fn set_text(&mut self, text: &str) -> Result<(), StaleEditor> {
            self.trace.lock().unwrap().push(json!(["editor", text]));
            Ok(())
        }
        fn goto_buffer_end(&mut self) -> Result<(), StaleEditor> {
            self.trace.lock().unwrap().push(json!("end"));
            Ok(())
        }
        fn focus(&mut self) -> Result<(), StaleEditor> {
            Err(StaleEditor)
        }
        fn focused(&self) -> bool {
            false
        }
    }

    struct Host {
        attachments: Vec<DraftAttachment>,
        draft: String,
        editor: Option<Editor>,
        next_id: u64,
        trace: Trace,
    }

    impl Host {
        fn new(editor: Option<&str>, draft: &str) -> Host {
            let trace = Trace::default();
            Host {
                attachments: Vec::new(),
                draft: draft.to_string(),
                editor: editor.map(|text| Editor {
                    text: text.to_string(),
                    gone: false,
                    trace: trace.clone(),
                }),
                next_id: 3,
                trace,
            }
        }
        fn log(&self, value: Value) {
            self.trace.lock().unwrap().push(value);
        }
    }

    impl ClipboardImageHost for Host {
        fn draft_value(&self) -> String {
            self.draft.clone()
        }
        fn input_editor(&mut self) -> Option<&mut dyn PromptInputEditor> {
            let editor = self.editor.as_mut()?;
            Some(editor)
        }
        fn next_attachment_id(&mut self) -> &mut u64 {
            &mut self.next_id
        }
        fn add_draft_attachment(&mut self, attachment: DraftAttachment) {
            self.attachments.push(attachment);
            self.log(json!(["attachments", self.attachments]));
        }
        fn set_draft_value(&mut self, value: &str) {
            self.log(json!(["draft", value]));
        }
        fn set_status(&mut self, status: &str) {
            self.log(json!(["status", status]));
        }
        fn set_status_details(&mut self, details: Vec<String>) {
            self.log(json!(["details", details]));
        }
    }

    fn image(data_url: &str) -> TuiClipboardImage {
        serde_json::from_value(
            json!({"dataUrl": data_url, "mediaType": "image/png", "sizeBytes": 3}),
        )
        .unwrap()
    }

    fn reader(kind: &str, trace: &Trace) -> TuiReadClipboardImage {
        let (kind, trace) = (kind.to_string(), trace.clone());
        Arc::new(move |_abort_signal| {
            trace.lock().unwrap().push(json!("read"));
            match kind.as_str() {
                "good" => Ok(Some(image("data:image/png;base64,QUJD"))),
                "wrong" => Ok(Some(image("data:image/gif;base64,QUJD"))),
                "fails" => Err("no clipboard".to_string()),
                "fails text" => Err("plain".to_string()),
                _ => Ok(None),
            }
        })
    }

    #[test]
    fn a_paste_does_what_the_original_does() {
        let rows = components_record("pasteImage");
        assert_eq!(rows.len(), 42);
        for row in rows {
            let mut host = Host::new(row["editor"].as_str(), row["draft"].as_str().unwrap());
            let read = row["read"].as_str().map(|kind| reader(kind, &host.trace));
            let busy = row["busy"].as_bool().unwrap();
            let paste =
                begin_clipboard_image_paste(busy, read.as_ref(), CancelToken::new(), &mut host);
            if let Some(paste) = paste {
                finish_clipboard_image_paste(paste.read(), &mut host);
            }
            assert_eq!(json!(*host.trace.lock().unwrap()), row["trace"], "{row}");
            assert_eq!(row["next"], host.next_id, "{row}");
        }
    }

    /// The order is from reading: the attachment is added before the editor is asked.
    #[test]
    fn read_not_probed_an_editor_that_is_gone_fails_the_paste() {
        let mut host = Host::new(Some(""), "");
        host.editor.as_mut().unwrap().gone = true;
        let answer = Ok(Some(image("data:image/png;base64,QUJD")));
        finish_clipboard_image_paste(answer, &mut host);
        assert_eq!(host.attachments.len(), 1);
        let trace = host.trace.lock().unwrap();
        assert_eq!(
            trace[1..],
            [
                json!(["status", "Could not read image from clipboard."]),
                json!(["details", ["EditorView is destroyed"]])
            ]
        );
    }
}
