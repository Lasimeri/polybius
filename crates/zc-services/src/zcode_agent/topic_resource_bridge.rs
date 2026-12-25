//! Port of `packages/services/src/zcode-agent/topicResourceBridge.ts` (78 lines).
//!
//! Carries one attachment of a bot's topic from the host to the agent that asked for it: the
//! bridge fetches it through one port, hands it to the agent through a second, and asks a third
//! whether the request may still have it, before it gives the reference away. It opens nothing
//! and asks no provider itself. NO IMPLEMENTATION OF THE PORT `read` IS BUILT: the way to a bot
//! provider's attachment waits on the owner of this program.
//!
//! Each connection to an agent has a bridge of its own, so that it cannot cancel the read of
//! another workspace or another task.
//!
//! What a caller has to know:
//! - One limit of 120 s covers all three ports. The limit, a cancel and a dispose fire the token
//!   of the read, and the first of them names the error. A PORT THAT DOES NOT HEED ITS TOKEN
//!   HOLDS ITS CALLER LONGER: the read ends when that port returns, and its id stays taken until
//!   then.
//! - The end of a read is one step with the last look at its token: a `cancel` that answers true
//!   belongs to a read that gives no reference (read, not probed: no test stands between the two).
//!
//! Differences:
//! - `read` blocks. It takes no token of its caller, as the original takes no signal:
//!   [`TopicResourceBridge::cancel`] is the way to stop it.
//! - The clock is handed in.
//! - A port that ends with the cancellation of its own token gets the bridge's error for it, which
//!   the original's ports pass on as the reason of their signal. Any other error of a port is the
//!   answer, also behind a cancel (row `a-port-that-fails-with-its-own-error-after-the-cancel`).
//! - The upload answers a typed result, so a foreign member in it cannot reach the last check.
//!
//! No Debug: the bridge, its ports and [`TopicResourceBridgeError`], which can hold a port's own
//! text. The texts of this file name no file and quote no byte; what a schema refuses is named by
//! its member.
//!
//! Proven by the 37 `script` rows of lanes/t26/topic_resource_bridge_probe.out, the 5 cases of the
//! original's own test among them (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde_json::Value;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_schema::SchemaError;
use zc_schema::typed::parse_as;
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol::{
    ZCodeProtocolTrace, ZCodeTopicResourceReadParams, ZCodeTopicResourceReadResult,
    zcode_topic_resource_read_params_schema, zcode_topic_resource_read_result_schema,
};
use zc_shared::zcode_task_types_core::ZCodePromptAttachment;

const RESOURCE_TIMEOUT: Duration = Duration::from_secs(120);

/// What stopped a read from outside.
#[derive(Clone, Copy)]
enum Stop {
    TimedOut,
    Cancelled,
    ConnectionClosed,
}

impl Stop {
    fn reason(self) -> CancelReason {
        match self {
            Stop::TimedOut => CancelReason::Timeout,
            Stop::Cancelled => CancelReason::User,
            Stop::ConnectionClosed => CancelReason::Shutdown,
        }
    }

    fn error(self) -> TopicResourceBridgeError {
        match self {
            Stop::TimedOut => TopicResourceBridgeError::TimedOut,
            Stop::Cancelled => TopicResourceBridgeError::Cancelled,
            Stop::ConnectionClosed => TopicResourceBridgeError::ConnectionClosed,
        }
    }
}

/// One open read.
struct Operation {
    task_id: String,
    token: CancelToken,
    /// Set with the bridge's lock held; the first one stays.
    stopped: OnceLock<Stop>,
}

#[derive(Default)]
struct State {
    disposed: bool,
    pending: HashMap<String, Arc<Operation>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Marks the read under the lock and fires its token without it, for the token calls its listeners.
fn stop(held: MutexGuard<'_, State>, operation: &Operation, why: Stop) {
    let first = *operation.stopped.get_or_init(|| why);
    drop(held);
    operation.token.cancel(first.reason());
}

/// Frees the id of a read at its end, whichever way it ends.
struct Active<'a> {
    state: &'a Mutex<State>,
    request_id: &'a str,
    operation: Arc<Operation>,
}

