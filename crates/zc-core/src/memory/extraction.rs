//! Port of `apps/zcode-cli/packages/core/src/memory/extraction.ts` (301 lines): the gate of the
//! background memory Extraction, its prompt, and the scheduler that keeps one Extraction running
//! and replaces the pending one with the latest snapshot.
//!
//! Differences from the original:
//! - `TSnapshot extends MemoryExtractionSnapshot` is the trait [`MemoryExtractionSnapshotSource`]
//!   (the snapshot's own [`MemoryExtractionSnapshot`] fields); the bound sits on the `impl`
//!   blocks only, so `MemoryExtractionScheduler<T>` names a type for any `T`.
//! - The scheduler is a cloneable handle (`Arc` inside) over one mutex; `running` is a worker
//!   thread of the `zc_rt` registry, `await running` a condition variable. `drain` takes an
//!   optional timeout (the caller's `Promise.race` against a timer); `None` waits for the end.
//! - `schedule(snapshot: TSnapshot | Promise<TSnapshot>)` takes a boxed function that produces
//!   the snapshot or fails (a rejected promise); it starts at once on its own registry thread,
//!   as the original's promise does, so that a shutdown stops the wait for it.
//! - `execute` is a blocking function; its thrown error is a panic, caught like the original's
//!   `catch`. `evaluateMemoryExtraction` returns the error of the path policy that the original
//!   throws (`Result`).
//! - `countWords` splits on the JavaScript `\s` set.

use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, MessageVisibility, MessageWithParts, ToolPart, ToolState,
};
use zc_contracts::interfaces::shared::MessageId;
use zc_rt::{CancelReason, CancelToken};

use crate::memory::memory_file_path::{
    ResolveContainedMemoryFilePathInput, resolve_contained_memory_file_path,
};
use crate::memory::recall::manifest::format_memory_manifest;
use crate::memory::recall::types::MemoryManifestEntry;
use crate::tool::types::ToolError;

const MINIMUM_USER_WORDS: usize = 3;

/// `MemoryExtractionExecutionStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryExtractionExecutionStatus {
    /// `"success"`.
    Success,
    /// `"no-op"`.
    NoOp,
    /// `"error"`.
    Error,
    /// `"aborted"`.
    Aborted,
}

/// `MemoryExtractionSnapshot`.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryExtractionSnapshot {
    /// `boundaryMessageId`.
    pub boundary_message_id: MessageId,
    /// `durableMessages`.
    pub durable_messages: Vec<MessageWithParts>,
    /// `memoryRoot`.
    pub memory_root: String,
    /// `workingDirectory`.
    pub working_directory: String,
    /// `workspaceRoot`.
    pub workspace_root: String,
}

/// `TSnapshot extends MemoryExtractionSnapshot`: a snapshot that carries the fields of
/// [`MemoryExtractionSnapshot`].
pub trait MemoryExtractionSnapshotSource: Send + 'static {
    /// The [`MemoryExtractionSnapshot`] fields of this snapshot.
    fn memory_extraction_snapshot(&self) -> &MemoryExtractionSnapshot;
}

impl MemoryExtractionSnapshotSource for MemoryExtractionSnapshot {
    fn memory_extraction_snapshot(&self) -> &MemoryExtractionSnapshot {
        self
    }
}

/// The `reason` of a skipped [`MemoryExtractionDecision`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryExtractionSkipReason {
    /// `"direct-memory-write"`.
    DirectMemoryWrite,
    /// `"no-user-prose"`.
    NoUserProse,
}

/// `MemoryExtractionDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryExtractionDecision {
    /// `{ decision: "run", messageCount }`.
    Run {
        /// `messageCount`.
        message_count: usize,
    },
    /// `{ decision: "skip", messageCount, reason }`.
    Skip {
        /// `messageCount`.
        message_count: usize,
        /// `reason`.
        reason: MemoryExtractionSkipReason,
    },
}

/// `MemoryExtractionExecutionInput` (with `snapshot: TSnapshot`).
#[derive(Debug, Clone)]
pub struct MemoryExtractionExecutionInput<T = MemoryExtractionSnapshot> {
    /// `abortSignal`.
    pub abort_signal: CancelToken,
    /// `messageCount`.
    pub message_count: usize,
    /// `snapshot`.
    pub snapshot: T,
}

/// The `execute` callback of [`create_memory_extraction_scheduler`].
pub type MemoryExtractionExecute<T> =
    dyn Fn(MemoryExtractionExecutionInput<T>) -> MemoryExtractionExecutionStatus + Send + Sync;

/// The argument of [`MemoryExtractionScheduler::schedule`]: `TSnapshot | Promise<TSnapshot>`;
/// an `Err` is a rejected promise.
pub type MemoryExtractionSnapshotThunk<T, E> = Box<dyn FnOnce() -> Result<T, E> + Send>;

