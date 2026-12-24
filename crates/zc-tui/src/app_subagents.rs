//! Port of `apps/zcode-cli/packages/tui/src/app-subagents.ts`: the subagents of the main session
//! as the interface holds them: the directory (running, and one or more pages of ended ones), the
//! selected one and its transcript.
//!
//! The React hook `useSubagents` becomes the state machine [`Subagents`]. Its asynchronous reads
//! are [`SubagentRead`]s handed to the caller's `spawn` (a thread that posts what the read
//! returns back to the owner of the state), and [`Subagents::settle`] is what follows the
//! `await`: a read of an earlier generation, or of another main session, is dropped as in the
//! original. The effect on the main session's id is [`Subagents::sync_main_session`], called by
//! the owner whenever the id may have changed. Errors are the original's `String(cause)`.

use std::sync::Arc;

use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_shared::zcode_protocol::index::{
    ZCodeSessionEndedSubagent, ZCodeSessionEndedSubagents, ZCodeSessionRunningSubagent,
    ZCodeSessionSubagentsResult,
};

use crate::app_subagent_events::changes_subagent_directory;
use crate::app_subagent_transcript::{
    SubagentTranscript, apply_subagent_transcript_event, hydrate_subagent_transcript,
};
use crate::types::{
    TuiReadSubagentTranscript, TuiReadSubagents, TuiReadSubagentsInput,
    TuiSubagentTranscriptSnapshot,
};

/// Live events kept while a transcript loads; one more starts the load again.
const MAX_PENDING_EVENTS: usize = 4096;

/// `SubagentItem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentItem {
    /// A running one.
    Running(ZCodeSessionRunningSubagent),
    /// An ended one.
    Ended(ZCodeSessionEndedSubagent),
}

impl SubagentItem {
    /// The child session.
    pub fn child_session_id(&self) -> &str {
        match self {
            SubagentItem::Running(item) => &item.child_session_id,
            SubagentItem::Ended(item) => &item.child_session_id,
        }
    }

    /// The title.
    pub fn title(&self) -> &str {
        match self {
            SubagentItem::Running(item) => &item.title,
            SubagentItem::Ended(item) => &item.title,
        }
    }

    /// The subagent type.
    pub fn subagent_type(&self) -> &str {
        match self {
            SubagentItem::Running(item) => &item.subagent_type,
            SubagentItem::Ended(item) => &item.subagent_type,
        }
    }
}

/// The members of `TuiOptions` the hook reads.
#[derive(Clone)]
pub struct SubagentsOptions {
    /// `getMainSessionId`.
    pub get_main_session_id: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    /// `readSubagents`.
    pub read_subagents: Option<TuiReadSubagents>,
    /// `readSubagentTranscript`.
    pub read_subagent_transcript: Option<TuiReadSubagentTranscript>,
    /// `workspaceDirectory`.
    pub workspace_directory: Option<String>,
}

/// A read to run away from the owner's thread.
pub type SubagentRead = Box<dyn FnOnce() -> SubagentReadResult + Send>;

/// Runs a read and brings its result to [`Subagents::settle`].
pub type SpawnSubagentRead = Arc<dyn Fn(SubagentRead) + Send + Sync>;

/// What a [`SubagentRead`] returned.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentReadResult(Settled);

#[derive(Debug, Clone, PartialEq)]
enum Settled {
    Directory {
        epoch: u64,
        parent_id: Option<String>,
        result: Result<ZCodeSessionSubagentsResult, String>,
    },
    Page {
        epoch: u64,
        result: Result<ZCodeSessionSubagentsResult, String>,
    },
    Transcript {
        epoch: u64,
        parent_id: Option<String>,
        child_session_id: String,
        result: Result<TuiSubagentTranscriptSnapshot, String>,
    },
}

/// `EMPTY_DIRECTORY`.
fn empty_directory() -> ZCodeSessionSubagentsResult {
    ZCodeSessionSubagentsResult {
        revision: 0,
        child_session_ids: Vec::new(),
        running: Vec::new(),
        ended: ZCodeSessionEndedSubagents {
            total: 0,
            items: Vec::new(),
            next_cursor: None,
        },
    }
}

/// `useSubagents`: `SubagentsController` with the state behind it.
pub struct Subagents {
    options: SubagentsOptions,
    spawn: SpawnSubagentRead,
    /// The main session the state belongs to (`None` before the first
    /// [`Subagents::sync_main_session`]).
    main_session_id: Option<Option<String>>,
    directory: ZCodeSessionSubagentsResult,
    directory_error: Option<String>,
    selected: Option<SubagentItem>,
    transcript: Option<SubagentTranscript>,
    loading: bool,
    error: Option<String>,
    generation: u64,
    pending_events: Option<Vec<SessionEvent>>,
    directory_generation: u64,
    directory_requested: bool,
    directory_dirty: bool,
}

