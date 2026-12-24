//! Port of `apps/zcode-cli/packages/bootstrap/src/app/node-repl-browser-broker.ts` (240 lines): the
//! server on a local socket through which the child process of the `node_repl` server reaches the
//! browser. It answers one request line per connection, and it is the only place that checks a
//! browser command of the model: the child sends unchecked and throws the text of the refusal.
//!
//! Threads instead of an event loop:
//! - `node-repl-browser-broker` accepts, until the broker is closed or dropped;
//! - `node-repl-browser-request`, one per connection, reads the line, asks the port and answers;
//! - `node-repl-browser-guest`, one per connection once the line is read, reads what the client
//!   still sends until it ends, and cancels the request when that happens before the answer.
//!
//! Differences from the TypeScript:
//! - The socket is bound when the function returns, so `ready` is a result and no promise.
//! - `close` takes a cancel token, because it waits until the last client has left, as the
//!   original's does. A broker that is dropped stops accepting; the original's lives on, but does
//!   not keep the process alive (`unref`).
//! - An error of accepting is logged once per series and tried again after 100 ms (read, not
//!   probed).
//! - The error texts of a socket follow the engine's as recorded under node v26.15.0 (24.14.0, which
//!   the original's package names, is not measured): a missing directory is EACCES there.
//!
//! [`timing_safe_equal`] of zc-libs is node's `timingSafeEqual`.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_adapters::exec::execution_utils::{node_error_code, node_tmpdir};
use zc_adapters::skills::roots::join;
use zc_contracts::interfaces::browser_control_port::{
    BrowserControlExecuteInput, BrowserControlListInput, BrowserControlPort,
};
use zc_contracts::interfaces::mcp_port::McpServerConfig;
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_json::js_parse::js_json_parse;
use zc_libs::fsx::io_error_description;
use zc_libs::ids::{random_hex, uuid_v4};
use zc_libs::timing_safe::timing_safe_equal;
use zc_rt::poll::{Interest, Waker, poll_fds};
use zc_rt::registry::{Handle, Registry};
use zc_rt::{CancelReason, CancelToken};
use zc_shared::browser_use::node_repl_broker::{
    NODE_REPL_BROWSER_BROKER_SOCKET_ENV, NODE_REPL_BROWSER_BROKER_TOKEN_ENV,
    node_repl_browser_broker_request_schema,
};

const NODE_REPL_MCP_SERVER_NAME: &str = "node_repl";
const MAX_REQUEST_BYTES: usize = 1024 * 1024;
/// What one read of a socket takes at most, as in node.
const READ_BYTES: usize = 64 * 1024;
/// How long accepting rests after an error.
const ACCEPT_REST: Duration = Duration::from_millis(100);

/// Why the broker did not start or did not close.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeReplBrowserBrokerError {
    /// The wait for the last client was cancelled.
    Cancelled(CancelReason),
    /// The message of the original's error.
    Failed(String),
}

impl fmt::Display for NodeReplBrowserBrokerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeReplBrowserBrokerError::Cancelled(reason) => reason.fmt(f),
            NodeReplBrowserBrokerError::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for NodeReplBrowserBrokerError {}

/// A running broker.
pub struct NodeReplBrowserBroker {
    /// The path of the socket.
    pub socket_path: String,
    /// The secret a request has to carry: only the child process the host started knows it.
    pub token: String,
    /// Whether the socket is bound.
    pub ready: Result<(), NodeReplBrowserBrokerError>,
    removes_socket: bool,
    server: Option<Arc<Server>>,
    accepting: Mutex<Option<Handle<()>>>,
}

/// The input of [`create_node_repl_browser_broker`].
pub struct CreateNodeReplBrowserBrokerInput {
    pub browser_control_port: Arc<dyn BrowserControlPort>,
    pub logger: Arc<dyn Logger>,
    /// `process.platform` by default.
    pub platform: Option<String>,
}

/// Starts a broker whose socket lies in the system's temporary directory.
pub fn create_node_repl_browser_broker(
    input: CreateNodeReplBrowserBrokerInput,
) -> NodeReplBrowserBroker {
    create_node_repl_browser_broker_in(input, &system_temporary_directory())
}

/// `os.tmpdir()` of this process (read, not probed: no test asks the system).
fn system_temporary_directory() -> String {
    node_tmpdir(&zc_shared::port_env::process_env())
}

