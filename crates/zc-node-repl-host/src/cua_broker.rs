//! Port of `apps/zcode-cli/packages/node-repl-host/src/cua-broker.ts`: the computer-use broker of the host, a
//! server on a local socket that hands each request, one JSON line each way, to the computer-use library.
//!
//! ONE INPUT MORE than the original: `temporary_directory`, where the original asks `os.tmpdir()`; the port's
//! lives in a crate that this one does not have. The caller (`server`) hands in the real one.
//!
//! TWO DIFFERENCES. A character that the socket cuts in two is joined before it becomes text; the original
//! turns each chunk into text by itself and spoils it (row `a_character_in_two_parts`). A peer that ends its
//! side while the library works gets a result that comes in spite of the fired signal; the original writes
//! nothing any more (read, not probed: no peer of this host ends its side before the answer).
//!
//! Rows: `lanes/t18/node_repl_cua_broker_probe.out`, taken under node 26.15.0; node 24.14.0, which the original
//! pins, is not measured.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_cua::index::{
    ComputerUseClientMode, ComputerUseRuntime, ComputerUseRuntimeContext,
    ComputerUseRuntimeExecuteInput, ComputerUseRuntimeScope,
};
use zc_json::js_parse::js_json_parse;
use zc_libs::fsx::io_error_description;
use zc_libs::ids::{random_hex, uuid_v4};
use zc_libs::timing_safe::timing_safe_equal;
use zc_rt::poll::{Interest, Waker, poll_fds};
use zc_rt::registry::{Handle, Registry};
use zc_rt::{CancelReason, CancelToken};

use crate::browser_bridge::{js_trim, socket_error_code};
use crate::cua_bridge::NodeReplCuaBrokerConnection;

const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const READ_BYTES: usize = 64 * 1024;
/// How long the broker rests after a connection that it could not accept.
const ACCEPT_REST: Duration = Duration::from_millis(100);

/// Why the broker does not listen, or did not close.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeReplCuaBrokerError {
    Failed(String),
    Cancelled(CancelReason),
}

impl fmt::Display for NodeReplCuaBrokerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeReplCuaBrokerError::Failed(message) => f.write_str(message),
            NodeReplCuaBrokerError::Cancelled(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for NodeReplCuaBrokerError {}

pub struct CreateNodeReplCuaBrokerInput {
    pub runtime: Arc<dyn ComputerUseRuntime>,
    pub logger: Option<Arc<dyn Logger>>,
    /// `process.platform`; only `win32` makes a difference.
    pub platform: Option<String>,
    /// `os.tmpdir()`.
    pub temporary_directory: String,
}

pub struct NodeReplCuaBroker {
    pub connection: NodeReplCuaBrokerConnection,
    /// Whether the socket is bound.
    pub ready: Result<(), NodeReplCuaBrokerError>,
    removes_socket: bool,
    server: Option<Arc<Server>>,
    accepting: Mutex<Option<Handle<()>>>,
}

pub fn create_node_repl_cua_broker(input: CreateNodeReplCuaBrokerInput) -> NodeReplCuaBroker {
    let is_windows = input.platform.as_deref() == Some("win32");
    let socket_path = create_socket_path(is_windows, &input.temporary_directory);
    let token = random_hex(32);
    let started = Server::start(&input, &socket_path, &token);
    if let Err(error) = &started
        && let Some(logger) = &input.logger
    {
        logger.error(
            "Node REPL CUA broker failed",
            Some(error),
            Some(&event("node_repl.cua_broker.failed")),
        );
    }
    let (ready, server, accepting) = match started {
        Ok((server, accepting)) => (Ok(()), Some(server), Some(accepting)),
        Err(error) => (Err(error), None, None),
    };
    NodeReplCuaBroker {
        connection: NodeReplCuaBrokerConnection { socket_path, token },
        ready,
        removes_socket: !is_windows,
        server,
        accepting: Mutex::new(accepting),
    }
}

fn create_socket_path(is_windows: bool, temporary_directory: &str) -> String {
    let id = uuid_v4();
    if is_windows {
        format!(r"\\.\pipe\zcode-node-repl-cua-{id}")
    } else {
        format!(
            "{}/znrc-{id}.sock",
            temporary_directory.trim_end_matches('/')
        )
    }
}

impl NodeReplCuaBroker {
    /// Stops accepting, removes the socket and waits until every peer has left, or until `cancel` fires.
    pub fn close(&self, cancel: &CancelToken) -> Result<(), NodeReplCuaBrokerError> {
        if let Some(server) = &self.server {
            self.stop_accepting(server);
            let accepting = lock(&self.accepting).take();
            if let Some(accepting) = accepting {
                // A thread that panicked accepts no longer either.
                let _ = accepting.join();
            }
            server.wait_for_guests(cancel)?;
        }
        if self.removes_socket {
            remove_socket(&self.connection.socket_path)?;
        }
        Ok(())
    }

    fn stop_accepting(&self, server: &Server) {
        // The engine takes the file away as soon as the server closes. What is wrong with a file that stays
        // is said by the removal at the end of `close`.
        let _ = remove_socket(&self.connection.socket_path);
        server.stop.wake();
    }
}

impl Drop for NodeReplCuaBroker {
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            self.stop_accepting(server);
        }
    }
}

