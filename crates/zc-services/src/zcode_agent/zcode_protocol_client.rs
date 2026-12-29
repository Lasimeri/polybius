//! Port of `packages/services/src/zcode-agent/zcodeProtocolClient.ts` (434 lines): the client of
//! the agent protocol. It gives each request an id, waits for the answer, a limit of time, a cancel
//! or the end of the connection, and hands on what the agent sends of its own accord.
//!
//! It starts no program and opens no connection: the transport is handed in, and so is the clock.
//!
//! Names of the port: [`ZCodeProtocolRequestError`] is the one error type of a request, and
//! [`ZCodeProtocolRequestLifecycle`] the original's two words for a request's part in the health of
//! the agent. A result is checked by its schema on the caller's thread and answered as a `Value`.
//!
//! CANCEL TOKENS. [`ZCodeProtocolClient::request`] takes one, the original's signal. `notify`,
//! `respond`, `respond_error` and `dispose_and_wait` wait WITHOUT a token, and a request whose
//! token fires during its send returns only when the send does: the methods of
//! [`ZCodeProtocolTransport`] take none. That is a debt of the transport's trait.
//!
//! LOCKS, two kinds, and no thread of its own:
//! - the state: the open requests in the order of their ids, the next id, `disposed`, the handles
//!   of the two listeners on the transport;
//! - one in each request's slot, where its thread waits. It is never held with another lock.
//!
//! Under the state lock two others are taken, each let go before the call returns: the gate's, in
//! `is_waiting`, so that no request slips past the frame that stops the clocks; and the clock's, in
//! `schedule`, so that no timer is started behind a dispose. A timer's task takes the state lock,
//! which is sound because both clocks of crates/zc-rt/src/clock.rs call a task with their own lock
//! released: `timer_loop` of the system's clock takes the task out, calls `drop(state)` and then
//! `task()` (lines 98 to 102), and `FakeClock::advance` ends the block that holds its guard before
//! `task()` (lines 217 to 244). Another clock has to do the same. To drop a timer takes the clock's
//! lock (`schedule`, lines 170 to 172), and none of this file is held then. No lock is held while
//! an event fires, while the transport is called or while a slot is settled.
//!
//! WHO ENDS A REQUEST. An answer, the limit, the token, a send that fails, a close and a dispose
//! can race for it. Whoever takes it out of the state settles its slot, once; the others find
//! nothing. The token's callback is registered with no lock held; it takes the request out under
//! the state lock, lets that go, fires the drain where it is due and then takes the slot's lock
//! alone. Its guard is dropped on every way out of `request`. A timer that already runs when a
//! frame stops the clocks finds by its turn that it is no longer meant.
//!
//! THE RULE OF crates/zc-rpc/src/foundation.rs: the listeners on the transport, the timers and the
//! callbacks of the tokens hold a `Weak`; dispose disposes the handles. A listener may call every
//! method of the client. One that calls `request` blocks the thread that fires, so it must not
//! wait for an answer that this very thread has to bring.
//!
//! Differences:
//! - A request returns only after the listeners of the step that ended it have run, as in the
//!   original, where an await goes on after them.
//! - A listener that panics cannot leave a request open (the original does; read, not probed). The
//!   panic goes to the thread that fired. The system's clock runs every timer of the program on one
//!   thread and does not guard a task, so a timer's task catches the panic itself, and the
//!   `request` that ran out of time raises it.
//! - The original asks the gate once before a request; the port asks again after the wait and once
//!   more under the state lock.
//! - A request that waited at the gate can be sent before the listeners of the same `ready` frame
//!   have run, and they may count it as open; the original sends it after them. A DEBT FOR CALLERS: a listener of the `ready`
//!   frame must not rely on running before a freed request is sent; whoever ports a caller that
//!   relies on it says so first.
//! - A FAULT OF THE ORIGINAL (rows `a-limit-during-a-send` and `a-cancel-during-a-send`): a request
//!   that ends while its send is still awaited rejects a promise that nobody holds, and node ends
//!   the process over it. The port answers that error when the send returns and ends nothing.
//! - A limit is taken as it is given; node makes 0, or more than 2147483647 ms, one of 1 ms (read,
//!   not probed).
//! - The transport hands on typed messages, so the original's checks of an unknown value have no
//!   counterpart.
//!
//! No Debug: the client, the options of a request, [`ZCodeProtocolClientError`] and
//! [`ZCodeProtocolRequestError`]. Parameters, answers and an error's data are free payload.
//!
//! Proven by the rows of lanes/t26/zcode_protocol_client_probe.out, the cases of the original's own
//! test among them (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::any::Any;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Serialize, Serializer};
use serde_json::Value;
use zc_json::Maybe;
use zc_rpc::foundation::{Disposable, Emitter, Event, IDisposable};
use zc_rt::clock::Scheduled;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_schema::Schema;
use zc_shared::database_startup::DatabaseStartupErrorCode;
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol::ZCodeStorageStartupPhase;
use zc_shared::zcode_protocol::index::{
    ZCodeProtocolError, ZCodeProtocolErrorBody, ZCodeProtocolMessage, ZCodeProtocolMethod,
    ZCodeProtocolNotification, ZCodeProtocolRequest, ZCodeProtocolRequestId, ZCodeProtocolResponse,
};
use zc_shared::zcode_protocol::trace::ZCodeProtocolTrace;
use zc_shared::zcode_protocol_v4::transport::V4Method;

use super::zcode_protocol_transport::{ZCodeProtocolTransport, ZCodeProtocolTransportKind};
use super::zcode_storage_startup_gate::{ZCodeStorageStartupError, ZCodeStorageStartupGate};

/// The limit of a request that names none.
pub const DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS: u64 = 3 * 60_000;

/// A method the client can send: one of the old protocol or one of version 4, which stand side by
/// side for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeProtocolClientMethod {
    Protocol(ZCodeProtocolMethod),
    V4(V4Method),
}

impl ZCodeProtocolClientMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            ZCodeProtocolClientMethod::Protocol(method) => method.as_str(),
            ZCodeProtocolClientMethod::V4(method) => method.as_str(),
        }
    }
}

impl From<ZCodeProtocolMethod> for ZCodeProtocolClientMethod {
    fn from(method: ZCodeProtocolMethod) -> Self {
        ZCodeProtocolClientMethod::Protocol(method)
    }
}

impl From<V4Method> for ZCodeProtocolClientMethod {
    fn from(method: V4Method) -> Self {
        ZCodeProtocolClientMethod::V4(method)
    }
}

impl Serialize for ZCodeProtocolClientMethod {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// What a client is made with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ZCodeProtocolClientOptions {
    /// Whether requests wait from the beginning until the agent's database is ready.
    pub require_storage_startup: bool,
    /// The limit of a request that names none, in milliseconds.
    pub request_timeout_ms: Option<u64>,
}

/// A request had no answer within its limit: the connection can no longer be trusted. The owner of
/// the agent's process decides what becomes of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProtocolRequestTimeoutEvent {
    pub method: ZCodeProtocolClientMethod,
    pub request_id: ZCodeProtocolRequestId,
    pub timeout_ms: u64,
}

/// A request's part in the health of the agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ZCodeProtocolRequestLifecycle {
    /// Work: it keeps the agent busy, and its limit says that the agent no longer answers.
    #[default]
    Operation,
    /// A look at the agent: it neither keeps it alive nor counts against it.
    Observation,
}

