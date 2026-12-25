//! Port of `apps/zcode-cli/packages/node-repl-host/src/cua-bridge.ts`: the transport of computer use of the
//! host. Each request opens a connection to the broker of `cua_broker`, writes one JSON line and reads one.
//!
//! The bridge checks and converts nothing of an input or of a result: what the model sees for a wrong one
//! is the broker's refusal, handed on as a plain `Error`, and a result goes through no schema.
//!
//! STAYS JAVASCRIPT, in the child: the object under `Symbol.for(NODE_REPL_CUA_BRIDGE_SYMBOL)` in the
//! model's `globalThis`, because that is a live object; its members ask this file. WAITING: the session
//! implements [`ComputerUseBridgeSession`] (step 4), `server` hands in the call that runs (step 6).
//!
//! TWO DIFFERENCES, both of the wire that this file shares with `browser_bridge`: a character that the
//! socket cuts in two is joined before it becomes text (row `a_character_in_two_parts`), and a broker whose
//! queue of connections is full is waited for, where node gets an error at once (read, not probed).
//!
//! Rows: `lanes/t18/node_repl_cua_bridge_probe.out`, taken under node 26.15.0; node 24.14.0, which the
//! original pins, is not measured.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_core::browser_client::playwright::JsValue;
use zc_core::browser_client::result::BrowserClientError;
use zc_core::repl::node_repl_session::{NodeReplCuaAppIdentity, NodeReplRequestMeta};
use zc_cua::host_display_contract::CUA_APP_ASSOCIATIONS_META_KEY;
use zc_json::Maybe;
use zc_json::js_parse::js_json_parse;
use zc_libs::ids::uuid_v4;
use zc_rt::{CancelReason, CancelToken};

use crate::browser_bridge::{BrokerRequest, ask_broker, js_trim, request_line};

/// The key of the symbol (`Symbol.for`) under which the bridge lies in the globals.
pub const NODE_REPL_CUA_BRIDGE_SYMBOL: &str = "zcode.node-repl.computer-use-bridge";
pub const CUA_UNAVAILABLE_IN_SUBAGENT_MESSAGE: &str = "Computer Use is not available in subagent";

/// The call of the `js` tool that runs now.
#[derive(Debug, Clone)]
pub struct ActiveCuaNodeReplCall {
    pub generation: i64,
    pub request_meta: NodeReplRequestMeta,
    pub signal: CancelToken,
}

/// Where the computer-use broker of this host listens, and the secret that a request has to carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeReplCuaBrokerConnection {
    pub socket_path: String,
    pub token: String,
}

pub trait ComputerUseRuntimeBridge: Send + Sync {
    /// A request of a private capability. This is no call of an MCP tool: MCP carries only the outer
    /// `node_repl`.
    fn call(&self, method: &str, input: &JsValue) -> Result<Value, BrowserClientError>;

    fn assert_available(&self) -> Result<(), BrowserClientError>;

    fn documentation_root(&self) -> &str;
}

/// What the bridge tells the session; `NodeReplSession` implements it (step 4).
pub trait ComputerUseBridgeSession: Send + Sync {
    /// Any truthy value of the broker's answer; what is no plain object the session refuses, and the call
    /// fails with its error.
    fn merge_response_meta(&self, meta: &Value) -> Result<(), BrowserClientError>;

    fn record_cua_app_identity(&self, app: NodeReplCuaAppIdentity);
}

pub struct ComputerUseBridgeInput {
    pub broker: Option<NodeReplCuaBrokerConnection>,
    pub generation: i64,
    pub get_active_call: Arc<dyn Fn() -> Option<ActiveCuaNodeReplCall> + Send + Sync>,
    pub session: Arc<dyn Fn() -> Arc<dyn ComputerUseBridgeSession> + Send + Sync>,
    pub documentation_root: String,
}

/// The one global of the bridge: the key of its symbol, and what lies under it.
pub fn create_computer_use_bridge_globals(
    input: ComputerUseBridgeInput,
) -> (&'static str, Arc<dyn ComputerUseRuntimeBridge>) {
    (NODE_REPL_CUA_BRIDGE_SYMBOL, Arc::new(Bridge(input)))
}

struct Bridge(ComputerUseBridgeInput);

