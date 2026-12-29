//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-process.ts` (188 lines): starts
//! the child of a script workflow, answers its requests, and gives the script's value or its error.
//! The lines both sides write are listed in `script_workflow_child_source.rs`.
//!
//! HOW THE CHILD IS STARTED, by the coordinator's rulings, each a difference from the original:
//! - WHICH PROGRAM RUNS and ITS WHOLE ENVIRONMENT are handed in. The original runs the program that
//!   runs itself, and its child inherits the host's environment. Finding the program is a named debt
//!   of whoever builds the app object; which list a caller gives is open.
//! - Nothing of a user stands on the command line: the payload is the first line of standard input.
//! - READ, NOT TESTED: `spawn_child` and what is taken from its `RunningChild` in
//!   [`ChildScriptWorkflowStarter`]. No test and no probe starts a program. A FIRST LIVE RUN owes: the
//!   start under bun, the line of the payload, the engine's own line in the error stream (see
//!   below), and the kill of the whole group.
//!
//! THREADS. This file has no lock. The caller's thread reads the child's events, cuts the lines, keeps
//! the completion and the error stream, and runs `handle_event` itself, in the order of the lines:
//! an event is done before a later request starts. AN EVENT HANDLER MUST RETURN SOON: nothing of
//! the child is read while it runs. Each request has a thread of its own, without a cap on their
//! number, as the original has none. One more thread owns the child's standard input.
//! On every way out, a panic included, `Run` cancels the token of the requests, kills the child, drops
//! the callback of the caller's token and joins its threads. A panic of a request handler ends the
//! child and rises on the caller's thread.
//!
//! WHAT CAN HOLD THE CALLER FOR EVER (read, not probed): a request handler that does not obey its
//! token; an event handler that does not return; a program outside the child's group that keeps a
//! pipe of it open. The child itself has no limit of time, as in the original; a cancel ends it.
//! WHAT HAS NO LIMIT OF SIZE: the mailbox of the child's events in `zc_rt::child`, which fills while an
//! event handler runs, and the buffer of a line that does not end.
//!
//! WHERE CONTENT GOES: the child's error stream, the script's error and a handler's message are the
//! answer to the user and belong in no log line. Nothing here logs, no type here has a debug text, and
//! no error text quotes the child's standard output.
//!
//! Differences from the TypeScript, each shown by a row unless it says otherwise:
//! - A token cancelled before the start starts nothing. The original starts the child, lets it run to
//!   its end and throws the reason then.
//! - Requests still open when the child has ended are cancelled and joined. In the original they run
//!   on. Their token is cancelled before each kill too.
//! - The kill takes the child's whole group, with SIGKILL after 2 seconds. The original signals the
//!   child alone, once; one that ignores it holds the original for ever (read, not probed).
//! - The two texts with an exit code stand first and the error stream follows on the next line; the
//!   original gives the error stream alone. By the comment of [`ENGINE_SWITCHES`] the engine writes
//!   one line of its own there, which would hide the code each time. `stderr` of a good answer holds
//!   that line too.
//! - A line ends at "\n" alone. The original's reader ends it at U+2028, U+2029 and a lone CR too, so a
//!   message that holds one of the first two raw fails the run there.
//! - U+2028 and U+2029 are escaped in every line to the child, whose reader would cut them.
//! - A line that is no JSON, or is `null`, is an error with a text of the port's own; the engine's
//!   quotes the line. JSON nested deeper than 1,000 levels is this error too (not in a row).
//! - The script's address in the payload keeps "[" and "]", which node escapes. The child never reads it.
//! - A child that cannot be started gives the text of `zc_rt`'s error; node's reads "spawn PROGRAM
//!   ENOENT" (read, not probed: in the row's test the double gives node's text, so no difference shows).
//! - An `error` of a completion that is neither a text nor a number reads "Workflow script failed"; the
//!   original writes it as a text (read, not probed). The child writes texts only.
//! - `ok` is true where it is the JSON value true (the child writes no other; read, not probed).
//! - A letter cut between two pieces of the error stream arrives whole. The cut to its last 64 KiB is
//!   the original's: it measures bytes and cuts by UTF-16 units. Where it falls inside a pair, the
//!   half that is left is U+FFFD here, a lone surrogate there (read, not probed).
//! - A write to a child that is gone is passed over, and its end tells the caller. The original has no
//!   listener for that error (read, not probed).
//! - A failing event and a completion in one piece: the order of the lines decides, the last wins. In the
//!   original the failure is written later and wins (read, not probed).
//! - A cancel without a text of its own reads "Workflow script run cancelled"; `abort()` without a
//!   reason has the engine's text in the original.
//!
//! Rows: lanes/t23/script_workflow_process_probe.out, recorded under node; 24.14.0 is not measured.
//! Nothing calls this file yet: its caller is `script_workflow_runtime.rs`.

use std::any::Any;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_core::repl::executors::ENGINE_SWITCHES;
use zc_json::js_parse::js_json_parse;
use zc_json::number::{canonical, is_js_whitespace, to_js_string};
use zc_json::{stringify, utf16};
use zc_libs::codec::base64url_encode;
use zc_net::url::Url;
use zc_rt::child::{ChildEvent, ChildSpec, spawn_child};
use zc_rt::registry::{Handle, Registry};
use zc_rt::{CancelGuard, CancelReason, CancelToken, RtError, RtResult, Sender, mailbox};

use super::script_workflow_child_source::SCRIPT_WORKFLOW_CHILD_SOURCE;
use super::script_workflow_meta::WorkflowScriptDocument;

const WORKFLOW_CHILD_STDERR_LIMIT: usize = 64 * 1024;
const REQUEST_THREAD: &str = "zc-script-workflow-request";
const INPUT_THREAD: &str = "zc-script-workflow-input";
const NO_MESSAGE: &str = "Workflow child wrote a line that is not a JSON message";

/// A request of the child. A member that the line does not hold is none; `type_` is none too where it
/// is no text.
pub struct ScriptWorkflowChildRequest {
    pub id: Option<Value>,
    pub payload: Option<Value>,
    pub type_: Option<String>,
}

/// An event of the child, with the same rule for its members.
pub struct ScriptWorkflowChildEvent {
    pub payload: Option<Value>,
    pub type_: Option<String>,
}