/// What a request can be given beside its method and its parameters.
#[derive(Clone, Default, PartialEq)]
pub struct ZCodeProtocolClientRequestOptions {
    pub lifecycle: ZCodeProtocolRequestLifecycle,
    pub trace: Option<ZCodeProtocolTrace>,
    /// In milliseconds.
    pub timeout_ms: Option<u64>,
}

/// The error the agent answered.
#[derive(Clone, PartialEq)]
pub struct ZCodeProtocolClientError {
    pub message: String,
    pub code: i64,
    pub data: Maybe<Value>,
}

impl fmt::Display for ZCodeProtocolClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// A request had no answer within its limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeProtocolRequestTimeoutError {
    pub method: ZCodeProtocolClientMethod,
    pub request_id: ZCodeProtocolRequestId,
    pub timeout_ms: u64,
}

impl fmt::Display for ZCodeProtocolRequestTimeoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ZCode Protocol request timed out: {}",
            self.method.as_str()
        )
    }
}

impl std::error::Error for ZCodeProtocolRequestTimeoutError {}

/// Why a request has no result.
#[derive(Clone, PartialEq)]
pub enum ZCodeProtocolRequestError {
    /// The caller's token fired; never shown as a failure.
    Cancelled(CancelReason),
    /// The agent answered an error.
    Answered(ZCodeProtocolClientError),
    TimedOut(ZCodeProtocolRequestTimeoutError),
    /// The agent's database did not start.
    StorageStartup(ZCodeStorageStartupError),
    /// The client or its transport has ended, the send failed, or the schema refused the result.
    Other(SharedError),
}

impl fmt::Display for ZCodeProtocolRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZCodeProtocolRequestError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            ZCodeProtocolRequestError::Answered(error) => error.fmt(f),
            ZCodeProtocolRequestError::TimedOut(error) => error.fmt(f),
            ZCodeProtocolRequestError::StorageStartup(error) => error.fmt(f),
            ZCodeProtocolRequestError::Other(error) => error.fmt(f),
        }
    }
}

impl From<SharedError> for ZCodeProtocolRequestError {
    fn from(error: SharedError) -> Self {
        match error {
            SharedError::Cancelled(reason) => ZCodeProtocolRequestError::Cancelled(reason),
            other => ZCodeProtocolRequestError::Other(other),
        }
    }
}

