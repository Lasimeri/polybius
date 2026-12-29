//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts` (181 lines): the
//! helpers of a script workflow run.
//!
//! NOTHING IN THE PROGRAM CALLS THIS FILE YET: its callers are the script workflow runtime, its
//! tool port and `script_workflow_prepare.rs`, which are not ported.
//!
//! THE LOCKS OF [`WorkflowLimiter`]:
//! - One order: the limiter's own lock before a ticket's, never the other way round. The callback
//!   of a token takes the ticket's lock alone. No lock is held while a work runs.
//! - `CancelToken::on_cancel` is called with neither lock held, because a token that is cancelled
//!   already runs the callback at once, on the caller's thread.
//! - The guard of that callback is dropped when the waiter leaves, on every way out: a token that
//!   lives long gathers no callbacks of waiters that are gone.
//! - A waiter that leaves without a place takes its own ticket out of the queue. So the queue
//!   holds at most one ticket for each call that is blocked, also when no place is ever freed.
//!
//! Differences from the TypeScript:
//! - [`WorkflowLimiter`] HOLDS ITS LIMIT. In the original a call that comes between a release and
//!   the woken waiter takes the place too, and one more than the limit runs (shown by a row of the
//!   kind `difference`). Here a freed place is handed to the first waiter and is never free in
//!   between. The wait takes a cancel token; a waiter that is cancelled in the moment a place is
//!   handed to it hands the place on, or back to the count. Only the wait asks the token: a call
//!   that finds a free place takes it with a cancelled token too, as in the original, whose limiter
//!   knows no signal, and the work meets the token itself.
//! - [`merged_signal`] takes the clock and answers the token with the guard of its deadline. The
//!   caller holds that guard as long as the call of the agent runs: dropped, the deadline never
//!   comes. No signal at all is a token that nothing cancels. A timeout below 0 is an error,
//!   as in the original, never a call without a limit of time. Its name is node's (`RangeError`,
//!   lanes/t23/abort_timeout_node_probe.out; bun says `TypeError`); its text is the port's own.
//! - [`serialize_error`] writes the message and the name and NO `stack`: the port has none, and one
//!   would put paths of the machine into a stored record. An error of the port always has a name,
//!   so the original's answer for a thrown value that is no error has no caller here. The names of
//!   a cancellation are those of the original's rows; its message is the port's own.
//! - [`parse_structured_response`]: the error keeps no `cause`; nothing in the original reads it.
//!   Its text never repeats the answer of the agent.
//! - `isScriptWorkflowStore` asks the store itself ([`as_script_workflow_store`]) where the
//!   original looks for two methods on the object.
//! - The sums of [`collect_script_workflow_session_stats`] stop at the ends of an `i64`. The read
//!   of the messages takes no cancel token, because the store's method has none.
//! - [`infer_script_workflow_scope`]: the home and the directory of the process are handed in, and
//!   the two folders are this program's own (the owner's decision of 2026-12-21). THIS PROGRAM HAS
//!   ONE NAME WHERE THE ORIGINAL HAS TWO, so in a session that works in the home the project's
//!   folder and the user's are one path: the answer is then "user", because a script in the user's
//!   own data root is the user's. In every other case the original's order stands.
//!
//! Rows: lanes/t23/script_workflow_utils_probe.out.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{MessageInfo, MessagePart, SessionStorePort};
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::workflow::script::{
    ScriptWorkflowDefinitionScope, ScriptWorkflowRunStats, ScriptWorkflowStorePort,
    WorkflowAgentCallInput,
};
use zc_json::js_parse::js_json_parse;
use zc_json::number::is_js_whitespace;
use zc_json::stringify;
use zc_libs::posix_path;
use zc_rt::{CancelReason, CancelToken, Clock, RtError, RtResult, Scheduled};
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::project_names::PROJECT_DIR_NAME;

const STRUCTURED_OUTPUT_PROMPT: &str =
    "Return only JSON that conforms to the provided JSON Schema. Do not wrap it in Markdown.";

/// The mark that opens and closes a fenced block.
const FENCE: &str = "```";

/// `WorkflowLimiter`: at most `max_concurrency` works run at one time, the others wait in the order
/// in which they came. The rules of its locks stand in the header of this file.
pub struct WorkflowLimiter {
    max_concurrency: usize,
    places: Mutex<Places>,
}

/// What the limiter's own lock guards.
#[derive(Default)]
struct Places {
    /// The places that are taken: by a work that runs, or by a waiter to whom one was handed.
    active: usize,
    queue: VecDeque<Arc<Ticket>>,
}