/// [`create_node_repl_browser_broker`] with the temporary directory handed in.
pub fn create_node_repl_browser_broker_in(
    input: CreateNodeReplBrowserBrokerInput,
    temporary_directory: &str,
) -> NodeReplBrowserBroker {
    let socket_path = create_socket_path(is_windows(&input), temporary_directory);
    create_node_repl_browser_broker_at(input, socket_path)
}

fn is_windows(input: &CreateNodeReplBrowserBrokerInput) -> bool {
    input.platform.as_deref() == Some("win32")
}

/// [`create_node_repl_browser_broker`] with the path of the socket handed in.
pub(super) fn create_node_repl_browser_broker_at(
    input: CreateNodeReplBrowserBrokerInput,
    socket_path: String,
) -> NodeReplBrowserBroker {
    let token = random_hex(32);
    let started = Server::start(&input, &socket_path, &token);
    if let Err(error) = &started {
        input.logger.error(
            "Node REPL browser broker failed",
            Some(error),
            Some(&event("node_repl.browser_broker.failed")),
        );
    }
    let (ready, server, accepting) = match started {
        Ok((server, accepting)) => (Ok(()), Some(server), Some(accepting)),
        Err(error) => (Err(error), None, None),
    };
    NodeReplBrowserBroker {
        socket_path,
        token,
        ready,
        removes_socket: !is_windows(&input),
        server,
        accepting: Mutex::new(accepting),
    }
}

impl NodeReplBrowserBroker {
    /// Stops accepting, removes the socket and waits until every client has left.
    pub fn close(&self, cancel: &CancelToken) -> Result<(), NodeReplBrowserBrokerError> {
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
            remove_socket(&self.socket_path)?;
        }
        Ok(())
    }

    fn stop_accepting(&self, server: &Server) {
        // The engine takes the file away as soon as the server closes. What is wrong with a file
        // that stays is said by the removal at the end of `close`.
        let _ = remove_socket(&self.socket_path);
        server.stop.wake();
    }
}

impl Drop for NodeReplBrowserBroker {
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            self.stop_accepting(server);
        }
    }
}

/// `rm(path, { force: true })`.
fn remove_socket(path: &str) -> Result<(), NodeReplBrowserBrokerError> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            let code = node_error_code(&error);
            let description = io_error_description(&code);
            let message = format!("{code}: {description}, rm '{path}'");
            Err(NodeReplBrowserBrokerError::Failed(message))
        }
        _ => Ok(()),
    }
}

/// Tells the `node_repl` server of `servers` where the broker listens; every other server stays as
/// it is.
pub fn inject_node_repl_browser_broker(
    mut servers: JsRecord<McpServerConfig>,
    broker: Option<&NodeReplBrowserBroker>,
) -> JsRecord<McpServerConfig> {
    let Some(broker) = broker else {
        return servers;
    };
    if let Some(McpServerConfig::Stdio(node_repl)) = servers.get_mut(NODE_REPL_MCP_SERVER_NAME) {
        let env = node_repl.env.get_or_insert_default();
        env.insert(
            NODE_REPL_BROWSER_BROKER_SOCKET_ENV.to_string(),
            json!(broker.socket_path),
        );
        env.insert(
            NODE_REPL_BROWSER_BROKER_TOKEN_ENV.to_string(),
            json!(broker.token),
        );
    }
    servers
}

fn create_socket_path(is_windows: bool, temporary_directory: &str) -> String {
    let id = uuid_v4();
    if is_windows {
        format!(r"\\.\pipe\zcode-node-repl-{id}")
    } else {
        join(temporary_directory, &format!("znr-{id}.sock"))
    }
}

/// What the threads of one broker share.
struct Server {
    port: Arc<dyn BrowserControlPort>,
    logger: Arc<dyn Logger>,
    token: String,
    stop: Waker,
    /// How many connections are open.
    guests: Mutex<usize>,
    guest_left: Condvar,
}