impl From<ZCodeStorageStartupError> for ZCodeProtocolRequestError {
    fn from(error: ZCodeStorageStartupError) -> Self {
        match error {
            ZCodeStorageStartupError::Cancelled(reason) => {
                ZCodeProtocolRequestError::Cancelled(reason)
            }
            failed => ZCodeProtocolRequestError::StorageStartup(failed),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// How a request ended.
enum Ending {
    Answer(Value),
    Error(ZCodeProtocolRequestError),
    /// A listener panicked on the clock's thread; the request raises it on its own.
    Panicked(Box<dyn Any + Send>),
}

/// Where a request's thread waits for its end.
#[derive(Default)]
struct Slot {
    ending: Mutex<Option<Ending>>,
    settled: Condvar,
}

impl Slot {
    fn settle(&self, ending: Ending) {
        *lock(&self.ending) = Some(ending);
        self.settled.notify_all();
    }

    fn wait(&self) -> Ending {
        let mut ending = lock(&self.ending);
        loop {
            if let Some(ending) = ending.take() {
                return ending;
            }
            ending = self
                .settled
                .wait(ending)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

/// The end of a request that was taken out of the state. The slot is settled when this is dropped:
/// behind the listeners of that step, and also when one of them panics.
struct Settlement {
    slot: Arc<Slot>,
    ending: Option<Ending>,
}

impl Settlement {
    fn new(slot: Arc<Slot>, ending: Ending) -> Self {
        Settlement {
            slot,
            ending: Some(ending),
        }
    }
}

impl Drop for Settlement {
    fn drop(&mut self) {
        if let Some(ending) = self.ending.take() {
            self.slot.settle(ending);
        }
    }
}

/// A request without an answer yet.
struct Open {
    key: i64,
    method: ZCodeProtocolClientMethod,
    observation: bool,
    limit_ms: u64,
    /// None while the start of the database stops the clocks.
    timer: Option<Scheduled>,
    /// Which of its timers is meant: one that runs already cannot be called back.
    turn: u64,
    slot: Arc<Slot>,
}

struct State {
    open: Vec<Open>,
    next_id: i64,
    disposed: bool,
    /// The listeners on the transport.
    handles: Vec<Disposable>,
}

impl State {
    fn operations(&self) -> usize {
        self.open.iter().filter(|open| !open.observation).count()
    }
}

/// What the timers and the listeners on the transport reach by a `Weak`.
struct Shared {
    state: Mutex<State>,
    clock: Arc<dyn Clock>,
    storage_startup: ZCodeStorageStartupGate,
    notifications: Emitter<ZCodeProtocolNotification>,
    requests: Emitter<ZCodeProtocolRequest>,
    timeouts: Emitter<ZCodeProtocolRequestTimeoutEvent>,
    /// Fires when no operation is open any more. The end of an observation does not fire it: a look
    /// at the agent must not prolong its life.
    drained: Emitter<()>,
    closed: Emitter<()>,
    /// Fires when a request is about to wait at the gate.
    #[cfg(test)]
    at_gate: Emitter<()>,
}

impl Shared {
    fn assert_not_disposed(&self) -> Result<(), SharedError> {
        if lock(&self.state).disposed {
            return Err(SharedError::message("ZCode Protocol client is disposed"));
        }
        Ok(())
    }

    /// Only queues; it is called under the state lock.
    fn timer(self: &Arc<Self>, key: i64, turn: u64, limit_ms: u64) -> Scheduled {
        let shared = Arc::downgrade(self);
        self.clock.schedule(
            Duration::from_millis(limit_ms),
            Box::new(move || {
                if let Some(shared) = shared.upgrade() {
                    shared.expire(key, turn);
                }
            }),
        )
    }

    /// Waits until the database is ready, then opens the request and starts its limit in one step.
    fn open(
        self: &Arc<Self>,
        method: ZCodeProtocolClientMethod,
        options: &ZCodeProtocolClientRequestOptions,
        limit_ms: u64,
        cancel: &CancelToken,
    ) -> Result<(i64, Arc<Slot>), ZCodeProtocolRequestError> {
        loop {
            self.assert_not_disposed()?;
            if self.storage_startup.is_waiting() {
                #[cfg(test)]
                self.at_gate.fire(&());
                self.storage_startup.wait(cancel)?;
                self.assert_not_disposed()?;
            }
            if let Some(reason) = cancel.reason() {
                return Err(ZCodeProtocolRequestError::Cancelled(reason));
            }
            let mut state = lock(&self.state);
            if state.disposed || self.storage_startup.is_waiting() {
                continue;
            }
            let key = state.next_id;
            state.next_id += 1;
            let slot = Arc::new(Slot::default());
            state.open.push(Open {
                key,
                method,
                observation: options.lifecycle == ZCodeProtocolRequestLifecycle::Observation,
                limit_ms,
                timer: Some(self.timer(key, 0, limit_ms)),
                turn: 0,
                slot: Arc::clone(&slot),
            });
            return Ok((key, slot));
        }
    }

    fn is_open(&self, key: i64) -> bool {
        lock(&self.state).open.iter().any(|open| open.key == key)
    }

    /// Takes a request out of the state: whoever gets it settles it. With it comes whether its end
    /// leaves no operation open. A `turn` that is no longer meant gets nothing.
    fn take(&self, key: i64, turn: Option<u64>) -> Option<(Open, bool)> {
        let mut state = lock(&self.state);
        let index = state
            .open
            .iter()
            .position(|open| open.key == key && turn.is_none_or(|turn| open.turn == turn))?;
        let open = state.open.remove(index);
        let drained = !open.observation && state.operations() == 0 && !state.disposed;
        Some((open, drained))
    }

    /// Ends one request, unless something else has ended it.
    fn end(&self, key: i64, ending: Ending) {
        let Some((open, drained)) = self.take(key, None) else {
            return;
        };
        drop(open.timer);
        let _settlement = Settlement::new(open.slot, ending);
        if drained {
            self.drained.fire(&());
        }
    }

    /// Ends every request. The slots are settled when the answer is dropped.
    fn end_all(&self, error: &ZCodeProtocolRequestError) -> Vec<Settlement> {
        let mut state = lock(&self.state);
        let drained = state.operations() > 0 && !state.disposed;
        let open = std::mem::take(&mut state.open);
        drop(state);
        let settlements = open
            .into_iter()
            .map(|open| Settlement::new(open.slot, Ending::Error(error.clone())))
            .collect();
        if drained {
            self.drained.fire(&());
        }
        settlements
    }

    /// A request had no answer within its limit. An agent whose process lives but no longer answers
    /// would let every later request run out of time too, so the owner is told; not so for an
    /// observation, whose short limit only says that there is no data this time.
    fn expire(&self, key: i64, turn: u64) {
        let Some((open, drained)) = self.take(key, Some(turn)) else {
            return;
        };
        drop(open.timer);
        let request_id = ZCodeProtocolRequestId::Number(key);
        let error = ZCodeProtocolRequestTimeoutError {
            method: open.method,
            request_id: request_id.clone(),
            timeout_ms: open.limit_ms,
        };
        let ending = Ending::Error(ZCodeProtocolRequestError::TimedOut(error));
        let mut settlement = Settlement::new(open.slot, ending);
        let fired = catch_unwind(AssertUnwindSafe(|| {
            if drained {
                self.drained.fire(&());
            }
            if !open.observation {
                self.timeouts.fire(&ZCodeProtocolRequestTimeoutEvent {
                    method: open.method,
                    request_id,
                    timeout_ms: open.limit_ms,
                });
            }
        }));
        if let Err(panic) = fired {
            settlement.ending = Some(Ending::Panicked(panic));
        }
    }

    fn receive(self: &Arc<Self>, message: &ZCodeProtocolMessage) {
        match message {
            ZCodeProtocolMessage::Response(ZCodeProtocolResponse { id, result }) => {
                if let Some(key) = key_of(id) {
                    self.end(key, Ending::Answer(result.clone()));
                }
            }
            ZCodeProtocolMessage::Error(ZCodeProtocolError { id, error }) => {
                if let Some(key) = key_of(id) {
                    let error = ZCodeProtocolRequestError::Answered(ZCodeProtocolClientError {
                        message: error.message.clone(),
                        code: error.code,
                        data: error.data.clone(),
                    });
                    self.end(key, Ending::Error(error));
                }
            }
            ZCodeProtocolMessage::Request(request) => self.requests.fire(request),
            ZCodeProtocolMessage::Notification(notification) => {
                let mut _ended = Vec::new();
                if notification.method == "startup/storageState" {
                    let params = notification.params.value_ref().unwrap_or(&Value::Null);
                    if self.storage_startup.accept(params) {
                        _ended = self.follow_startup();
                    }
                }
                self.notifications.fire(notification);
            }
        }
    }

    /// An agent that was started by the user's own command cannot say beforehand that its database
    /// starts, so requests can be on their way when its first frame comes. A frame that is taken
    /// stops their clocks, and `ready` starts them anew; behind the end of the start no frame is
    /// taken, so none can prolong a request again.
    fn follow_startup(self: &Arc<Self>) -> Vec<Settlement> {
        let Some(startup) = self.storage_startup.snapshot() else {
            return Vec::new();
        };
        if startup.phase == ZCodeStorageStartupPhase::Failed {
            // The schema refuses a failed frame without a code.
            let code = startup
                .error_code
                .unwrap_or(DatabaseStartupErrorCode::SqlFailed);
            return self.end_all(&ZCodeStorageStartupError::Failed(code).into());
        }
        let ready = startup.phase == ZCodeStorageStartupPhase::Ready;
        let mut stopped = Vec::new();
        let mut state = lock(&self.state);
        for open in &mut state.open {
            open.turn += 1;
            let timer = ready.then(|| self.timer(open.key, open.turn, open.limit_ms));
            stopped.push(std::mem::replace(&mut open.timer, timer));
        }
        drop(state);
        drop(stopped);
        Vec::new()
    }

    /// The transport has closed.
    fn close(&self, reason: Option<&str>) {
        self.storage_startup.dispose();
        let suffix = reason
            .filter(|reason| !reason.is_empty())
            .map(|reason| format!(": {reason}"))
            .unwrap_or_default();
        let error = SharedError::message(format!("ZCode agent transport closed{suffix}"));
        let _ended = self.end_all(&error.into());
        self.closed.fire(&());
    }

    /// Marks the client as disposed and gives back what it holds. None when it was disposed before;
    /// else the open requests, which are settled when the answer is dropped.
    fn dispose(&self) -> Option<Vec<Settlement>> {
        let mut state = lock(&self.state);
        if std::mem::replace(&mut state.disposed, true) {
            return None;
        }
        let handles = std::mem::take(&mut state.handles);
        drop(state);
        let ended = self.end_all(&SharedError::message("ZCode Protocol client disposed").into());
        for handle in handles {
            handle.dispose();
        }
        self.storage_startup.dispose();
        self.notifications.dispose();
        self.requests.dispose();
        self.timeouts.dispose();
        self.drained.dispose();
        self.closed.dispose();
        Some(ended)
    }
}

/// The key of the request an answer names. An id that is a text counts when it is the number as the
/// original writes it.
fn key_of(id: &ZCodeProtocolRequestId) -> Option<i64> {
    match id {
        ZCodeProtocolRequestId::Number(key) => Some(*key),
        ZCodeProtocolRequestId::String(text) => text
            .parse()
            .ok()
            .filter(|key: &i64| key.to_string() == *text),
    }
}

/// The client of one connection to the agent.
pub struct ZCodeProtocolClient {
    transport: Arc<dyn ZCodeProtocolTransport>,
    request_timeout_ms: u64,
    shared: Arc<Shared>,
}

impl ZCodeProtocolClient {
    pub fn new(
        transport: Arc<dyn ZCodeProtocolTransport>,
        options: ZCodeProtocolClientOptions,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                open: Vec::new(),
                next_id: 1,
                disposed: false,
                handles: Vec::new(),
            }),
            storage_startup: ZCodeStorageStartupGate::new(
                options.require_storage_startup,
                None,
                Arc::clone(&clock),
            ),
            clock,
            notifications: Emitter::new(),
            requests: Emitter::new(),
            timeouts: Emitter::new(),
            drained: Emitter::new(),
            closed: Emitter::new(),
            #[cfg(test)]
            at_gate: Emitter::new(),
        });
        let (receiver, closer) = (Arc::downgrade(&shared), Arc::downgrade(&shared));
        let handles = vec![
            transport.on_message().listen(move |message| {
                if let Some(shared) = receiver.upgrade() {
                    shared.receive(message);
                }
            }),
            transport.on_close().listen(move |event| {
                if let Some(shared) = closer.upgrade() {
                    shared.close(event.reason.as_deref());
                }
            }),
        ];
        lock(&shared.state).handles = handles;
        ZCodeProtocolClient {
            transport,
            request_timeout_ms: options
                .request_timeout_ms
                .unwrap_or(DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS),
            shared,
        }
    }

    pub fn storage_startup(&self) -> &ZCodeStorageStartupGate {
        &self.shared.storage_startup
    }

    /// Whether the client is disposed. Whoever keeps a client asks before using it again: a request
    /// of a disposed client fails at once.
    pub fn is_disposed(&self) -> bool {
        lock(&self.shared.state).disposed
    }

    pub fn on_notification(&self) -> Event<ZCodeProtocolNotification> {
        self.shared.notifications.event()
    }

    pub fn on_request(&self) -> Event<ZCodeProtocolRequest> {
        self.shared.requests.event()
    }

    pub fn on_request_timeout(&self) -> Event<ZCodeProtocolRequestTimeoutEvent> {
        self.shared.timeouts.event()
    }

    /// Fires when no operation is open any more.
    pub fn on_pending_requests_drained(&self) -> Event<()> {
        self.shared.drained.event()
    }

    pub fn on_close(&self) -> Event<()> {
        self.shared.closed.event()
    }

    /// How many requests have no answer yet.
    pub fn pending_request_count(&self) -> usize {
        lock(&self.shared.state).open.len()
    }

    /// How many of them are operations.
    pub fn pending_operation_request_count(&self) -> usize {
        lock(&self.shared.state).operations()
    }

    pub fn transport_kind(&self) -> ZCodeProtocolTransportKind {
        self.transport.kind()
    }

    /// Sends a request and blocks until it has ended. Its limit starts once the agent's database is
    /// ready. A request that is cancelled before it is sent never reaches the agent, which would
    /// else work for a caller that has gone.
    pub fn request(
        &self,
        method: ZCodeProtocolClientMethod,
        params: Maybe<Value>,
        result_schema: Option<&Schema>,
        options: ZCodeProtocolClientRequestOptions,
        cancel: &CancelToken,
    ) -> Result<Value, ZCodeProtocolRequestError> {
        let limit_ms = options.timeout_ms.unwrap_or(self.request_timeout_ms);
        let (key, slot) = self.shared.open(method, &options, limit_ms, cancel)?;
        let shared = Arc::downgrade(&self.shared);
        let _guard = cancel.on_cancel(move |reason| {
            if let Some(shared) = shared.upgrade() {
                let error = ZCodeProtocolRequestError::Cancelled(reason.clone());
                shared.end(key, Ending::Error(error));
            }
        });
        let mut unsent = None;
        if self.shared.is_open(key) {
            let message = ZCodeProtocolMessage::Request(ZCodeProtocolRequest {
                id: ZCodeProtocolRequestId::Number(key),
                method: method.as_str().to_owned(),
                params,
                trace: options.trace,
            });
            if let Err(error) = self.transport.send(&message) {
                let error = ZCodeProtocolRequestError::from(error);
                self.shared.end(key, Ending::Error(error.clone()));
                unsent = Some(error);
            }
        }
        match (slot.wait(), unsent) {
            (Ending::Panicked(panic), _) => resume_unwind(panic),
            // The original answers the send's error also behind an end that came before it.
            (_, Some(error)) | (Ending::Error(error), None) => Err(error),
            (Ending::Answer(result), None) => match result_schema {
                Some(schema) => Ok(schema.parse(&result).map_err(SharedError::from)?),
                None => Ok(result),
            },
        }
    }

    pub fn notify(
        &self,
        method: ZCodeProtocolClientMethod,
        params: Maybe<Value>,
    ) -> Result<(), SharedError> {
        self.send(ZCodeProtocolMessage::Notification(
            ZCodeProtocolNotification {
                method: method.as_str().to_owned(),
                params,
                trace: None,
            },
        ))
    }

    /// Answers a request of the agent.
    pub fn respond(&self, id: ZCodeProtocolRequestId, result: Value) -> Result<(), SharedError> {
        self.send(ZCodeProtocolMessage::Response(ZCodeProtocolResponse {
            id,
            result,
        }))
    }

    /// Answers a request of the agent with an error.
    pub fn respond_error(
        &self,
        id: ZCodeProtocolRequestId,
        error: ZCodeProtocolErrorBody,
    ) -> Result<(), SharedError> {
        self.send(ZCodeProtocolMessage::Error(ZCodeProtocolError {
            id,
            error,
        }))
    }

    fn send(&self, message: ZCodeProtocolMessage) -> Result<(), SharedError> {
        self.shared.assert_not_disposed()?;
        self.transport.send(&message)
    }

    /// Disposes the client and waits until the transport has ended, where it offers such a wait.
    pub fn dispose_and_wait(&self) -> Result<(), SharedError> {
        // The open requests end before the wait, not behind it.
        let first = self.shared.dispose().is_some();
        if let Some(ended) = self.transport.dispose_and_wait() {
            return ended;
        }
        if first {
            self.transport.dispose();
        }
        Ok(())
    }
}

impl IDisposable for ZCodeProtocolClient {
    fn dispose(&self) {
        if let Some(_ended) = self.shared.dispose() {
            self.transport.dispose();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier, Condvar, Mutex, MutexGuard, mpsc};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use serde_json::{Map, Value, json};
    use zc_json::Maybe;
    use zc_rpc::foundation::{Emitter, EmitterOptions, Event, IDisposable};
    use zc_rt::clock::FakeClock;
    use zc_rt::{CancelReason, CancelToken};
    use zc_schema::{boolean, object};
    use zc_shared::errors::SharedError;
    use zc_shared::zcode_protocol::index::{
        ZCodeProtocolErrorBody, ZCodeProtocolMessage, ZCodeProtocolMethod, ZCodeProtocolRequestId,
    };
    use zc_shared::zcode_protocol::trace::ZCodeProtocolTrace;
    use zc_shared::zcode_protocol_v4::transport::V4Method;

    use super::{
        DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS, ZCodeProtocolClient, ZCodeProtocolClientMethod,
        ZCodeProtocolClientOptions, ZCodeProtocolClientRequestOptions, ZCodeProtocolRequestError,
        ZCodeProtocolRequestLifecycle,
    };
    use crate::zcode_agent::zcode_protocol_transport::{
        ZCodeProtocolTransport, ZCodeProtocolTransportClosedEvent, ZCodeProtocolTransportKind,
    };

    const RECORD: &str = include_str!("../../../../lanes/t26/zcode_protocol_client_probe.out");
    /// No wait of a test is longer.
    const LIMIT: Duration = Duration::from_secs(10);

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What has happened, and a way to wait for it.
    #[derive(Default)]
    struct Journal {
        seen: Mutex<Seen>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct Seen {
        /// Sent messages, events and calls of the transport's end, in their order.
        log: Vec<Value>,
        /// The calls that ended, by name.
        ends: Vec<(String, Value)>,
        /// How often a request came to wait at the gate.
        at_gate: usize,
    }

    impl Seen {
        fn sent(&self) -> usize {
            let sent = self.log.iter().filter(|entry| entry.get("sent").is_some());
            sent.count()
        }
    }

    impl Journal {
        fn change(&self, change: impl FnOnce(&mut Seen)) {
            change(&mut lock(&self.seen));
            self.changed.notify_all();
        }

        fn note(&self, entry: Value) {
            self.change(|seen| seen.log.push(entry));
        }

        fn end(&self, name: &str, end: Value) {
            self.change(|seen| seen.ends.push((name.to_owned(), end)));
        }

        /// Whether it came to that within the limit.
        fn wait(&self, done: impl Fn(&Seen) -> bool) -> bool {
            let seen = lock(&self.seen);
            let (_seen, limit) = self
                .changed
                .wait_timeout_while(seen, LIMIT, |seen| !done(seen))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            !limit.timed_out()
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Sending {
        Works,
        Fails,
        Held,
    }

    struct Pipe {
        sending: Sending,
        /// Goes up when the held sends are released.
        round: u64,
        broken: bool,
    }

    /// The transport's double. It keeps what it is given and counts its events that are listened to.
    struct Double {
        journal: Arc<Journal>,
        messages: Emitter<ZCodeProtocolMessage>,
        closes: Emitter<ZCodeProtocolTransportClosedEvent>,
        listened: Arc<AtomicUsize>,
        pipe: Mutex<Pipe>,
        released: Condvar,
        /// None where it offers no wait for its end, else whether that wait works.
        waits: Option<bool>,
        /// Where its next `dispose` is held.
        on_dispose: Mutex<Option<Arc<Latch>>>,
    }

    fn counted<T: 'static>(listened: &Arc<AtomicUsize>) -> Emitter<T> {
        let (first, last) = (Arc::clone(listened), Arc::clone(listened));
        Emitter::with_options(EmitterOptions {
            on_will_add_first_listener: Some(Box::new(move || {
                first.fetch_add(1, Ordering::SeqCst);
            })),
            on_did_remove_last_listener: Some(Box::new(move || {
                last.fetch_sub(1, Ordering::SeqCst);
            })),
        })
    }

    impl Double {
        fn new(waits: Option<bool>) -> Self {
            let listened = Arc::new(AtomicUsize::new(0));
            Double {
                journal: Arc::default(),
                messages: counted(&listened),
                closes: counted(&listened),
                listened,
                pipe: Mutex::new(Pipe {
                    sending: Sending::Works,
                    round: 0,
                    broken: false,
                }),
                released: Condvar::new(),
                waits,
                on_dispose: Mutex::new(None),
            }
        }

        fn release(&self, broken: bool) {
            let mut pipe = lock(&self.pipe);
            pipe.round += 1;
            pipe.broken = broken;
            drop(pipe);
            self.released.notify_all();
        }
    }

    impl IDisposable for Double {
        fn dispose(&self) {
            self.journal.note(json!({ "transport": "dispose" }));
            let latch = lock(&self.on_dispose).take();
            if let Some(latch) = latch {
                latch.hold();
            }
        }
    }

    /// A place where a thread is held until the test lets it go on.
    #[derive(Default)]
    struct Latch {
        /// Whether a thread has come, and whether the way is open.
        state: Mutex<(bool, bool)>,
        changed: Condvar,
    }

    impl Latch {
        fn hold(&self) {
            lock(&self.state).0 = true;
            self.changed.notify_all();
            assert!(self.wait(|state| state.1), "a latch is never opened");
        }

        fn open(&self) {
            lock(&self.state).1 = true;
            self.changed.notify_all();
        }

        fn wait(&self, done: impl Fn(&(bool, bool)) -> bool) -> bool {
            let (_state, limit) = self
                .changed
                .wait_timeout_while(lock(&self.state), LIMIT, |state| !done(state))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            !limit.timed_out()
        }

        /// Whether a thread has come within the limit.
        fn is_reached(&self) -> bool {
            self.wait(|state| state.0)
        }
    }

    impl ZCodeProtocolTransport for Double {
        fn kind(&self) -> ZCodeProtocolTransportKind {
            ZCodeProtocolTransportKind::Memory
        }

        fn on_message(&self) -> Event<ZCodeProtocolMessage> {
            self.messages.event()
        }

        fn on_close(&self) -> Event<ZCodeProtocolTransportClosedEvent> {
            self.closes.event()
        }

        fn send(&self, message: &ZCodeProtocolMessage) -> Result<(), SharedError> {
            let pipe = lock(&self.pipe);
            let round = pipe.round;
            let sent = serde_json::to_value(message).expect("a message is JSON");
            self.journal.note(json!({ "sent": sent }));
            let broken = match pipe.sending {
                Sending::Works => false,
                Sending::Fails => true,
                Sending::Held => {
                    let (pipe, limit) = self
                        .released
                        .wait_timeout_while(pipe, LIMIT, |pipe| pipe.round == round)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    pipe.broken || limit.timed_out()
                }
            };
            if broken {
                return Err(SharedError::message("the pipe is broken"));
            }
            Ok(())
        }

        fn dispose_and_wait(&self) -> Option<Result<(), SharedError>> {
            let works = self.waits?;
            self.journal.note(json!({ "transport": "disposeAndWait" }));
            Some(if works {
                Ok(())
            } else {
                Err(SharedError::message("the transport did not end"))
            })
        }
    }

    fn shared_error(error: &SharedError) -> Value {
        match error {
            SharedError::Cancelled(_) => json!({ "cancelled": true }),
            SharedError::Error { name, message } => json!({ "name": name, "message": message }),
            SharedError::Schema(error) => {
                let issues = error.issues_json();
                let issues: Vec<Value> = issues
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|issue| json!({ "code": issue["code"], "path": issue["path"] }))
                    .collect();
                json!({ "name": "ZodError", "issues": issues })
            }
            SharedError::Api(_) => json!({ "name": "ApiError" }),
        }
    }

    fn request_error(error: &ZCodeProtocolRequestError) -> Value {
        match error {
            ZCodeProtocolRequestError::Cancelled(_) => json!({ "cancelled": true }),
            ZCodeProtocolRequestError::Answered(answered) => {
                let mut entry = json!({
                    "name": "ZCodeProtocolClientError",
                    "message": answered.to_string(),
                    "code": answered.code,
                });
                match &answered.data {
                    Maybe::Absent => {}
                    Maybe::Null => entry["data"] = Value::Null,
                    Maybe::Value(data) => entry["data"] = data.clone(),
                }
                entry
            }
            ZCodeProtocolRequestError::TimedOut(error) => json!({
                "name": "ZCodeProtocolRequestTimeoutError",
                "message": error.to_string(),
                "method": error.method,
                "requestId": error.request_id,
                "timeoutMs": error.timeout_ms,
            }),
            ZCodeProtocolRequestError::StorageStartup(error) => {
                json!({ "name": "Error", "message": error.to_string() })
            }
            ZCodeProtocolRequestError::Other(error) => shared_error(error),
        }
    }

    fn ended(result: Result<Value, Value>) -> Value {
        match result {
            Ok(value) => json!({ "value": value }),
            Err(error) => json!({ "error": error }),
        }
    }

    fn ended_call(result: Result<(), SharedError>) -> Value {
        ended(match result {
            Ok(()) => Ok(json!("UNDEFINED")),
            Err(error) => Err(shared_error(&error)),
        })
    }

    fn state_of(client: &ZCodeProtocolClient) -> Value {
        json!({
            "pending": client.pending_request_count(),
            "operations": client.pending_operation_request_count(),
            "disposed": client.is_disposed(),
        })
    }

    fn method_of(step: &Value) -> ZCodeProtocolClientMethod {
        let name = step["method"].as_str().expect("a step names its method");
        let old = ZCodeProtocolMethod::ALL.iter().find(|m| m.as_str() == name);
        let new = V4Method::ALL.iter().find(|m| m.as_str() == name);
        match (old, new) {
            (Some(method), _) => (*method).into(),
            (None, Some(method)) => (*method).into(),
            (None, None) => panic!("no such method"),
        }
    }

    fn params_of(step: &Value) -> Maybe<Value> {
        match step.get("params") {
            None => Maybe::Absent,
            Some(Value::Null) => Maybe::Null,
            Some(params) => Maybe::Value(params.clone()),
        }
    }

    fn id_of(step: &Value) -> ZCodeProtocolRequestId {
        serde_json::from_value(step["id"].clone()).expect("a step's id")
    }

    /// A step that is one call of the client but `request`; None for any other step.
    fn call(client: &ZCodeProtocolClient, step: &Value) -> Option<Result<(), SharedError>> {
        match step["do"].as_str() {
            Some("notify") => Some(client.notify(method_of(step), params_of(step))),
            Some("respond") => Some(client.respond(id_of(step), step["result"].clone())),
            Some("respondError") => {
                let error: ZCodeProtocolErrorBody =
                    serde_json::from_value(step["error"].clone()).expect("a step's error");
                Some(client.respond_error(id_of(step), error))
            }
            Some("disposeAndWait") => Some(client.dispose_and_wait()),
            _ => None,
        }
    }

    type Reactions = Arc<Mutex<HashMap<String, Vec<Value>>>>;

    /// One client over the doubles, with a listener on each of its events.
    struct World {
        client: Arc<ZCodeProtocolClient>,
        transport: Arc<Double>,
        journal: Arc<Journal>,
        clock: FakeClock,
        reactions: Reactions,
        tokens: HashMap<String, CancelToken>,
        /// Each with a channel that closes when it ends.
        threads: Vec<(JoinHandle<()>, mpsc::Receiver<()>)>,
    }

    impl World {
        fn new(options: ZCodeProtocolClientOptions, waits: Option<bool>) -> Self {
            let transport = Arc::new(Double::new(waits));
            let clock = FakeClock::new(0);
            let client = Arc::new(ZCodeProtocolClient::new(
                transport.clone(),
                options,
                Arc::new(clock.clone()),
            ));
            let world = World {
                journal: transport.journal.clone(),
                client,
                transport,
                clock,
                reactions: Reactions::default(),
                tokens: HashMap::new(),
                threads: Vec::new(),
            };
            world.listen(&world.client.on_notification(), "notification", |value| {
                serde_json::to_value(value).ok()
            });
            world.listen(&world.client.on_request(), "request", |value| {
                serde_json::to_value(value).ok()
            });
            world.listen(&world.client.on_request_timeout(), "timeout", |value| {
                serde_json::to_value(value).ok()
            });
            world.listen(
                &world.client.on_pending_requests_drained(),
                "drained",
                |()| None,
            );
            world.listen(&world.client.on_close(), "close", |()| None);
            let journal = world.journal.clone();
            world.client.shared.at_gate.event().listen(move |()| {
                journal.change(|seen| seen.at_gate += 1);
            });
            world
        }

        fn listen<T: 'static>(
            &self,
            event: &Event<T>,
            kind: &'static str,
            value_of: impl Fn(&T) -> Option<Value> + Send + Sync + 'static,
        ) {
            let client = Arc::downgrade(&self.client);
            let journal = self.journal.clone();
            let reactions = self.reactions.clone();
            event.listen(move |value| {
                let Some(client) = client.upgrade() else {
                    return;
                };
                let mut entry = json!({ "event": kind, "state": state_of(&client) });
                if let Some(value) = value_of(value) {
                    entry["value"] = value;
                }
                journal.note(entry);
                let steps = lock(&reactions).remove(kind).unwrap_or_default();
                for step in &steps {
                    match call(&client, step) {
                        Some(result) => journal.end(name_of(step), ended_call(result)),
                        None => client.dispose(),
                    }
                }
            });
        }

        fn request(
            &mut self,
            name: &str,
            step: &Value,
            options: ZCodeProtocolClientRequestOptions,
        ) {
            let cancel = CancelToken::new();
            if step["aborted"] == true {
                cancel.cancel(stopped());
            }
            self.tokens.insert(name.to_owned(), cancel.clone());
            let (client, journal) = (self.client.clone(), self.journal.clone());
            let (method, params, name) = (method_of(step), params_of(step), name.to_owned());
            let checked = step["schema"] == true;
            self.spawn(move || {
                let schema = object([("ok", boolean())]);
                let result =
                    client.request(method, params, checked.then_some(&schema), options, &cancel);
                let result = result.map_err(|error| request_error(&error));
                journal.end(&name, ended(result));
            });
        }

        fn spawn(&mut self, work: impl FnOnce() + Send + 'static) {
            let (done, end) = mpsc::channel::<()>();
            let thread = thread::spawn(move || {
                // Dropped when the work has returned or panicked.
                let _done = done;
                work();
            });
            self.threads.push((thread, end));
        }

        /// Waits for a thread of the world within the limit. The answer is its panic.
        fn join((thread, end): (JoinHandle<()>, mpsc::Receiver<()>)) -> thread::Result<()> {
            let ended = end.recv_timeout(LIMIT);
            assert!(
                ended != Err(mpsc::RecvTimeoutError::Timeout),
                "a thread does not end"
            );
            thread.join()
        }

        fn take(&mut self, step: &Value) {
            match step["do"].as_str().expect("a step says what it does") {
                "new" => {}
                "request" => {
                    let options = ZCodeProtocolClientRequestOptions {
                        lifecycle: if step["options"]["lifecycle"] == "observation" {
                            ZCodeProtocolRequestLifecycle::Observation
                        } else {
                            ZCodeProtocolRequestLifecycle::Operation
                        },
                        trace: step["options"].get("trace").map(|trace| {
                            serde_json::from_value::<ZCodeProtocolTrace>(trace.clone())
                                .expect("a step's trace")
                        }),
                        timeout_ms: step["options"]["timeoutMs"].as_u64(),
                    };
                    self.request(name_of(step), step, options);
                }
                "message" => {
                    let message = serde_json::from_value(step["message"].clone());
                    self.transport
                        .messages
                        .fire(&message.expect("a step's message"));
                }
                "close" => self
                    .transport
                    .closes
                    .fire(&ZCodeProtocolTransportClosedEvent {
                        reason: step["event"]["reason"].as_str().map(str::to_owned),
                        ..Default::default()
                    }),
                "tick" => {
                    let ms = step["ms"].as_u64().expect("a step's milliseconds");
                    self.clock.advance(Duration::from_millis(ms));
                }
                "abort" => {
                    self.tokens[name_of(step)].cancel(stopped());
                }
                "send" => {
                    lock(&self.transport.pipe).sending = match step["how"].as_str() {
                        Some("fail") => Sending::Fails,
                        Some("hold") => Sending::Held,
                        _ => Sending::Works,
                    };
                }
                "release" => self.transport.release(step["fail"] == true),
                "react" => {
                    let steps = step["steps"].as_array().cloned().unwrap_or_default();
                    let kind = step["to"].as_str().unwrap_or_default().to_owned();
                    lock(&self.reactions).insert(kind, steps);
                }
                "dispose" => self.client.dispose(),
                _ => {
                    let result = call(&self.client, step).expect("a known step");
                    self.journal.end(name_of(step), ended_call(result));
                }
            }
        }

        /// Ends the client and every thread of the world. The answer is how many events of the
        /// transport are still listened to and how many timers are left on the clock.
        fn finish(self) -> (usize, usize) {
            self.client.dispose();
            self.transport.release(true);
            for thread in self.threads {
                World::join(thread).expect("a thread of the world");
            }
            let listeners = self.transport.listened.load(Ordering::SeqCst);
            (listeners, self.clock.pending_tasks())
        }
    }

    fn name_of(step: &Value) -> &str {
        step["name"].as_str().unwrap_or_default()
    }

    fn stopped() -> CancelReason {
        CancelReason::Shutdown
    }

    fn options_of(step: &Value) -> ZCodeProtocolClientOptions {
        ZCodeProtocolClientOptions {
            require_storage_startup: step["options"]["requireStorageStartup"] == true,
            request_timeout_ms: step["options"]["requestTimeoutMs"].as_u64(),
        }
    }

    /// Plays one script; the error names the first step that differs and in what.
    fn play(row: &Value) -> Result<(), String> {
        let answers = row["answers"].as_array().expect("a script has answers");
        let first = &answers[0]["step"];
        let waits = first.get("waits").map(|waits| waits == "ok");
        let mut world = World::new(options_of(first), waits);
        let mut failed = None;
        for (index, answer) in answers.iter().enumerate() {
            let step = &answer["step"];
            let mut log: Vec<Value> = Vec::new();
            let mut ends: Vec<(String, Value)> = Vec::new();
            for entry in answer["log"].as_array().expect("a step has a log") {
                if let Some(name) = entry.get("ended").and_then(Value::as_str) {
                    let mut end: Map<String, Value> =
                        entry.as_object().cloned().unwrap_or_default();
                    end.remove("ended");
                    ends.push((name.to_owned(), Value::Object(end)));
                } else if entry.get("unhandled").is_none() {
                    // What nobody handles ends the original's process; the port has no such notion.
                    log.push(entry.clone());
                }
            }
            ends.sort_by(|a, b| a.0.cmp(&b.0));
            let sent = log.iter().filter(|e| e.get("sent").is_some()).count();
            let waits_at_gate = step["do"] == "request" && sent == 0 && ends.is_empty();
            world.take(step);
            let came = world.journal.wait(|seen| {
                let all = seen.ends.len() >= ends.len()
                    && seen.sent() >= sent
                    && (!waits_at_gate || seen.at_gate > 0);
                let ended = seen.ends.iter().any(|(name, _)| name == name_of(step));
                all || (step["do"] == "request" && ended)
            });
            let mut seen = std::mem::take(&mut *lock(&world.journal.seen));
            // A `ready` frame frees the requests at the gate, and on their own threads they can be
            // sent before that frame's listeners have run (header, Differences). So in the steps
            // that hand on a frame of the start, and in no other, the sent messages are compared
            // apart from the events, each in its own order. Where such a step sends a request, its
            // listeners may count that request already, so what they counted is not compared: step 4
            // of `requests-wait-for-the-database`, step 6 of `a-first-frame-stops-the-clocks`.
            if step["message"]["method"] == "startup/storageState" {
                for log in [&mut seen.log, &mut log] {
                    log.sort_by_key(|entry| entry.get("sent").is_some());
                    for state in log.iter_mut().filter_map(|entry| entry.get_mut("state")) {
                        if sent > 0 {
                            state["pending"] = Value::Null;
                            state["operations"] = Value::Null;
                        }
                    }
                }
            }
            let mut seen_ends = seen.ends;
            seen_ends.sort_by(|a, b| a.0.cmp(&b.0));
            let part = if !came {
                "what it waits for"
            } else if seen.log != log {
                "the log"
            } else if seen_ends != ends {
                "the ended calls"
            } else if state_of(&world.client) != answer["state"] {
                "the state"
            } else {
                continue;
            };
            failed = Some(format!("{} step {index}: {part}", row["name"]));
            break;
        }
        let left = world.finish();
        if failed.is_none() && left != (0, 0) {
            failed = Some(format!("{} leaves listeners or timers", row["name"]));
        }
        failed.map_or(Ok(()), Err)
    }

    #[test]
    fn the_scripts_of_the_original() {
        let scripts = rows("script");
        assert!(!scripts.is_empty());
        let failed: Vec<String> = scripts.iter().filter_map(|row| play(row).err()).collect();
        assert!(
            failed.is_empty(),
            "{} of {} scripts: {}",
            failed.len(),
            scripts.len(),
            failed.join("; ")
        );
    }

    /// What can end a request.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum End {
        Answer,
        Limit,
        Cancel,
        Dispose,
        Close,
    }

    const ENDS: [End; 5] = [
        End::Answer,
        End::Limit,
        End::Cancel,
        End::Dispose,
        End::Close,
    ];

    impl End {
        /// How the request `a` of [`with_a_request`] ends by it.
        fn of_the_request(self) -> Value {
            let error = |message: &str| json!({ "error": { "name": "Error", "message": message } });
            match self {
                End::Answer => json!({ "value": "answer" }),
                End::Limit => json!({ "error": {
                    "name": "ZCodeProtocolRequestTimeoutError",
                    "message": "ZCode Protocol request timed out: session/read",
                    "method": "session/read",
                    "requestId": 1,
                    "timeoutMs": 50,
                } }),
                End::Cancel => json!({ "error": { "cancelled": true } }),
                End::Dispose => error("ZCode Protocol client disposed"),
                End::Close => error("ZCode agent transport closed"),
            }
        }
    }

    /// What a thread needs to bring an end.
    #[derive(Clone)]
    struct Ender {
        client: Arc<ZCodeProtocolClient>,
        transport: Arc<Double>,
        clock: FakeClock,
        cancel: CancelToken,
    }

    fn answer(id: i64) -> ZCodeProtocolMessage {
        serde_json::from_value(json!({ "id": id, "result": "answer" })).expect("an answer")
    }

    impl Ender {
        fn bring(&self, end: End) {
            match end {
                End::Answer => self.transport.messages.fire(&answer(1)),
                End::Limit => self.clock.advance(Duration::from_millis(50)),
                End::Cancel => {
                    self.cancel.cancel(stopped());
                }
                End::Dispose => self.client.dispose(),
                End::Close => self
                    .transport
                    .closes
                    .fire(&ZCodeProtocolTransportClosedEvent::default()),
            }
        }
    }

    /// A client whose request `a`, with a limit of 50 ms, is sent and open.
    fn with_a_request() -> (World, Ender) {
        let options = ZCodeProtocolClientOptions {
            request_timeout_ms: Some(50),
            ..Default::default()
        };
        let mut world = World::new(options, Some(true));
        let step = json!({ "method": "session/read" });
        world.request("a", &step, ZCodeProtocolClientRequestOptions::default());
        assert!(world.journal.wait(|seen| seen.sent() == 1), "not sent");
        let ender = Ender {
            client: world.client.clone(),
            transport: world.transport.clone(),
            clock: world.clock.clone(),
            cancel: world.tokens["a"].clone(),
        };
        (world, ender)
    }

    /// The first end is held inside its own listeners, behind its taking the request out; the
    /// second one runs whole meanwhile.
    #[test]
    fn the_first_end_wins_and_settles_behind_its_listeners() {
        let mut failed = Vec::new();
        for first in ENDS {
            for second in ENDS.into_iter().filter(|second| *second != first) {
                let (mut world, ender) = with_a_request();
                let latch = Arc::new(Latch::default());
                if first == End::Dispose {
                    // A client that is disposed fires no drain.
                    *lock(&world.transport.on_dispose) = Some(latch.clone());
                } else {
                    let latch = latch.clone();
                    let drained = world.client.on_pending_requests_drained();
                    drained.listen(move |()| latch.hold());
                }
                let held = ender.clone();
                world.spawn(move || held.bring(first));
                assert!(latch.is_reached(), "{first:?} does not come");
                world.spawn(move || ender.bring(second));
                let thread = world.threads.pop().expect("the second end's thread");
                World::join(thread).expect("the second end");
                let early = !lock(&world.journal.seen).ends.is_empty();
                latch.open();
                let ended = world.journal.wait(|seen| !seen.ends.is_empty());
                let ends = lock(&world.journal.seen).ends.clone();
                let wins = ends.len() == 1 && ends[0].1 == first.of_the_request();
                let open = world.client.pending_request_count();
                if early || !ended || !wins || open != 0 {
                    failed.push(format!("{first:?} then {second:?}"));
                }
                assert_eq!(world.finish(), (0, 0), "{first:?} then {second:?}");
            }
        }
        assert!(failed.is_empty(), "pairs: {}", failed.join(", "));
    }

    #[test]
    fn two_ends_at_once_leave_one_answer() {
        let mut failed = Vec::new();
        for (index, one) in ENDS.into_iter().enumerate() {
            for other in ENDS.into_iter().skip(index + 1) {
                for _round in 0..20 {
                    let (mut world, ender) = with_a_request();
                    let start = Arc::new(Barrier::new(2));
                    for end in [one, other] {
                        let (ender, start) = (ender.clone(), start.clone());
                        world.spawn(move || {
                            start.wait();
                            ender.bring(end);
                        });
                    }
                    let journal = world.journal.clone();
                    let ended = journal.wait(|seen| !seen.ends.is_empty());
                    let open = world.client.pending_request_count();
                    let left = world.finish();
                    let ends = lock(&journal.seen).ends.clone();
                    let one_of_both = ends.len() == 1
                        && [one, other].map(End::of_the_request).contains(&ends[0].1);
                    if !ended || open != 0 || left != (0, 0) || !one_of_both {
                        failed.push(format!("{one:?} with {other:?}"));
                        break;
                    }
                }
            }
        }
        assert!(failed.is_empty(), "pairs: {}", failed.join(", "));
    }

    /// Inside each event a listener sends a request and waits for its answer, which another thread
    /// brings, then notifies, then disposes the client.
    #[test]
    fn a_listener_may_call_the_client_again() {
        for kind in ["notification", "request", "timeout", "drained", "close"] {
            let (mut world, ender) = with_a_request();
            let weak = Arc::downgrade(&world.client);
            let journal = world.journal.clone();
            let once = Mutex::new(true);
            let again = move || {
                if !std::mem::take(&mut *lock(&once)) {
                    return;
                }
                let client = weak.upgrade().expect("the client");
                let result = client.request(
                    ZCodeProtocolMethod::SessionRead.into(),
                    Maybe::Absent,
                    None,
                    ZCodeProtocolClientRequestOptions::default(),
                    &CancelToken::new(),
                );
                journal.end("again", ended(result.map_err(|e| request_error(&e))));
                let told = client.notify(V4Method::ControllerResync.into(), Maybe::Null);
                journal.end("told", ended_call(told));
                client.dispose();
                journal.end("disposed", Value::Null);
            };
            let message = |value: Value| {
                let message = serde_json::from_value(value).expect("a message");
                let transport = world.transport.clone();
                move || transport.messages.fire(&message)
            };
            let client = &world.client;
            let bring: Box<dyn FnOnce() + Send> = match kind {
                "notification" => {
                    client.on_notification().listen(move |_| again());
                    Box::new(message(json!({ "method": "session/event" })))
                }
                "request" => {
                    client.on_request().listen(move |_| again());
                    Box::new(message(json!({ "id": 9, "method": "session/ask" })))
                }
                "timeout" => {
                    client.on_request_timeout().listen(move |_| again());
                    Box::new(move || ender.bring(End::Limit))
                }
                "drained" => {
                    client
                        .on_pending_requests_drained()
                        .listen(move |()| again());
                    Box::new(move || ender.bring(End::Cancel))
                }
                _ => {
                    client.on_close().listen(move |()| again());
                    Box::new(move || ender.bring(End::Close))
                }
            };
            world.spawn(bring);
            let sent = world.journal.wait(|seen| seen.sent() == 2);
            assert!(sent, "{kind}: the request from inside is not sent");
            world.transport.messages.fire(&answer(2));
            let all = |seen: &Seen| seen.ends.len() == 4;
            assert!(world.journal.wait(all), "{kind}: a call does not end");
            let ends = lock(&world.journal.seen).ends.clone();
            let end_of = |name: &str| ends.iter().find(|end| end.0 == name).map(|end| &end.1);
            assert_eq!(
                end_of("again"),
                Some(&json!({ "value": "answer" })),
                "{kind}"
            );
            assert_eq!(
                end_of("told"),
                Some(&json!({ "value": "UNDEFINED" })),
                "{kind}"
            );
            assert_eq!(world.finish(), (0, 0), "{kind}");
        }
    }

    #[test]
    fn dispose_and_wait_leaves_no_timer_and_no_listener() {
        for round in 0..20 {
            let options = ZCodeProtocolClientOptions {
                // Its gate has a timer of its own.
                require_storage_startup: round % 2 == 0,
                request_timeout_ms: Some(50),
            };
            let mut world = World::new(options, Some(true));
            let step = json!({ "method": "session/read" });
            if round % 2 == 1 {
                world.request("a", &step, ZCodeProtocolClientRequestOptions::default());
                assert!(world.journal.wait(|seen| seen.sent() == 1), "not sent");
            }
            assert_eq!(world.clock.pending_tasks(), 1);
            assert_eq!(world.transport.listened.load(Ordering::SeqCst), 2);
            // These race the dispose.
            for name in ["b", "c", "d"] {
                world.request(name, &step, ZCodeProtocolClientRequestOptions::default());
            }
            let result = world.client.dispose_and_wait();
            assert!(result.is_ok(), "the wait fails");
            assert_eq!(world.clock.pending_tasks(), 0, "a timer is left");
            let listened = world.transport.listened.load(Ordering::SeqCst);
            assert_eq!(listened, 0, "a listener is left");
            assert_eq!(world.finish(), (0, 0), "something came behind the end");
        }
    }

    #[test]
    fn a_listener_that_panics_leaves_no_request_open() {
        // On the thread that brings the answer the panic goes to that thread.
        let (world, ender) = with_a_request();
        let drained = world.client.on_pending_requests_drained();
        drained.listen(|()| panic!("a listener's panic"));
        let brought = catch_unwind(AssertUnwindSafe(|| ender.bring(End::Answer)));
        assert!(brought.is_err(), "the panic is swallowed");
        let ended = world.journal.wait(|seen| !seen.ends.is_empty());
        assert!(ended, "the request stays open");
        let ends = lock(&world.journal.seen).ends.clone();
        assert_eq!(ends[0].1, End::Answer.of_the_request());
        assert_eq!(world.finish(), (0, 0));

        // On the clock's thread it is caught and raised in the request.
        let (mut world, ender) = with_a_request();
        let timeouts = world.client.on_request_timeout();
        timeouts.listen(|_| panic!("a listener's panic"));
        let brought = catch_unwind(AssertUnwindSafe(|| ender.bring(End::Limit)));
        assert!(brought.is_ok(), "the clock's thread panics");
        let thread = world.threads.pop().expect("the request's thread");
        let panic = World::join(thread).expect_err("the panic is swallowed");
        assert_eq!(panic.downcast_ref(), Some(&"a listener's panic"));
        assert_eq!(world.finish(), (0, 0));
    }

    #[test]
    fn the_default_limit_is_the_originals() {
        let row = rows("constant").pop().expect("the record holds the row");
        assert_eq!(
            row["DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS"],
            DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS
        );
    }
}