/// One waiting call.
struct Ticket {
    state: Mutex<TicketState>,
    changed: Condvar,
}

/// A ticket leaves `Waiting` once and never changes again.
enum TicketState {
    Waiting,
    Handed,
    Cancelled(CancelReason),
}

/// A place that is taken; dropped, also by a panic of the work, it is handed on.
struct Place<'a> {
    limiter: &'a WorkflowLimiter,
}

/// A call that waits. Dropped before it has claimed its place, on whatever way out, it takes its
/// ticket out of the queue and hands on a place that it was given.
struct Waiter<'a> {
    limiter: &'a WorkflowLimiter,
    ticket: &'a Arc<Ticket>,
    claimed: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl WorkflowLimiter {
    /// A limiter with no work. With a `max_concurrency` of 0 every call waits until its token is
    /// cancelled, as the original's waits for ever.
    pub fn new(max_concurrency: usize) -> WorkflowLimiter {
        WorkflowLimiter {
            max_concurrency,
            places: Mutex::new(Places::default()),
        }
    }

    /// Runs `task` on the caller's thread as soon as there is a place for it. Only the wait asks
    /// `cancel`: a call that finds a free place runs its task with a cancelled token too.
    pub fn run<T>(&self, cancel: &CancelToken, task: impl FnOnce() -> T) -> RtResult<T> {
        let _place = match self.enter() {
            None => Place { limiter: self },
            Some(ticket) => self.wait(&ticket, cancel)?,
        };
        Ok(task())
    }

    /// Takes a free place and answers none, or queues a ticket and answers it.
    fn enter(&self) -> Option<Arc<Ticket>> {
        let mut places = lock(&self.places);
        if places.active < self.max_concurrency {
            places.active += 1;
            return None;
        }
        let ticket = Arc::new(Ticket {
            state: Mutex::new(TicketState::Waiting),
            changed: Condvar::new(),
        });
        places.queue.push_back(ticket.clone());
        Some(ticket)
    }

    /// Blocks until a place is handed to `ticket` or `cancel` is cancelled. A place that comes
    /// together with the cancellation is not used: the waiter hands it on as it goes.
    fn wait(&self, ticket: &Arc<Ticket>, cancel: &CancelToken) -> RtResult<Place<'_>> {
        let mut waiter = Waiter {
            limiter: self,
            ticket,
            claimed: false,
        };
        let woken = ticket.clone();
        // Declared behind the waiter, so it is dropped before it: the callback is gone first.
        let _callback = cancel.on_cancel(move |reason| woken.cancel(reason));
        ticket.wait()?;
        cancel.check()?;
        waiter.claimed = true;
        Ok(Place { limiter: self })
    }
}

impl Places {
    /// Gives one taken place to the first ticket that still waits; the count stays as it is,
    /// because the place never becomes free. With no such ticket the place is free again.
    fn hand_on(&mut self) {
        while let Some(ticket) = self.queue.pop_front() {
            if ticket.hand() {
                return;
            }
        }
        self.active -= 1;
    }
}

impl Ticket {
    /// Hands a place to the ticket; false when its waiter was cancelled before.
    fn hand(&self) -> bool {
        let mut state = lock(&self.state);
        let waits = matches!(*state, TicketState::Waiting);
        if waits {
            *state = TicketState::Handed;
            self.changed.notify_one();
        }
        waits
    }

    /// Cancels the wait; a ticket that already has its place keeps it, and its waiter sees the
    /// token itself.
    fn cancel(&self, reason: &CancelReason) {
        let mut state = lock(&self.state);
        if matches!(*state, TicketState::Waiting) {
            *state = TicketState::Cancelled(reason.clone());
            self.changed.notify_one();
        }
    }

    fn wait(&self) -> RtResult<()> {
        let state = self
            .changed
            .wait_while(lock(&self.state), |state| {
                matches!(state, TicketState::Waiting)
            })
            .unwrap_or_else(PoisonError::into_inner);
        match &*state {
            TicketState::Cancelled(reason) => Err(RtError::Cancelled(reason.clone())),
            TicketState::Waiting | TicketState::Handed => Ok(()),
        }
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        lock(&self.limiter.places).hand_on();
    }
}

impl Drop for Waiter<'_> {
    fn drop(&mut self) {
        if self.claimed {
            return;
        }
        let mut places = lock(&self.limiter.places);
        places
            .queue
            .retain(|ticket| !Arc::ptr_eq(ticket, self.ticket));
        // Out of the queue nobody can hand it a place any more, so this answer is final.
        let handed = matches!(*lock(&self.ticket.state), TicketState::Handed);
        if handed {
            places.hand_on();
        }
    }
}

