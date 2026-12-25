//! Port of `apps/zcode-cli/packages/node-repl-host/src/browser-bridge.ts`: the browser's transport of the
//! host. Each request opens a connection to the browser's broker, writes one JSON line and reads one.
//!
//! The bridge checks and converts nothing of a command: what the model sees for a wrong one is the
//! broker's refusal, handed on as a plain `Error`.
//!
//! STAYS JAVASCRIPT, in the child: the object under `Symbol.for(NODE_REPL_BROWSER_BRIDGE_SYMBOL)` in the
//! model's `globalThis`; its members ask this file.
//!
//! ONE INPUT MORE than the original: `environment`, because the original asks `process.env` at each
//! request. The caller (`server`) hands in the real one.
//!
//! THREE DIFFERENCES. A character that the socket cuts in two is joined before it becomes text; the
//! original turns each chunk into text by itself and spoils it, and where a socket cuts is in nobody's
//! hands (row `a_character_in_two_parts`). A broker whose queue of connections is full is waited for, where
//! node gets an error at once (read, not probed); the caller still leaves on its token. The contracts' type
//! of a result holds whole milliseconds: a fraction in `elapsedMs`, which the schema allows and the port's
//! broker, writing the same type, cannot send, is dropped (row `a_result_in_another_order`).
//!
//! `is_browser_surface_side_effect` is this file's own copy, as the original has two: the one of the `js`
//! tool (zc-core `tool/handlers/node_repl.rs`) counts `evaluate`, this one does not.
//!
//! Rows: `lanes/t18/node_repl_bridge_probe.out`, taken under node 26.15.0; node 24.14.0, which the original
//! pins, is not measured.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use zc_contracts::interfaces::browser_control_port::{BrowserCommandResult, BrowserImage};
use zc_core::browser_client::facade::{BrowserClientTransport, BrowserInfo};
use zc_core::browser_client::playwright::JsValue;
use zc_core::browser_client::result::BrowserClientError;
use zc_core::repl::node_repl_session::NodeReplRequestMeta;
use zc_json::Maybe;
use zc_json::js_parse::js_json_parse;
use zc_libs::fsx::io_error_code;
use zc_libs::ids::uuid_v4;
use zc_rt::CancelToken;
use zc_rt::mailbox::mailbox;
use zc_rt::registry::spawn;
use zc_schema::typed::from_value;
use zc_shared::browser_use::node_repl_broker::{
    NODE_REPL_BROWSER_BROKER_SOCKET_ENV, NODE_REPL_BROWSER_BROKER_TOKEN_ENV,
    node_repl_browser_broker_response_schema,
};

use crate::runtime_bridge::{NODE_REPL_BROWSER_BRIDGE_SYMBOL, NodeReplBrowserRuntimeBridge};

const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;
const READ_BYTES: usize = 64 * 1024;

/// The call of the `js` tool that runs now.
#[derive(Debug, Clone)]
pub struct ActiveNodeReplCall {
    pub generation: i64,
    pub request_meta: NodeReplRequestMeta,
    pub signal: CancelToken,
}

/// What the bridge tells the session; `NodeReplSession` implements it (step 4).
pub trait BrowserBridgeSession: Send + Sync {
    fn record_browser_screenshot(&self, image: &BrowserImage);

    fn merge_response_meta(&self, meta: Map<String, Value>);
}

/// Gives the call that runs now, if one does.
pub type GetActiveCall = Arc<dyn Fn() -> Option<ActiveNodeReplCall> + Send + Sync>;

/// Gives the value of an environment variable.
pub type ReadEnvironment = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub struct BrowserBridgeInput {
    pub documentation_root: String,
    pub generation: i64,
    pub get_active_call: GetActiveCall,
    pub session: Arc<dyn Fn() -> Arc<dyn BrowserBridgeSession> + Send + Sync>,
    pub environment: ReadEnvironment,
}