impl Bridge {
    fn assert_active(&self) -> Result<ActiveCuaNodeReplCall, BrowserClientError> {
        (self.0.get_active_call)()
            .filter(|active| active.generation == self.0.generation)
            .ok_or_else(|| {
                BrowserClientError::new("Computer Use runtime binding is stale after kernel reset")
            })
    }

    /// The call that runs now and the broker to ask, if this call may use the computer.
    fn available(
        &self,
    ) -> Result<(ActiveCuaNodeReplCall, &NodeReplCuaBrokerConnection), BrowserClientError> {
        let active = self.assert_active()?;
        if is_subagent(&active.request_meta) {
            return Err(BrowserClientError::new(CUA_UNAVAILABLE_IN_SUBAGENT_MESSAGE));
        }
        let broker = self.0.broker.as_ref().ok_or_else(|| {
            BrowserClientError::new("Computer Use is unavailable for this node_repl session")
        })?;
        Ok((active, broker))
    }
}

impl ComputerUseRuntimeBridge for Bridge {
    fn call(&self, method: &str, input: &JsValue) -> Result<Value, BrowserClientError> {
        let (active, broker) = self.available()?;
        let mut request = Map::new();
        request.insert("method".to_string(), json!(method));
        match input.to_json() {
            Maybe::Absent => {}
            Maybe::Null => {
                request.insert("input".to_string(), Value::Null);
            }
            Maybe::Value(input) => {
                request.insert("input".to_string(), input);
            }
        }
        let context = request_context(&active.request_meta)?;
        request.insert("context".to_string(), Value::Object(context));
        let answer = send_cua_broker_request(broker, request, &active.signal)?;
        self.assert_active()?;
        if is_truthy(&answer.response_meta) {
            (self.0.session)().merge_response_meta(&answer.response_meta)?;
        }
        // The identity of the target app has to be taken here: the broker's answer is a step that the model
        // neither sees nor changes. Once `projectToHost` hands `_meta` to
        // `nodeRepl.emitStructuredResult`, it lies on a channel of the sandbox that the model can write,
        // and what the producer gave can no longer be told from what the cell wrote itself.
        if let Some(app) = read_primary_app_identity(&answer.result) {
            (self.0.session)().record_cua_app_identity(app);
        }
        Ok(answer.result)
    }

    fn assert_available(&self) -> Result<(), BrowserClientError> {
        self.available().map(drop)
    }

    fn documentation_root(&self) -> &str {
        &self.0.documentation_root
    }
}

/// Takes the one target app out of the producer's metadata on associated apps.
///
/// Only `primary` is read: `list_apps` uses the mode `items` (tied to the results by their index, and
/// node_repl has no card for each entry of a list), `request_access` and `stop_computer_control` declare
/// `none`; none of the three may replace the identity that an earlier action of the same cell has set. The
/// icon that the producer sends along as a PNG is left on purpose: the protocol of the session carries no
/// bytes of icons, the interface derives a locator from the app's key and has the platform resolve it.
fn read_primary_app_identity(result: &Value) -> Option<NodeReplCuaAppIdentity> {
    let primary = result
        .get("_meta")?
        .get(CUA_APP_ASSOCIATIONS_META_KEY)?
        .get("primary")?;
    Some(NodeReplCuaAppIdentity {
        app_key: trimmed(primary.get("appKey"))?.to_string(),
        display_name: trimmed(primary.get("displayName")).map(str::to_string),
    })
}

/// A text that is not blank, trimmed.
fn trimmed(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(js_trim)
        .filter(|text| !text.is_empty())
}

fn is_subagent(meta: &NodeReplRequestMeta) -> bool {
    meta.get("runtime_scope").and_then(Value::as_str) == Some("subagent")
}