/// `MemoryExtractionScheduler<TSnapshot>`: a cloneable handle.
pub struct MemoryExtractionScheduler<T = MemoryExtractionSnapshot> {
    inner: Arc<SchedulerInner<T>>,
}

impl<T> Clone for MemoryExtractionScheduler<T> {
    fn clone(&self) -> Self {
        MemoryExtractionScheduler {
            inner: Arc::clone(&self.inner),
        }
    }
}

struct SchedulerInner<T> {
    state: Mutex<SchedulerState<T>>,
    settled: Condvar,
    shutdown_controller: CancelToken,
    execute: Box<MemoryExtractionExecute<T>>,
}

struct SchedulerState<T> {
    cursor: Option<MessageId>,
    latest_pending: Option<Arc<AcquisitionSlot<T>>>,
    running: bool,
    shutting_down: bool,
}

fn relock<S>(mutex: &Mutex<S>) -> MutexGuard<'_, S> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The input of [`build_memory_extraction_prompt`].
#[derive(Debug, Clone, Copy)]
pub struct BuildMemoryExtractionPromptInput<'a> {
    /// `manifest`.
    pub manifest: &'a [MemoryManifestEntry],
    /// `messageCount`.
    pub message_count: usize,
}

/// `buildMemoryExtractionPrompt`.
pub fn build_memory_extraction_prompt(input: BuildMemoryExtractionPromptInput<'_>) -> String {
    let existing_memories = if !input.manifest.is_empty() {
        format!(
            "\n\n## Existing memory files\n\n{}\n\nCheck this list before writing \u{2014} update an existing file rather than creating a duplicate.",
            format_memory_manifest(input.manifest)
        )
    } else {
        String::new()
    };

    [
        format!(
            "You are now acting as the memory extraction subagent. Analyze the most recent ~{} messages above and use them to update your persistent memory systems.",
            input.message_count
        ),
        String::new(),
        "Available tools: Read, Grep, Glob, read-only Bash (ls/find/cat/stat/wc/head/tail and similar), and Edit/Write for paths inside the memory directory only, and Bash rm with paths inside the memory directory only. All other tools \u{2014} MCP, Agent, write-capable Bash, etc \u{2014} will be denied.".to_string(),
        String::new(),
        "You have a limited turn budget. Edit requires a prior Read of the same file, so the efficient strategy is: turn 1 \u{2014} issue all Read calls in parallel for every file you might update; turn 2 \u{2014} issue all Write/Edit calls in parallel. Do not interleave reads and writes across multiple turns.".to_string(),
        String::new(),
        format!(
            "You MUST only use content from the last ~{} messages to update your persistent memories. Do not waste any turns attempting to investigate or verify that content further \u{2014} no grepping source files, no reading code to confirm a pattern exists, no git commands.{existing_memories}",
            input.message_count
        ),
        String::new(),
        "If nothing is worth saving, output only 'Nothing to save.' Do not explain why.".to_string(),
        String::new(),
        "If the user explicitly asks you to remember something, save it immediately as whichever type fits best. If they ask you to forget something, find and remove the relevant entry.".to_string(),
        String::new(),
        "Apply the memory types, what-not-to-save criteria, and frontmatter format from the Memory section of your system prompt \u{2014} it is already in your context above.".to_string(),
    ]
    .join("\n")
}

/// `evaluateMemoryExtraction`; `Err` is the path policy's thrown error.
pub fn evaluate_memory_extraction(
    snapshot: &MemoryExtractionSnapshot,
    cursor: Option<&str>,
) -> Result<MemoryExtractionDecision, ToolError> {
    let message_count = count_messages_after_cursor(&snapshot.durable_messages, cursor);

    if contains_direct_memory_write(snapshot, cursor)? {
        return Ok(MemoryExtractionDecision::Skip {
            message_count,
            reason: MemoryExtractionSkipReason::DirectMemoryWrite,
        });
    }

    if !contains_eligible_user_prose(&snapshot.durable_messages, cursor) {
        return Ok(MemoryExtractionDecision::Skip {
            message_count,
            reason: MemoryExtractionSkipReason::NoUserProse,
        });
    }

    Ok(MemoryExtractionDecision::Run { message_count })
}

/// `createMemoryExtractionScheduler`.
pub fn create_memory_extraction_scheduler<T: MemoryExtractionSnapshotSource>(
    execute: impl Fn(MemoryExtractionExecutionInput<T>) -> MemoryExtractionExecutionStatus
    + Send
    + Sync
    + 'static,
) -> MemoryExtractionScheduler<T> {
    MemoryExtractionScheduler {
        inner: Arc::new(SchedulerInner {
            state: Mutex::new(SchedulerState {
                cursor: None,
                latest_pending: None,
                running: false,
                shutting_down: false,
            }),
            settled: Condvar::new(),
            shutdown_controller: CancelToken::new(),
            execute: Box::new(execute),
        }),
    }
}