/// The one global of the bridge: the key of its symbol, and what lies under it.
pub fn create_browser_bridge_globals(
    input: BrowserBridgeInput,
) -> (&'static str, Arc<dyn NodeReplBrowserRuntimeBridge>) {
    (NODE_REPL_BROWSER_BRIDGE_SYMBOL, Arc::new(Bridge(input)))
}

struct Bridge(BrowserBridgeInput);

impl Bridge {
    fn assert_active(&self) -> Result<ActiveNodeReplCall, BrowserClientError> {
        (self.0.get_active_call)()
            .filter(|active| active.generation == self.0.generation)
            .ok_or_else(|| {
                BrowserClientError::new("Browser runtime binding is stale after kernel reset")
            })
    }

    fn send(
        &self,
        request: Map<String, Value>,
        active: &ActiveNodeReplCall,
    ) -> Result<SuccessfulBrokerResponse, BrowserClientError> {
        send_broker_request(request, &*self.0.environment, &active.signal)
    }
}

impl BrowserClientTransport for Bridge {
    fn list(&self) -> Result<Vec<BrowserInfo>, BrowserClientError> {
        let active = self.assert_active()?;
        let mut request = Map::new();
        request.insert("op".to_string(), json!("list"));
        request.extend(request_context(&active.request_meta)?);
        let response = self.send(request, &active)?;
        self.assert_active()?;
        Ok(response.browsers.unwrap_or_default())
    }

    fn execute(
        &self,
        browser_id: &str,
        browser_generation: i64,
        command: &JsValue,
    ) -> Result<BrowserCommandResult, BrowserClientError> {
        let active = self.assert_active()?;
        let command = match command.to_json() {
            Maybe::Absent => None,
            Maybe::Null => Some(Value::Null),
            Maybe::Value(command) => Some(command),
        };
        let mut request = Map::new();
        request.insert("op".to_string(), json!("execute"));
        request.insert("browserId".to_string(), json!(browser_id));
        request.insert("browserGeneration".to_string(), json!(browser_generation));
        if let Some(command) = &command {
            request.insert("command".to_string(), command.clone());
        }
        request.extend(request_context(&active.request_meta)?);
        let response = self.send(request, &active)?;
        self.assert_active()?;
        let result = response
            .result
            .ok_or_else(|| BrowserClientError::new("Browser broker returned no command result"))?;
        let session = (self.0.session)();
        merge_browser_response_meta(&*session, &command.unwrap_or_default(), &result);
        Ok(result)
    }
}

impl NodeReplBrowserRuntimeBridge for Bridge {
    fn documentation_root(&self) -> &str {
        &self.0.documentation_root
    }

    fn assert_available(&self) -> Result<(), BrowserClientError> {
        self.assert_active().map(drop)
    }
}

/// The members of a request that come from the metadata of the call.
fn request_context(meta: &NodeReplRequestMeta) -> Result<Map<String, Value>, BrowserClientError> {
    let session_id = string_meta(meta, "session_id").ok_or_else(|| {
        BrowserClientError::new("node_repl browser request is missing session_id metadata")
    })?;
    let is_subagent = meta.get("runtime_scope").and_then(Value::as_str) == Some("subagent");
    let scope = if is_subagent { "subagent" } else { "main" };
    let mut context = Map::new();
    context.insert("runtimeScope".to_string(), json!(scope));
    context.insert("sessionId".to_string(), json!(session_id));
    if let Some(turn_id) = string_meta(meta, "turn_id") {
        context.insert("turnId".to_string(), json!(turn_id));
    }
    if let Some(trace_id) = string_meta(meta, "trace_id") {
        let mut trace = Map::new();
        trace.insert("traceId".to_string(), json!(trace_id));
        if let Some(span_id) = string_meta(meta, "span_id") {
            trace.insert("spanId".to_string(), json!(span_id));
        }
        if let Some(parent_span_id) = string_meta(meta, "parent_span_id") {
            trace.insert("parentSpanId".to_string(), json!(parent_span_id));
        }
        context.insert("trace".to_string(), Value::Object(trace));
    }
    Ok(context)
}