/// What a script that ended well gave.
pub struct ScriptWorkflowChildRunResult {
    /// The end of the child's error stream.
    pub stderr: String,
    /// The script's value; none is `undefined`.
    pub value: Option<Value>,
}

/// Why there is no value.
pub enum ScriptWorkflowChildError {
    Cancelled(CancelReason),
    Failed {
        message: String,
        /// The `cause` of the original's error: the stack of the script's own.
        stack: Option<String>,
    },
}

impl ScriptWorkflowChildError {
    fn failed(message: impl Into<String>) -> ScriptWorkflowChildError {
        ScriptWorkflowChildError::Failed {
            message: message.into(),
            stack: None,
        }
    }

    /// The `message` of the original's error.
    pub fn message(&self) -> &str {
        match self {
            Self::Cancelled(
                CancelReason::Other(text) | CancelReason::Fault { message: text, .. },
            ) => text,
            Self::Cancelled(_) => "Workflow script run cancelled",
            Self::Failed { message, .. } => message,
        }
    }
}

/// Runs an event of the child; the error is a message.
pub type EventHandler<'a> = &'a mut dyn FnMut(ScriptWorkflowChildEvent) -> Result<(), String>;

/// Answers a request of the child on a thread of its own; none is `undefined`, the error is a message.
/// It returns soon after its token is cancelled.
pub type RequestHandler = Arc<
    dyn Fn(ScriptWorkflowChildRequest, &CancelToken) -> Result<Option<Value>, String> + Send + Sync,
>;

pub struct RunScriptWorkflowChildInput<'a> {
    /// The arguments of the run; none is `undefined`.
    pub args: Option<Value>,
    pub budget_total: Option<f64>,
    pub document: &'a WorkflowScriptDocument,
    pub handle_event: EventHandler<'a>,
    pub handle_request: RequestHandler,
    pub working_directory: &'a str,
}

type Kill = Arc<dyn Fn() + Send + Sync>;

/// A child that was started, as this file uses it.
pub struct StartedScriptWorkflowChild {
    /// Its standard input; dropping it closes the pipe.
    pub input: Box<dyn Write + Send>,
    /// Waits for its next event; none when no more can come.
    pub next_event: Box<dyn FnMut() -> Option<ChildEvent>>,
    /// Ends the child and all it started. Returns at once, and does nothing after the child's end.
    pub kill: Kill,
}

/// Starts the child in a working directory.
pub trait ScriptWorkflowChildStarter: Send + Sync {
    fn start(&self, working_directory: &str) -> RtResult<StartedScriptWorkflowChild>;
}

/// The starter of a real child. It holds an environment: no debug text.
pub struct ChildScriptWorkflowStarter {
    program: String,
    env: Vec<(String, String)>,
}

impl ChildScriptWorkflowStarter {
    /// `program` is the engine, a `bun`; `env` is the child's whole environment.
    pub fn new(
        program: impl Into<String>,
        env: Vec<(String, String)>,
    ) -> ChildScriptWorkflowStarter {
        ChildScriptWorkflowStarter {
            program: program.into(),
            env,
        }
    }

    fn spec(&self, working_directory: &str) -> ChildSpec {
        let mut spec = ChildSpec::new(self.program.as_str())
            .args(ENGINE_SWITCHES)
            .args(["-e", SCRIPT_WORKFLOW_CHILD_SOURCE])
            .cwd(working_directory)
            .clear_env();
        spec.env = self.env.clone();
        spec
    }
}

impl ScriptWorkflowChildStarter for ChildScriptWorkflowStarter {
    fn start(&self, working_directory: &str) -> RtResult<StartedScriptWorkflowChild> {
        let mut child = spawn_child(&self.spec(working_directory))?;
        let input = child.take_stdin().ok_or(RtError::Closed)?;
        let killer = child.killer();
        Ok(StartedScriptWorkflowChild {
            input: Box::new(input),
            // A cancel kills the child, and its end comes as an event: this wait needs no token.
            next_event: Box::new(move || child.events().recv(&CancelToken::new()).ok()),
            kill: Arc::new(move || killer.kill_tree()),
        })
    }
}

/// `runScriptWorkflowChild`: runs the script of `input.document` to its end.
pub fn run_script_workflow_child(
    starter: &dyn ScriptWorkflowChildStarter,
    input: RunScriptWorkflowChildInput<'_>,
    cancel: &CancelToken,
) -> Result<ScriptWorkflowChildRunResult, ScriptWorkflowChildError> {
    if let Some(reason) = cancel.reason() {
        return Err(ScriptWorkflowChildError::Cancelled(reason));
    }
    let payload = payload_line(&input)?;
    let started = starter.start(input.working_directory);
    let child = started.map_err(|error| ScriptWorkflowChildError::failed(error.to_string()))?;
    // Declared before the run, so dropped behind it: it may own the child.
    let mut next_event = child.next_event;
    let mut listener = Listener {
        run: Run::begin(child.input, child.kill, payload, cancel)?,
        completed: None,
        handle_event: input.handle_event,
        handle_request: input.handle_request,
    };
    let mut errors = ErrorStream::default();
    let mut rest = Vec::new();
    let status = loop {
        match next_event() {
            Some(ChildEvent::Stdout(piece)) => {
                for line in take_lines(&mut rest, &piece) {
                    listener.line(&line);
                }
            }
            Some(ChildEvent::Stderr(piece)) => errors.push(&piece),
            Some(ChildEvent::Exit { status, .. }) => break status,
            None => break None,
        }
    };
    listener.line(&String::from_utf8_lossy(&rest));
    let cancelled = cancel.reason();
    let Listener {
        mut run, completed, ..
    } = listener;
    if let Some(panic) = run.finish() {
        std::panic::resume_unwind(panic);
    }
    if let Some(reason) = cancelled {
        return Err(ScriptWorkflowChildError::Cancelled(reason));
    }
    answer(completed, status, errors.finish())
}