/// `rm(path, { force: true })`.
fn remove_socket(path: &str) -> Result<(), NodeReplCuaBrokerError> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            let code = socket_error_code(&error);
            let description = io_error_description(code);
            Err(NodeReplCuaBrokerError::Failed(format!(
                "{code}: {description}, rm '{path}'"
            )))
        }
        _ => Ok(()),
    }
}

/// What the threads of one broker share.
struct Server {
    runtime: Arc<dyn ComputerUseRuntime>,
    logger: Option<Arc<dyn Logger>>,
    token: String,
    stop: Waker,
    /// How many connections are open.
    guests: Mutex<usize>,
    guest_left: Condvar,
}

impl Server {
    fn start(
        input: &CreateNodeReplCuaBrokerInput,
        socket_path: &str,
        token: &str,
    ) -> Result<(Arc<Server>, Handle<()>), NodeReplCuaBrokerError> {
        let failed = |message: String| NodeReplCuaBrokerError::Failed(message);
        let stop = Waker::new().map_err(|error| failed(error.to_string()))?;
        let listener = UnixListener::bind(socket_path)
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
            .map_err(|error| failed(listen_error(&error, socket_path)))?;
        let server = Arc::new(Server {
            runtime: input.runtime.clone(),
            logger: input.logger.clone(),
            token: token.to_string(),
            stop,
            guests: Mutex::new(0),
            guest_left: Condvar::new(),
        });
        let accepting = {
            let server = server.clone();
            Registry::global().try_spawn("node-repl-cua-broker", move || {
                server.accept(&listener);
            })
        };
        let accepting = accepting.map_err(|error| failed(error.to_string()))?;
        Ok((server, accepting))
    }