impl Active<'_> {
    fn check(&self) -> Result<(), TopicResourceBridgeError> {
        let _held = lock(self.state);
        self.operation
            .stopped
            .get()
            .map_or(Ok(()), |why| Err(why.error()))
    }

    /// A port's failure. One that only reports the end of this read is that end's own error.
    fn failed(&self, error: SharedError) -> TopicResourceBridgeError {
        match self.operation.stopped.get() {
            Some(why) if error.is_cancelled() => why.error(),
            _ => TopicResourceBridgeError::Port(error),
        }
    }

    /// The last look at the token and the end of the read, in one step.
    fn finish(self) -> Result<(), TopicResourceBridgeError> {
        let mut state = lock(self.state);
        if let Some(why) = self.operation.stopped.get() {
            return Err(why.error());
        }
        state.pending.remove(self.request_id);
        Ok(())
    }
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        let mut state = lock(self.state);
        // Behind the end of this read the id can belong to a later one.
        if state
            .pending
            .get(self.request_id)
            .is_some_and(|open| Arc::ptr_eq(open, &self.operation))
        {
            state.pending.remove(self.request_id);
        }
    }
}

/// The bridge of one connection to an agent.
pub struct TopicResourceBridge {
    ports: TopicResourceBridgePorts,
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<State>>,
}

impl TopicResourceBridge {
    /// A bridge over `ports`, with its limit of time by `clock`.
    pub fn new(ports: TopicResourceBridgePorts, clock: Arc<dyn Clock>) -> Self {
        TopicResourceBridge {
            ports,
            clock,
            state: Arc::default(),
        }
    }

    /// Fetches one resource, hands it to the agent and answers its reference there.
    pub fn read(
        &self,
        value: &Value,
        trace: Option<&ZCodeProtocolTrace>,
    ) -> Result<ZCodeTopicResourceReadResult, TopicResourceBridgeError> {
        let request: ZCodeTopicResourceReadParams =
            parse_as(&zcode_topic_resource_read_params_schema(), value)
                .map_err(TopicResourceBridgeError::InvalidRequest)?;
        let operation = Arc::new(Operation {
            task_id: request.task_id.clone(),
            token: CancelToken::new(),
            stopped: OnceLock::new(),
        });
        {
            let mut state = lock(&self.state);
            if state.disposed {
                return Err(TopicResourceBridgeError::Closed);
            }
            match state.pending.entry(request.request_id.clone()) {
                Entry::Occupied(_) => return Err(TopicResourceBridgeError::AlreadyActive),
                Entry::Vacant(place) => place.insert(Arc::clone(&operation)),
            };
        }
        let active = Active {
            state: &self.state,
            request_id: &request.request_id,
            operation: Arc::clone(&operation),
        };
        let (state, timed) = (Arc::downgrade(&self.state), Arc::clone(&operation));
        let _timer = self.clock.schedule(
            RESOURCE_TIMEOUT,
            Box::new(move || {
                if let Some(state) = state.upgrade() {
                    stop(lock(&state), &timed, Stop::TimedOut);
                }
            }),
        );
        // The route of this read is fixed here: a later access to another workspace must not turn
        // a download that runs to another session.
        let ports = match &self.ports {
            TopicResourceBridgePorts::Fixed(ports) => Arc::clone(ports),
            TopicResourceBridgePorts::AskedForEachRead(ask) => {
                ask().map_err(TopicResourceBridgeError::Port)?
            }
        };
        let token = &operation.token;
        let attachment = ports
            .read(&request, token, trace)
            .map_err(|error| active.failed(error))?;
        active.check()?;
        let result = ports
            .upload(&request, &attachment, token, trace)
            .map_err(|error| active.failed(error))?;
        active.check()?;
        // The group can be switched off during the upload: whether the request may still have the
        // resource is asked again before its reference is given away.
        ports
            .validate(&request, token, trace)
            .map_err(|error| active.failed(error))?;
        let checked = serde_json::to_value(&result)
            .map_err(|error| SchemaError::custom(error.to_string()))
            .and_then(|value| zcode_topic_resource_read_result_schema().parse(&value));
        // That question takes time as well, and a read that was cancelled meanwhile gives nothing.
        active.finish()?;
        checked
            .map(|_| result)
            .map_err(TopicResourceBridgeError::InvalidResult)
    }

    /// Stops the read with this id if it belongs to this task. The answer is whether there is one.
    pub fn cancel(&self, request_id: &str, task_id: &str) -> bool {
        let state = lock(&self.state);
        let Some(operation) = state
            .pending
            .get(request_id)
            .filter(|operation| operation.task_id == task_id)
            .map(Arc::clone)
        else {
            return false;
        };
        stop(state, &operation, Stop::Cancelled);
        true
    }