/// What the caller gets of a child that ended by itself or by a failure.
fn answer(
    completed: Option<Completion>,
    status: Option<i32>,
    stderr: String,
) -> Result<ScriptWorkflowChildRunResult, ScriptWorkflowChildError> {
    let code = status.map_or_else(|| "null".to_owned(), |status| status.to_string());
    let with_errors = |text: String| {
        ScriptWorkflowChildError::failed(match stderr.as_str() {
            "" => text,
            stderr => format!("{text}\n{stderr}"),
        })
    };
    match completed {
        None => Err(with_errors(format!(
            "Workflow child exited without completion: {code}"
        ))),
        Some(Completion::Failed { message, stack }) => {
            Err(ScriptWorkflowChildError::Failed { message, stack })
        }
        Some(Completion::Value(_)) if status != Some(0) => Err(with_errors(format!(
            "Workflow child exited with code {code}"
        ))),
        Some(Completion::Value(value)) => Ok(ScriptWorkflowChildRunResult { stderr, value }),
    }
}

/// The first line of the child's standard input: what it runs, as base64url.
fn payload_line(
    input: &RunScriptWorkflowChildInput<'_>,
) -> Result<String, ScriptWorkflowChildError> {
    let path = Path::new(input.working_directory).join(&input.document.path);
    let url = Url::from_file_path(&path).ok_or_else(|| {
        ScriptWorkflowChildError::failed("Workflow script path is not an absolute path")
    })?;
    let mut payload = Map::new();
    if let Some(args) = &input.args {
        payload.insert("args".to_owned(), args.clone());
    }
    if let Some(total) = input.budget_total {
        let total = canonical(total).map_or(Value::Null, Value::Number);
        payload.insert("budgetTotal".to_owned(), total);
    }
    payload.insert("scriptBody".to_owned(), input.document.body.as_str().into());
    payload.insert("scriptUrl".to_owned(), url.href().into());
    let text = stringify::to_string(&Value::Object(payload));
    Ok(base64url_encode(text.as_bytes()) + "\n")
}

/// The last word of the child, or of what failed for it.
enum Completion {
    Value(Option<Value>),
    Failed {
        message: String,
        stack: Option<String>,
    },
}

impl Completion {
    /// `error || "Workflow script failed"`, as the text of an error.
    fn failed(error: Option<&Value>, stack: Option<&Value>) -> Completion {
        let message = match error {
            Some(Value::String(text)) if !text.is_empty() => text.clone(),
            Some(Value::Number(number)) if number.as_f64() != Some(0.0) => {
                to_js_string(number.as_f64().unwrap_or(f64::NAN))
            }
            _ => "Workflow script failed".to_owned(),
        };
        Completion::Failed {
            message,
            stack: stack.and_then(Value::as_str).map(str::to_owned),
        }
    }
}

/// What the lines of the child do.
struct Listener<'a> {
    run: Run,
    completed: Option<Completion>,
    handle_event: EventHandler<'a>,
    handle_request: RequestHandler,
}

impl Listener<'_> {
    /// `handleChildLine`.
    fn line(&mut self, line: &str) {
        if line.chars().all(is_js_whitespace) {
            return;
        }
        let message = match js_json_parse(line) {
            Ok(Value::Null) | Err(_) => return self.fail(NO_MESSAGE),
            Ok(message) => message,
        };
        let payload = message.get("payload").cloned();
        let type_ = message.get("type").and_then(Value::as_str);
        let type_ = type_.map(str::to_owned);
        match message.get("kind").and_then(Value::as_str) {
            Some("event") => {
                let event = ScriptWorkflowChildEvent { payload, type_ };
                if let Err(message) = (self.handle_event)(event) {
                    self.fail(&message);
                }
            }
            Some("complete") => {
                self.completed = Some(if message.get("ok") == Some(&Value::Bool(true)) {
                    Completion::Value(message.get("value").cloned())
                } else {
                    Completion::failed(message.get("error"), message.get("stack"))
                });
            }
            _ => {
                let id = message.get("id").cloned();
                let request = ScriptWorkflowChildRequest { id, payload, type_ };
                self.run.request(request, &self.handle_request);
            }
        }
    }

    fn fail(&mut self, message: &str) {
        self.completed = Some(Completion::failed(Some(&message.into()), None));
        self.run.end_child();
    }
}

type Panic = Box<dyn Any + Send>;

/// The child and the threads that belong to it. Its drop ends them all.
struct Run {
    /// The token of the request handlers.
    requests: CancelToken,
    kill: Kill,
    on_cancel: Option<CancelGuard>,
    /// The lines for the child; the input thread ends when no sender is left.
    lines: Option<Sender<String>>,
    input: Option<Handle<()>>,
    open: Vec<Handle<()>>,
    /// The first panic of a request handler.
    panic: Option<Panic>,
    finished: bool,
}

impl Run {
    fn begin(
        mut input: Box<dyn Write + Send>,
        kill: Kill,
        payload: String,
        cancel: &CancelToken,
    ) -> Result<Run, ScriptWorkflowChildError> {
        let (lines, to_write) = mailbox::<String>();
        // The child token stands before the callback, so a cancel reaches the handlers before the
        // kill. Both take effect at once where the token was cancelled while the child started.
        let mut run = Run {
            requests: cancel.child(),
            kill: Arc::clone(&kill),
            on_cancel: Some(cancel.on_cancel(move |_| kill())),
            lines: Some(lines),
            input: None,
            open: Vec::new(),
            panic: None,
            finished: false,
        };
        run.send(payload);
        let write = move || {
            while let Ok(line) = to_write.recv(&CancelToken::new()) {
                let written = input.write_all(line.as_bytes());
                if written.and_then(|()| input.flush()).is_err() {
                    break;
                }
            }
        };
        let started = Registry::global().try_spawn(INPUT_THREAD, write);
        run.input =
            Some(started.map_err(|error| ScriptWorkflowChildError::failed(error.to_string()))?);
        Ok(run)
    }

    /// Hands a line to the input thread. One that has ended takes none: the child is gone.
    fn send(&self, line: String) {
        if let Some(lines) = &self.lines {
            let _ = lines.send(line);
        }
    }

    /// Answers one request on a thread of its own.
    fn request(&mut self, request: ScriptWorkflowChildRequest, handler: &RequestHandler) {
        let (ended, open) = self.open.drain(..).partition(Handle::is_finished);
        self.open = open;
        self.join(ended);
        let Some(lines) = self.lines.clone() else {
            return;
        };
        let id = request.id.clone();
        let handler = Arc::clone(handler);
        let end = EndOnPanic {
            requests: self.requests.clone(),
            kill: Arc::clone(&self.kill),
        };
        let work = {
            let id = id.clone();
            move || {
                let answer = handler(request, &end.requests);
                let _ = lines.send(response_line(id, answer));
            }
        };
        match Registry::global().try_spawn(REQUEST_THREAD, work) {
            Ok(thread) => self.open.push(thread),
            Err(error) => self.send(response_line(id, Err(error.to_string()))),
        }
    }

