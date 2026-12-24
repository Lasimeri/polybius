//! Port of `apps/zcode-cli/packages/tui/src/app-input-history.ts`: walking back and forth through
//! the inputs sent before.
//!
//! Differences: the hook `useInputHistory` is [`recall_previous_input`] and [`recall_next_input`].
//! The three refs only the history uses are [`InputHistory`]; the host owns them, since the screen
//! resets them when the draft is edited, also in the middle of a step forward. The draft's refs and
//! setters are the trait [`InputHistoryHost`]. Where the original waits for the store, a function
//! gives an [`InputHistoryRead`]: the host reads on a thread of its own and hands the answer to
//! [`InputHistoryRead::finish`].

use zc_i18n::types::TuiCopy;

use crate::app_input::to_draft_attachments;
use crate::app_model::{DraftAttachment, SlashSelectionState};
use crate::types::{TuiPromptAttachment, TuiRecallPreviousInput, TuiRecalledInput};

/// The draft and what is shown around it (the refs and setters of `UseInputHistoryOptions`).
pub trait InputHistoryHost {
    /// The three refs of the history.
    fn history(&mut self) -> &mut InputHistory;
    /// `draftRef.current`.
    fn draft(&self) -> String;
    /// `draftAttachmentsRef.current`.
    fn draft_attachments(&self) -> Vec<DraftAttachment>;
    /// `nextAttachmentIdRef.current`.
    fn next_attachment_id(&mut self) -> &mut u64;
    /// `setDraftAttachments`.
    fn set_draft_attachments(&mut self, attachments: Vec<DraftAttachment>);
    /// `draftRef.current = value` and `setDraftState(value)`: the draft without the side effects
    /// of an edit.
    fn set_draft_state(&mut self, value: &str);
    /// `setDraftValue`: the draft as if it was edited.
    fn set_draft_value(&mut self, value: &str);
    /// `setInputCursorToEndVersion((current) => current + 1)`: the cursor goes to the end.
    fn move_input_cursor_to_end(&mut self);
    /// `setSlashSelection`.
    fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>);
    /// `setStatus`.
    fn set_status(&mut self, status: &str);
    /// `setStatusDetails`.
    fn set_status_details(&mut self, details: Vec<String>);
}

/// `useInputHistory`: how far back the draft shows, and what was typed before.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputHistory {
    /// `inputHistoryDraftAttachmentsRef`.
    pub draft_attachments: Option<Vec<DraftAttachment>>,
    /// `inputHistoryDraftRef`: the text typed before the first step back; none while no recalled
    /// input is shown.
    pub draft: Option<String>,
    /// `inputHistoryIndexRef`: how many inputs back the draft shows.
    pub index: usize,
}

/// A reading of the store that is to be made, with what follows its answer.
#[derive(Clone)]
pub struct InputHistoryRead {
    recall: TuiRecallPreviousInput,
    skip: usize,
    /// The copy of a step back, which says how it went; none for a step forward.
    step_back: Option<&'static TuiCopy>,
}

/// `recallPreviousInput` up to its `await`: the input before the one shown. The status says that
/// there is no store.
pub fn recall_previous_input(
    recall: Option<&TuiRecallPreviousInput>,
    copy: &'static TuiCopy,
    host: &mut dyn InputHistoryHost,
) -> Option<InputHistoryRead> {
    let Some(recall) = recall else {
        host.set_status(copy.input.no_history_source);
        return None;
    };
    if host.history().draft.is_none() {
        let (draft, draft_attachments) = (host.draft(), host.draft_attachments());
        let history = host.history();
        history.draft = Some(draft);
        history.draft_attachments = Some(draft_attachments);
    }
    Some(InputHistoryRead {
        recall: recall.clone(),
        skip: host.history().index,
        step_back: Some(copy),
    })
}

/// `recallNextInput` up to its `await`: the input after the one shown; after the newest the draft
/// typed before comes back at once. Nothing without a step back before.
pub fn recall_next_input(
    recall: Option<&TuiRecallPreviousInput>,
    copy: &TuiCopy,
    host: &mut dyn InputHistoryHost,
) -> Option<InputHistoryRead> {
    let draft = host.history().draft.clone()?;
    if host.history().index <= 1 {
        host.set_draft_value(&draft);
        // Read after the edit, as in the original: a host whose edit resets the refs has none left.
        let attachments = host.history().draft_attachments.take();
        host.set_draft_attachments(attachments.unwrap_or_default());
        host.move_input_cursor_to_end();
        *host.history() = InputHistory::default();
        host.set_status(copy.status.ready);
        return None;
    }
    host.history().index -= 1;
    Some(InputHistoryRead {
        recall: recall?.clone(),
        skip: host.history().index - 1,
        step_back: None,
    })
}

impl InputHistoryRead {
    /// Asks the store (blocks).
    pub fn read(&self) -> Result<Option<TuiRecalledInput>, String> {
        (self.recall)(Some(self.skip))
    }

    /// What follows the `await`. After a step back the status says how it went; a step forward
    /// passes over a store that fails: the history is a convenience.
    pub fn finish(
        self,
        answer: Result<Option<TuiRecalledInput>, String>,
        host: &mut dyn InputHistoryHost,
    ) {
        let Some(copy) = self.step_back else {
            if let Ok(Some(previous)) = answer
                && !previous.text.is_empty()
            {
                restore_history_draft(host, &previous.text, previous.attachments.as_deref());
            }
            return;
        };
        match answer {
            Ok(previous) => {
                let Some(previous) = previous.filter(|input| !input.text.is_empty()) else {
                    host.set_status(copy.input.no_previous_input);
                    return;
                };
                host.history().index = self.skip + 1;
                restore_history_draft(host, &previous.text, previous.attachments.as_deref());
                let count = previous
                    .attachments
                    .map_or(0, |attachments| attachments.len());
                if count > 0 {
                    let count = i64::try_from(count).unwrap_or(i64::MAX);
                    host.set_status(&(copy.input.restored_previous_input_with_attachments)(
                        count,
                    ));
                } else {
                    host.set_status(copy.input.restored_previous_input);
                }
            }
            Err(message) => {
                host.set_status(copy.input.restore_previous_input_failed);
                host.set_status_details(vec![message]);
            }
        }
    }
}