/// `processSnapshot`; `Err` is a throw before `execute` (the caller's `catch`).
fn process_snapshot<T: MemoryExtractionSnapshotSource>(
    inner: &SchedulerInner<T>,
    snapshot: T,
) -> Result<(), ToolError> {
    let cursor = relock(&inner.state).cursor.clone();
    let decision =
        evaluate_memory_extraction(snapshot.memory_extraction_snapshot(), cursor.as_deref())?;
    let snapshot_end = snapshot
        .memory_extraction_snapshot()
        .boundary_message_id
        .clone();

    let message_count = match decision {
        MemoryExtractionDecision::Skip { .. } => {
            if !snapshot_end.is_empty() {
                relock(&inner.state).cursor = Some(snapshot_end);
            }
            return Ok(());
        }
        MemoryExtractionDecision::Run { message_count } => message_count,
    };

    let status = match panic::catch_unwind(AssertUnwindSafe(|| {
        (inner.execute)(MemoryExtractionExecutionInput {
            abort_signal: inner.shutdown_controller.clone(),
            message_count,
            snapshot,
        })
    })) {
        Ok(status) => status,
        Err(_) => return Ok(()),
    };

    let mut state = relock(&inner.state);
    if !state.shutting_down
        && (status == MemoryExtractionExecutionStatus::Success
            || status == MemoryExtractionExecutionStatus::NoOp)
        && !snapshot_end.is_empty()
    {
        state.cursor = Some(snapshot_end);
    }
    Ok(())
}

/// `run`: the worker thread's body.
fn run<T: MemoryExtractionSnapshotSource>(
    inner: &SchedulerInner<T>,
    first: Arc<AcquisitionSlot<T>>,
) {
    let mut current = Some(first);
    loop {
        let Some(acquisition_slot) = current.take() else {
            break;
        };
        if relock(&inner.state).shutting_down {
            break;
        }
        let acquisition = wait_for_snapshot_acquisition_or_shutdown(
            &acquisition_slot,
            &inner.shutdown_controller,
        );
        if matches!(acquisition, SnapshotAcquisitionWait::Shutdown)
            || relock(&inner.state).shutting_down
        {
            break;
        }
        if let SnapshotAcquisitionWait::Acquired(snapshot) = acquisition {
            // An error does not move the cursor; the latest pending snapshot still runs, with the
            // coalescing semantics as they are.
            let _ = process_snapshot(inner, snapshot);
        }
        let mut state = relock(&inner.state);
        current = if state.shutting_down {
            None
        } else {
            state.latest_pending.take()
        };
        state.latest_pending = None;
        if current.is_none() {
            // `finally`, in the same critical section as the empty pick, so that a snapshot
            // scheduled in between is never stranded.
            state.running = false;
            inner.settled.notify_all();
            return;
        }
    }
    // `finally`.
    let mut state = relock(&inner.state);
    if state.shutting_down {
        state.latest_pending = None;
    }
    state.running = false;
    inner.settled.notify_all();
}

impl<T: MemoryExtractionSnapshotSource> MemoryExtractionScheduler<T> {
    /// `drain`: waits while an Extraction runs; `timeout` is the caller's bound (`None` waits
    /// for the end). Returns whether the scheduler settled.
    pub fn drain(&self, timeout: Option<Duration>) -> bool {
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        let mut state = relock(&self.inner.state);
        while state.running {
            match deadline {
                None => {
                    state = self
                        .inner
                        .settled
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return false;
                    }
                    state = self
                        .inner
                        .settled
                        .wait_timeout(state, deadline - now)
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .0;
                }
            }
        }
        true
    }

    /// `getCursor`.
    pub fn get_cursor(&self) -> Option<MessageId> {
        relock(&self.inner.state).cursor.clone()
    }

    /// `hasPendingWork`.
    pub fn has_pending_work(&self) -> bool {
        let state = relock(&self.inner.state);
        state.running || state.latest_pending.is_some()
    }

    /// `schedule`.
    pub fn schedule<E: 'static>(&self, snapshot: MemoryExtractionSnapshotThunk<T, E>) {
        if relock(&self.inner.state).shutting_down {
            return;
        }
        let acquisition = acquire_snapshot(snapshot);
        let mut state = relock(&self.inner.state);
        if state.shutting_down {
            return;
        }
        if state.running {
            state.latest_pending = Some(acquisition);
            return;
        }

        state.running = true;
        drop(state);
        let inner = Arc::clone(&self.inner);
        drop(zc_rt::registry::spawn("memory-extraction", move || {
            run(&inner, acquisition);
        }));
    }

    /// `shutdown`.
    pub fn shutdown(&self) {
        let mut state = relock(&self.inner.state);
        if state.shutting_down {
            return;
        }
        // ZCode keeps running after one session closes; the old scheduler only let the caller
        // stop waiting, so a running or pending Extraction could still call the model and write
        // memory.
        state.shutting_down = true;
        state.latest_pending = None;
        drop(state);
        self.inner
            .shutdown_controller
            .cancel(CancelReason::Shutdown);
    }
}