    /// Joins request threads and keeps the first panic.
    fn join(&mut self, threads: Vec<Handle<()>>) {
        for thread in threads {
            if let Err(panic) = thread.join() {
                self.panic.get_or_insert(panic);
            }
        }
    }

    fn end_child(&self) {
        end_child(&self.requests, &self.kill);
    }

    /// Ends the child and every thread, once; answers the first panic of a request handler.
    fn finish(&mut self) -> Option<Panic> {
        if self.finished {
            return None;
        }
        self.finished = true;
        self.end_child();
        self.on_cancel = None;
        let open = std::mem::take(&mut self.open);
        self.join(open);
        self.lines = None;
        if let Some(input) = self.input.take() {
            // Its body cannot fail but by a panic of the pipe's own writer, which ends it as well.
            let _ = input.join();
        }
        self.panic.take()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.finish();
    }
}

/// The handlers learn of the end before the child is killed.
fn end_child(requests: &CancelToken, kill: &Kill) {
    requests.cancel(CancelReason::Other("Workflow child ended".to_owned()));
    kill();
}

/// Ends the child when the request thread that owns it panics.
struct EndOnPanic {
    requests: CancelToken,
    kill: Kill,
}

impl Drop for EndOnPanic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            end_child(&self.requests, &self.kill);
        }
    }
}

/// `writeResponse`: the answer to the request `id`, as a line for the child.
fn response_line(id: Option<Value>, answer: Result<Option<Value>, String>) -> String {
    let ok = answer.is_ok();
    let (value, error) = match answer {
        Ok(value) => (value, None),
        Err(message) => (None, Some(Value::from(message))),
    };
    let members = [
        ("kind", Some(Value::from("response"))),
        ("error", error),
        ("id", id),
        ("ok", Some(Value::from(ok))),
        ("value", value),
    ];
    let message = members
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)))
        .collect();
    let text = stringify::to_string(&Value::Object(message));
    // Both stand inside strings alone, where the escape means the same.
    let text = text.replace('\u{2028}', "\\u2028");
    text.replace('\u{2029}', "\\u2029") + "\n"
}

/// Adds a piece of the child's standard output to `rest` and takes the lines that end in it.
fn take_lines(rest: &mut Vec<u8>, piece: &[u8]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut parts = piece.split(|byte| *byte == b'\n');
    let mut part = parts.next().unwrap_or_default();
    for next in parts {
        rest.extend_from_slice(part);
        lines.push(String::from_utf8_lossy(rest).into_owned());
        rest.clear();
        part = next;
    }
    rest.extend_from_slice(part);
    lines
}

/// The end of the child's error stream.
#[derive(Default)]
struct ErrorStream {
    text: String,
    /// The bytes of a letter whose end has not come yet.
    cut: Vec<u8>,
}

impl ErrorStream {
    fn push(&mut self, piece: &[u8]) {
        let mut bytes = std::mem::take(&mut self.cut);
        bytes.extend_from_slice(piece);
        let tail = bytes.utf8_chunks().last().map_or(0, |chunk| {
            let is_cut = std::str::from_utf8(chunk.invalid())
                .is_err_and(|error| error.error_len().is_none());
            if is_cut { chunk.invalid().len() } else { 0 }
        });
        self.cut = bytes.split_off(bytes.len() - tail);
        self.add(&bytes);
    }

    fn finish(mut self) -> String {
        let cut = std::mem::take(&mut self.cut);
        self.add(&cut);
        self.text
    }