/// The recalled input becomes the draft; its attachments get new ids.
fn restore_history_draft(
    host: &mut dyn InputHistoryHost,
    value: &str,
    attachments: Option<&[TuiPromptAttachment]>,
) {
    let next = host.next_attachment_id();
    // Every id comes from the counter, so the counter is past all of them already.
    let restored = to_draft_attachments(attachments, &mut || {
        *next += 1;
        *next - 1
    });
    host.set_draft_state(value);
    host.set_draft_attachments(restored);
    host.set_slash_selection(None);
    host.move_input_cursor_to_end();
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_sidebar::tests::record;
    use crate::types::TuiRecalledInput;

    struct Host {
        trace: Arc<Mutex<Vec<Value>>>,
        draft: String,
        attachments: Vec<DraftAttachment>,
        next_id: u64,
        cursor: u64,
        history: InputHistory,
    }

    impl Host {
        fn log(&self, row: Value) {
            self.trace.lock().unwrap().push(row);
        }
    }

    impl InputHistoryHost for Host {
        fn history(&mut self) -> &mut InputHistory {
            &mut self.history
        }
        fn draft(&self) -> String {
            self.draft.clone()
        }
        fn draft_attachments(&self) -> Vec<DraftAttachment> {
            self.attachments.clone()
        }
        fn next_attachment_id(&mut self) -> &mut u64 {
            &mut self.next_id
        }
        fn set_draft_attachments(&mut self, attachments: Vec<DraftAttachment>) {
            self.log(json!(["attachments", attachments]));
            self.attachments = attachments;
        }
        fn set_draft_state(&mut self, value: &str) {
            self.log(json!(["draftState", value]));
            self.draft = value.to_string();
        }
        fn set_draft_value(&mut self, value: &str) {
            self.log(json!(["draftValue", value]));
            self.draft = value.to_string();
        }
        fn move_input_cursor_to_end(&mut self) {
            self.cursor += 1;
            self.log(json!(["cursor", self.cursor]));
        }
        fn set_slash_selection(&mut self, selection: Option<SlashSelectionState>) {
            assert!(selection.is_none());
            self.log(json!(["slash", null]));
        }
        fn set_status(&mut self, status: &str) {
            self.log(json!(["status", status]));
        }
        fn set_status_details(&mut self, details: Vec<String>) {
            self.log(json!(["details", details]));
        }
    }

    /// The store of the record: the newest input has an attachment, the third is empty, then
    /// there is none; from a `fail` step on it fails.
    fn store(
        trace: &Arc<Mutex<Vec<Value>>>,
        failing: &Arc<Mutex<Option<String>>>,
    ) -> TuiRecallPreviousInput {
        let (trace, failing) = (trace.clone(), failing.clone());
        Arc::new(move |skip| {
            trace.lock().unwrap().push(json!(["recall", skip]));
            if let Some(message) = failing.lock().unwrap().clone() {
                return Err(message);
            }
            let input = |text: &str, attachments: Option<Value>| TuiRecalledInput {
                attachments: attachments.map(|list| serde_json::from_value(list).unwrap()),
                text: text.to_string(),
            };
            Ok(match skip {
                Some(0) => Some(input(
                    "newest",
                    Some(json!([{"type": "file", "path": "a.ts"}])),
                )),
                Some(1) => Some(input("older", None)),
                Some(2) => Some(input("", None)),
                _ => None,
            })
        })
    }

    #[test]
    fn walking_through_the_history_follows_the_record() {
        let rows = record("inputHistory");
        assert_eq!(rows.len(), 14);
        for row in rows {
            let trace: Arc<Mutex<Vec<Value>>> = Arc::default();
            let failing: Arc<Mutex<Option<String>>> = Arc::default();
            let recall = store(&trace, &failing);
            let recall = row["source"].as_bool().unwrap().then_some(&recall);
            let mut host = Host {
                trace: trace.clone(),
                draft: "my draft".to_string(),
                attachments: serde_json::from_value(json!([
                    {"id": 1, "path": "d.ts", "placeholder": "@d.ts", "type": "file"}
                ]))
                .unwrap(),
                next_id: 2,
                cursor: 0,
                history: InputHistory::default(),
            };
            let copy = default_tui_copy();
            for step in row["script"].as_array().unwrap() {
                let read = match step.as_str().unwrap() {
                    "previous" => recall_previous_input(recall, copy, &mut host),
                    "next" => recall_next_input(recall, copy, &mut host),
                    "fail" => {
                        *failing.lock().unwrap() = Some("no store".to_string());
                        None
                    }
                    // The record's `fail text` step walks back once itself.
                    _ => {
                        *failing.lock().unwrap() = Some("plain".to_string());
                        recall_previous_input(recall, copy, &mut host)
                    }
                };
                if let Some(read) = read {
                    let answer = read.read();
                    read.finish(answer, &mut host);
                }
            }
            let history = &host.history;
            assert_eq!(json!(*trace.lock().unwrap()), row["trace"], "{row}");
            assert_eq!(
                json!({"index": history.index, "draft": history.draft, "next": host.next_id}),
                row["refs"],
                "{row}"
            );
        }
    }
}