/// A text of the metadata that is not blank, untrimmed.
fn string_meta<'a>(meta: &'a NodeReplRequestMeta, key: &str) -> Option<&'a str> {
    meta.get(key)
        .and_then(Value::as_str)
        .filter(|text| !js_trim(text).is_empty())
}

/// `String.prototype.trim`.
pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

/// The connection of one request, held by the side that waits, so that an abort can shut it down.
#[derive(Default)]
struct Connection {
    socket: Option<UnixStream>,
    is_over: bool,
}

type SharedConnection = Arc<Mutex<Connection>>;

fn lock(connection: &SharedConnection) -> MutexGuard<'_, Connection> {
    connection
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Ends the thread of the request, wherever it stands.
fn destroy(connection: &SharedConnection) {
    let mut connection = lock(connection);
    connection.is_over = true;
    if let Some(socket) = connection.socket.take() {
        // It fails only where the other side is gone already.
        let _ = socket.shutdown(Shutdown::Both);
    }
}

/// What the bridge takes from a good answer of the broker.
#[derive(Debug, Deserialize)]
struct SuccessfulBrokerResponse {
    browsers: Option<Vec<BrowserInfo>>,
    result: Option<BrowserCommandResult>,
}

fn aborted() -> BrowserClientError {
    BrowserClientError::Error {
        name: "AbortError".to_string(),
        message: "aborted".to_string(),
    }
}

fn send_broker_request(
    request: Map<String, Value>,
    environment: &(dyn Fn(&str) -> Option<String> + Send + Sync),
    signal: &CancelToken,
) -> Result<SuccessfulBrokerResponse, BrowserClientError> {
    let variable = |name: &str| {
        environment(name)
            .map(|value| js_trim(&value).to_string())
            .filter(|value| !value.is_empty())
    };
    let (Some(socket_path), Some(token)) = (
        variable(NODE_REPL_BROWSER_BROKER_SOCKET_ENV),
        variable(NODE_REPL_BROWSER_BROKER_TOKEN_ENV),
    ) else {
        return Err(BrowserClientError::new(
            "Browser control is unavailable for this node_repl session",
        ));
    };
    let id = uuid_v4();
    let request = BrokerRequest {
        broker: "Browser broker",
        thread: "node-repl-bridge-request",
        line: request_line(&id, &token, request),
        socket_path,
    };
    let read = move |line: &str| read_response(line, &id);
    ask_broker(request, signal, aborted, read)
}

/// The line of a request: its id and the token first, then the members of the request.
pub(crate) fn request_line(id: &str, token: &str, request: Map<String, Value>) -> String {
    let mut message = Map::new();
    message.insert("id".to_string(), json!(id));
    message.insert("token".to_string(), json!(token));
    message.extend(request);
    format!(
        "{}\n",
        zc_json::stringify::to_string(&Value::Object(message))
    )
}

/// One request to a broker of the host; the bridge of computer use asks in the same way.
pub(crate) struct BrokerRequest {
    /// How the texts of the errors call the broker.
    pub(crate) broker: &'static str,
    /// The name of the thread that speaks to it.
    pub(crate) thread: &'static str,
    pub(crate) socket_path: String,
    pub(crate) line: String,
}

/// Sends the request on a thread of its own and waits for what `read` makes of the line of the answer, or
/// until the signal fires; `aborted` gives the error for that. The thread ends with the call.
pub(crate) fn ask_broker<T: Send + 'static>(
    request: BrokerRequest,
    signal: &CancelToken,
    aborted: impl Fn() -> BrowserClientError,
    read: impl FnOnce(&str) -> Result<T, BrowserClientError> + Send + 'static,
) -> Result<T, BrowserClientError> {
    if signal.is_cancelled() {
        return Err(aborted());
    }
    let broker = request.broker;
    let connection = SharedConnection::default();
    let (sender, answer) = mailbox();
    let thread = {
        let connection = connection.clone();
        spawn(request.thread, move || {
            let answer = exchange(&connection, &request).and_then(|line| read(&line));
            // Nobody waits for the answer any more when the caller was aborted.
            let _ = sender.send(answer);
        })
    };
    let answer = answer.recv(signal);
    destroy(&connection);
    drop(thread);
    match answer {
        Ok(answer) => answer,
        Err(_) if signal.is_cancelled() => Err(aborted()),
        Err(_) => Err(BrowserClientError::new(format!(
            "{broker} returned no response"
        ))),
    }
}