    /// Adds text and cuts as `trimStderr` does: measured in bytes, cut by UTF-16 units.
    fn add(&mut self, bytes: &[u8]) {
        self.text.push_str(&String::from_utf8_lossy(bytes));
        if self.text.len() > WORKFLOW_CHILD_STDERR_LIMIT {
            self.text = utf16::slice_from(&self.text, -(WORKFLOW_CHILD_STDERR_LIMIT as i64));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;
    use std::io;
    use std::sync::{Condvar, Mutex, PoisonError};
    use std::time::Duration;
    use zc_adapters::plugins::zip_source::sha256_hex;

    /// The limit of every wait for something that has to come.
    const LIMIT: Duration = Duration::from_secs(10);

    /// What happened, in order: a list for each entry, its name first.
    #[derive(Default)]
    struct Log {
        entries: Mutex<Vec<Value>>,
        changed: Condvar,
    }

    impl Log {
        fn add(&self, entry: Value) {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            entries.push(entry);
            self.changed.notify_all();
        }

        fn entries(&self) -> Vec<Value> {
            let entries = self.entries.lock();
            entries.unwrap_or_else(PoisonError::into_inner).clone()
        }

        /// Waits until `count` entries have this name; false after `limit`.
        fn wait(&self, name: &str, count: usize, limit: Duration) -> bool {
            let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            let missing = |entries: &mut Vec<Value>| named(entries, name) < count;
            let waited = self.changed.wait_timeout_while(entries, limit, missing);
            !waited.unwrap_or_else(PoisonError::into_inner).1.timed_out()
        }
    }

    fn named(entries: &[Value], name: &str) -> usize {
        entries.iter().filter(|entry| entry[0] == name).count()
    }

    /// The child's standard input: logs each whole line, the payload apart, and its own end.
    struct Pipe {
        log: Arc<Log>,
        bytes: Vec<u8>,
        payload: bool,
    }

    impl Write for Pipe {
        fn write(&mut self, piece: &[u8]) -> io::Result<usize> {
            for line in take_lines(&mut self.bytes, piece) {
                let name = if self.payload { "payload" } else { "stdin" };
                self.payload = false;
                self.log.add(json!([name, line + "\n"]));
            }
            Ok(piece.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for Pipe {
        fn drop(&mut self) {
            self.log.add(json!(["input closed"]));
        }
    }

    type NextEvent = Box<dyn FnMut() -> Option<ChildEvent> + Send>;

    /// The double in the place of the child: no program is started.
    struct Double {
        log: Arc<Log>,
        /// What the child does; an error is a child that is not started.
        child: Mutex<Option<Result<NextEvent, String>>>,
    }

    impl Double {
        fn new(log: &Arc<Log>, child: Result<NextEvent, String>) -> Double {
            Double {
                log: Arc::clone(log),
                child: Mutex::new(Some(child)),
            }
        }
    }

    impl ScriptWorkflowChildStarter for Double {
        fn start(&self, working_directory: &str) -> RtResult<StartedScriptWorkflowChild> {
            assert_eq!(working_directory, "/work/project");
            self.log.add(json!(["started"]));
            let child = self.child.lock().expect("no test panics with it").take();
            let next_event = child
                .expect("a double starts once")
                .map_err(RtError::Other)?;
            let log = Arc::clone(&self.log);
            Ok(StartedScriptWorkflowChild {
                input: Box::new(Pipe {
                    log: Arc::clone(&self.log),
                    bytes: Vec::new(),
                    payload: true,
                }),
                next_event,
                kill: Arc::new(move || log.add(json!(["kill"]))),
            })
        }
    }

    fn document(body: &str, path: &str) -> WorkflowScriptDocument {
        WorkflowScriptDocument {
            body: body.to_owned(),
            content: String::new(),
            hash: String::new(),
            meta: serde_json::from_value(json!({ "name": "n", "description": "d" }))
                .expect("a meta of its type"),
            path: path.to_owned(),
        }
    }

    // ---- the rows ----

    /// The latches of the held requests, by their id.
    #[derive(Default)]
    struct Holds(Mutex<HashMap<String, CancelToken>>);

    impl Holds {
        fn latch(&self, id: &str) -> CancelToken {
            let mut latches = self.0.lock().expect("no test panics with it");
            latches.entry(id.to_owned()).or_default().clone()
        }
    }

    /// What the probe's handlers do for the `plan` of a payload.
    fn plan(payload: Option<&Value>, hold: impl Fn()) -> Result<Option<Value>, String> {
        let Some(payload) = payload else {
            return Ok(Some("no payload".into()));
        };
        match payload["plan"].as_str() {
            Some("fail" | "fail with a text") => {
                return Err(payload["text"].as_str().expect("a text").to_owned());
            }
            Some("hold") => hold(),
            _ => {}
        }
        Ok(payload.get("value").cloned())
    }

    fn members(id: Option<&Value>, payload: Option<&Value>, type_: Option<&str>) -> Value {
        let type_ = type_.map(Value::from);
        [("id", id), ("payload", payload), ("type", type_.as_ref())]
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?.clone())))
            .collect::<Map<_, _>>()
            .into()
    }

    /// The members of a message that the port hands on.
    fn handed_on(message: &Value) -> Value {
        let type_ = message.get("type").and_then(Value::as_str);
        members(message.get("id"), message.get("payload"), type_)
    }

    fn text(value: &Value) -> String {
        match value.as_str() {
            Some(text) => text.to_owned(),
            None => {
                let times = value["times"].as_u64().expect("a count") as usize;
                value["of"].as_str().expect("a text").repeat(times)
            }
        }
    }

    fn reason(what: &str) -> CancelReason {
        match what {
            "error" => CancelReason::Fault {
                code: String::new(),
                message: "stop it".to_owned(),
            },
            _ => CancelReason::User,
        }
    }

    /// Plays the steps of a row; before each it waits for what the ones before it have to cause.
    fn player(row: &Value, log: &Arc<Log>, holds: &Arc<Holds>, cancel: &CancelToken) -> NextEvent {
        let (log, holds, cancel) = (Arc::clone(log), Arc::clone(holds), cancel.clone());
        let mut steps = row["steps"].as_array().expect("steps").clone().into_iter();
        let (mut requests, mut answers, mut rest) = (0, 0, Vec::new());
        Box::new(move || {
            loop {
                assert!(log.wait("request", requests, LIMIT), "a request is missing");
                assert!(log.wait("stdin", answers, LIMIT), "an answer is missing");
                let step = steps.next()?;
                let value = &step[1];
                match step[0].as_str().expect("the kind of a step") {
                    "out" => {
                        let piece = text(value).into_bytes();
                        for line in take_lines(&mut rest, &piece) {
                            let message = js_json_parse(&line).unwrap_or_default();
                            let kind = message.get("kind").and_then(Value::as_str);
                            if !message.is_null() && !matches!(kind, Some("event" | "complete")) {
                                requests += 1;
                                let held = message["payload"]["plan"] == "hold";
                                answers += usize::from(!held);
                            }
                        }
                        return Some(ChildEvent::Stdout(piece));
                    }
                    "err" => return Some(ChildEvent::Stderr(text(value).into_bytes())),
                    "errHex" => {
                        let hex = value.as_str().expect("hex");
                        let byte = |at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex");
                        let bytes = (0..hex.len()).step_by(2).map(byte).collect();
                        return Some(ChildEvent::Stderr(bytes));
                    }
                    "settle" => {
                        let id = value.as_str().expect("an id");
                        holds.latch(id).cancel(CancelReason::User);
                        answers += 1;
                    }
                    "abort" => {
                        cancel.cancel(reason(value.as_str().expect("a reason")));
                    }
                    "end" => {
                        let status = value.as_i64().map(|code| code as i32);
                        let signal = status.is_none().then_some(15);
                        return Some(ChildEvent::Exit { status, signal });
                    }
                    step => panic!("an unknown step: {step}"),
                }
            }
        })
    }

    /// A long text of an answer by its measures, as the probe writes it.
    fn told(text: &str) -> Value {
        match utf16::len(text) {
            ..=200 => text.into(),
            units => json!({
                "units": units, "bytes": text.len(), "sha256": sha256_hex(text.as_bytes()),
            }),
        }
    }

    /// Runs a row on the port: its log, its answer, and the line of the payload.
    fn play(row: &Value) -> (Vec<Value>, Value, Option<Value>) {
        let (log, holds) = (Arc::new(Log::default()), Arc::new(Holds::default()));
        let cancel = CancelToken::new();
        let input = &row["input"];
        if input["cancelled"] == true {
            cancel.cancel(reason("error"));
        }
        let first = &row["steps"][0];
        let child = if first[0] == "fail" {
            Err(text(&first[1]))
        } else {
            Ok(player(row, &log, &holds, &cancel))
        };
        let document = document("return 1;", input["path"].as_str().expect("a path"));
        let mut handle_event = |event: ScriptWorkflowChildEvent| {
            let handed = members(None, event.payload.as_ref(), event.type_.as_deref());
            log.add(json!(["event", handed]));
            plan(event.payload.as_ref(), || panic!("no event is held")).map(|_| ())
        };
        let requests = Arc::clone(&log);
        let handle_request = move |request: ScriptWorkflowChildRequest, token: &CancelToken| {
            let (id, payload) = (request.id.as_ref(), request.payload.as_ref());
            requests.add(json!([
                "request",
                members(id, payload, request.type_.as_deref())
            ]));
            plan(payload, || {
                let id = id.and_then(Value::as_str).expect("a held request's id");
                let released = CancelToken::any(&[holds.latch(id), token.clone()]);
                assert!(released.wait(LIMIT), "a held request was forgotten");
            })
        };
        let answer = run_script_workflow_child(
            &Double::new(&log, child),
            RunScriptWorkflowChildInput {
                args: input.get("args").cloned(),
                budget_total: input["budgetTotal"].as_f64(),
                document: &document,
                handle_event: &mut handle_event,
                handle_request: Arc::new(handle_request),
                working_directory: "/work/project",
            },
            &cancel,
        );
        let mut told_answer = Map::new();
        match answer {
            Ok(ScriptWorkflowChildRunResult { stderr, value }) => {
                let mut result = Map::new();
                result.insert("stderr".to_owned(), told(&stderr));
                result.extend(value.map(|value| ("value".to_owned(), value)));
                told_answer.insert("result".to_owned(), result.into());
            }
            Err(error) => {
                let mut throws = Map::new();
                throws.insert("message".to_owned(), told(error.message()));
                if let ScriptWorkflowChildError::Failed {
                    stack: Some(stack), ..
                } = error
                {
                    throws.insert("cause".to_owned(), stack.into());
                }
                told_answer.insert("throws".to_owned(), throws.into());
            }
        }
        let mut entries = log.entries();
        let payload = entries.iter().position(|entry| entry[0] == "payload");
        let payload = payload.map(|at| entries.remove(at)[1].take());
        (entries, told_answer.into(), payload)
    }

    /// What the original did, in the port's terms.
    fn original(row: &Value) -> (Vec<Value>, Value) {
        let mut log = row["log"].as_array().expect("a log").clone();
        for entry in &mut log {
            if entry[0] == "request" {
                entry[1] = handed_on(&entry[1]);
            }
        }
        let mut answer = row["answer"].clone();
        if let Some(throws) = answer.get_mut("throws").and_then(Value::as_object_mut) {
            throws.remove("name");
        }
        (log, answer)
    }

    /// The differences of the header: what the port does instead, where a row shows one.
    fn instead(case: &str, (mut log, mut answer): (Vec<Value>, Value)) -> (Vec<Value>, Value) {
        let throws = |message: &str| json!({ "throws": { "message": message } });
        match case {
            "cancelled before the start" => log.clear(),
            "not started" => log.truncate(1),
            "cancelled while it runs" => answer = throws("Workflow script run cancelled"),
            "a line that is no JSON" | "a line that is null" => answer = throws(NO_MESSAGE),
            "a completion with a raw U+2028" => {
                log.truncate(1);
                answer = throws("Workflow child exited with code null");
            }
            "a request with a raw U+2029" => {
                let request = json!({
                    "id": "req_1", "payload": { "value": "a\u{2029}b" }, "type": "agent",
                });
                let response =
                    r#"{"kind":"response","id":"req_1","ok":true,"value":"a\u2029b"}"#.to_owned();
                log.truncate(1);
                log.push(json!(["request", request]));
                log.push(json!(["stdin", response + "\n"]));
                answer = throws("Workflow child exited with code null");
            }
            "an answer with U+2028 and U+2029" => {
                let line = log.last_mut().expect("the answer to the second request");
                let raw = line[1].as_str().expect("a line");
                let escaped = raw
                    .replace('\u{2028}', "\\u2028")
                    .replace('\u{2029}', "\\u2029");
                line[1] = escaped.into();
            }
            "no completion, the error stream" => {
                answer = throws("Workflow child exited without completion: 1\nit broke\n");
            }
            "a value, then a code, and the error stream" => {
                answer = throws("Workflow child exited with code 3\nbroken");
            }
            "a letter cut in the error stream" => {
                answer["result"]["stderr"] = "a\u{e9}b".into();
            }
            _ => {}
        }
        (log, answer)
    }

    /// The rows whose expected form is not the original's.
    const DIFFERENT: usize = 11;

    #[test]
    fn a_child_is_answered_as_in_the_original() {
        let rows: Vec<Value> =
            include_str!("../../../../lanes/t23/script_workflow_process_probe.out")
                .lines()
                .map(|line| serde_json::from_str(line).expect("a row is JSON"))
                .collect();
        assert_eq!(rows.len(), 64);
        let mut failures = Vec::new();
        let mut different = 0;
        for row in &rows {
            let case = row["case"].as_str().expect("a case");
            // The port runs an event on the caller's thread: it would wait for the latch for ever.
            if case == "a held event holds no line up" {
                continue;
            }
            let plain = original(row);
            let (mut log, mut answer) = instead(case, plain.clone());
            different += usize::from((&log, &answer) != (&plain.0, &plain.1));
            let (mut played, got, payload) = play(row);
            // A request that is open at the end is answered to a child that is gone, or not.
            if case.contains("request open") {
                played.retain(|entry| entry[0] != "stdin");
            }
            if payload.is_some() {
                // The end of every run that has a child.
                log.extend([json!(["kill"]), json!(["input closed"])]);
                let text = row["start"]["payload"].as_str().expect("a payload");
                // The address keeps its brackets in the port, see the header.
                let text = text.replace("%5B", "[").replace("%5D", "]");
                if payload != Some((base64url_encode(text.as_bytes()) + "\n").into()) {
                    failures.push(format!("{case}: the payload"));
                }
            } else if !log.is_empty() && case != "not started" {
                failures.push(format!("{case}: no payload"));
            }
            if played != log {
                failures.push(format!("{case}: the log"));
            }
            if got != answer.take() {
                failures.push(format!("{case}: the answer"));
            }
        }
        let first = &failures[..failures.len().min(5)];
        assert!(
            failures.is_empty(),
            "{} failures: {first:?}",
            failures.len()
        );
        assert_eq!(different, DIFFERENT);
    }

    // ---- at latches ----

    /// How long a test looks for something that must not come.
    const ABSENCE: Duration = Duration::from_millis(150);

    type Step = Box<dyn FnOnce() -> ChildEvent + Send>;

    fn script(steps: Vec<Step>) -> Result<NextEvent, String> {
        let mut steps = steps.into_iter();
        Ok(Box::new(move || steps.next().map(|step| step())))
    }

    fn out(messages: &[Value]) -> ChildEvent {
        let lines = messages.iter().map(|message| format!("{message}\n"));
        ChildEvent::Stdout(lines.collect::<String>().into_bytes())
    }

    fn request(id: &str) -> Value {
        json!({ "id": id, "kind": "request", "payload": {}, "type": "agent" })
    }

    fn done() -> Value {
        json!({ "kind": "complete", "ok": true, "value": 1 })
    }

    fn exit(status: Option<i32>) -> ChildEvent {
        let signal = status.is_none().then_some(15);
        ChildEvent::Exit { status, signal }
    }

    fn run(
        starter: &dyn ScriptWorkflowChildStarter,
        handle_event: EventHandler<'_>,
        handle_request: RequestHandler,
        cancel: &CancelToken,
    ) -> Result<ScriptWorkflowChildRunResult, ScriptWorkflowChildError> {
        let input = RunScriptWorkflowChildInput {
            args: None,
            budget_total: None,
            document: &document("return 1;", "/work/project/a.js"),
            handle_event,
            handle_request,
            working_directory: "/work/project",
        };
        run_script_workflow_child(starter, input, cancel)
    }

    /// The place of the first entry with this name.
    fn place(entries: &[Value], name: &str) -> usize {
        let place = entries.iter().position(|entry| entry[0] == name);
        place.unwrap_or_else(|| panic!("no entry {name}"))
    }

    /// "req_1" waits for its token and tells when it is cancelled and when it ends; another panics.
    fn open_request(log: &Arc<Log>) -> RequestHandler {
        let log = Arc::clone(log);
        Arc::new(move |request, token| {
            if request.id != Some("req_1".into()) {
                std::panic::panic_any("a request handler");
            }
            let told = Arc::clone(&log);
            let _told = token.on_cancel(move |_| told.add(json!(["request cancelled"])));
            log.add(json!(["request", std::thread::current().name()]));
            let cancelled = token.wait(LIMIT);
            log.add(json!(["request ended", cancelled]));
            Ok(None)
        })
    }

    #[test]
    fn every_way_out_ends_the_child_and_its_threads() {
        let cases = [
            ("a value", "ok"),
            ("a cancel", "Workflow script run cancelled"),
            ("no JSON", NO_MESSAGE),
            ("a failing event", "no event"),
            ("a panic of an event handler", "panic: an event handler"),
            ("a panic of a request handler", "panic: a request handler"),
        ];
        let mut failures = Vec::new();
        for (case, expected) in cases {
            let log = Arc::new(Log::default());
            let cancel = CancelToken::new();
            let (opened, killed, token) = (Arc::clone(&log), Arc::clone(&log), cancel.clone());
            let end: Step = Box::new(move || {
                assert!(opened.wait("request", 1, LIMIT), "the request is missing");
                match case {
                    "a value" => out(&[done()]),
                    "a cancel" => {
                        token.cancel(CancelReason::User);
                        ChildEvent::Stderr(Vec::new())
                    }
                    "no JSON" => ChildEvent::Stdout(b"hello\n".to_vec()),
                    "a panic of a request handler" => out(&[request("req_2")]),
                    _ => out(&[json!({ "kind": "event", "type": case, "payload": {} })]),
                }
            });
            let last: Step = Box::new(move || {
                // Whatever fails ends the child before the child ends by itself.
                let kills = usize::from(case != "a value");
                assert!(killed.wait("kill", kills, LIMIT), "nothing ended the child");
                exit((case == "a value").then_some(0))
            });
            let steps = script(vec![Box::new(|| out(&[request("req_1")])), end, last]);
            let double = Double::new(&log, steps);
            let mut handle_event = |event: ScriptWorkflowChildEvent| {
                if event.type_.as_deref() == Some("a failing event") {
                    return Err("no event".to_owned());
                }
                std::panic::panic_any("an event handler")
            };
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(&double, &mut handle_event, open_request(&log), &cancel)
            }));
            let entries = log.entries();
            let got = match &ran {
                Ok(Ok(_)) => "ok".to_owned(),
                Ok(Err(error)) => error.message().to_owned(),
                Err(panic) => format!("panic: {}", panic.downcast_ref::<&str>().unwrap_or(&"")),
            };
            // A later cancel must find no callback of a run that is over.
            cancel.cancel(CancelReason::User);
            let kills = named(&entries, "kill");
            let checks = [
                ("the answer", got == expected),
                ("the child is not killed", kills > 0),
                (
                    "the kill comes before the token",
                    entries.iter().position(|entry| entry[0] == "kill")
                        > entries
                            .iter()
                            .position(|entry| entry[0] == "request cancelled"),
                ),
                (
                    "a request runs on",
                    entries.contains(&json!(["request ended", true])),
                ),
                (
                    "the name of its thread",
                    entries.contains(&json!(["request", REQUEST_THREAD])),
                ),
                (
                    "the input thread runs on",
                    named(&entries, "input closed") == 1,
                ),
                (
                    "the callback is left",
                    named(&log.entries(), "kill") == kills,
                ),
            ];
            let failed = checks.into_iter().filter(|(_, holds)| !holds);
            failures.extend(failed.map(|(what, _)| format!("{case}: {what}")));
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    #[test]
    fn an_open_request_is_joined_before_the_answer() {
        let log = Arc::new(Log::default());
        let latch = CancelToken::new();
        let opened = Arc::clone(&log);
        let steps: Vec<Step> = vec![
            Box::new(|| out(&[request("req_1"), done()])),
            Box::new(move || {
                assert!(opened.wait("request", 1, LIMIT), "the request is missing");
                exit(Some(0))
            }),
        ];
        let double = Double::new(&log, script(steps));
        let (handler_log, handler_latch) = (Arc::clone(&log), latch.clone());
        let handler: RequestHandler = Arc::new(move |_, token| {
            handler_log.add(json!(["request"]));
            handler_log.add(json!(["reached", token.wait(LIMIT)]));
            handler_latch.wait(LIMIT);
            handler_log.add(json!(["request ended"]));
            Ok(None)
        });
        let caller_log = Arc::clone(&log);
        let caller = zc_rt::registry::spawn("test-script-workflow-caller", move || {
            let answer = run(&double, &mut |_| Ok(()), handler, &CancelToken::new());
            caller_log.add(json!(["returned", answer.is_ok()]));
        });
        assert!(log.wait("reached", 1, LIMIT));
        let early = log.wait("returned", 1, ABSENCE);
        latch.cancel(CancelReason::User);
        assert!(caller.join().is_ok());
        assert!(!early, "the caller has its answer while a request runs");
        let entries = log.entries();
        assert!(entries.contains(&json!(["reached", true])));
        assert!(entries.contains(&json!(["returned", true])));
        assert!(place(&entries, "request ended") < place(&entries, "returned"));
    }

    /// Cancels the caller's token when the child has started and nobody listens yet.
    struct CancelledWhileStarting {
        double: Double,
        cancel: CancelToken,
    }

    impl ScriptWorkflowChildStarter for CancelledWhileStarting {
        fn start(&self, working_directory: &str) -> RtResult<StartedScriptWorkflowChild> {
            let child = self.double.start(working_directory);
            self.cancel.cancel(CancelReason::User);
            child
        }
    }

    #[test]
    fn a_cancel_wins_over_a_completion() {
        for case in ["before", "behind", "while it starts"] {
            let log = Arc::new(Log::default());
            let cancel = CancelToken::new();
            let (stepped, before, behind) = (Arc::clone(&log), cancel.clone(), cancel.clone());
            let steps: Vec<Step> = vec![
                Box::new(move || {
                    if case == "before" {
                        before.cancel(CancelReason::User);
                    }
                    stepped.add(json!(["first step"]));
                    out(&[done()])
                }),
                Box::new(move || {
                    if case == "behind" {
                        behind.cancel(CancelReason::User);
                    }
                    exit(Some(0))
                }),
            ];
            let double = Double::new(&log, script(steps));
            let none: RequestHandler = Arc::new(|_, _| Ok(None));
            let answer = if case == "while it starts" {
                let cancel = cancel.clone();
                let starter = CancelledWhileStarting { double, cancel };
                run(&starter, &mut |_| Ok(()), none, &starter.cancel)
            } else {
                run(&double, &mut |_| Ok(()), none, &cancel)
            };
            let cancelled = matches!(
                answer,
                Err(ScriptWorkflowChildError::Cancelled(CancelReason::User))
            );
            assert!(cancelled, "{case}: the answer");
            let entries = log.entries();
            // One kill by the callback, one at the end of the run.
            assert_eq!(named(&entries, "kill"), 2, "{case}: the kills");
            let first = place(&entries, "kill") < place(&entries, "first step");
            assert_eq!(first, case != "behind", "{case}: when the child is killed");
        }
    }

    #[test]
    fn an_event_is_done_before_a_later_request_starts() {
        let log = Arc::new(Log::default());
        let event = json!({ "kind": "event", "type": "log", "payload": {} });
        let piece = out(&[event, request("req_1"), done()]);
        let steps: Vec<Step> = vec![Box::new(move || piece), Box::new(|| exit(Some(0)))];
        let double = Double::new(&log, script(steps));
        let events = Arc::clone(&log);
        let mut handle_event = move |_| {
            let early = events.wait("request", 1, ABSENCE);
            events.add(json!(["event done", early]));
            Ok(())
        };
        let requests = Arc::clone(&log);
        let handler: RequestHandler = Arc::new(move |_, _| {
            requests.add(json!(["request"]));
            Ok(None)
        });
        let answer = run(&double, &mut handle_event, handler, &CancelToken::new());
        assert!(answer.is_ok());
        let entries = log.entries();
        assert!(entries.contains(&json!(["event done", false])));
        assert!(place(&entries, "event done") < place(&entries, "request"));
    }

    /// A child whose standard input is gone.
    struct WithoutInput(Double);

    struct BrokenPipe(Arc<Log>);

    impl Write for BrokenPipe {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for BrokenPipe {
        fn drop(&mut self) {
            self.0.add(json!(["broken input closed"]));
        }
    }

    impl ScriptWorkflowChildStarter for WithoutInput {
        fn start(&self, working_directory: &str) -> RtResult<StartedScriptWorkflowChild> {
            let mut child = self.0.start(working_directory)?;
            child.input = Box::new(BrokenPipe(Arc::clone(&self.0.log)));
            Ok(child)
        }
    }

    #[test]
    fn a_child_that_takes_no_input_ends_the_input_thread_alone() {
        let log = Arc::new(Log::default());
        let closed = Arc::clone(&log);
        let steps: Vec<Step> = vec![
            Box::new(move || {
                let ended = closed.wait("broken input closed", 1, LIMIT);
                assert!(ended, "the input thread waits for a child that is gone");
                out(&[request("req_1"), done()])
            }),
            Box::new(|| exit(Some(0))),
        ];
        let starter = WithoutInput(Double::new(&log, script(steps)));
        let none: RequestHandler = Arc::new(|_, _| Ok(None));
        let answer = run(&starter, &mut |_| Ok(()), none, &CancelToken::new());
        assert!(answer.is_ok_and(|result| result.value == Some(1.into())));
    }

    #[test]
    fn the_child_is_started_with_what_is_handed_in_and_nothing_else() {
        let env = vec![("NAME".to_owned(), "value".to_owned())];
        let spec = ChildScriptWorkflowStarter::new("engine", env.clone()).spec("/work/project");
        let mut args = ENGINE_SWITCHES.to_vec();
        args.extend(["-e", SCRIPT_WORKFLOW_CHILD_SOURCE]);
        let checks = [
            ("the program", spec.program == "engine"),
            ("the arguments", spec.args == args),
            ("the directory", spec.cwd == Some("/work/project".into())),
            ("the variables", spec.env == env),
            ("an environment of its own", spec.clear_env),
            ("an open input", spec.stdin.is_none()),
            ("a group of its own", spec.new_process_group),
        ];
        let failed = checks.iter().filter(|(_, holds)| !holds);
        let failed: Vec<_> = failed.map(|(what, _)| *what).collect();
        assert!(failed.is_empty(), "{failed:?}");
    }
}