impl Subagents {
    /// The controller before its first effect: empty, nothing read.
    pub fn new(options: SubagentsOptions, spawn: SpawnSubagentRead) -> Subagents {
        Subagents {
            options,
            spawn,
            main_session_id: None,
            directory: empty_directory(),
            directory_error: None,
            selected: None,
            transcript: None,
            loading: false,
            error: None,
            generation: 0,
            pending_events: None,
            directory_generation: 0,
            directory_requested: false,
            directory_dirty: false,
        }
    }

    /// The effect on the main session's id: another session empties the state and reads its
    /// directory. The first call does so for the first session.
    pub fn sync_main_session(&mut self) {
        let current = (self.options.get_main_session_id)();
        if self.main_session_id.as_ref() == Some(&current) {
            return;
        }
        self.main_session_id = Some(current);
        self.directory_generation += 1;
        self.directory_requested = false;
        self.directory = empty_directory();
        self.directory_error = None;
        self.back();
        self.refresh_directory();
    }

    /// The screen has other options: the effect runs again with them, also for the same session.
    /// Its cleanup makes every read under way one of an earlier generation.
    pub fn set_options(&mut self, options: SubagentsOptions) {
        self.options = options;
        self.main_session_id = None;
    }

    /// `directory`.
    pub fn directory(&self) -> &ZCodeSessionSubagentsResult {
        &self.directory
    }

    /// `directoryError`.
    pub fn directory_error(&self) -> Option<&str> {
        self.directory_error.as_deref()
    }

    /// `selected`: the selected subagent as the directory has it now, else as it was opened.
    pub fn selected(&self) -> Option<SubagentItem> {
        let selected = self.selected.as_ref()?;
        let id = selected.child_session_id();
        let running = self
            .directory
            .running
            .iter()
            .find(|item| item.child_session_id == id)
            .cloned()
            .map(SubagentItem::Running);
        let ended = || {
            self.directory
                .ended
                .items
                .iter()
                .find(|item| item.child_session_id == id)
                .cloned()
                .map(SubagentItem::Ended)
        };
        running.or_else(ended).or_else(|| Some(selected.clone()))
    }

    /// `transcript`.
    pub fn transcript(&self) -> Option<&SubagentTranscript> {
        self.transcript.as_ref()
    }

    /// `loading`.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// `error`.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// `refreshDirectory`: reads the directory again; while a read runs, once more after it.
    pub fn refresh_directory(&mut self) {
        let Some(read_subagents) = self.options.read_subagents.clone() else {
            return;
        };
        self.directory_dirty = true;
        if self.directory_requested {
            return;
        }
        self.directory_requested = true;
        self.directory_dirty = false;
        let epoch = self.directory_generation;
        let parent_id = (self.options.get_main_session_id)();
        (self.spawn)(Box::new(move || {
            SubagentReadResult(Settled::Directory {
                epoch,
                parent_id,
                result: read_subagents(&TuiReadSubagentsInput::default()),
            })
        }));
    }

    /// `back`: nothing is selected any more.
    pub fn back(&mut self) {
        self.generation += 1;
        self.pending_events = None;
        self.selected = None;
        self.transcript = None;
        self.loading = false;
        self.error = None;
    }

    /// `open`: selects `item` and reads its transcript; its live events wait for it.
    pub fn open(&mut self, item: SubagentItem) {
        self.generation += 1;
        let epoch = self.generation;
        let parent_id = (self.options.get_main_session_id)();
        let child_session_id = item.child_session_id().to_string();
        self.selected = Some(item);
        self.pending_events = Some(Vec::new());
        self.transcript = None;
        self.loading = true;
        self.error = None;
        let read = self.options.read_subagent_transcript.clone();
        (self.spawn)(Box::new(move || {
            let result = match read {
                Some(read) => read(&child_session_id),
                None => Err("Error: Subagent transcript is unavailable.".to_string()),
            };
            SubagentReadResult(Settled::Transcript {
                epoch,
                parent_id,
                child_session_id,
                result,
            })
        }));
    }