/// `buildAgentPrompt(input)`: the instructions, the skills, the prompt and the schema of the
/// answer, each a block of its own.
pub fn build_agent_prompt(input: &WorkflowAgentCallInput) -> String {
    let opts = input.opts.as_ref();
    let mut blocks = Vec::new();
    if let Some(instructions) = opts.and_then(|opts| opts.instructions.as_ref())
        && !instructions.is_empty()
    {
        blocks.push(instructions.clone());
    }
    if let Some(skills) = opts.and_then(|opts| opts.skills.as_ref())
        && !skills.is_empty()
    {
        blocks.push(format!(
            "Use these skills if they are available: {}",
            skills.join(", ")
        ));
    }
    blocks.push(input.prompt.clone());
    if let Some(schema) = opts.and_then(|opts| opts.schema.as_ref()) {
        let schema = stringify::to_string(&Value::Object(schema.clone()));
        blocks.push(format!("{STRUCTURED_OUTPUT_PROMPT}\nSchema:\n{schema}"));
    }
    blocks.join("\n\n")
}

/// `parseStructuredResponse(response)`: the JSON value in the answer of an agent, which may stand
/// in a fenced block or in prose.
pub fn parse_structured_response(response: &str) -> Result<Value, PortError> {
    js_json_parse(extract_json_response(response))
        .map_err(|_| PortError::failed("Workflow agent returned non-JSON structured output"))
}

/// The first fenced block when it holds anything, else the first object or list of the text, else
/// the whole text.
fn extract_json_response(response: &str) -> &str {
    let trimmed = response.trim_matches(is_js_whitespace);
    if let Some(fenced) = first_fenced_block(trimmed)
        && !fenced.is_empty()
    {
        return fenced.trim_matches(is_js_whitespace);
    }
    trimmed
        .find(['{', '['])
        .and_then(|start| Some(&trimmed[start..=json_value_end(trimmed.as_bytes(), start)?]))
        .unwrap_or(trimmed)
}

/// The original's expression: three backticks, the word json in any case or nothing, blanks up to
/// the end of a line, then everything before the next three backticks.
fn first_fenced_block(text: &str) -> Option<&str> {
    let mut from = 0;
    while let Some(found) = text[from..].find(FENCE) {
        // Backticks may overlap: the next try begins one behind this one.
        from += found + 1;
        let mut rest = &text[from - 1 + FENCE.len()..];
        if rest
            .get(..4)
            .is_some_and(|word| word.eq_ignore_ascii_case("json"))
        {
            rest = &rest[4..];
        }
        let blanks = rest.len() - rest.trim_start_matches(is_js_whitespace).len();
        let block = rest[..blanks]
            .rfind('\n')
            .map(|line_end| &rest[line_end + 1..]);
        if let Some(block) = block
            && let Some(end) = block.find(FENCE)
        {
            return Some(&block[..end]);
        }
    }
    None
}