/// `SnapshotAcquisition<TSnapshot>`.
enum SnapshotAcquisition<T> {
    /// `{ status: "acquired", snapshot }`.
    Acquired(T),
    /// `{ status: "error" }`.
    Error,
}

/// `SnapshotAcquisitionWait<TSnapshot>`.
enum SnapshotAcquisitionWait<T> {
    /// `{ status: "acquired", snapshot }`.
    Acquired(T),
    /// `{ status: "error" }`.
    Error,
    /// `{ status: "shutdown" }`.
    Shutdown,
}

/// The settled value of an acquisition (the original's promise).
struct AcquisitionSlot<T> {
    value: Mutex<Option<SnapshotAcquisition<T>>>,
    settled: Condvar,
}

/// `acquireSnapshot`: produces the snapshot on its own registry thread.
fn acquire_snapshot<T: Send + 'static, E: 'static>(
    snapshot: MemoryExtractionSnapshotThunk<T, E>,
) -> Arc<AcquisitionSlot<T>> {
    let slot = Arc::new(AcquisitionSlot {
        value: Mutex::new(None),
        settled: Condvar::new(),
    });
    let target = Arc::clone(&slot);
    drop(zc_rt::registry::spawn(
        "memory-extraction-snapshot",
        move || {
            let acquisition = match snapshot() {
                Ok(value) => SnapshotAcquisition::Acquired(value),
                Err(_) => SnapshotAcquisition::Error,
            };
            *relock(&target.value) = Some(acquisition);
            target.settled.notify_all();
        },
    ));
    slot
}

/// `waitForSnapshotAcquisitionOrShutdown`.
fn wait_for_snapshot_acquisition_or_shutdown<T: Send + 'static>(
    acquisition: &Arc<AcquisitionSlot<T>>,
    signal: &CancelToken,
) -> SnapshotAcquisitionWait<T> {
    if signal.is_cancelled() {
        return SnapshotAcquisitionWait::Shutdown;
    }

    let on_abort_target = Arc::clone(acquisition);
    let _cleanup = signal.on_cancel(move |_| {
        let _value = relock(&on_abort_target.value);
        on_abort_target.settled.notify_all();
    });
    let mut value = relock(&acquisition.value);
    loop {
        if let Some(result) = value.take() {
            return match result {
                SnapshotAcquisition::Acquired(snapshot) => {
                    SnapshotAcquisitionWait::Acquired(snapshot)
                }
                SnapshotAcquisition::Error => SnapshotAcquisitionWait::Error,
            };
        }
        if signal.is_cancelled() {
            return SnapshotAcquisitionWait::Shutdown;
        }
        value = acquisition
            .settled
            .wait(value)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}

/// `countMessagesAfterCursor`.
fn count_messages_after_cursor(messages: &[MessageWithParts], cursor: Option<&str>) -> usize {
    let Some(cursor) = cursor.filter(|cursor| !cursor.is_empty()) else {
        return messages.len();
    };
    match messages
        .iter()
        .position(|message| message.info.id() == cursor)
    {
        None => messages.len(),
        Some(cursor_index) => messages.len() - cursor_index - 1,
    }
}

/// `containsDirectMemoryWrite`.
fn contains_direct_memory_write(
    snapshot: &MemoryExtractionSnapshot,
    cursor: Option<&str>,
) -> Result<bool, ToolError> {
    let Some(messages) = messages_after_found_cursor(&snapshot.durable_messages, cursor) else {
        return Ok(false);
    };

    for message in messages {
        if !matches!(message.info, MessageInfo::Assistant(_)) {
            continue;
        }
        for part in &message.parts {
            let Some(part) = is_memory_mutation_tool_part(part) else {
                continue;
            };
            let Some(file_path) = tool_state_input(&part.state)
                .get("file_path")
                .and_then(|value| value.as_str())
            else {
                continue;
            };
            if file_path.is_empty() {
                continue;
            }
            if resolve_contained_memory_file_path(ResolveContainedMemoryFilePathInput {
                file_path,
                root_dir: &snapshot.memory_root,
                working_directory: &snapshot.working_directory,
                workspace_root: &snapshot.workspace_root,
            })?
            .is_some()
            {
                return Ok(true);
            }
        }
    }

    Ok(false)
}

/// `part.state.input` of every tool state.
fn tool_state_input(state: &ToolState) -> &serde_json::Map<String, serde_json::Value> {
    match state {
        ToolState::Pending(state) => &state.input,
        ToolState::Running(state) => &state.input,
        ToolState::Completed(state) => &state.input,
        ToolState::Error(state) => &state.input,
    }
}

/// `containsEligibleUserProse`.
fn contains_eligible_user_prose(messages: &[MessageWithParts], cursor: Option<&str>) -> bool {
    let messages_after_cursor = messages_after_found_cursor(messages, cursor).unwrap_or(messages);
    for message in messages_after_cursor {
        if !is_non_meta_user_message(message) {
            continue;
        }
        for part in &message.parts {
            if let MessagePart::Text(part) = part
                && part.ignored != Some(true)
                && part.synthetic != Some(true)
                && count_words(&part.text) >= MINIMUM_USER_WORDS
            {
                return true;
            }
        }
    }
    false
}

/// `messagesAfterFoundCursor`.
fn messages_after_found_cursor<'a>(
    messages: &'a [MessageWithParts],
    cursor: Option<&str>,
) -> Option<&'a [MessageWithParts]> {
    let Some(cursor) = cursor.filter(|cursor| !cursor.is_empty()) else {
        return Some(messages);
    };
    messages
        .iter()
        .position(|message| message.info.id() == cursor)
        .map(|cursor_index| &messages[cursor_index + 1..])
}