    /// What the original does after the `await` of a read.
    pub fn settle(&mut self, result: SubagentReadResult) {
        match result.0 {
            Settled::Directory {
                epoch,
                parent_id,
                result,
            } => {
                if epoch != self.directory_generation {
                    return;
                }
                match result {
                    Ok(snapshot) => {
                        if parent_id == (self.options.get_main_session_id)() {
                            self.directory = snapshot;
                            self.directory_error = None;
                        }
                    }
                    Err(cause) => self.directory_error = Some(cause),
                }
                self.directory_requested = false;
                if self.directory_dirty {
                    self.refresh_directory();
                }
            }
            Settled::Page { epoch, result } => {
                if epoch != self.directory_generation {
                    return;
                }
                match result {
                    Ok(page) => self.add_page(page.ended),
                    Err(cause) => self.directory_error = Some(cause),
                }
            }
            Settled::Transcript {
                epoch,
                parent_id,
                child_session_id,
                result,
            } => {
                if epoch != self.generation {
                    return;
                }
                self.loading = false;
                let snapshot = match result {
                    Ok(_) if parent_id != (self.options.get_main_session_id)() => return,
                    Ok(snapshot) if snapshot.session_id != child_session_id => {
                        Err("Error: Subagent transcript session mismatch.".to_string())
                    }
                    other => other,
                };
                let pending = self.pending_events.take().unwrap_or_default();
                match snapshot {
                    Ok(snapshot) => {
                        let workspace = self.options.workspace_directory.as_deref();
                        let mut next = hydrate_subagent_transcript(&snapshot, workspace);
                        for event in &pending {
                            apply_subagent_transcript_event(&mut next, event, workspace);
                        }
                        self.transcript = Some(next);
                    }
                    Err(cause) => self.error = Some(cause),
                }
            }
        }
    }

    /// The page after the ended ones held: an item that is held already takes its new value at
    /// its place.
    fn add_page(&mut self, page: ZCodeSessionEndedSubagents) {
        let mut items = std::mem::take(&mut self.directory.ended.items);
        for item in page.items {
            match items
                .iter_mut()
                .find(|known| known.child_session_id == item.child_session_id)
            {
                Some(known) => *known = item,
                None => items.push(item),
            }
        }
        self.directory.ended = ZCodeSessionEndedSubagents {
            total: page.total,
            items,
            next_cursor: page.next_cursor,
        };
    }

    /// `onEvent`: a session event of any session. One that changes the directory reads it
    /// again; one of the selected child goes into its transcript.
    pub fn on_event(&mut self, event: &SessionEvent) {
        if changes_subagent_directory(event)
            && (event.type_ != SessionEventType::ToolCallResult
                || (self.options.get_main_session_id)().as_deref()
                    == Some(event.session_id.as_str()))
        {
            self.refresh_directory();
        }
        let Some(selection) = self
            .selected
            .as_ref()
            .filter(|item| item.child_session_id() == event.session_id.as_str())
        else {
            return;
        };
        if let Some(pending) = &mut self.pending_events {
            pending.push(event.clone());
            if pending.len() > MAX_PENDING_EVENTS {
                let selection = selection.clone();
                self.open(selection);
            }
        } else if let Some(transcript) = &mut self.transcript {
            if event.sequence_number > transcript.sequence_number + 1 {
                let selection = selection.clone();
                self.open(selection);
                return;
            }
            apply_subagent_transcript_event(
                transcript,
                event,
                self.options.workspace_directory.as_deref(),
            );
        }
    }