/// Connects, writes the line of the request and reads the line of the answer.
fn exchange(
    connection: &SharedConnection,
    request: &BrokerRequest,
) -> Result<String, BrowserClientError> {
    let BrokerRequest {
        broker,
        socket_path,
        ..
    } = request;
    let failed = |call: &str, error: &io::Error| {
        BrowserClientError::new(format!("{call} {}", socket_error_code(error)))
    };
    let closed = || BrowserClientError::new(format!("{broker} closed before returning a response"));
    let mut socket = UnixStream::connect(socket_path)
        .map_err(|error| BrowserClientError::new(connect_error(&error, socket_path)))?;
    {
        let mut connection = lock(connection);
        if connection.is_over {
            // The caller has left already, nobody reads this error.
            return Err(closed());
        }
        connection.socket = Some(
            socket
                .try_clone()
                .map_err(|error| failed("connect", &error))?,
        );
    }
    // A broker may answer and leave before it has read everything: its answer counts first.
    let written = socket.write_all(request.line.as_bytes());
    let mut buffer = Vec::new();
    let mut chunk = vec![0; READ_BYTES];
    loop {
        let count = match socket.read(&mut chunk) {
            Ok(0) => {
                return Err(match written {
                    Err(error) => failed("write", &error),
                    Ok(()) => closed(),
                });
            }
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(failed("read", &error)),
        };
        let before = buffer.len();
        buffer.extend_from_slice(&chunk[..count]);
        if buffer.len() > MAX_RESPONSE_BYTES {
            return Err(BrowserClientError::new(format!(
                "{broker} response exceeded the 32 MiB limit"
            )));
        }
        if let Some(at) = buffer[before..].iter().position(|byte| *byte == b'\n') {
            return Ok(String::from_utf8_lossy(&buffer[..before + at]).into_owned());
        }
    }
}

fn read_response(line: &str, id: &str) -> Result<SuccessfulBrokerResponse, BrowserClientError> {
    let named = |name: &str, message: String| BrowserClientError::Error {
        name: name.to_string(),
        message,
    };
    let response = js_json_parse(line).map_err(|message| named("SyntaxError", message))?;
    let mut parsed = node_repl_browser_broker_response_schema()
        .parse(&response)
        .map_err(|error| named("ZodError", error.message()))?;
    if parsed["id"] != id {
        return Err(BrowserClientError::new(
            "Browser broker response id mismatch",
        ));
    }
    if parsed["ok"] != true {
        let refusal = parsed["error"].as_str().unwrap_or_default();
        return Err(BrowserClientError::new(refusal));
    }
    if let Some(elapsed) = parsed.pointer_mut("/result/elapsedMs")
        && let Some(milliseconds) = elapsed.as_f64()
    {
        *elapsed = json!(milliseconds as i64);
    }
    from_value(parsed).map_err(|error| named("ZodError", error.message()))
}

/// node's text of a refused connection. A path that does not fit into the address of a socket has a text
/// of its own.
pub(crate) fn connect_error(error: &io::Error, path: &str) -> String {
    let code = socket_error_code(error);
    match error.kind() {
        io::ErrorKind::InvalidInput => {
            format!("connect {code} {path} - Local (undefined:undefined)")
        }
        _ => format!("connect {code} {path}"),
    }
}