impl Server {
    fn start(
        input: &CreateNodeReplBrowserBrokerInput,
        socket_path: &str,
        token: &str,
    ) -> Result<(Arc<Server>, Handle<()>), NodeReplBrowserBrokerError> {
        let failed = |message: String| NodeReplBrowserBrokerError::Failed(message);
        let stop = Waker::new().map_err(|error| failed(error.to_string()))?;
        let listener = UnixListener::bind(socket_path)
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
            .map_err(|error| failed(listen_error(&error, socket_path)))?;
        let server = Arc::new(Server {
            port: input.browser_control_port.clone(),
            logger: input.logger.clone(),
            token: token.to_string(),
            stop,
            guests: Mutex::new(0),
            guest_left: Condvar::new(),
        });
        let accepting = {
            let server = server.clone();
            Registry::global().try_spawn("node-repl-browser-broker", move || {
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
                    if !is_failing {
                        let context = event("node_repl.browser_broker.failed");
                        self.logger.error(
                            "Node REPL browser broker failed",
                            Some(&error),
                            Some(&context),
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
        let served = Registry::global().try_spawn("node-repl-browser-request", move || {
            if let Err(error) = handle_socket(socket, &guest.0) {
                guest.0.warn_failed(&error);
            }
        });
        if let Err(error) = served {
            self.warn_failed(&error.to_string());
        }
    }

    fn warn_failed(&self, error: &str) {
        self.logger.warn(
            "Node REPL browser broker request failed",
            Some(&event_with_error(
                "node_repl.browser_broker.request.failed",
                error,
            )),
        );
    }

    fn wait_for_guests(
        self: &Arc<Server>,
        cancel: &CancelToken,
    ) -> Result<(), NodeReplBrowserBrokerError> {
        let server = self.clone();
        let _wakes = cancel.on_cancel(move |_| {
            let _guests = lock(&server.guests);
            server.guest_left.notify_all();
        });
        let mut guests = lock(&self.guests);
        while *guests > 0 {
            if let Some(reason) = cancel.reason() {
                return Err(NodeReplBrowserBrokerError::Cancelled(reason));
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

fn event_with_error(name: &str, error: &str) -> LogContext {
    let mut context = event(name);
    context.extra.insert("error".to_string(), json!(error));
    context
}

/// The engine's text of a refused `listen`. It calls a missing directory EACCES.
fn listen_error(error: &io::Error, path: &str) -> String {
    let code = match error.kind() {
        io::ErrorKind::NotFound => "EACCES".to_string(),
        // The path does not fit into the address of a socket.
        io::ErrorKind::InvalidInput => "EINVAL".to_string(),
        io::ErrorKind::AddrInUse => "EADDRINUSE".to_string(),
        _ => node_error_code(error),
    };
    format!("listen {code}: {} {path}", io_error_description(&code))
}

/// A connection whose request line was read. A client may cancel its call and leave while the
/// answer (the text of a screenshot) is on its way: that ends this one request and nothing else.
struct Connection {
    socket: UnixStream,
    logger: Arc<dyn Logger>,
    cancel: CancelToken,
    /// The answer stands; leaving cancels nothing any more.
    is_completed: AtomicBool,
    /// The client has ended or the socket has failed: nothing can be written.
    is_over: AtomicBool,
    is_drop_logged: AtomicBool,
}

impl Connection {
    fn new(socket: UnixStream, logger: Arc<dyn Logger>) -> Connection {
        Connection {
            socket,
            logger,
            cancel: CancelToken::new(),
            is_completed: AtomicBool::new(false),
            is_over: AtomicBool::new(false),
            is_drop_logged: AtomicBool::new(false),
        }
    }

    fn end(&self) {
        self.is_over.store(true, Ordering::SeqCst);
        if !self.is_completed.load(Ordering::SeqCst) {
            let reason = CancelReason::Other("This operation was aborted".to_string());
            self.cancel.cancel(reason);
        }
    }

    /// The socket's `error` event, which comes once.
    fn fail(&self, call: &str, error: &io::Error) {
        self.end();
        if self.is_drop_logged.swap(true, Ordering::SeqCst) {
            return;
        }
        let code = match error.kind() {
            io::ErrorKind::ConnectionReset => "ECONNRESET".to_string(),
            _ => node_error_code(error),
        };
        self.logger.debug(
            "Node REPL browser broker connection dropped",
            Some(&event_with_error(
                "node_repl.browser_broker.connection.dropped",
                &format!("{call} {code}"),
            )),
        );
    }

    /// Reads what the client still sends, which nobody asks for, until it has left.
    fn read_until_the_end(&self) {
        let mut chunk = vec![0; READ_BYTES];
        loop {
            match (&self.socket).read(&mut chunk) {
                Ok(0) => return self.end(),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return self.fail("read", &error),
            }
        }
    }

    fn respond(&self, response: &Value) {
        // Whoever has left reads no answer; writing one would only bring an EPIPE.
        if self.is_over.load(Ordering::SeqCst) {
            return;
        }
        let line = format!("{}\n", zc_json::stringify::to_string(response));
        let ended = match (&self.socket).write_all(line.as_bytes()) {
            Ok(()) => self.socket.shutdown(Shutdown::Write),
            Err(error) => {
                self.fail("write", &error);
                self.socket.shutdown(Shutdown::Both)
            }
        };
        // It fails only where the other side is gone already, which the reading side tells.
        let _ = ended;
    }
}

/// Why no request line came.
enum NoLine {
    Ended,
    Failed(io::Error),
    TooLong,
}

/// The text up to the first line end; what follows it is dropped. As in the original every read is
/// decoded by itself, so a character that two reads share is lost.
fn read_line(mut socket: impl Read) -> Result<String, NoLine> {
    let mut buffer = String::new();
    let mut chunk = vec![0; READ_BYTES];
    loop {
        let count = match socket.read(&mut chunk) {
            Ok(0) => return Err(NoLine::Ended),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(NoLine::Failed(error)),
        };
        let before = buffer.len();
        buffer.push_str(&String::from_utf8_lossy(&chunk[..count]));
        if buffer.len() > MAX_REQUEST_BYTES {
            return Err(NoLine::TooLong);
        }
        if let Some(at) = buffer[before..].find('\n') {
            buffer.truncate(before + at);
            return Ok(buffer);
        }
    }
}

fn handle_socket(socket: UnixStream, server: &Server) -> Result<(), String> {
    let connection = Arc::new(Connection::new(socket, server.logger.clone()));
    let raw = match read_line(&connection.socket) {
        Ok(raw) => Ok(raw),
        Err(NoLine::Ended) => return Ok(()),
        Err(NoLine::Failed(error)) => {
            connection.fail("read", &error);
            return Ok(());
        }
        Err(NoLine::TooLong) => Err("Node REPL browser broker request exceeded 1 MiB".to_string()),
    };
    let guest = {
        let connection = connection.clone();
        Registry::global().try_spawn("node-repl-browser-guest", move || {
            connection.read_until_the_end();
        })
    };
    let guest = guest.map_err(|error| error.to_string())?;

    let mut request_id = uuid_v4();
    let answered = raw.and_then(|raw| answer(&raw, server, &connection.cancel, &mut request_id));
    connection.is_completed.store(true, Ordering::SeqCst);
    connection.respond(
        &answered.unwrap_or_else(|error| json!({"id": request_id, "ok": false, "error": error})),
    );
    guest.join().map_err(|_| "the reader panicked".to_string())
}

/// The answer to a request line, or the text of its refusal.
fn answer(
    raw: &str,
    server: &Server,
    cancel: &CancelToken,
    request_id: &mut String,
) -> Result<Value, String> {
    let payload = js_json_parse(raw)?;
    // The id is taken before the check, so that a refusal reaches the call it belongs to; the
    // client would otherwise hide it behind an error about a foreign id.
    if let Some(id) = request_id_from_payload(&payload) {
        *request_id = id.to_string();
    }
    let request = node_repl_browser_broker_request_schema()
        .parse(&payload)
        .map_err(|error| error.to_string())?;
    let text = |name: &str| request[name].as_str().unwrap_or_default();
    *request_id = text("id").to_string();
    authorize_request(text("token"), &server.token)?;
    execute_request(&request, server.port.as_ref(), cancel)
}

fn request_id_from_payload(payload: &Value) -> Option<&str> {
    payload
        .as_object()?
        .get("id")?
        .as_str()
        .filter(|id| is_request_id(id))
}

/// The original's `UUID_PATTERN`: versions 1 to 8, the variant 8 to b, in either case.
fn is_request_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            14 => (b'1'..=b'8').contains(&byte),
            19 => matches!(byte, b'8' | b'9' | b'a' | b'b' | b'A' | b'B'),
            _ => byte.is_ascii_hexdigit(),
        })
}

/// The token proves that the request comes from the process the host started. The session is
/// judged by the port: a child session it was not told of is refused there.
fn authorize_request(actual: &str, expected: &str) -> Result<(), String> {
    if actual.len() != expected.len() || !timing_safe_equal(actual.as_bytes(), expected.as_bytes())
    {
        return Err("Node REPL browser broker request is not authorized".to_string());
    }
    Ok(())
}

/// Runs a checked request on the port. `request` is what the schema gave: its members have their
/// types, and the port's own types are read from them.
fn execute_request(
    request: &Value,
    port: &dyn BrowserControlPort,
    cancel: &CancelToken,
) -> Result<Value, String> {
    let mut input = Map::new();
    for (name, to) in [
        ("browserId", "browserId"),
        ("browserGeneration", "browserGeneration"),
        ("sessionId", "sessionId"),
        ("turnId", "turnId"),
        ("command", "command"),
        ("trace", "traceContext"),
    ] {
        if let Some(value) = request.get(name) {
            input.insert(to.to_string(), value.clone());
        }
    }
    let input = Value::Object(input);
    let (name, result) = if request["op"] == "list" {
        let input: BrowserControlListInput =
            zc_schema::typed::from_value(input).map_err(|error| error.to_string())?;
        let browsers = port.list(&input, cancel).map_err(|error| error.message())?;
        ("browsers", serde_json::to_value(browsers))
    } else {
        let input: BrowserControlExecuteInput =
            zc_schema::typed::from_value(input).map_err(|error| error.to_string())?;
        let result = port.execute(&input, cancel);
        let result = result.map_err(|error| error.message())?;
        ("result", serde_json::to_value(result))
    };
    let result = result.map_err(|error| error.to_string())?;
    let mut response = Map::new();
    response.insert("id".to_string(), request["id"].clone());
    response.insert("ok".to_string(), json!(true));
    response.insert(name.to_string(), result);
    Ok(Value::Object(response))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs::File;
    use std::path::Path;
    use std::thread;

    use serde::de::DeserializeOwned;
    use zc_contracts::interfaces::browser_control_port::{
        BrowserBackendDescriptor, BrowserCommandResult,
    };
    use zc_contracts::interfaces::session_port::PortError;

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::scratch;

    /// The rows of one kind of lanes/t23/node_repl_broker_probe.out: the original under node
    /// v26.15.0 (24.14.0 is not measured) with zod 4.6.5 and a scripted port.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = include_str!("../../../../lanes/t23/node_repl_broker_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a JSON row"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    /// What differs between a row and the port: the case, the member and the text around the
    /// first difference.
    #[derive(Default)]
    struct Differences(Vec<String>);

    impl Differences {
        fn compare(&mut self, case: &str, member: &str, original: &Value, port: &Value) {
            if original == port {
                return;
            }
            let [original, port] = [original, port].map(|value| match value {
                Value::String(text) => text.clone(),
                value => value.to_string(),
            });
            let same = original.bytes().zip(port.bytes());
            let at = same.take_while(|(left, right)| left == right).count();
            let around = |text: &str| {
                let bytes = text.as_bytes();
                let part = &bytes[at.saturating_sub(30).min(bytes.len())..];
                String::from_utf8_lossy(&part[..part.len().min(90)]).into_owned()
            };
            let (original, port) = (around(&original), around(&port));
            self.0.push(format!(
                "{case}, {member}:\n  original {original:?}\n  port     {port:?}"
            ));
        }

        fn assert_none(self) {
            let first = &self.0[..self.0.len().min(5)];
            assert!(first.is_empty(), "{}:\n{}", self.0.len(), first.join("\n"));
        }
    }

    /// The port and the logger of the probe.
    #[derive(Default)]
    struct Script {
        answer: Mutex<Value>,
        calls: Mutex<Vec<Value>>,
        logs: Mutex<Vec<Value>>,
    }

    impl Script {
        fn answer<T: DeserializeOwned>(
            &self,
            op: &str,
            input: Value,
            cancel: &CancelToken,
        ) -> Result<T, PortError> {
            let script = lock(&self.answer).clone();
            let mut call = json!({"op": op, "input": input, "signal": true});
            let mut value = &script["value"];
            if let Some(late) = script.get("untilAbort") {
                call["aborted"] = json!(cancel.wait(Duration::from_secs(60)));
                value = late;
            }
            lock(&self.calls).push(call);
            match script["throws"].as_str() {
                Some(message) => Err(PortError::failed(message)),
                None => Ok(serde_json::from_value(value.clone()).expect("the scripted answer")),
            }
        }

        fn log(&self, level: &str, message: &str, error: Option<String>, context: Value) {
            let mut log = json!({"level": level, "message": message, "fields": context});
            if let Some(error) = error {
                log["error"] = json!(error);
            }
            lock(&self.logs).push(log);
        }
    }

    impl BrowserControlPort for Script {
        fn list(
            &self,
            input: &BrowserControlListInput,
            cancel: &CancelToken,
        ) -> Result<Vec<BrowserBackendDescriptor>, PortError> {
            self.answer("list", json!(input), cancel)
        }
        fn execute(
            &self,
            input: &BrowserControlExecuteInput,
            cancel: &CancelToken,
        ) -> Result<BrowserCommandResult, PortError> {
            self.answer("execute", json!(input), cancel)
        }
    }

    struct ScriptLogger(Arc<Script>);

    impl Logger for ScriptLogger {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.0.log("debug", message, None, json!(context));
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.0.log("info", message, None, json!(context));
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.0.log("warn", message, None, json!(context));
        }
        fn error(
            &self,
            message: &str,
            error: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            let error = error.map(ToString::to_string);
            self.0.log("error", message, error, json!(context));
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(ScriptLogger(self.0.clone()))
        }
    }

    /// A scratch directory under a name that is short enough for the address of a socket.
    struct Directory {
        path: String,
        _open: File,
    }

    impl Directory {
        fn new(name: &str) -> Directory {
            let open = File::open(scratch(name)).expect("the directory");
            let path = format!("/proc/self/fd/{}", open.as_raw_fd());
            Directory { path, _open: open }
        }

        fn broker(&self, script: &Arc<Script>, below: &str) -> NodeReplBrowserBroker {
            let input = CreateNodeReplBrowserBrokerInput {
                browser_control_port: script.clone(),
                logger: Arc::new(ScriptLogger(script.clone())),
                platform: None,
            };
            create_node_repl_browser_broker_in(input, &format!("{}{below}", self.path))
        }

        /// A text of the port with the placeholders of the record.
        fn masked(&self, text: &str, broker: &NodeReplBrowserBroker) -> String {
            let name = broker.socket_path.rsplit('/').next().expect("a name");
            assert!(name.starts_with("znr-") && name.ends_with(".sock") && name.len() == 45);
            assert!(is_request_id(&name[4..40]), "{name}");
            text.replace(name, "znr-RANDOM-ID.sock")
                .replace(&self.path, "SCRATCH")
        }
    }

    /// The bytes of a row's writes.
    fn writes(row: &Value, token: &str) -> Vec<Vec<u8>> {
        let mut parts = Vec::new();
        let mut fill = 0;
        for write in row["writes"].as_array().expect("the writes") {
            if let Some(size) = write["fillTo"].as_u64() {
                fill = usize::try_from(size).expect("a size");
                continue;
            }
            let bytes = match write.as_str() {
                Some(text) => text.replace("TOKEN", token).into_bytes(),
                None => serde_json::from_value(write["bytes"].clone()).expect("the bytes"),
            };
            let mut filled = vec![b' '; fill.saturating_sub(bytes.len())];
            filled.extend(bytes);
            parts.push(filled);
            fill = 0;
        }
        parts
    }

    /// An answer with the placeholder for an id that the client did not send.
    fn masked_answer(row: &Value, answer: &str) -> String {
        let Some(id) = answer.get(7..43) else {
            return answer.to_string();
        };
        let writes = row["writes"].as_array().expect("the writes");
        let is_sent = |write: &Value| write.as_str().is_some_and(|text| text.contains(id));
        if writes.iter().any(is_sent) {
            return answer.to_string();
        }
        assert!(is_request_id(id), "{id}");
        // The probe masked the two ids in the pattern that the schema's message quotes as well.
        answer
            .replacen(id, "RANDOM-ID", 1)
            .replace("00000000-0000-0000-0000-000000000000", "RANDOM-ID")
            .replace("ffffffff-ffff-ffff-ffff-ffffffffffff", "RANDOM-ID")
    }

    /// One answer per read.
    struct Parts(VecDeque<Vec<u8>>);

    impl Read for Parts {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let part = self.0.pop_front().unwrap_or_default();
            into[..part.len()].copy_from_slice(&part);
            Ok(part.len())
        }
    }

    /// Waits until the broker has accepted the client that just connected.
    fn someone_entered(broker: &NodeReplBrowserBroker) {
        let server = broker.server.as_ref().expect("a server");
        while *lock(&server.guests) == 0 {
            thread::yield_now();
        }
    }

    fn everyone_left(broker: &NodeReplBrowserBroker) {
        let server = broker.server.as_ref().expect("a server");
        server
            .wait_for_guests(&CancelToken::new())
            .expect("nobody cancels");
    }

    #[test]
    fn every_request_is_answered_as_in_the_original() {
        let directory = Directory::new("node-repl-broker-exchange");
        let script = Arc::new(Script::default());
        let broker = directory.broker(&script, "");
        assert_eq!(broker.ready, Ok(()));
        let mut differences = Differences::default();
        for row in rows("exchange", 104) {
            let name = row["name"].as_str().expect("a name");
            *lock(&script.answer) = row["port"].clone();
            lock(&script.calls).clear();
            lock(&script.logs).clear();
            let parts = writes(&row, &broker.token);
            let mut answered = String::new();
            if name == "a character cut between two writes" {
                // Whether two writes are two reads is the system's choice, so the reads are given.
                let raw = read_line(Parts(parts.into())).ok().expect("a line");
                let server = broker.server.as_ref().expect("a server");
                let mut id = String::new();
                let response = answer(&raw, server, &CancelToken::new(), &mut id);
                answered = format!(
                    "{}\n",
                    zc_json::stringify::to_string(&response.expect("ok"))
                );
            } else {
                let mut client = UnixStream::connect(&broker.socket_path).expect("a connection");
                client.write_all(&parts.concat()).expect("written");
                match row["then"].as_str() {
                    Some("destroy") => someone_entered(&broker),
                    then => {
                        if then == Some("half-close") {
                            client.shutdown(Shutdown::Write).expect("ended");
                        }
                        client.read_to_string(&mut answered).expect("the answer");
                    }
                }
            }
            everyone_left(&broker);
            let answered = json!(masked_answer(&row, &answered));
            differences.compare(name, "answer", &row["answer"], &answered);
            let calls = json!(*lock(&script.calls));
            differences.compare(name, "calls", &row["calls"], &calls);
            let logs = json!(*lock(&script.logs));
            differences.compare(name, "logs", &row["logs"], &logs);
        }
        differences.assert_none();
    }

    #[test]
    fn a_client_that_leaves_in_the_answer_ends_its_own_request_only() {
        let row = &rows("exchange-dropped-in-the-answer", 1)[0];
        let script = Arc::new(Script::default());
        let (socket, client) = UnixStream::pair().expect("a pair");
        drop(client);
        let connection = Connection::new(socket, Arc::new(ScriptLogger(script.clone())));
        connection.is_completed.store(true, Ordering::SeqCst);
        connection.respond(&json!({"value": "A".repeat(4 * 1024 * 1024)}));
        connection.read_until_the_end();
        let mut differences = Differences::default();
        let logs = json!(*lock(&script.logs));
        differences.compare("one side is gone", "logs", &row["logs"], &logs);
        differences.assert_none();
        assert!(!connection.cancel.is_cancelled());

        // The same through the server, where the client leaves in the middle of the answer.
        let directory = Directory::new("node-repl-broker-dropped");
        let broker = directory.broker(&script, "");
        lock(&script.logs).clear();
        let request = |id: &str, name: &str| {
            let row = rows("exchange", 104)
                .into_iter()
                .find(|row| row["name"] == name);
            let line = &writes(&row.expect("the row"), &broker.token)[0];
            let text = String::from_utf8(line.clone()).expect("a text");
            text.replace("3f0c2a52", id)
        };
        let large = "A".repeat(4 * 1024 * 1024);
        *lock(&script.answer) = json!({"value": {"ok": true, "value": large, "elapsedMs": 1}});
        let mut client = UnixStream::connect(&broker.socket_path).expect("a connection");
        let line = request("3f0c2a52", "the port throws");
        client.write_all(line.as_bytes()).expect("written");
        client.read_exact(&mut [0]).expect("the answer has begun");
        drop(client);
        everyone_left(&broker);
        let events: Vec<Value> = lock(&script.logs)
            .iter()
            .map(|log| log["fields"]["event"].clone())
            .collect();
        assert_eq!(events, ["node_repl.browser_broker.connection.dropped"]);

        *lock(&script.answer) = json!({"value": []});
        let mut client = UnixStream::connect(&broker.socket_path).expect("a connection");
        let line = request("00000000", "list, a subagent, no browser");
        client.write_all(line.as_bytes()).expect("written");
        let mut answered = String::new();
        client.read_to_string(&mut answered).expect("the answer");
        assert!(answered.starts_with(r#"{"id":"00000000-"#));
        assert!(answered.ends_with("\"ok\":true,\"browsers\":[]}\n"));
    }

    #[test]
    fn the_broker_starts_and_closes_as_in_the_original() {
        let directory = Directory::new("node-repl-broker-life");
        let mut differences = Differences::default();
        for row in rows("life", 5) {
            let name = row["name"].as_str().expect("a name");
            if name == "the platform win32" {
                let path = create_socket_path(true, "unused");
                let (start, id) = path.split_at(path.len() - 36);
                assert!(is_request_id(id));
                let path = json!(format!("{start}RANDOM-ID"));
                differences.compare(name, "socketPath", &row["socketPath"], &path);
                continue;
            }
            let script = Arc::new(Script::default());
            let long = format!("/{}", "d".repeat(60));
            let below = match name {
                "a directory that is missing" => "/x",
                "a path that is too long" => &long,
                _ => "",
            };
            let broker = directory.broker(&script, below);
            let told = |result: Result<(), NodeReplBrowserBrokerError>| match result {
                Ok(()) => json!("resolved"),
                Err(error) => {
                    let error = directory.masked(&error.to_string(), &broker);
                    json!(format!("rejected: {error}"))
                }
            };
            let connects = || match UnixStream::connect(&broker.socket_path) {
                Ok(_) => json!("connected"),
                Err(error) => json!(node_error_code(&error)),
            };
            let never = CancelToken::new();
            let mut got = json!({"socketPath": directory.masked(&broker.socket_path, &broker)});
            let is_token = broker.token.len() == 64
                && (broker.token.bytes()).all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
            assert!(is_token);
            got["token"] = json!("64 hexadecimal digits");
            let exists = || json!(Path::new(&broker.socket_path).exists());
            if name == "close with a guest inside" {
                let guest = UnixStream::connect(&broker.socket_path).expect("a connection");
                someone_entered(&broker);
                got["exists"] = exists();
                thread::scope(|scope| {
                    let closing = scope.spawn(|| broker.close(&never));
                    while Path::new(&broker.socket_path).exists() {
                        thread::yield_now();
                    }
                    // A second caller that waits no longer finds the guest still inside.
                    let impatient = CancelToken::new();
                    impatient.cancel(CancelReason::Shutdown);
                    let cancelled = NodeReplBrowserBrokerError::Cancelled(CancelReason::Shutdown);
                    assert_eq!(broker.close(&impatient), Err(cancelled));
                    assert!(!closing.is_finished());
                    got["withGuest"] = json!("pending");
                    got["connectsMeanwhile"] = connects();
                    drop(guest);
                    got["afterGuest"] = told(closing.join().expect("closed"));
                });
                got["connectsAfter"] = connects();
                got["again"] = told(broker.close(&never));
            } else {
                got["closed"] = told(broker.close(&never));
                got["ready"] = told(broker.ready.clone());
            }
            if row.get("existsAfter").is_some() {
                got["existsAfter"] = exists();
            }
            let logs = json!(*lock(&script.logs)).to_string();
            let logs = directory.masked(&logs, &broker);
            got["logs"] = serde_json::from_str(&logs).expect("the logs");
            for (member, original) in row.as_object().expect("a row") {
                if !["kind", "name", "node", "zod"].contains(&member.as_str()) {
                    differences.compare(name, member, original, &got[member]);
                }
            }
        }
        differences.assert_none();
    }

    #[test]
    fn a_dropped_broker_accepts_no_longer() {
        let directory = Directory::new("node-repl-broker-drop");
        let broker = directory.broker(&Arc::new(Script::default()), "");
        let accepting = lock(&broker.accepting).take().expect("a thread");
        let path = broker.socket_path.clone();
        assert!(Path::new(&path).exists());
        drop(broker);
        accepting.join().expect("the thread ends");
        assert!(!Path::new(&path).exists());
    }

    #[test]
    fn the_servers_are_those_of_the_original() {
        let mut differences = Differences::default();
        for row in rows("inject", 6) {
            let name = row["name"].as_str().expect("a name");
            let text = |member: &str| row["broker"][member].as_str().map(str::to_string);
            let broker = text("socketPath").map(|socket_path| NodeReplBrowserBroker {
                socket_path,
                token: text("token").expect("a token"),
                ready: Ok(()),
                removes_socket: false,
                server: None,
                accepting: Mutex::new(None),
            });
            let servers = serde_json::from_value(row["servers"].clone()).expect("the servers");
            let result = json!(inject_node_repl_browser_broker(servers, broker.as_ref()));
            differences.compare(name, "result", &row["result"], &result);
            let order = |servers: &Value| {
                let names = |value: &Value| {
                    let members = value.as_object().into_iter().flatten();
                    members.map(|(name, _)| name.clone()).collect::<Vec<_>>()
                };
                json!([names(servers), names(&servers["node_repl"]["env"])])
            };
            differences.compare(name, "order", &order(&row["result"]), &order(&result));
        }
        differences.assert_none();
    }
}