/// `isNonMetaUserMessage`.
fn is_non_meta_user_message(message: &MessageWithParts) -> bool {
    match &message.info {
        MessageInfo::User(info) => {
            info.synthetic != Some(true) && info.visibility != Some(MessageVisibility::ModelOnly)
        }
        MessageInfo::Assistant(_) => false,
    }
}

/// `isMemoryMutationToolPart`: the part as a [`ToolPart`] when it is one.
fn is_memory_mutation_tool_part(part: &MessagePart) -> Option<&ToolPart> {
    match part {
        MessagePart::Tool(part) if part.tool == "Write" || part.tool == "Edit" => Some(part),
        _ => None,
    }
}

/// JavaScript's `\s` (with the `u` flag).
fn is_js_whitespace(character: char) -> bool {
    (character.is_whitespace() && character != '\u{85}') || character == '\u{feff}'
}

/// `countWords`.
fn count_words(text: &str) -> usize {
    text.split(is_js_whitespace)
        .filter(|word| !word.is_empty())
        .count()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use serde_json::{Value, json};

    use super::*;
    use crate::memory::recall::types::MemoryRecallType;

    const SESSION_ID: &str = "memory-extraction";
    const PROVIDER_ID: &str = "test-provider";
    const MODEL_ID: &str = "test-model";
    const WORKSPACE_ROOT: &str = "/workspace";
    const MEMORY_ROOT: &str = "/storage/memories/project/memory";

    /// tests/fixtures/memory/extraction-prompt.md of the original, `<TIMESTAMP>` replaced.
    const EXTRACTION_PROMPT_FIXTURE: &str = "You are now acting as the memory extraction subagent. Analyze the most recent ~2 messages above and use them to update your persistent memory systems.\n\
\n\
Available tools: Read, Grep, Glob, read-only Bash (ls/find/cat/stat/wc/head/tail and similar), and Edit/Write for paths inside the memory directory only, and Bash rm with paths inside the memory directory only. All other tools \u{2014} MCP, Agent, write-capable Bash, etc \u{2014} will be denied.\n\
\n\
You have a limited turn budget. Edit requires a prior Read of the same file, so the efficient strategy is: turn 1 \u{2014} issue all Read calls in parallel for every file you might update; turn 2 \u{2014} issue all Write/Edit calls in parallel. Do not interleave reads and writes across multiple turns.\n\
\n\
You MUST only use content from the last ~2 messages to update your persistent memories. Do not waste any turns attempting to investigate or verify that content further \u{2014} no grepping source files, no reading code to confirm a pattern exists, no git commands.\n\
\n\
## Existing memory files\n\
\n\
- [feedback] database-test-policy.md (2026-07-16T01:02:03.000Z): Database tests must use the real database rather than mocks.\n\
\n\
Check this list before writing \u{2014} update an existing file rather than creating a duplicate.\n\
\n\
If nothing is worth saving, output only 'Nothing to save.' Do not explain why.\n\
\n\
If the user explicitly asks you to remember something, save it immediately as whichever type fits best. If they ask you to forget something, find and remove the relevant entry.\n\
\n\
Apply the memory types, what-not-to-save criteria, and frontmatter format from the Memory section of your system prompt \u{2014} it is already in your context above.";

    fn snapshot(messages: Vec<MessageWithParts>) -> MemoryExtractionSnapshot {
        MemoryExtractionSnapshot {
            boundary_message_id: messages.last().expect("one message").info.id().clone(),
            durable_messages: messages,
            memory_root: MEMORY_ROOT.to_string(),
            working_directory: WORKSPACE_ROOT.to_string(),
            workspace_root: WORKSPACE_ROOT.to_string(),
        }
    }

    fn user_message(
        id: &str,
        text_blocks: &[&str],
        synthetic: Option<bool>,
        visibility: Option<&str>,
    ) -> MessageWithParts {
        let mut info = json!({
            "id": id,
            "sessionID": SESSION_ID,
            "role": "user",
            "time": { "created": 1 },
            "agent": "zcode-agent",
            "model": { "providerID": PROVIDER_ID, "modelID": MODEL_ID },
        });
        if let Some(synthetic) = synthetic {
            info["synthetic"] = json!(synthetic);
        }
        if let Some(visibility) = visibility {
            info["visibility"] = json!(visibility);
        }
        let parts: Vec<Value> = text_blocks
            .iter()
            .enumerate()
            .map(|(index, text)| {
                json!({
                    "id": format!("{id}-{index}"),
                    "sessionID": SESSION_ID,
                    "messageID": id,
                    "type": "text",
                    "text": text,
                })
            })
            .collect();
        serde_json::from_value(json!({ "info": info, "parts": parts })).expect("user message")
    }

    fn assistant_tool_message(id: &str, tool: &str, state: Value) -> MessageWithParts {
        serde_json::from_value(json!({
            "info": {
                "id": id,
                "sessionID": SESSION_ID,
                "role": "assistant",
                "time": { "created": 1, "completed": 2 },
                "parentID": format!("{id}-parent"),
                "agent": "zcode-agent",
                "cost": 0,
                "mode": "build",
                "modelID": MODEL_ID,
                "path": { "cwd": WORKSPACE_ROOT, "root": WORKSPACE_ROOT },
                "providerID": PROVIDER_ID,
                "tokens": {
                    "cache": { "read": 0, "write": 0 },
                    "input": 0,
                    "output": 0,
                    "reasoning": 0,
                },
            },
            "parts": [{
                "id": format!("{id}-tool"),
                "sessionID": SESSION_ID,
                "messageID": id,
                "type": "tool",
                "callID": format!("{id}-call"),
                "tool": tool,
                "state": state,
            }],
        }))
        .expect("assistant tool message")
    }

    fn value_thunk(
        snapshot: MemoryExtractionSnapshot,
    ) -> MemoryExtractionSnapshotThunk<MemoryExtractionSnapshot, ()> {
        Box::new(move || Ok(snapshot))
    }

    fn last_id(input: &MemoryExtractionExecutionInput) -> String {
        input
            .snapshot
            .durable_messages
            .last()
            .expect("one message")
            .info
            .id()
            .clone()
    }

    fn wait_until(condition: impl Fn() -> bool) {
        let started = Instant::now();
        while !condition() {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "condition timed out"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn prompt_matches_the_fixture_and_omits_the_empty_manifest() {
        let manifest = [MemoryManifestEntry {
            description: Some(
                "Database tests must use the real database rather than mocks.".into(),
            ),
            file_path: format!("{MEMORY_ROOT}/database-test-policy.md"),
            filename: "database-test-policy.md".into(),
            mtime_ms: 1_784_163_723_000.0,
            type_: Some(MemoryRecallType::Feedback),
        }];
        assert_eq!(
            build_memory_extraction_prompt(BuildMemoryExtractionPromptInput {
                manifest: &manifest,
                message_count: 2,
            }),
            EXTRACTION_PROMPT_FIXTURE
        );

        let prompt = build_memory_extraction_prompt(BuildMemoryExtractionPromptInput {
            manifest: &[],
            message_count: 4,
        });
        assert!(prompt.contains("most recent ~4 messages"));
        assert!(!prompt.contains("## Existing memory files"));
    }

    #[test]
    fn gate_requires_one_non_meta_user_text_block_with_three_words() {
        let cursor = user_message("cursor", &["previous durable request"], None, None);
        let short_blocks = user_message("short-blocks", &["one two", "three four"], None, None);
        let meta = user_message("meta", &["meta text has words"], Some(true), None);
        let model_only = user_message(
            "model-only",
            &["hidden text has words"],
            None,
            Some("model-only"),
        );
        let cursor_id = cursor.info.id().clone();

        assert_eq!(
            evaluate_memory_extraction(
                &snapshot(vec![cursor.clone(), short_blocks, meta, model_only]),
                Some(&cursor_id)
            )
            .expect("decision"),
            MemoryExtractionDecision::Skip {
                message_count: 3,
                reason: MemoryExtractionSkipReason::NoUserProse
            }
        );

        let eligible = user_message("eligible", &["one two", "one two three"], None, None);
        assert_eq!(
            evaluate_memory_extraction(&snapshot(vec![cursor, eligible]), Some(&cursor_id))
                .expect("decision"),
            MemoryExtractionDecision::Run { message_count: 1 }
        );
    }

    #[test]
    fn gate_skips_after_a_contained_write_or_edit_and_does_not_backscan() {
        let cursor = user_message("cursor", &["previous durable request"], None, None);
        let prose = user_message("prose", &["save this durable preference"], None, None);
        let cursor_id = cursor.info.id().clone();
        let statuses = [
            json!({ "status": "pending", "input": { "file_path": format!("{MEMORY_ROOT}/pending.txt") }, "raw": "" }),
            json!({
                "status": "error",
                "input": { "file_path": format!("{MEMORY_ROOT}/failed-without-extension") },
                "error": "write failed",
                "time": { "start": 1, "end": 2 },
            }),
        ];
        for (index, state) in statuses.into_iter().enumerate() {
            let write = assistant_tool_message(
                &format!("write-{index}"),
                if index == 0 { "Write" } else { "Edit" },
                state,
            );
            assert_eq!(
                evaluate_memory_extraction(
                    &snapshot(vec![cursor.clone(), prose.clone(), write]),
                    Some(&cursor_id)
                )
                .expect("decision"),
                MemoryExtractionDecision::Skip {
                    message_count: 2,
                    reason: MemoryExtractionSkipReason::DirectMemoryWrite
                }
            );
        }

        let completed = |file_path: String| {
            json!({
                "status": "completed",
                "input": { "file_path": file_path },
                "output": "ok",
                "title": "write",
                "metadata": {},
                "time": { "start": 1, "end": 2 },
            })
        };
        let outside_write = assistant_tool_message(
            "outside",
            "Write",
            completed("/workspace/not-memory.md".into()),
        );
        assert_eq!(
            evaluate_memory_extraction(
                &snapshot(vec![cursor, prose, outside_write]),
                Some(&cursor_id)
            )
            .expect("decision"),
            MemoryExtractionDecision::Run { message_count: 2 }
        );

        let old_write = assistant_tool_message(
            "old-write",
            "Write",
            completed(format!("{MEMORY_ROOT}/old.md")),
        );
        let new_prose = user_message("new-prose", &["new durable preference here"], None, None);
        assert_eq!(
            evaluate_memory_extraction(
                &snapshot(vec![old_write, new_prose]),
                Some("missing-cursor")
            )
            .expect("decision"),
            MemoryExtractionDecision::Run { message_count: 2 }
        );
    }

    #[test]
    fn scheduler_reports_pending_work_and_keeps_only_the_latest_snapshot() {
        let (release, gate) = mpsc::channel::<MemoryExtractionExecutionStatus>();
        let gate = Mutex::new(gate);
        let scheduler =
            create_memory_extraction_scheduler(move |_| relock(&gate).recv().expect("released"));
        assert!(!scheduler.has_pending_work());
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "pending",
            &["durable preference remains useful"],
            None,
            None,
        )])));
        assert!(scheduler.has_pending_work());
        release
            .send(MemoryExtractionExecutionStatus::Success)
            .expect("send");
        assert!(scheduler.drain(None));
        assert!(!scheduler.has_pending_work());

        let (release, gate) = mpsc::channel::<MemoryExtractionExecutionStatus>();
        let gate = Mutex::new(gate);
        let executed = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&executed);
        let scheduler = create_memory_extraction_scheduler(move |input| {
            let id = last_id(&input);
            relock(&seen).push(id.clone());
            if id == "a" {
                return relock(&gate).recv().expect("released");
            }
            MemoryExtractionExecutionStatus::Success
        });
        for (id, text) in [
            ("a", "alpha durable preference"),
            ("b", "beta durable preference"),
            ("c", "gamma durable preference"),
        ] {
            scheduler.schedule(value_thunk(snapshot(vec![user_message(
                id,
                &[text],
                None,
                None,
            )])));
        }
        wait_until(|| !relock(&executed).is_empty());
        assert_eq!(*relock(&executed), ["a"]);
        release
            .send(MemoryExtractionExecutionStatus::Success)
            .expect("send");
        assert!(scheduler.drain(None));
        assert_eq!(*relock(&executed), ["a", "c"]);
        assert_eq!(scheduler.get_cursor().as_deref(), Some("c"));
    }

    #[test]
    fn scheduler_advances_the_cursor_only_after_success_or_no_op() {
        for (status, name, advances) in [
            (MemoryExtractionExecutionStatus::Success, "success", true),
            (MemoryExtractionExecutionStatus::NoOp, "no-op", true),
            (MemoryExtractionExecutionStatus::Error, "error", false),
            (MemoryExtractionExecutionStatus::Aborted, "aborted", false),
        ] {
            let scheduler = create_memory_extraction_scheduler(move |_| status);
            scheduler.schedule(value_thunk(snapshot(vec![user_message(
                name,
                &["durable preference to save"],
                None,
                None,
            )])));
            assert!(scheduler.drain(None));
            assert_eq!(
                scheduler.get_cursor().as_deref(),
                advances.then_some(name),
                "{name}"
            );
        }
    }

    #[test]
    fn scheduler_advances_on_skips_without_executing() {
        let executed = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&executed);
        let scheduler = create_memory_extraction_scheduler(move |input| {
            relock(&seen).push(last_id(&input));
            MemoryExtractionExecutionStatus::Success
        });
        let direct_write = assistant_tool_message(
            "direct-write",
            "Write",
            json!({
                "status": "error",
                "input": { "file_path": format!("{MEMORY_ROOT}/direct") },
                "error": "failed",
                "time": { "start": 1, "end": 2 },
            }),
        );
        scheduler.schedule(value_thunk(snapshot(vec![direct_write.clone()])));
        assert!(scheduler.drain(None));
        assert_eq!(scheduler.get_cursor().as_deref(), Some("direct-write"));

        scheduler.schedule(value_thunk(snapshot(vec![
            direct_write,
            user_message("no-prose", &["one two", "three four"], Some(false), None),
        ])));
        assert!(scheduler.drain(None));
        assert!(relock(&executed).is_empty());
        assert_eq!(scheduler.get_cursor().as_deref(), Some("no-prose"));
    }

    #[test]
    fn scheduler_survives_a_thrown_execution_and_an_acquisition_error() {
        let (release, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let executed = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&executed);
        let scheduler = create_memory_extraction_scheduler(move |input| {
            let id = last_id(&input);
            relock(&seen).push(id.clone());
            if id == "throws" {
                relock(&gate).recv().expect("released");
                panic!("model failed");
            }
            MemoryExtractionExecutionStatus::Success
        });
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "throws",
            &["first durable preference"],
            None,
            None,
        )])));
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "latest",
            &["latest durable preference"],
            None,
            None,
        )])));
        release.send(()).expect("send");
        assert!(scheduler.drain(None));
        assert_eq!(*relock(&executed), ["throws", "latest"]);
        assert_eq!(scheduler.get_cursor().as_deref(), Some("latest"));

        let executed = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&executed);
        let scheduler =
            create_memory_extraction_scheduler(move |input: MemoryExtractionExecutionInput| {
                relock(&seen).push(input.snapshot.boundary_message_id.clone());
                MemoryExtractionExecutionStatus::Success
            });
        scheduler.schedule(Box::new(|| {
            Err::<MemoryExtractionSnapshot, _>("boundary missing")
        }));
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "latest",
            &["latest durable preference"],
            None,
            None,
        )])));
        assert!(scheduler.drain(None));
        assert_eq!(*relock(&executed), ["latest"]);
        assert_eq!(scheduler.get_cursor().as_deref(), Some("latest"));
    }

    #[test]
    fn scheduler_does_not_strand_a_snapshot_scheduled_while_the_run_completes() {
        let (release, gate) = mpsc::channel::<MemoryExtractionExecutionStatus>();
        let gate = Mutex::new(gate);
        let executed = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&executed);
        let scheduler = create_memory_extraction_scheduler(move |input| {
            let id = last_id(&input);
            relock(&seen).push(id.clone());
            if id == "first" {
                return relock(&gate).recv().expect("released");
            }
            MemoryExtractionExecutionStatus::Success
        });
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "first",
            &["first durable preference"],
            None,
            None,
        )])));
        wait_until(|| !relock(&executed).is_empty());
        release
            .send(MemoryExtractionExecutionStatus::Success)
            .expect("send");
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "during-cleanup",
            &["latest durable preference"],
            None,
            None,
        )])));
        assert!(scheduler.drain(None));
        assert_eq!(*relock(&executed), ["first", "during-cleanup"]);
        assert_eq!(scheduler.get_cursor().as_deref(), Some("during-cleanup"));
    }

    #[test]
    fn scheduler_shutdown_aborts_drops_pending_and_rejects_later_schedules() {
        let (signal_tx, signal_rx) = mpsc::channel::<CancelToken>();
        let signal_tx = Mutex::new(signal_tx);
        let executed = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&executed);
        let scheduler =
            create_memory_extraction_scheduler(move |input: MemoryExtractionExecutionInput| {
                relock(&seen).push(input.snapshot.boundary_message_id.clone());
                relock(&signal_tx)
                    .send(input.abort_signal.clone())
                    .expect("send");
                while !input.abort_signal.wait(Duration::from_secs(10)) {}
                MemoryExtractionExecutionStatus::Aborted
            });
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "running",
            &["running durable preference"],
            None,
            None,
        )])));
        let signal = signal_rx.recv().expect("running signal");
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "pending",
            &["pending durable preference"],
            None,
            None,
        )])));
        scheduler.shutdown();
        assert!(scheduler.drain(None));
        scheduler.schedule(value_thunk(snapshot(vec![user_message(
            "after-close",
            &["later durable preference"],
            None,
            None,
        )])));
        assert!(!scheduler.has_pending_work());
        assert!(signal.is_cancelled());
        assert_eq!(*relock(&executed), ["running"]);
        assert_eq!(scheduler.get_cursor(), None);

        let (release, gate) = mpsc::channel::<()>();
        let execute_count = Arc::new(Mutex::new(0_usize));
        let counter = Arc::clone(&execute_count);
        let scheduler =
            create_memory_extraction_scheduler(move |_: MemoryExtractionExecutionInput| {
                *relock(&counter) += 1;
                MemoryExtractionExecutionStatus::Success
            });
        let gated = snapshot(vec![user_message(
            "gated",
            &["gated durable preference"],
            None,
            None,
        )]);
        scheduler.schedule(Box::new(move || {
            let _ = gate.recv();
            Ok::<_, ()>(gated)
        }));
        scheduler.shutdown();
        assert!(scheduler.drain(None));
        assert_eq!(*relock(&execute_count), 0);
        assert_eq!(scheduler.get_cursor(), None);
        drop(release);
    }
}