    /// The connection is closed: every open read is stopped and no other begins.
    pub fn dispose(&self) {
        let mut state = lock(&self.state);
        state.disposed = true;
        let open = std::mem::take(&mut state.pending);
        let stopped: Vec<(&Arc<Operation>, Stop)> = open
            .values()
            .map(|operation| {
                let first = operation.stopped.get_or_init(|| Stop::ConnectionClosed);
                (operation, *first)
            })
            .collect();
        drop(state);
        for (operation, why) in stopped {
            operation.token.cancel(why.reason());
        }
    }
}

/// The three ports that a bridge carries a resource over. Each gets the token of its read and
/// should return soon after it fires: a port that does not heed it holds its caller longer.
pub trait TopicResourceBridgeDependencies: Send + Sync {
    /// Whether the request may still have the resource.
    fn validate(
        &self,
        request: &ZCodeTopicResourceReadParams,
        cancel: &CancelToken,
        trace: Option<&ZCodeProtocolTrace>,
    ) -> Result<(), SharedError>;

    /// Fetches the attachment.
    fn read(
        &self,
        request: &ZCodeTopicResourceReadParams,
        cancel: &CancelToken,
        trace: Option<&ZCodeProtocolTrace>,
    ) -> Result<ZCodePromptAttachment, SharedError>;

    /// Hands the attachment to the agent and answers the reference under which it lies there.
    fn upload(
        &self,
        request: &ZCodeTopicResourceReadParams,
        attachment: &ZCodePromptAttachment,
        cancel: &CancelToken,
        trace: Option<&ZCodeProtocolTrace>,
    ) -> Result<ZCodeTopicResourceReadResult, SharedError>;
}

/// Answers the ports for one read.
pub type AskForPorts =
    Box<dyn Fn() -> Result<Arc<dyn TopicResourceBridgeDependencies>, SharedError> + Send + Sync>;

/// How the ports are handed in.
pub enum TopicResourceBridgePorts {
    /// The same ports for every read.
    Fixed(Arc<dyn TopicResourceBridgeDependencies>),
    /// Asked once at the start of each read.
    AskedForEachRead(AskForPorts),
}

/// Why a read gave no reference.
pub enum TopicResourceBridgeError {
    /// The schema refused the request.
    InvalidRequest(SchemaError),
    /// The bridge was disposed before the read.
    Closed,
    /// A read with this id is still open.
    AlreadyActive,
    /// The limit of 120 s was reached.
    TimedOut,
    /// [`TopicResourceBridge::cancel`] was called for this read.
    Cancelled,
    /// The bridge was disposed during the read.
    ConnectionClosed,
    /// A port failed.
    Port(SharedError),
    /// The schema refused what the upload answered.
    InvalidResult(SchemaError),
}