fn request_context(meta: &NodeReplRequestMeta) -> Result<Map<String, Value>, BrowserClientError> {
    let string_meta = |key: &str| trimmed(meta.get(key));
    let session_id = string_meta("session_id").ok_or_else(|| {
        BrowserClientError::new("node_repl CUA request is missing session_id metadata")
    })?;
    let workspace_path = string_meta("workspace_path");
    let workspace_identity = string_meta("workspace_identity");
    let workspace_key = string_meta("workspace_key")
        .or(workspace_identity)
        .or(workspace_path)
        .ok_or_else(|| {
            BrowserClientError::new("node_repl CUA request is missing workspaceKey metadata")
        })?;
    let client_mode = string_meta("client_mode").unwrap_or("desktop-continuous");
    let delivery_kind = string_meta("delivery_kind").unwrap_or(client_mode);
    let scope = if is_subagent(meta) {
        "subagent"
    } else {
        "main"
    };
    let mut context = members([
        ("runtimeScope", Some(scope)),
        ("sessionId", Some(session_id)),
        ("workspacePath", workspace_path),
        ("workspaceIdentity", workspace_identity),
        ("workspaceKey", Some(workspace_key)),
        ("remoteSessionId", string_meta("remote_session_id")),
        ("turnId", string_meta("turn_id")),
        ("clientMode", Some(client_mode)),
        ("deliveryKind", Some(delivery_kind)),
    ]);
    if let Some(trace_id) = string_meta("trace_id") {
        let trace = members([
            ("traceId", Some(trace_id)),
            ("spanId", string_meta("span_id")),
            ("parentSpanId", string_meta("parent_span_id")),
        ]);
        context.insert("trace".to_string(), Value::Object(trace));
    }
    Ok(context)
}

/// An object of the texts that are there, in their order.
fn members<const N: usize>(texts: [(&str, Option<&str>); N]) -> Map<String, Value> {
    texts
        .into_iter()
        .filter_map(|(name, text)| Some((name.to_string(), json!(text?))))
        .collect()
}

/// What the bridge takes from a good answer of the broker. `response_meta` is null where the answer has
/// none.
struct SuccessfulBrokerAnswer {
    result: Value,
    response_meta: Value,
}

fn send_cua_broker_request(
    broker: &NodeReplCuaBrokerConnection,
    request: Map<String, Value>,
    signal: &CancelToken,
) -> Result<SuccessfulBrokerAnswer, BrowserClientError> {
    let id = uuid_v4();
    let request = BrokerRequest {
        broker: "Computer Use broker",
        thread: "node-repl-cua-bridge",
        line: request_line(&id, &broker.token, request),
        socket_path: broker.socket_path.clone(),
    };
    let read = move |line: &str| read_answer(line, &id);
    ask_broker(request, signal, || abort_error(signal.reason()), read)
}

fn read_answer(line: &str, id: &str) -> Result<SuccessfulBrokerAnswer, BrowserClientError> {
    let mut answer = js_json_parse(line).map_err(|message| BrowserClientError::Error {
        name: "SyntaxError".to_string(),
        message,
    })?;
    if answer.is_null() {
        return Err(BrowserClientError::type_error(
            "Cannot read properties of null (reading 'id')",
        ));
    }
    let mut take = |name: &str| answer.get_mut(name).map(Value::take).unwrap_or_default();
    if take("id") != id {
        return Err(BrowserClientError::new(
            "Computer Use broker response id mismatch",
        ));
    }
    if take("ok") != true {
        let error = take("error");
        let error = error.as_str().unwrap_or("Computer Use broker failed");
        return Err(BrowserClientError::new(error));
    }
    let result = take("result");
    if !is_truthy(&result) {
        return Err(BrowserClientError::new(
            "Computer Use broker returned no result",
        ));
    }
    Ok(SuccessfulBrokerAnswer {
        result,
        response_meta: take("responseMeta"),
    })
}