    /// `loadMore`: reads the next page of the ended ones.
    pub fn load_more(&mut self) {
        let (Some(cursor), Some(read_subagents)) = (
            self.directory
                .ended
                .next_cursor
                .clone()
                .filter(|cursor| !cursor.is_empty()),
            self.options.read_subagents.clone(),
        ) else {
            return;
        };
        let epoch = self.directory_generation;
        (self.spawn)(Box::new(move || {
            SubagentReadResult(Settled::Page {
                epoch,
                result: read_subagents(&TuiReadSubagentsInput {
                    ended_cursor: Some(cursor),
                    ended_limit: None,
                }),
            })
        }));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::collections::VecDeque;
    use std::sync::Mutex;

    type Queue<T> = Arc<Mutex<VecDeque<T>>>;

    /// The state the probe prints.
    fn shown(state: &Subagents) -> Value {
        json!({
            "directory": state.directory(),
            "directoryError": state.directory_error(),
            "selected": state.selected().map(|item| match item {
                SubagentItem::Running(item) => json!(item),
                SubagentItem::Ended(item) => json!(item),
            }),
            "transcript": state.transcript().map(|t| json!({
                "sequenceNumber": t.sequence_number, "messages": t.messages})),
            "loading": state.loading(),
            "error": state.error(),
        })
    }

    /// The `hook` line of lanes/t18/subagent_view_probe.out: a script of calls, of answers to
    /// the reads in the order they were asked, and the original hook's state after each step.
    #[test]
    fn the_controller_steps_are_the_originals() {
        let line = include_str!("../../../lanes/t18/subagent_view_probe.out")
            .lines()
            .find_map(|line| line.strip_prefix("hook\t"))
            .unwrap();
        let steps: Vec<Value> = serde_json::from_str(line).unwrap();
        let main: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(Some("sess_parent".into())));
        // A read waits as a closure; the script answers it with a value the reader then returns.
        let reads: Queue<SubagentRead> = Arc::default();
        let answers: Queue<Value> = Arc::default();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
        fn answer<T: serde::de::DeserializeOwned>(answers: &Queue<Value>) -> Result<T, String> {
            let value = answers.lock().unwrap().pop_front().expect("an answer");
            match value["throws"].as_str() {
                Some(text) => Err(format!("Error: {text}")),
                None => Ok(serde_json::from_value(value).unwrap()),
            }
        }
        let options = SubagentsOptions {
            get_main_session_id: {
                let main = main.clone();
                Arc::new(move || main.lock().unwrap().clone())
            },
            read_subagents: Some({
                let (answers, asked) = (answers.clone(), asked.clone());
                Arc::new(move |input: &TuiReadSubagentsInput| {
                    asked
                        .lock()
                        .unwrap()
                        .push(json!(["directory", input.ended_cursor]));
                    answer(&answers)
                })
            }),
            read_subagent_transcript: Some({
                let (answers, asked) = (answers.clone(), asked.clone());
                Arc::new(move |id: &str| {
                    asked.lock().unwrap().push(json!(["transcript", id]));
                    answer(&answers)
                })
            }),
            workspace_directory: Some("/w".to_string()),
        };
        let mut state = Subagents::new(options, {
            let reads = reads.clone();
            Arc::new(move |read| reads.lock().unwrap().push_back(read))
        });
        for (index, step) in steps.iter().enumerate() {
            let argument = &step["argument"];
            match step["do"].as_str().unwrap() {
                "mount" => state.sync_main_session(),
                "session" => {
                    *main.lock().unwrap() = argument.as_str().map(str::to_string);
                    state.sync_main_session();
                }
                "settle" => {
                    let at = step["at"].as_u64().unwrap_or(0) as usize;
                    let read = reads.lock().unwrap().remove(at).expect("a waiting read");
                    answers.lock().unwrap().push_back(argument.clone());
                    let result = read();
                    state.settle(result);
                }
                "open" => state.open(
                    serde_json::from_value(argument.clone())
                        .map(SubagentItem::Running)
                        .unwrap_or_else(|_| {
                            SubagentItem::Ended(serde_json::from_value(argument.clone()).unwrap())
                        }),
                ),
                "back" => state.back(),
                "event" => state.on_event(&serde_json::from_value(argument.clone()).unwrap()),
                "loadMore" => state.load_more(),
                other => panic!("{other}"),
            }
            assert_eq!(shown(&state), step["state"], "step {index}: {}", step["do"]);
            assert_eq!(
                json!(reads.lock().unwrap().len()),
                step["waiting"],
                "step {index}: the reads that wait"
            );
        }
        assert_eq!(steps.len(), 26, "the probe's steps");
        assert_eq!(
            json!(*asked.lock().unwrap()),
            steps.last().unwrap()["asked"],
            "what was read"
        );
    }

    #[test]
    fn without_a_transcript_reader_the_error_says_so() {
        let reads: Queue<SubagentRead> = Arc::default();
        let mut state = Subagents::new(
            SubagentsOptions {
                get_main_session_id: Arc::new(|| None),
                read_subagents: None,
                read_subagent_transcript: None,
                workspace_directory: None,
            },
            {
                let reads = reads.clone();
                Arc::new(move |read| reads.lock().unwrap().push_back(read))
            },
        );
        state.sync_main_session();
        assert!(reads.lock().unwrap().is_empty(), "no reader, no read");
        let item = json!({"childSessionId": "c", "subagentType": "x", "title": "t",
                          "status": "running"});
        state.open(SubagentItem::Running(serde_json::from_value(item).unwrap()));
        let read = reads.lock().unwrap().pop_front().unwrap();
        let result = read();
        state.settle(result);
        assert_eq!(
            state.error(),
            Some("Error: Subagent transcript is unavailable.")
        );
    }
}