/// The place of the bracket that closes the one at `start`, or none when a closer is wrong or
/// missing. Brackets inside a text, in double or in single quotes, do not count. Every mark is
/// ASCII, so the bytes of a longer character are never taken for one.
fn json_value_end(text: &[u8], start: usize) -> Option<usize> {
    let mut closers = Vec::new();
    let mut index = start;
    while let Some(&byte) = text.get(index) {
        match byte {
            b'"' | b'\'' => index = json_string_end(text, index, byte)?,
            b'{' => closers.push(b'}'),
            b'[' => closers.push(b']'),
            b'}' | b']' => {
                if closers.pop() != Some(byte) {
                    return None;
                }
                if closers.is_empty() {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// The place of the quote that closes the text at `start`; a backslash hides the unit behind it.
fn json_string_end(text: &[u8], start: usize, quote: u8) -> Option<usize> {
    let mut index = start + 1;
    while let Some(&byte) = text.get(index) {
        if byte == quote {
            return Some(index);
        }
        index += if byte == b'\\' { 2 } else { 1 };
    }
    None
}

/// `mergedSignal(signal, timeoutMs)`: `signal` itself when there is no timeout, else a token that
/// `signal` and the deadline both cancel, with the guard of the deadline. A timeout below 0 is an
/// error.
pub fn merged_signal(
    signal: &CancelToken,
    timeout_ms: Option<i64>,
    clock: &dyn Clock,
) -> Result<(CancelToken, Option<Scheduled>), PortError> {
    let timeout = timeout_ms.unwrap_or(0);
    if timeout == 0 {
        return Ok((signal.clone(), None));
    }
    let after = u64::try_from(timeout).map_err(|_| {
        let message = format!("The timeout of a workflow agent is below 0: {timeout}");
        PortError::named("RangeError", message)
    })?;
    let (merged, deadline) = signal.with_deadline(clock, Duration::from_millis(after));
    Ok((merged, Some(deadline)))
}

/// `isScriptWorkflowStore(store)`: the store itself when it keeps script workflows, else none.
pub fn as_script_workflow_store(
    store: &Arc<dyn SessionStorePort>,
) -> Option<Arc<dyn ScriptWorkflowStorePort>> {
    store.clone().script_workflow_store()
}

/// `isRecord(value)`: an object that is no list.
pub fn is_record(value: &Value) -> bool {
    value.is_object()
}

/// `serializeError(error)`: the form in which a failure is stored.
pub fn serialize_error(error: &PortError) -> Value {
    let name = match error {
        PortError::Cancelled(CancelReason::Timeout) => "TimeoutError",
        PortError::Cancelled(_) => "AbortError",
        // Where a method is absent the original's call of it is a type error (read, not probed).
        PortError::Unsupported { .. } => "TypeError",
        PortError::Failed { name, .. } => name,
    };
    json!({ "message": error.message(), "name": name })
}

/// `collectScriptWorkflowSessionStats(store, id, createEmptyStats)`: the counters of the session of
/// one agent.
pub fn collect_script_workflow_session_stats(
    session_store: &dyn SessionStorePort,
    session_id: &SessionId,
    create_empty_stats: impl FnOnce() -> ScriptWorkflowRunStats,
) -> Result<ScriptWorkflowRunStats, PortError> {
    let messages = session_store.messages(session_id)?;
    let mut stats = create_empty_stats();
    stats.agent_calls = 1;
    let add = |sum: &mut i64, more: i64| *sum = sum.saturating_add(more);
    for message in &messages {
        for part in &message.parts {
            if matches!(part, MessagePart::Tool(_)) {
                add(&mut stats.tool_calls, 1);
            }
        }
        let MessageInfo::Assistant(answer) = &message.info else {
            continue;
        };
        let used = &answer.tokens;
        add(&mut stats.tokens.cache_read, used.cache.read);
        add(&mut stats.tokens.cache_write, used.cache.write);
        add(&mut stats.tokens.input, used.input);
        add(&mut stats.tokens.output, used.output);
        add(&mut stats.tokens.reasoning, used.reasoning);
        let parts = used.input.saturating_add(used.output);
        let total = used.total.unwrap_or(parts.saturating_add(used.reasoning));
        add(&mut stats.tokens.total, total);
    }
    Ok(stats)
}

/// `inferScriptWorkflowScope(scriptPath, workingDirectory)`: whose script it is by its place.
/// `cwd` is the directory of the process, against which a relative path is read.
pub fn infer_script_workflow_scope(
    script_path: &str,
    working_directory: &str,
    home: &str,
    cwd: &str,
) -> ScriptWorkflowDefinitionScope {
    let project = posix_path::join(&[working_directory, PROJECT_DIR_NAME, "workflows"]);
    let user = posix_path::join(&[home, ZCODE_DATA_ROOT_DIR_NAME, "workflows"]);
    let one_folder = posix_path::relative(cwd, &project, &user).is_empty();
    if !one_folder && is_within(script_path, &project, cwd) {
        return ScriptWorkflowDefinitionScope::Project;
    }
    if is_within(script_path, &user, cwd) {
        return ScriptWorkflowDefinitionScope::User;
    }
    ScriptWorkflowDefinitionScope::Explicit
}

/// Whether `path` is `directory` or lies in it, by the text of both alone. As in the original, a
/// name in the directory that begins with two dots counts as outside.
fn is_within(path: &str, directory: &str, cwd: &str) -> bool {
    let relative = posix_path::relative(cwd, directory, path);
    relative.is_empty() || (!relative.starts_with("..") && !posix_path::is_absolute(&relative))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde::de::DeserializeOwned;
    use serde_json::json;
    use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
    use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
    use zc_contracts::interfaces::session_store_port::MessageWithParts;
    use zc_rt::{CancelReason, FakeClock};
    use zc_shared::data_root::{ORIGINAL_DATA_ROOT_DIR_NAME, ZCODE_DATA_ROOT_DIR_NAME};
    use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};

    use super::super::script_workflow_format::empty_script_workflow_stats;
    use super::*;

    fn typed<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("a row has the shape of its type")
    }

    /// The `count` rows of one kind in the record of the original (lanes/t23,
    /// script_workflow_utils_probe.ts).
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> =
            include_str!("../../../../lanes/t23/script_workflow_utils_probe.out")
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
                .filter(|row| row["kind"] == kind)
                .collect();
        assert_eq!(rows.len(), count, "rows of the kind {kind}");
        rows
    }

    /// Names how many rows differ, with the first five by their case alone.
    fn compare(rows: &[Value], answer: impl Fn(&Value) -> Value) {
        let failures: Vec<&Value> = rows
            .iter()
            .filter(|row| row["answer"] != answer(row))
            .map(|row| &row["case"])
            .collect();
        let first: Vec<&&Value> = failures.iter().take(5).collect();
        assert!(
            failures.is_empty(),
            "{} of {} differ: {first:?}",
            failures.len(),
            rows.len()
        );
    }

    #[test]
    fn prompts_are_those_of_the_original() {
        compare(&rows("prompt", 10), |row| {
            json!(build_agent_prompt(&typed(row["input"].clone())))
        });
    }

    #[test]
    fn answers_are_read_as_the_original() {
        compare(&rows("structured", 40), |row| {
            let response = row["response"].as_str().expect("a response");
            match parse_structured_response(response) {
                Ok(value) => json!({ "value": value }),
                Err(error) => json!({ "error": error.message() }),
            }
        });
    }

    #[test]
    fn records_are_those_of_the_original() {
        compare(&rows("record", 11), |row| json!(is_record(&row["value"])));
    }

    /// The row of a thrown text is not played: an error of the port always has a name.
    #[test]
    fn errors_are_stored_with_the_names_of_the_original() {
        let mut errors = rows("error", 10);
        errors.retain(|row| row["case"] != "a text");
        assert_eq!(errors.len(), 9);
        compare(&errors, |row| {
            let broke = |name: &str| PortError::named(name, "it broke");
            let stored = serialize_error(&match row["case"].as_str().expect("a case") {
                "an error" | "a class without a name of its own" => PortError::failed("it broke"),
                "an error without a text" => PortError::failed(""),
                "a type error" => broke("TypeError"),
                "a syntax error" => broke("SyntaxError"),
                "a range error" => broke("RangeError"),
                "a class with a name of its own" => broke("StoreError"),
                "an abort" => PortError::Cancelled(CancelReason::Other("it broke".to_string())),
                "a timeout" => PortError::Cancelled(CancelReason::Timeout),
                other => panic!("an unknown case: {other}"),
            });
            if row["case"] == "a timeout" {
                // The message of a deadline is the port's own.
                assert_eq!(stored["message"], CancelReason::Timeout.to_string());
                return json!({ "message": "it broke", "name": stored["name"] });
            }
            stored
        });
    }

    /// The record holds the original's two folder names; here they are mapped to this program's
    /// ONE. In two rows a folder has the name of the OTHER place: those are played with the names
    /// as they stand, because mapped they would name this program's folder.
    #[test]
    fn a_script_belongs_where_the_original_says() {
        let scope = |row: &Value| {
            let foreign = [
                "the user's name in the project",
                "the project's name in the user's directory",
            ];
            let case = row["case"].as_str().expect("a case");
            let member = |name: &str| {
                let path = row[name].as_str().expect("a path");
                if foreign.contains(&case) {
                    return path.to_string();
                }
                path.replace(ORIGINAL_DATA_ROOT_DIR_NAME, ZCODE_DATA_ROOT_DIR_NAME)
                    .replace(ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME)
            };
            json!(infer_script_workflow_scope(
                &member("path"),
                &member("directory"),
                "/u",
                "/elsewhere"
            ))
        };
        compare(&rows("scope", 21), scope);
        let mut one_folder = rows("difference", 2);
        one_folder.retain(|row| row["case"] == "a script of the project in the user's directory");
        assert_eq!(one_folder.len(), 1);
        assert_eq!(one_folder[0]["answer"], "project", "the original's answer");
        assert_eq!(scope(&one_folder[0]), "user", "two folders that are one");
    }

    /// A store with the session `ses_1` and the messages of a row, in memory.
    fn store_with(messages: Vec<MessageWithParts>) -> Arc<dyn SessionStorePort> {
        let options = SqliteSessionStoreOptions {
            db_path: Some(":memory:".to_string()),
            ..Default::default()
        };
        let store: Arc<dyn SessionStorePort> =
            Arc::new(SqliteSessionStore::open(&options, None).expect("the store opens"));
        store
            .create_session(&typed(json!({
                "id": "ses_1", "projectID": "proj_1", "slug": "s", "directory": "/work",
                "title": "T", "version": "0.1.0", "time": { "created": 5 }
            })))
            .expect("a session");
        for message in messages {
            store.save_message(&message.info, None).expect("a message");
            for part in &message.parts {
                store.save_part(part, None).expect("a part");
            }
        }
        store
    }

    #[test]
    fn counters_of_a_session_are_those_of_the_original() {
        compare(&rows("stats", 7), |row| {
            let store = store_with(typed(row["messages"].clone()));
            let asked: SessionId = typed(row["asked"][0]["sessionID"].clone());
            json!(
                collect_script_workflow_session_stats(&*store, &asked, empty_script_workflow_stats)
                    .expect("the counters")
            )
        });
    }

    /// Not a row: the floats of the original go on where an `i64` ends. The store writes a number as
    /// JavaScript does, so each total is one that a float holds exactly.
    #[test]
    fn counters_stop_at_the_end_of_their_type() {
        let mut messages: Vec<Value> = vec![rows("stats", 7)[3]["messages"][1].clone(); 2];
        for (index, message) in messages.iter_mut().enumerate() {
            message["info"]["id"] = json!(format!("msg_{index}"));
            message["info"]["tokens"]["total"] = json!(9_000_000_000_000_000_000_i64);
        }
        let store = store_with(typed(json!(messages)));
        let stats = collect_script_workflow_session_stats(
            &*store,
            &typed(json!("ses_1")),
            empty_script_workflow_stats,
        )
        .expect("the counters");
        assert_eq!(stats.tokens.total, i64::MAX);
    }

    #[test]
    fn the_sqlite_store_keeps_script_workflows() {
        assert!(as_script_workflow_store(&store_with(Vec::new())).is_some());
    }

    #[test]
    fn signals_are_merged_as_the_original() {
        compare(&rows("signal", 6), |row| {
            let clock = FakeClock::new(0);
            let signal = CancelToken::new();
            let given = row["given"] == true;
            let (merged, deadline) =
                merged_signal(&signal, row["timeout"].as_i64(), &clock).expect("a timeout");
            let is = match (&deadline, given) {
                (Some(_), _) => "a new one",
                (None, true) => "the same",
                (None, false) => "none",
            };
            if given {
                signal.cancel(CancelReason::Other("StoreError".to_string()));
            }
            let reason = merged.reason().map(|reason| reason.to_string());
            let aborted = (is != "none").then(|| merged.is_cancelled());
            json!({ "is": is, "abortedByTheSignal": aborted, "reason": reason })
        });
        // The same signal, not a copy of its state: cancelled through the answer, it is cancelled.
        let signal = CancelToken::new();
        let (same, _) = merged_signal(&signal, None, &FakeClock::new(0)).expect("no timeout");
        same.cancel(CancelReason::User);
        assert!(signal.is_cancelled(), "without a timeout it is the signal");
    }

    /// The original throws under both engines, each with a name of its own; the port has node's.
    #[test]
    fn a_timeout_below_zero_is_refused() {
        for row in rows("signal below 0", 2) {
            assert!(row["answer"]["thrown"].is_string(), "the original throws");
        }
        let node = include_str!("../../../../lanes/t23/abort_timeout_node_probe.out");
        let node: Value = serde_json::from_str(node).expect("the row is JSON");
        let clock = FakeClock::new(0);
        let refused = merged_signal(&CancelToken::new(), node["timeout"].as_i64(), &clock).err();
        assert_eq!(
            serialize_error(&refused.expect("a timeout below 0 is an error")),
            json!({
                "message": "The timeout of a workflow agent is below 0: -1",
                "name": node["answer"]["thrown"]
            })
        );
    }

    #[test]
    fn a_deadline_cancels_the_merged_signal_alone() {
        compare(&rows("signal passes its time", 2), |row| {
            let clock = FakeClock::new(0);
            let signal = CancelToken::new();
            let (merged, _deadline) = merged_signal(&signal, Some(5), &clock).expect("a timeout");
            clock.advance(Duration::from_millis(4));
            assert!(!merged.is_cancelled(), "before its time");
            clock.advance(Duration::from_millis(1));
            let error = PortError::Cancelled(merged.reason().expect("a reason"));
            let itself = (row["given"] == true).then(|| signal.is_cancelled());
            json!({ "reason": serialize_error(&error)["name"], "theSignalItself": itself })
        });
        let clock = FakeClock::new(0);
        let (merged, deadline) =
            merged_signal(&CancelToken::new(), Some(5), &clock).expect("a timeout");
        drop(deadline);
        clock.advance(Duration::from_millis(50));
        assert!(!merged.is_cancelled(), "a dropped guard ends the deadline");
    }

    /// The tickets are taken on the thread of the test, so the order of the waiters is fixed; every
    /// wait ends at `LIMIT`, and nothing sleeps.
    mod limiter {
        use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
        use std::sync::atomic::{AtomicUsize, Ordering};

        use zc_rt::{Latch, SystemClock, mailbox, registry};

        use super::*;

        const LIMIT: Duration = Duration::from_secs(20);

        /// A token that ends a wait that would never end, with what keeps its deadline alive.
        fn limited() -> (CancelToken, Scheduled, SystemClock) {
            let clock = SystemClock::new();
            let (token, deadline) = CancelToken::new().with_deadline(&clock, LIMIT);
            (token, deadline, clock)
        }

        /// The places that are taken and the tickets in the queue.
        fn counts(limiter: &WorkflowLimiter) -> (usize, usize) {
            let places = lock(&limiter.places);
            (places.active, places.queue.len())
        }

        /// A limiter of one place, which is taken.
        fn taken_limiter() -> WorkflowLimiter {
            let limiter = WorkflowLimiter::new(1);
            assert!(limiter.enter().is_none(), "the first call has its place");
            limiter
        }

        fn queued(limiter: &WorkflowLimiter) -> Arc<Ticket> {
            limiter.enter().expect("no place is free")
        }

        /// A work that fails in the original panics here. The first works begin in any order.
        #[test]
        fn the_limit_holds_and_the_first_come_are_the_first_served() {
            compare(&rows("limiter", 4), |row| {
                let ends: Vec<i64> = typed(row["ends"].clone());
                let limiter = Arc::new(WorkflowLimiter::new(typed(row["limit"].clone())));
                let running = Arc::new(AtomicUsize::new(0));
                let most = Arc::new(AtomicUsize::new(0));
                let gates: Vec<Arc<Latch>> = ends.iter().map(|_| Arc::default()).collect();
                let (begins, begun) = mailbox::<usize>();
                let mut at_first = 0;
                let mut works = Vec::new();
                for (index, gate) in gates.iter().enumerate() {
                    let ticket = limiter.enter();
                    at_first += usize::from(ticket.is_none());
                    let fails = index > 0 && ends.contains(&-(index as i64));
                    let (limiter, gate, begins) = (limiter.clone(), gate.clone(), begins.clone());
                    let (running, most) = (running.clone(), most.clone());
                    works.push(registry::spawn("limiter-row", move || {
                        let (within, _deadline, _clock) = limited();
                        let _place = match ticket {
                            None => Place { limiter: &limiter },
                            Some(ticket) => limiter.wait(&ticket, &within).expect("a place"),
                        };
                        most.fetch_max(
                            running.fetch_add(1, Ordering::SeqCst) + 1,
                            Ordering::SeqCst,
                        );
                        begins.send(index).expect("the test listens");
                        let ended = gate.wait_timeout(LIMIT, &CancelToken::new());
                        running.fetch_sub(1, Ordering::SeqCst);
                        if fails {
                            resume_unwind(Box::new("it broke"));
                        }
                        ended.expect("no token is cancelled")
                    }));
                }
                let next = || {
                    let begun = begun.recv_timeout(LIMIT, &CancelToken::new());
                    begun.expect("the box is open").expect("a work begins")
                };
                let mut began: Vec<usize> = (0..at_first).map(|_| next()).collect();
                began.sort_unstable();
                for end in &ends {
                    gates[end.unsigned_abs() as usize].set();
                    if began.len() < ends.len() {
                        began.push(next());
                    }
                }
                let failed = works.into_iter().map(|work| work.join());
                let failed = failed.filter(Result::is_err).count();
                assert_eq!(failed, ends.iter().filter(|end| **end < 0).count());
                assert_eq!(counts(&limiter), (0, 0), "every place is free again");
                let most = most.load(Ordering::SeqCst);
                json!({ "atFirst": at_first, "began": began, "most": most })
            });
        }

        /// The gap of the original: a call that comes between a release and the woken waiter takes
        /// a place too, so two run where the limit is one. Here that call waits.
        #[test]
        fn a_call_behind_a_release_does_not_pass_the_waiter() {
            let mut gap = rows("difference", 2);
            gap.retain(|row| row["case"] == "a call between a release and the woken waiter");
            assert_eq!(gap.len(), 1);
            assert_eq!(gap[0]["limit"], 1);
            assert_eq!(gap[0]["answer"]["most"], 2, "the original's answer");
            assert_eq!(
                gap[0]["answer"]["began"],
                json!(["first", "late", "waiter"])
            );
            let limiter = taken_limiter();
            let waiter = queued(&limiter);
            drop(Place { limiter: &limiter });
            let late = queued(&limiter);
            assert_eq!(
                counts(&limiter),
                (1, 1),
                "one place, and the late call waits"
            );
            let (within, _deadline, _clock) = limited();
            drop(limiter.wait(&waiter, &within).expect("the waiter's place"));
            drop(limiter.wait(&late, &within).expect("the late call's place"));
            assert_eq!(counts(&limiter), (0, 0));
        }

        #[test]
        fn a_place_handed_to_a_waiter_that_is_cancelled_goes_to_the_next() {
            let limiter = taken_limiter();
            let (first, second) = (queued(&limiter), queued(&limiter));
            drop(Place { limiter: &limiter });
            let cancelled = CancelToken::new();
            cancelled.cancel(CancelReason::User);
            assert!(limiter.wait(&first, &cancelled).is_err());
            assert_eq!(counts(&limiter), (1, 0), "handed on, not counted twice");
            let (within, _deadline, _clock) = limited();
            drop(limiter.wait(&second, &within).expect("the next has it"));
            assert_eq!(counts(&limiter), (0, 0), "none is lost");
        }

        #[test]
        fn a_place_handed_to_the_last_waiter_that_is_cancelled_is_free_again() {
            let limiter = taken_limiter();
            let only = queued(&limiter);
            drop(Place { limiter: &limiter });
            let cancelled = CancelToken::new();
            cancelled.cancel(CancelReason::User);
            assert!(limiter.wait(&only, &cancelled).is_err());
            assert_eq!(counts(&limiter), (0, 0));
        }

        #[test]
        fn a_waiter_cancelled_before_the_release_is_passed_over() {
            let limiter = taken_limiter();
            let (first, second) = (queued(&limiter), queued(&limiter));
            // What the callback of the token does, before the waiter has left the queue.
            first.cancel(&CancelReason::User);
            drop(Place { limiter: &limiter });
            let (within, _deadline, _clock) = limited();
            assert!(limiter.wait(&first, &within).is_err());
            assert_eq!(counts(&limiter), (1, 0), "the place is the second's");
            drop(limiter.wait(&second, &within).expect("the second has it"));
            assert_eq!(counts(&limiter), (0, 0));
        }

        /// The place never becomes free: the token alone ends the wait and empties the queue.
        #[test]
        fn a_cancelled_waiter_leaves_the_queue() {
            let limiter = Arc::new(taken_limiter());
            let ticket = queued(&limiter);
            let cancel = CancelToken::new();
            let (ends, ended) = mailbox::<bool>();
            let waiting = (limiter.clone(), cancel.clone());
            let waiter = registry::spawn("limiter-cancelled", move || {
                let (limiter, cancel) = waiting;
                let left = limiter.wait(&ticket, &cancel).is_err();
                ends.send(left).expect("the test listens");
            });
            cancel.cancel(CancelReason::User);
            let left = ended.recv_timeout(LIMIT, &CancelToken::new());
            assert_eq!(left.expect("the box is open"), Some(true));
            waiter.join().expect("the waiter ends");
            assert_eq!(counts(&limiter), (1, 0));
        }

        /// The callback holds a copy of the ticket: after the wait the test has the only one.
        #[test]
        fn a_token_that_lives_on_keeps_no_callback_of_a_waiter() {
            let limiter = taken_limiter();
            let ticket = queued(&limiter);
            drop(Place { limiter: &limiter });
            let (within, _deadline, _clock) = limited();
            let place = limiter.wait(&ticket, &within).expect("a place");
            assert_eq!(Arc::strong_count(&ticket), 1);
            drop(place);
        }

        #[test]
        fn a_panic_of_the_work_frees_its_place() {
            let limiter = WorkflowLimiter::new(1);
            let work = || limiter.run(&CancelToken::new(), || resume_unwind(Box::new("it broke")));
            let ended: std::thread::Result<RtResult<()>> = catch_unwind(AssertUnwindSafe(work));
            assert!(ended.is_err());
            assert_eq!(counts(&limiter), (0, 0));
        }

        #[test]
        fn a_free_place_is_taken_with_a_cancelled_token_too() {
            let limiter = WorkflowLimiter::new(1);
            let cancelled = CancelToken::new();
            cancelled.cancel(CancelReason::User);
            assert_eq!(limiter.run(&cancelled, || 7).ok(), Some(7));
            assert_eq!(counts(&limiter), (0, 0));
        }
    }
}