    fn accept(self: &Arc<Server>, listener: &UnixListener) {
        let sources = [
            (listener.as_raw_fd(), Interest::Read),
            (self.stop.fd(), Interest::Read),
        ];
        let mut is_failing = false;
        while !self.stop.is_woken() {
            let accepted = match poll_fds(&sources, None) {
                Ok(_) if self.stop.is_woken() => return,
                Ok(_) => listener.accept(),
                Err(error) => Err(io::Error::other(error.to_string())),
            };
            match accepted {
                Ok((socket, _)) => {
                    is_failing = false;
                    self.receive(socket);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => {
                    if let Some(logger) = self.logger.as_ref().filter(|_| !is_failing) {
                        logger.error(
                            "Node REPL CUA broker failed",
                            Some(&error),
                            Some(&event("node_repl.cua_broker.failed")),
                        );
                    }
                    is_failing = true;
                    // Woken or not, the loop asks again.
                    let _ = poll_fds(&sources[1..], Some(ACCEPT_REST));
                }
            }
        }
    }

    /// Serves one connection on a thread of its own.
    fn receive(self: &Arc<Server>, socket: UnixStream) {
        let guest = Guest::enter(self);
        let served = Registry::global().try_spawn("node-repl-cua-request", move || {
            if let Err(error) = handle_socket(socket, &guest.0) {
                guest.0.warn_failed(&error);
            }
        });
        if let Err(error) = served {
            self.warn_failed(&error.to_string());
        }
    }

    fn warn_failed(&self, error: &str) {
        if let Some(logger) = &self.logger {
            let mut context = event("node_repl.cua_broker.request.failed");
            context.extra.insert("error".to_string(), json!(error));
            logger.warn("Node REPL CUA broker request failed", Some(&context));
        }
    }

    fn wait_for_guests(
        self: &Arc<Server>,
        cancel: &CancelToken,
    ) -> Result<(), NodeReplCuaBrokerError> {
        let server = self.clone();
        let _wakes = cancel.on_cancel(move |_| {
            let _guests = lock(&server.guests);
            server.guest_left.notify_all();
        });
        let mut guests = lock(&self.guests);
        while *guests > 0 {
            if let Some(reason) = cancel.reason() {
                return Err(NodeReplCuaBrokerError::Cancelled(reason));
            }
            guests = self
                .guest_left
                .wait(guests)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        Ok(())
    }
}

/// One open connection, counted until it is dropped.
struct Guest(Arc<Server>);

impl Guest {
    fn enter(server: &Arc<Server>) -> Guest {
        *lock(&server.guests) += 1;
        Guest(server.clone())
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        *lock(&self.0.guests) -= 1;
        self.0.guest_left.notify_all();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn event(name: &str) -> LogContext {
    LogContext {
        event: Some(name.to_string()),
        ..LogContext::default()
    }
}

/// The engine's text of a refused `listen`. It calls a missing directory EACCES.
fn listen_error(error: &io::Error, path: &str) -> String {
    let code = match error.kind() {
        io::ErrorKind::NotFound => "EACCES",
        _ => socket_error_code(error),
    };
    format!("listen {code}: {} {path}", io_error_description(code))
}

/// Why no request line came.
enum NoLine {
    /// The peer has left, or its socket has failed: nobody reads an answer.
    Gone,
    TooLong,
}

/// The text up to the first line end; what follows it is dropped.
fn read_line(mut socket: &UnixStream) -> Result<String, NoLine> {
    let mut buffer = Vec::new();
    let mut chunk = vec![0; READ_BYTES];
    loop {
        let count = match socket.read(&mut chunk) {
            Ok(0) => return Err(NoLine::Gone),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(NoLine::Gone),
        };
        let before = buffer.len();
        buffer.extend_from_slice(&chunk[..count]);
        if buffer.len() > MAX_REQUEST_BYTES {
            return Err(NoLine::TooLong);
        }
        if let Some(at) = buffer[before..].iter().position(|byte| *byte == b'\n') {
            return Ok(String::from_utf8_lossy(&buffer[..before + at]).into_owned());
        }
    }
}

/// Reads what the peer still sends, which nobody asks for, until it has left. A peer that leaves before the
/// answer stands ends the work of the library.
fn read_until_the_end(mut socket: &UnixStream, signal: &CancelToken, is_completed: &AtomicBool) {
    let mut chunk = vec![0; READ_BYTES];
    loop {
        match socket.read(&mut chunk) {
            Ok(count) if count > 0 => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            _ => break,
        }
    }
    if !is_completed.load(Ordering::SeqCst) {
        let reason = "This operation was aborted".to_string();
        signal.cancel(CancelReason::Other(reason));
    }
}

/// Fails only when no thread can be had.
fn handle_socket(socket: UnixStream, server: &Server) -> Result<(), String> {
    let socket = Arc::new(socket);
    let raw = match read_line(&socket) {
        Ok(raw) => Ok(raw),
        Err(NoLine::Gone) => return Ok(()),
        Err(NoLine::TooLong) => Err("Computer Use broker request exceeded 1 MiB".to_string()),
    };
    let signal = CancelToken::new();
    let is_completed = Arc::new(AtomicBool::new(false));
    let guest = {
        let (socket, signal, is_completed) = (socket.clone(), signal.clone(), is_completed.clone());
        Registry::global()
            .try_spawn("node-repl-cua-guest", move || {
                read_until_the_end(&socket, &signal, &is_completed);
            })
            .map_err(|error| error.to_string())?
    };
    let mut request_id = None;
    let answered = raw.and_then(|raw| answer(&raw, server, &signal, &mut request_id));
    is_completed.store(true, Ordering::SeqCst);
    let response = match answered {
        Ok(result) => Some(json!({ "id": request_id, "ok": true, "result": result })),
        // Whoever has left while the library worked reads no error.
        Err(_) if signal.is_cancelled() => None,
        Err(error) => Some(json!({ "id": request_id, "ok": false, "error": error })),
    };
    if let Some(response) = response {
        let line = format!("{}\n", zc_json::stringify::to_string(&response));
        // It fails only where the peer is gone already, which the reading side tells.
        let _ = (&*socket).write_all(line.as_bytes());
    }
    let _ = socket.shutdown(Shutdown::Write);
    // The connection is open until the peer has left; a reader that panicked reads no longer either.
    let _ = guest.join();
    Ok(())
}

/// The result of the library for the line of a request. The id is kept as soon as it is known.
fn answer(
    raw: &str,
    server: &Server,
    signal: &CancelToken,
    request_id: &mut Option<String>,
) -> Result<Value, String> {
    let payload = js_json_parse(raw)?;
    if payload.is_null() {
        return Err("Cannot read properties of null (reading 'token')".to_string());
    }
    assert_token(&payload["token"], &server.token)?;
    let (Some(id), Some(method)) = (payload["id"].as_str(), payload["method"].as_str()) else {
        return Err("Computer Use broker request is invalid".to_string());
    };
    *request_id = Some(id.to_string());
    let context = parse_context(&payload["context"])?;
    server.runtime.execute(ComputerUseRuntimeExecuteInput {
        // The method of the capability is the name that the library has for its handler; no envelope of an MCP
        // tool is built or called here.
        tool_name: method.to_string(),
        arguments: payload.get("input").cloned(),
        context,
        signal: Some(signal.clone()),
    })
}

fn assert_token(actual: &Value, expected: &str) -> Result<(), String> {
    let is_equal = actual.as_str().is_some_and(|actual| {
        actual.len() == expected.len() && timing_safe_equal(actual.as_bytes(), expected.as_bytes())
    });
    if is_equal {
        Ok(())
    } else {
        Err("Computer Use broker request is not authorized".to_string())
    }
}

fn parse_context(context: &Value) -> Result<ComputerUseRuntimeContext, String> {
    if !context.is_object() && !context.is_array() {
        return Err("Computer Use request context is missing".to_string());
    }
    let text = |name: &str| context[name].as_str();
    let trimmed = |name: &str| {
        text(name)
            .map(|text| js_trim(text).to_string())
            .filter(|text| !text.is_empty())
    };
    let session_id = text("sessionId")
        .filter(|session_id| !js_trim(session_id).is_empty())
        .ok_or("Computer Use request context is missing sessionId")?;
    let workspace_path = trimmed("workspacePath");
    let workspace_identity = trimmed("workspaceIdentity");
    let workspace_key = trimmed("workspaceKey")
        .or_else(|| workspace_identity.clone())
        .or_else(|| workspace_path.clone())
        .ok_or("Computer Use request context is missing workspaceKey")?;
    let mode = |name: &str| match text(name) {
        Some("web-remote-replayable") => Some(ComputerUseClientMode::WebRemoteReplayable),
        Some("desktop-continuous") => Some(ComputerUseClientMode::DesktopContinuous),
        _ => None,
    };
    Ok(ComputerUseRuntimeContext {
        session_id: session_id.to_string(),
        runtime_scope: match text("runtimeScope") {
            Some("subagent") => ComputerUseRuntimeScope::Subagent,
            _ => ComputerUseRuntimeScope::Main,
        },
        workspace_key,
        workspace_path,
        workspace_identity,
        remote_session_id: text("remoteSessionId").map(str::to_string),
        turn_id: text("turnId").map(str::to_string),
        client_mode: mode("clientMode"),
        delivery_kind: mode("deliveryKind"),
        trace: context
            .get("trace")
            .filter(|trace| trace.is_object() || trace.is_array())
            .cloned(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::Map;
    use zc_cua::index::create_computer_use_runtime;
    use zc_rt::mailbox::{Mailbox, Sender, mailbox};

    use crate::browser_bridge::tests::{Directory, bytes_of_hex};

    use super::*;

    fn rows() -> Vec<Value> {
        include_str!("../../../lanes/t18/node_repl_cua_broker_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .collect()
    }

    fn life(name: &str) -> Value {
        let mut rows = rows().into_iter();
        rows.find(|row| row["kind"] == "life" && row["name"] == name)
            .expect("a row")
    }

    /// The library behind the broker of a row, and what it saw.
    struct Script {
        runtime: String,
        saw: Mutex<Vec<Value>>,
        signal: Mutex<Option<CancelToken>>,
        called: Sender<()>,
    }

    impl ComputerUseRuntime for Script {
        fn execute(&self, input: ComputerUseRuntimeExecuteInput) -> Result<Value, String> {
            let signal = input.signal.clone().expect("a signal");
            let mut saw = Map::new();
            saw.insert("toolName".to_string(), json!(input.tool_name));
            if let Some(arguments) = &input.arguments {
                saw.insert("arguments".to_string(), arguments.clone());
            }
            saw.insert("context".to_string(), json!(input.context));
            let text = zc_json::stringify::to_string(&Value::Object(saw));
            lock(&self.saw).push(json!(text));
            *lock(&self.signal) = Some(signal.clone());
            self.called.send(()).expect("the test listens");
            match self.runtime.as_str() {
                "stub" => create_computer_use_runtime(None).execute(input),
                "echo" => Ok(json!({ "done": true })),
                "null" => Ok(Value::Null),
                "throws" => Err("the runtime failed".to_string()),
                "throws_text" => Err("a plain text".to_string()),
                _ => {
                    while !signal.wait(Duration::from_secs(3600)) {}
                    Err("gone".to_string())
                }
            }
        }

        fn close_session(&self, _: &ComputerUseRuntimeContext) -> Result<(), String> {
            Err("not asked for".to_string())
        }

        fn dispose(&self) -> Result<(), String> {
            Err("not asked for".to_string())
        }
    }

    #[derive(Default)]
    struct Log(Mutex<Vec<Value>>);

    impl Log {
        fn tell(
            &self,
            level: &str,
            message: &str,
            error: Option<String>,
            context: Option<&LogContext>,
        ) {
            let mut line = json!({ "level": level, "message": message, "context": context });
            if let Some(error) = error {
                line["error"] = json!(error);
            }
            lock(&self.0).push(line);
        }
    }

    impl Logger for Log {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.tell("debug", message, None, context);
        }

        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.tell("info", message, None, context);
        }

        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.tell("warn", message, None, context);
        }

        fn error(
            &self,
            message: &str,
            error: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            let error = error.map(ToString::to_string);
            self.tell("error", message, error, context);
        }

        fn child(&self, _: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Log::default())
        }
    }

    fn broker_of(
        runtime: Arc<dyn ComputerUseRuntime>,
        log: &Arc<Log>,
        directory: &str,
    ) -> NodeReplCuaBroker {
        create_node_repl_cua_broker(CreateNodeReplCuaBrokerInput {
            runtime,
            logger: Some(log.clone()),
            platform: None,
            temporary_directory: directory.to_string(),
        })
    }

    /// Plays the client of a row; gives all that it read.
    fn play(row: &Value, broker: &NodeReplCuaBroker, called: &Mailbox<()>) -> String {
        let connection = &broker.connection;
        let socket = UnixStream::connect(&connection.socket_path).expect("a connection");
        for step in row["client"].as_array().expect("steps") {
            // The broker may have answered already: a write that fails is no fault of the script.
            if let Some(text) = step["write"].as_str() {
                let text = text.replace("TOKEN", &connection.token);
                let _ = (&socket).write_all(text.as_bytes());
            }
            if let Some(hex) = step["write_hex"].as_str() {
                let _ = (&socket).write_all(&bytes_of_hex(hex));
            }
            if let Some(count) = step["fill"].as_u64() {
                let _ = (&socket).write_all(&vec![b'x'; count as usize]);
            }
            if step["until_called"] == true {
                // The call comes at once; the limit is for a broker that never makes it.
                let limit = Duration::from_secs(10);
                let call = called.recv_timeout(limit, &CancelToken::new());
                if !matches!(call, Ok(Some(()))) {
                    return "THE LIBRARY WAS NOT CALLED".to_string();
                }
            }
            if step["end"] == true {
                socket.shutdown(Shutdown::Write).expect("ended");
            }
            if step["destroy"] == true {
                return String::new();
            }
        }
        let mut answer = Vec::new();
        (&socket).read_to_end(&mut answer).expect("an answer");
        let answer = String::from_utf8(answer).expect("a text");
        answer.replace(&connection.token, "TOKEN")
    }

    /// Every request of the original: what the library was handed, whether its signal fired, the whole answer,
    /// the log. One row differs as the header of this file says. `ends_after_the_line` is not asked for the
    /// signal: whether the end of the peer or the result is seen first is a matter of two threads here.
    #[test]
    fn every_computer_use_request_is_answered_as_in_the_original() {
        let scratch = Directory::new("cua-broker");
        let mut differences = Vec::new();
        for row in rows().iter().filter(|row| row["kind"] != "life") {
            let name = row["name"].as_str().expect("a name");
            let (sender, called) = mailbox();
            let script = Arc::new(Script {
                runtime: row["runtime"].as_str().expect("a runtime").to_string(),
                saw: Mutex::default(),
                signal: Mutex::default(),
                called: sender,
            });
            let log = Arc::new(Log::default());
            let broker = broker_of(script.clone(), &log, &scratch.path);
            let answer = play(row, &broker, &called);
            broker.close(&CancelToken::new()).expect("closed");
            let signal = lock(&script.signal).clone();
            let mut aborted = json!(signal.is_some_and(|signal| signal.is_cancelled()));
            if name == "ends_after_the_line" {
                aborted = row["aborted"].clone();
            }
            let saw = lock(&script.saw).clone();
            let port = [json!(saw), aborted, json!(answer), json!(*lock(&log.0))];
            let mut original =
                ["saw", "aborted", "answer", "log"].map(|member| row[member].clone());
            if name == "a_character_in_two_parts" {
                let text = original[2].as_str().expect("an answer");
                assert!(text.contains("\u{fffd}\u{fffd}"), "{text}");
                original[2] = json!(text.replace("\u{fffd}\u{fffd}", "\u{e9}"));
            }
            if port != original {
                differences.push(format!("{name}: {port:?} for {original:?}"));
            }
        }
        assert!(
            differences.is_empty(),
            "{} rows differ, the first: {}",
            differences.len(),
            differences[0]
        );
    }

    fn masked(text: &str, broker: &NodeReplCuaBroker, scratch: &Directory) -> String {
        let name = broker.connection.socket_path.rsplit('/').next();
        let name = name.expect("a name");
        // Only the random part is masked: the rest of the name is compared with the row.
        let id = &name["znrc-".len()..name.len() - ".sock".len()];
        assert_eq!((id.len(), id.split('-').count()), (36, 5));
        text.replace(id, "RANDOM-ID")
            .replace(&scratch.path, "SCRATCH")
            .replace(&"x".repeat(200), "LONG")
    }

    fn connects(path: &str) -> &'static str {
        match UnixStream::connect(path) {
            Ok(_) => "connected",
            Err(error) => socket_error_code(&error),
        }
    }

    #[test]
    fn the_computer_use_broker_starts_and_closes_as_in_the_original() {
        let scratch = Directory::new("cua-life");
        let row = life("starts_and_closes");
        let log = Arc::new(Log::default());
        let broker = broker_of(create_computer_use_runtime(None), &log, &scratch.path);
        let path = &broker.connection.socket_path;
        let state = || json!({ "file": Path::new(path).exists(), "connects": connects(path) });
        assert_eq!(row["path"], masked(path, &broker, &scratch));
        assert_eq!(broker.connection.token.len(), 64);
        assert_eq!(broker.ready, Ok(()));
        assert_eq!(state(), row["open"]);
        assert_eq!(broker.close(&CancelToken::new()), Ok(()));
        assert_eq!(state(), row["shut"]);
        assert_eq!(broker.close(&CancelToken::new()), Ok(()));
        assert_eq!(json!(*lock(&log.0)), row["log"]);

        let long = "x".repeat(200);
        for (name, below) in [
            ("no_directory", "missing"),
            ("a_path_that_is_too_long", &long),
        ] {
            let row = life(name);
            let log = Arc::new(Log::default());
            let directory = format!("{}/{below}", scratch.path);
            let broker = broker_of(create_computer_use_runtime(None), &log, &directory);
            let error = broker.ready.clone().expect_err("no socket").to_string();
            let error = masked(&error, &broker, &scratch);
            assert_eq!(row["ready"]["throws"]["message"], error);
            let mut told = json!(*lock(&log.0));
            told[0]["error"] = json!(error);
            assert_eq!(told, row["log"]);
            assert_eq!(broker.close(&CancelToken::new()), Ok(()));
        }

        let on_windows = create_socket_path(true, &scratch.path);
        let (name, id) = on_windows.split_at(on_windows.len() - 36);
        assert_eq!(id.split('-').count(), 5);
        assert_eq!(life("on_windows")["path"], format!("{name}RANDOM-ID"));
    }

    /// The row says that the file is gone and the broker is not closed while a guest stays. A token that
    /// fires ends the wait; a guest that leaves ends it too.
    #[test]
    fn closing_waits_for_a_guest_or_for_its_token() {
        let scratch = Directory::new("cua-guest");
        let row = life("waits_for_a_guest");
        let log = Arc::new(Log::default());
        let broker = broker_of(create_computer_use_runtime(None), &log, &scratch.path);
        let path = &broker.connection.socket_path;
        let guest = UnixStream::connect(path).expect("a connection");
        let server = broker.server.as_ref().expect("a server");
        while *lock(&server.guests) == 0 {
            std::thread::yield_now();
        }
        let cancel = CancelToken::new();
        let reason = CancelReason::Other("enough".to_string());
        cancel.cancel(reason.clone());
        let closed = broker.close(&cancel);
        assert_eq!(closed, Err(NodeReplCuaBrokerError::Cancelled(reason)));
        let state = json!({ "closed": closed.is_ok(), "file": Path::new(path).exists() });
        assert_eq!(state, row["while_it_stays"]);
        drop(guest);
        let closed = broker.close(&CancelToken::new());
        assert_eq!(json!({ "closed": closed.is_ok() }), row["when_it_has_left"]);
    }
}