/// node's code of an error of a socket.
pub(crate) fn socket_error_code(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::ConnectionRefused => "ECONNREFUSED",
        io::ErrorKind::ConnectionReset => "ECONNRESET",
        io::ErrorKind::BrokenPipe => "EPIPE",
        io::ErrorKind::AddrInUse => "EADDRINUSE",
        io::ErrorKind::InvalidInput => "EINVAL",
        _ => io_error_code(error).unwrap_or("UNKNOWN"),
    }
}

fn merge_browser_response_meta(
    session: &dyn BrowserBridgeSession,
    command: &Value,
    result: &BrowserCommandResult,
) {
    let method = command["method"].as_str().unwrap_or_default();
    if result.ok
        && method == "screenshot"
        && let Some(image) = &result.image
    {
        session.record_browser_screenshot(image);
    }
    let Some(meta) = &result.meta else {
        return;
    };
    let is_finalized = result.ok && method == "finalizeTabs";
    let includes_open_tabs = result.ok && is_browser_surface_side_effect(command);
    let mut surface = Map::new();
    surface.insert("kind".to_string(), json!("browserUse"));
    surface.insert("backend".to_string(), json!(meta.backend_type));
    surface.insert("browserId".to_string(), json!(meta.browser_id));
    if includes_open_tabs || is_finalized {
        surface.insert("openTabIds".to_string(), json!(meta.open_tab_ids));
    }
    if is_finalized {
        surface.insert("sessionEnded".to_string(), json!(true));
    }
    let mut browser_use = Map::new();
    if let Some(url) = meta.current_url.as_ref().filter(|url| !url.is_empty()) {
        browser_use.insert("url".to_string(), json!(url));
    }
    let mut merged = Map::new();
    merged.insert("zcode/browserUse".to_string(), json!(true));
    merged.insert("zcode/toolSurface".to_string(), Value::Object(surface));
    merged.insert("browser_use".to_string(), Value::Object(browser_use));
    let tab_id = meta.tab_id.as_ref().filter(|tab_id| !tab_id.is_empty());
    if let Some(tab_id) = tab_id
        && result.ok
        && is_auto_screenshot_trigger_command(method)
    {
        merged.insert(
            "zcode/browserTurnScreenshot".to_string(),
            json!({
                "browserGeneration": meta.browser_generation,
                "browserId": meta.browser_id,
                "tabId": tab_id,
            }),
        );
    }
    session.merge_response_meta(merged);
}

fn is_auto_screenshot_trigger_command(method: &str) -> bool {
    !matches!(
        method,
        "capabilities"
            | "list"
            | "listUserTabs"
            | "browserVisibilityGet"
            | "cancelRequest"
            | "closeSession"
            | "finalizeTabs"
            | "nameSession"
            | "turnEnded"
    )
}