/// What JavaScript takes for true.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The error that the reason of a signal is in the original. `User`, `Shutdown` and `Superseded` stand for
/// an `abort()` without a reason, for which node makes an error of its own.
fn abort_error(reason: Option<CancelReason>) -> BrowserClientError {
    let (name, message) = match reason {
        None => ("AbortError", "aborted".to_string()),
        Some(CancelReason::User | CancelReason::Shutdown | CancelReason::Superseded) => {
            ("AbortError", "This operation was aborted".to_string())
        }
        Some(CancelReason::Timeout) => (
            "TimeoutError",
            "The operation was aborted due to timeout".to_string(),
        ),
        Some(CancelReason::Other(message) | CancelReason::Fault { message, .. }) => {
            ("Error", message)
        }
    };
    BrowserClientError::Error {
        name: name.to_string(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::Shutdown;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::Mutex;
    use std::time::Duration;

    use zc_json::stringify::to_string;
    use zc_rt::registry::{Handle, spawn};

    use super::*;
    use crate::browser_bridge::tests::{Directory, bytes_of_hex};

    /// How long the scripted broker waits for the bridge before it gives up and lets the connection go,
    /// which ends the bridge's own wait too.
    const LIMIT: Duration = Duration::from_secs(20);

    fn rows() -> Vec<Value> {
        include_str!("../../../lanes/t18/node_repl_cua_bridge_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .collect()
    }

    #[derive(Default)]
    struct Told {
        told: Mutex<Vec<Value>>,
        refuses_the_meta: bool,
    }

    impl ComputerUseBridgeSession for Told {
        fn merge_response_meta(&self, meta: &Value) -> Result<(), BrowserClientError> {
            if self.refuses_the_meta {
                return Err(BrowserClientError::type_error("no plain object"));
            }
            let mut told = self.told.lock().expect("told");
            told.push(json!({ "meta": to_string(meta) }));
            Ok(())
        }

        fn record_cua_app_identity(&self, app: NodeReplCuaAppIdentity) {
            let mut told = self.told.lock().expect("told");
            told.push(json!({ "app": to_string(&json!(app)) }));
        }
    }

    type SharedCall = Arc<Mutex<Option<ActiveCuaNodeReplCall>>>;

    fn reason_of(row: &Value) -> CancelReason {
        match row["reason"].as_str().expect("a reason") {
            "none" => CancelReason::User,
            "timeout" => CancelReason::Timeout,
            "own_error" => CancelReason::Other("the caller's own reason".to_string()),
            other => panic!("no reason of the port stands for {other}"),
        }
    }

    /// The scripted broker for one connection: reads the line, plays the steps of the row, and waits
    /// until the bridge has left. Gives the line with its id as ID.
    fn play(mut socket: UnixStream, row: &Value, call: &SharedCall) -> Option<String> {
        socket.set_read_timeout(Some(LIMIT)).expect("a limit");
        socket.set_write_timeout(Some(LIMIT)).expect("a limit");
        let mut text = Vec::new();
        let mut byte = [0];
        while !text.ends_with(b"\n") {
            if socket.read(&mut byte).expect("a line within the limit") == 0 {
                return None;
            }
            text.push(byte[0]);
        }
        text.pop();
        let line = String::from_utf8(text).expect("a line of text");
        let request: Value = serde_json::from_str(&line).expect("a request is JSON");
        let id = request["id"].as_str().expect("an id").to_string();
        if row["stale"] == true {
            *call.lock().expect("a call") = None;
        } else if row["abort"] == "waiting" {
            let active = call.lock().expect("a call").clone();
            active
                .expect("an active call")
                .signal
                .cancel(reason_of(row));
        }
        for step in row["peer"].as_array().into_iter().flatten() {
            // The bridge may have left already: a write that fails is no fault of the script.
            if let Some(text) = step["write"].as_str() {
                let _ = socket.write_all(text.replace("ID", &id).as_bytes());
            }
            if let Some(hex) = step["write_hex"].as_str() {
                let _ = socket.write_all(&bytes_of_hex(hex));
            }
            if let Some(count) = step["fill"].as_u64() {
                let _ = socket.write_all(&vec![b'x'; count as usize]);
            }
            if step["end"] == true {
                let _ = socket.shutdown(Shutdown::Write);
            }
        }
        let mut rest = Vec::new();
        if let Err(error) = socket.read_to_end(&mut rest) {
            let kind = error.kind();
            assert_eq!(
                kind,
                std::io::ErrorKind::ConnectionReset,
                "the bridge did not leave"
            );
        }
        Some(line.replacen(&id, "ID", 1))
    }

    /// Runs the case of a row: the line that arrived, the outcome, what the session was told.
    fn run(row: &Value, scratch: &Directory, number: usize, told: Arc<Told>) -> [Value; 3] {
        let own_path = format!("{}/{number}.sock", scratch.path);
        let socket_path = match row["socket"].as_str() {
            Some(name) => format!("{}/{name}.sock", scratch.path),
            None => own_path.clone(),
        };
        let signal = CancelToken::new();
        let generation = row["generation"].as_i64().unwrap_or(1);
        let request_meta = row["meta"].as_object().cloned().unwrap_or_else(|| {
            NodeReplRequestMeta::from_iter([
                ("session_id".to_string(), json!("s")),
                ("workspace_key".to_string(), json!("w")),
            ])
        });
        let call: SharedCall = Arc::new(Mutex::new((generation != 0).then(|| {
            ActiveCuaNodeReplCall {
                generation,
                request_meta,
                signal: signal.clone(),
            }
        })));
        if row["abort"] == "before" {
            signal.cancel(reason_of(row));
        }

        let listener = UnixListener::bind(&own_path).expect("a socket");
        let peer: Handle<Option<String>> = {
            let (row, call) = (row.clone(), call.clone());
            spawn("node-repl-cua-bridge-test-peer", move || {
                play(listener.accept().ok()?.0, &row, &call)
            })
        };
        let (symbol, bridge) = create_computer_use_bridge_globals(ComputerUseBridgeInput {
            broker: (row["broker"] != false).then(|| NodeReplCuaBrokerConnection {
                socket_path,
                token: "T".to_string(),
            }),
            generation: 1,
            get_active_call: {
                let call = call.clone();
                Arc::new(move || call.lock().expect("a call").clone())
            },
            session: {
                let told = told.clone();
                Arc::new(move || told.clone())
            },
            documentation_root: "docs".to_string(),
        });
        assert_eq!(row["symbol"], symbol);
        assert_eq!(row["root"], bridge.documentation_root());
        let outcome = if row["ask"] == "assertAvailable" {
            bridge.assert_available().map(|()| json!("available"))
        } else {
            let input = row
                .get("input")
                .map_or(JsValue::Undefined, |input| JsValue::from(input.clone()));
            bridge.call(row["method"].as_str().unwrap_or("click"), &input)
        };
        let outcome = match outcome {
            Ok(value) => json!({ "value": to_string(&value) }),
            Err(error) => {
                let message = error.message().replace(&scratch.path, "SCRATCH");
                json!({ "throws": { "name": error.name(), "message": message } })
            }
        };
        // A bridge that never came would leave the peer waiting; a guest without a word lets it go.
        let _ = UnixStream::connect(&own_path);
        let request = peer.join().expect("the peer ended");
        let told = told.told.lock().expect("told").clone();
        [json!(request), outcome, json!(told)]
    }

    /// Every row of the original but the two whose reason is null, which no reason of the port stands for;
    /// one differs as the header of this file says, pinned here. That the peer ends in each of them shows
    /// that the bridge lets its connection go.
    #[test]
    fn every_request_of_computer_use_goes_and_ends_as_in_the_original() {
        let scratch = Directory::new("cua-bridge");
        let mut differences = Vec::new();
        for (number, row) in rows().iter().enumerate() {
            if row["reason"] == "null" {
                continue;
            }
            let name = row["name"].as_str().expect("a name");
            let port = run(row, &scratch, number, Arc::default());
            let mut original =
                [&row["request"], &row["outcome"], &row["session"]].map(Clone::clone);
            if name == "a_character_in_two_parts" {
                assert_eq!(original[1]["throws"]["message"], "\u{fffd}\u{fffd}");
                original[1] = json!({ "throws": { "name": "Error", "message": "\u{e9}" } });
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

    #[test]
    fn a_signal_without_any_reason_gives_the_originals_own_error() {
        let rows = rows();
        let rows: Vec<_> = rows.iter().filter(|row| row["reason"] == "null").collect();
        assert_eq!(rows.len(), 2);
        for row in rows {
            let error = abort_error(None);
            let error = json!({ "name": error.name(), "message": error.message() });
            assert_eq!(row["outcome"]["throws"], error);
        }
    }

    #[test]
    fn a_meta_that_the_session_refuses_fails_the_call_before_the_app_read_not_probed() {
        let rows = rows();
        let row = rows
            .iter()
            .find(|row| row["name"] == "a_response_meta_and_an_app");
        let told = Arc::new(Told {
            refuses_the_meta: true,
            ..Told::default()
        });
        let scratch = Directory::new("cua-bridge-refused");
        let [_, outcome, told] = run(row.expect("the row"), &scratch, 0, told);
        let refused = json!({ "name": "TypeError", "message": "no plain object" });
        assert_eq!(outcome, json!({ "throws": refused }));
        assert_eq!(told, json!([]));
    }
}