impl fmt::Display for TopicResourceBridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TopicResourceBridgeError::InvalidRequest(error)
            | TopicResourceBridgeError::InvalidResult(error) => error.fmt(f),
            TopicResourceBridgeError::Closed => f.write_str("Topic resource connection is closed"),
            TopicResourceBridgeError::AlreadyActive => {
                f.write_str("Topic resource request is already active")
            }
            TopicResourceBridgeError::TimedOut => f.write_str("Topic resource request timed out"),
            TopicResourceBridgeError::Cancelled => f.write_str("Topic resource request cancelled"),
            TopicResourceBridgeError::ConnectionClosed => {
                f.write_str("Topic resource connection closed")
            }
            TopicResourceBridgeError::Port(error) => error.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
    use std::thread;
    use std::time::Duration;

    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use serde_json::json;
    use zc_rt::CancelReason;
    use zc_rt::clock::FakeClock;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/topic_resource_bridge_probe.out");
    const LIMIT: Duration = Duration::from_secs(10);

    #[derive(Default)]
    struct Progress {
        calls: Vec<Value>,
        /// What each port call is settled with, by its number.
        open: Vec<Option<Result<Value, String>>>,
        aborted: Vec<Value>,
        ended: Vec<Value>,
        over: bool,
    }

    #[derive(Default)]
    struct Stage {
        progress: Mutex<Progress>,
        moved: Condvar,
    }

    impl Stage {
        fn lock(&self) -> MutexGuard<'_, Progress> {
            self.progress.lock().expect("no step panics with the stage")
        }

        fn change(&self, change: impl FnOnce(&mut Progress)) {
            change(&mut self.lock());
            self.moved.notify_all();
        }

        fn wait_until(&self, reached: impl Fn(&Progress) -> bool) -> MutexGuard<'_, Progress> {
            self.moved
                .wait_timeout_while(self.lock(), LIMIT, |progress| !reached(progress))
                .expect("no step panics with the stage")
                .0
        }
    }

    /// Ports that wait until a step of the script settles them.
    struct Double {
        via: &'static str,
        stage: Arc<Stage>,
    }

    impl Double {
        fn call(
            &self,
            port: &str,
            request: &ZCodeTopicResourceReadParams,
            attachment: Option<&ZCodePromptAttachment>,
            cancel: &CancelToken,
            trace: Option<&ZCodeProtocolTrace>,
        ) -> Result<Value, SharedError> {
            let mut number = 0;
            self.stage.change(|progress| {
                number = progress.open.len();
                progress.open.push(None);
                progress.calls.push(json!({
                    "number": number,
                    "via": self.via,
                    "port": port,
                    "request": request,
                    "attachment": attachment,
                    "trace": trace,
                }));
            });
            let stage = Arc::clone(&self.stage);
            let _fired = cancel.on_cancel(move |reason| {
                let text = match reason {
                    CancelReason::Timeout => "Topic resource request timed out",
                    CancelReason::User => "Topic resource request cancelled",
                    CancelReason::Shutdown => "Topic resource connection closed",
                    _ => "another reason",
                };
                stage.change(|progress| {
                    if progress.open[number].is_none() {
                        progress.aborted.push(json!([number, text]));
                    }
                });
            });
            let progress = self
                .stage
                .wait_until(|progress| progress.over || progress.open[number].is_some());
            match &progress.open[number] {
                Some(Ok(value)) => Ok(value.clone()),
                Some(Err(message)) => Err(SharedError::message(message.clone())),
                None => Err(SharedError::message("no step settled this call")),
            }
        }
    }

    fn typed<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).unwrap_or_else(|_| panic!("a value of the record has a type"))
    }

    /// A value of the record as the port's type writes it.
    fn as_written<T: DeserializeOwned + Serialize>(value: &Value) -> Value {
        if value.is_null() {
            return Value::Null;
        }
        serde_json::to_value(typed::<T>(value.clone())).expect("a type of the port is JSON")
    }

    impl TopicResourceBridgeDependencies for Double {
        fn validate(
            &self,
            request: &ZCodeTopicResourceReadParams,
            cancel: &CancelToken,
            trace: Option<&ZCodeProtocolTrace>,
        ) -> Result<(), SharedError> {
            self.call("validate", request, None, cancel, trace)
                .map(|_| ())
        }

        fn read(
            &self,
            request: &ZCodeTopicResourceReadParams,
            cancel: &CancelToken,
            trace: Option<&ZCodeProtocolTrace>,
        ) -> Result<ZCodePromptAttachment, SharedError> {
            self.call("read", request, None, cancel, trace).map(typed)
        }

        fn upload(
            &self,
            request: &ZCodeTopicResourceReadParams,
            attachment: &ZCodePromptAttachment,
            cancel: &CancelToken,
            trace: Option<&ZCodeProtocolTrace>,
        ) -> Result<ZCodeTopicResourceReadResult, SharedError> {
            self.call("upload", request, Some(attachment), cancel, trace)
                .map(typed)
        }
    }

    fn number(value: &Value) -> usize {
        value.as_u64().expect("a number") as usize
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text")
    }

    fn list(value: &Value) -> &Vec<Value> {
        value.as_array().expect("a list")
    }

    fn play(row: &Value) -> Result<(), String> {
        let stage = Arc::new(Stage::default());
        let clock = FakeClock::new(1_000_000);
        let via = Arc::new(Mutex::new("A"));
        let bridge: OnceLock<TopicResourceBridge> = OnceLock::new();
        let double =
            |via: &'static str, stage: &Arc<Stage>| -> Arc<dyn TopicResourceBridgeDependencies> {
                Arc::new(Double {
                    via,
                    stage: Arc::clone(stage),
                })
            };
        let gate = || bridge.get().expect("the first step makes the bridge");
        thread::scope(|scope| {
            let mut outcome = Ok(());
            let steps = list(&row["answers"]);
            // The last step of this script answers the second read with null, which the original
            // takes for an attachment and which no port of these types can give.
            let steps = if row["name"] == "the-ports-of-a-function-stay-for-one-read" {
                &steps[..steps.len() - 1]
            } else {
                steps
            };
            for (at, wanted) in steps.iter().enumerate() {
                let step = &wanted["step"];
                let mut answer = Value::Null;
                match text(&step[0]) {
                    "new" => {
                        let ports = if step[1] == "value" {
                            TopicResourceBridgePorts::Fixed(double("A", &stage))
                        } else {
                            let (via, stage) = (Arc::clone(&via), Arc::clone(&stage));
                            TopicResourceBridgePorts::AskedForEachRead(Box::new(move || match *via
                                .lock()
                                .expect("no step panics with it")
                            {
                                "none" => Err(SharedError::message("no ports")),
                                via => Ok(double(via, &stage)),
                            }))
                        };
                        let made = TopicResourceBridge::new(ports, Arc::new(clock.clone()));
                        assert!(bridge.set(made).is_ok(), "one bridge for each script");
                    }
                    "read" => {
                        let (bridge, stage) = (gate(), &stage);
                        scope.spawn(move || {
                            let trace = (!step[3].is_null()).then(|| typed(step[3].clone()));
                            let ended = match bridge.read(&step[2], trace.as_ref()) {
                                Ok(result) => json!({ "name": step[1], "result": result }),
                                Err(error) => {
                                    json!({ "name": step[1], "error": error.to_string() })
                                }
                            };
                            stage.change(|progress| progress.ended.push(ended));
                        });
                    }
                    kind @ ("answer" | "fail") => stage.change(|progress| {
                        let at = number(&step[1]);
                        if let Some(slot) = progress.open.get_mut(at) {
                            *slot = Some(if kind == "answer" {
                                Ok(step[2].clone())
                            } else {
                                Err(text(&step[2]).to_string())
                            });
                        }
                    }),
                    "cancel" => {
                        let request = &step[1];
                        answer = gate()
                            .cancel(text(&request["requestId"]), text(&request["taskId"]))
                            .into();
                    }
                    "tick" => clock.advance(Duration::from_millis(number(&step[1]) as u64)),
                    "dispose" => gate().dispose(),
                    "turn" => {
                        *via.lock().expect("no step panics with it") = match text(&step[1]) {
                            "A" => "A",
                            "B" => "B",
                            _ => "none",
                        }
                    }
                    other => panic!("no such step: {other}"),
                }
                let calls: Vec<Value> = list(&wanted["calls"])
                    .iter()
                    .map(|call| {
                        let mut call = call.clone();
                        call["attachment"] =
                            as_written::<ZCodePromptAttachment>(&call["attachment"]);
                        call
                    })
                    .collect();
                let aborted = list(&wanted["aborted"]);
                let ended = list(&wanted["ended"]);
                let mut progress = stage.wait_until(|progress| {
                    progress.calls.len() >= calls.len()
                        && progress.aborted.len() >= aborted.len()
                        && progress.ended.len() >= ended.len()
                });
                let its_calls = std::mem::take(&mut progress.calls);
                let mut its_aborted = std::mem::take(&mut progress.aborted);
                let its_ended = std::mem::take(&mut progress.ended);
                drop(progress);
                its_aborted.sort_by_key(|entry| number(&entry[0]));
                let what = if answer != wanted["answer"] {
                    "answer"
                } else if its_calls != calls {
                    "port calls"
                } else if its_aborted != *aborted {
                    "fired signals"
                } else if its_ended != *ended {
                    "ended reads"
                } else {
                    continue;
                };
                outcome = Err(format!("step {at}: {what}"));
                break;
            }
            stage.change(|progress| progress.over = true);
            outcome
        })
    }

    #[test]
    fn the_scripts_of_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "script")
            .collect();
        assert_eq!(rows.len(), 37);
        // Side by side, for a script that fails can take the whole limit.
        let faults: Vec<String> = thread::scope(|scope| {
            let running: Vec<_> = rows
                .iter()
                .map(|row| (row, scope.spawn(|| play(row))))
                .collect();
            running
                .into_iter()
                .filter_map(|(row, script)| {
                    let fault = script.join().expect("a script does not panic").err()?;
                    Some(format!("{}: {fault}", row["name"]))
                })
                .collect()
        });
        assert!(
            faults.is_empty(),
            "{} of 37 failed: {faults:#?}",
            faults.len()
        );
    }
}