/// Counts no `evaluate`; the copy of the `js` tool does.
fn is_browser_surface_side_effect(command: &Value) -> bool {
    let method = command["method"].as_str().unwrap_or_default();
    let action = &command["action"];
    if method == "playwright" && action["name"] == "locator" {
        return matches!(
            action["operation"].as_str().unwrap_or_default(),
            "click"
                | "dblclick"
                | "downloadMedia"
                | "fill"
                | "press"
                | "selectOption"
                | "setChecked"
        );
    }
    matches!(
        method,
        "navigate"
            | "back"
            | "forward"
            | "reload"
            | "click"
            | "fill"
            | "type"
            | "press"
            | "scroll"
            | "hover"
            | "select"
            | "check"
            | "drag"
            | "handleDialog"
            | "close"
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs::{File, create_dir_all, remove_dir_all};
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;

    use zc_rt::CancelReason;
    use zc_rt::registry::Handle;

    use super::*;

    fn rows() -> Vec<Value> {
        include_str!("../../../lanes/t18/node_repl_bridge_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .collect()
    }

    /// A scratch directory beside the test program, under a name that fits into the address of a socket.
    pub(crate) struct Directory {
        pub(crate) path: String,
        place: PathBuf,
        _open: File,
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            // What stays behind does no harm to the next run, which has a name of its own.
            let _ = remove_dir_all(&self.place);
        }
    }

    impl Directory {
        pub(crate) fn new(name: &str) -> Directory {
            let program = std::env::current_exe().expect("the test program");
            let own = format!("node-repl-bridge-{name}-{}", std::process::id());
            let place = program.with_file_name(own);
            create_dir_all(&place).expect("a scratch directory");
            let open = File::open(&place).expect("the directory");
            let path = format!("/proc/self/fd/{}", open.as_raw_fd());
            Directory {
                path,
                place,
                _open: open,
            }
        }
    }

    #[derive(Default)]
    struct Told(Mutex<Vec<Value>>);

    impl BrowserBridgeSession for Told {
        fn record_browser_screenshot(&self, image: &BrowserImage) {
            let mut told = self.0.lock().expect("told");
            told.push(json!({ "screenshot": image }));
        }

        fn merge_response_meta(&self, meta: Map<String, Value>) {
            let text = zc_json::stringify::to_string(&Value::Object(meta));
            self.0.lock().expect("told").push(json!({ "meta": text }));
        }
    }

    type SharedCall = Arc<Mutex<Option<ActiveNodeReplCall>>>;

    pub(crate) fn bytes_of_hex(hex: &str) -> Vec<u8> {
        (0..hex.len() / 2)
            .map(|at| u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).expect("hex"))
            .collect()
    }

    /// The scripted broker for one connection: reads the line, plays the steps of the row, and waits
    /// until the bridge has left. Gives the line with its id as ID.
    fn play(socket: UnixStream, row: &Value, call: &SharedCall) -> Option<String> {
        let mut text = Vec::new();
        let mut byte = [0];
        while !text.ends_with(b"\n") {
            if (&socket).read(&mut byte).ok()? == 0 {
                return None;
            }
            text.push(byte[0]);
        }
        text.pop();
        let line = String::from_utf8(text).expect("a line of text");
        let request: Value = serde_json::from_str(&line).expect("a request is JSON");
        let id = request["id"].as_str().expect("an id").to_string();
        if row["abort"] == "waiting" {
            let active = call
                .lock()
                .expect("a call")
                .clone()
                .expect("an active call");
            let reason = "the caller's own reason".to_string();
            active.signal.cancel(CancelReason::Other(reason));
        }
        if row["stale"] == true {
            *call.lock().expect("a call") = None;
        }
        for step in row["peer"].as_array().into_iter().flatten() {
            // The bridge may have left already: a write that fails is no fault of the script.
            if let Some(text) = step["write"].as_str() {
                let _ = (&socket).write_all(text.replace("ID", &id).as_bytes());
            }
            if let Some(hex) = step["write_hex"].as_str() {
                let _ = (&socket).write_all(&bytes_of_hex(hex));
            }
            if let Some(count) = step["fill"].as_u64() {
                let _ = (&socket).write_all(&vec![b'x'; count as usize]);
            }
            if step["end"] == true || step["destroy"] == true {
                let _ = socket.shutdown(Shutdown::Write);
            }
        }
        let mut rest = Vec::new();
        let _ = (&socket).read_to_end(&mut rest);
        Some(line.replacen(&id, "ID", 1))
    }

    /// Runs the case of a row: the line that arrived, the outcome, what the session was told.
    fn run(row: &Value, scratch: &Directory, number: usize) -> [Value; 3] {
        let socket_path = format!("{}/{number}.sock", scratch.path);
        let plain = format!("{}/plain", scratch.path);
        File::create(&plain).expect("a plain file");
        let places = [
            ("SOCKET", socket_path.clone()),
            ("PLAIN", plain),
            ("NOWHERE", format!("{}/nowhere.sock", scratch.path)),
            ("LONG", format!("{}/{}", scratch.path, "x".repeat(200))),
        ];
        let set = row.get("env").cloned().unwrap_or_else(
            || json!({ NODE_REPL_BROWSER_BROKER_SOCKET_ENV: "SOCKET", NODE_REPL_BROWSER_BROKER_TOKEN_ENV: "T" }),
        );
        let environment = {
            let places = places.clone();
            move |name: &str| {
                let value = set[name].as_str()?.to_string();
                Some(
                    places
                        .iter()
                        .fold(value, |value, (mark, path)| value.replace(mark, path)),
                )
            }
        };
        let signal = CancelToken::new();
        let generation = row["generation"].as_i64().unwrap_or(1);
        let request_meta = match &row["meta"] {
            Value::Object(meta) => meta.clone(),
            _ => json!({ "session_id": "s" })
                .as_object()
                .expect("an object")
                .clone(),
        };
        let call: SharedCall =
            Arc::new(Mutex::new((generation != 0).then(|| ActiveNodeReplCall {
                generation,
                request_meta,
                signal: signal.clone(),
            })));
        if row["abort"] == "before" {
            signal.cancel(CancelReason::Other(
                "This operation was aborted".to_string(),
            ));
        }

        let listener = UnixListener::bind(&socket_path).expect("a socket");
        let peer: Handle<Option<String>> = {
            let (row, call) = (row.clone(), call.clone());
            spawn("node-repl-bridge-test-peer", move || {
                play(listener.accept().ok()?.0, &row, &call)
            })
        };
        let told = Arc::new(Told::default());
        let (symbol, bridge) = create_browser_bridge_globals(BrowserBridgeInput {
            documentation_root: "docs".to_string(),
            generation: 1,
            get_active_call: {
                let call = call.clone();
                Arc::new(move || call.lock().expect("a call").clone())
            },
            session: {
                let told = told.clone();
                Arc::new(move || told.clone())
            },
            environment: Arc::new(environment),
        });
        assert_eq!(symbol, NODE_REPL_BROWSER_BRIDGE_SYMBOL);
        assert_eq!(bridge.documentation_root(), "docs");
        let asked = &row["call"];
        let outcome = if asked["op"] == "assertAvailable" {
            bridge.assert_available().map(|()| json!("available"))
        } else if asked["op"] == "execute" {
            let browser_id = asked["browserId"].as_str().expect("a browser");
            let generation = asked["browserGeneration"].as_i64().expect("a generation");
            let command = JsValue::from(asked["command"].clone());
            let result = bridge.execute(browser_id, generation, &command);
            result.map(|result| json!(result))
        } else {
            bridge.list().map(|browsers| json!(browsers))
        };
        let outcome = match outcome {
            Ok(value) => json!({ "value": zc_json::stringify::to_string(&value) }),
            Err(error) => {
                let message = places
                    .iter()
                    .fold(error.message().to_string(), |text, (mark, path)| {
                        text.replace(path, mark)
                    });
                json!({ "throws": { "name": error.name(), "message": message } })
            }
        };
        // A bridge that never came would leave the peer waiting; a guest without a word lets it go.
        let _ = UnixStream::connect(&socket_path);
        let request = peer.join().expect("the peer ended");
        let told = told.0.lock().expect("told").clone();
        [json!(request), outcome, json!(told)]
    }

    /// Every row of the original; two differ as the header of this file says, pinned here. That the peer ends in each of them shows that the bridge lets its connection go.
    #[test]
    fn every_request_goes_and_ends_as_in_the_original() {
        let scratch = Directory::new("rows");
        let mut differences = Vec::new();
        for (number, row) in rows().iter().enumerate() {
            let name = row["name"].as_str().expect("a name");
            let port = run(row, &scratch, number);
            let mut original =
                [&row["request"], &row["outcome"], &row["session"]].map(Clone::clone);
            if name == "a_character_in_two_parts" {
                assert_eq!(original[1]["throws"]["message"], "\u{fffd}\u{fffd}");
                original[1] = json!({ "throws": { "name": "Error", "message": "\u{e9}" } });
            }
            if name == "a_result_in_another_order" {
                let value = original[1]["value"].as_str().expect("a value");
                assert!(value.ends_with(r#""elapsedMs":5.5}"#), "{value}");
                original[1] = json!({ "value": value.replace("5.5}", "5}") });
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
}
