//! Port of `apps/zcode-cli/packages/adapters/src/browser/index.ts` (444 lines): the managed
//! headless Chromium behind the contract [`BrowserControlPort`]: its launch, one context per
//! session, the generation that a lost browser raises, the abort of a command, the shutdown.
//!
//! WHAT IS MISSING: the default of the option `loadPlaywright`, `loadPlaywrightChromium` of
//! `executable.rs`, which is not ported yet; here the load is always handed in.
//!
//! THREADS. The original has one thread and goes on beside a promise; the port starts a thread
//! where it does so, each named with its kind and the first digits of the browser's id:
//! - `browser launch`: `#launchPromise ??= (async () => ...)()` (line 189), which outlives a
//!   caller that leaves it;
//! - `browser command`: `this.executeSessionCommand(...)` inside `raceWithAbort` (line 98);
//! - `browser close`: each promise that `waitForPromise` gives a limit (lines 149, 167, 174, 263
//!   and 403);
//! - `browser late clean-up`: `void creating.then(...)` (line 137).
//!
//! A context is created on the thread of its first caller, who awaits it without a race (line
//! 272). Every wait goes through [`race_with_abort`]; the limit of a close is a deadline of the
//! clock that is its signal, so a close that answers right at its limit counts as closed.
//!
//! NAMED DIFFERENCE: where the original leaves a promise behind that never settles, the port
//! leaves a thread behind, blocked in the library until the library's child ends;
//! [`zc_rt::registry::live`] names it.
//!
//! THE LOCK. One mutex guards the fields of the original's class. It is never held across a call of
//! the library: where the original asks `isConnected()` between two looks at its fields, the port
//! looks at them again behind the call and starts over when they have changed.
//!
//! THE ORDER OF WAITERS. Two promises have several waiters: the launch (line 231: `list` and every
//! command that finds no browser; `close`, line 175) and the creation of a context (lines 247 and
//! 272: the commands of its session; `closeSession` and `close`, lines 134 and 162). They go on in
//! the order in which they began to wait: a queue stands at both ([`Promised`]), and at the closes
//! that the shutdown starts together (line 166). A waiter holds its turn until its first call that
//! waits is sent, until it waits for something else, or until it is done, whatever way it ends.
//! NAMED DIFFERENCE: behind that first call the order follows the answers of the library; the
//! original's order between two answers that are there at once is not reproduced.
//!
//! TWO COMMANDS OF ONE SESSION run at the same time, as in the original: `execute` (lines 95 to 101)
//! chains nothing, they share only the creation of the context.
//!
//! NAMED DIFFERENCE, lines 233 to 236: the original closes the browser when the signal has fired
//! behind an answer that won the race. It gets there only when the abort comes 6 or 7 microtasks
//! behind the launch's answer (rows of 13 distances). Between threads that cannot be told from an
//! abort that came first, where the original keeps the browser. So the statement
//! `closeBrowserInstance` behind the race has no counterpart here: the port answers
//! [`abort_error`] and leaves the browser open for the other sessions.
//!
//! WHO WAITS FOR A PROMISE WHOSE OWNER ENDS WITHOUT AN ANSWER gets an error and never hangs: a
//! dropped `Resolver` says so to its `Deferred`, and [`Owner`] settles a promise with several
//! waiters when its thread panics.
//!
//! What JavaScript leaves to its garbage collector is disposed here: a browser and a context once
//! they are closed or lost.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use serde_json::{Value, json};
use zc_contracts::interfaces::browser_control_port::{
    BrowserBackendDescriptor, BrowserBackendType, BrowserCommand, BrowserCommandError,
    BrowserCommandResult, BrowserControlExecuteInput, BrowserControlListInput,
    BrowserControlOptionalMethod, BrowserControlPort, BrowserDialog, BrowserErrorCode,
    BrowserErrorSideEffect, BrowserResponseLifecycle, BrowserResponseMeta, BrowserTabSummary,
    BrowserUseFlag, BrowserViewportSize,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_json::Maybe;
use zc_libs::ids::uuid_v4;
use zc_rt::{CancelReason, CancelToken, Clock, Deferred, Resolver, Scheduled, deferred, registry};

use super::descriptor::create_managed_cdp_descriptor;
pub use super::executable::{
    BrowserExecutableResolutionOptions, PlaywrightChromiumModule,
    resolve_installed_browser_executable, validate_explicit_browser_executable,
};
use super::executable::{LibraryListener, LibraryObject, LibraryValue, PlaywrightLibrary};
use super::page_command::execute_managed_page_command;
pub use super::page_command::is_allowed_managed_browser_url;
use super::playwright_command::ok_result;
use super::request::{
    BrowserError, abort_error, classify_error, has_side_effects, race_with_abort,
};
use super::session::{ManagedCdpSession, ManagedCdpTab};
use super::snapshot::{ManagedPage, PageRefs};

/// Loads the library.
pub type LoadPlaywright =
    Arc<dyn Fn() -> Result<PlaywrightChromiumModule, BrowserError> + Send + Sync>;

/// What [`create_managed_cdp_browser_runtime`] is told.
#[derive(Clone)]
pub struct ManagedCdpBrowserRuntimeOptions {
    pub executable: BrowserExecutableResolutionOptions,
    pub close_timeout_ms: Option<f64>,
    pub load_playwright: LoadPlaywright,
    pub clock: Arc<dyn Clock>,
}

/// The port and its end.
pub struct ManagedCdpBrowserRuntime {
    pub browser_control_port: Arc<dyn BrowserControlPort>,
    runtime: Arc<Runtime>,
}

impl ManagedCdpBrowserRuntime {
    /// Cancels what runs and closes the browser; a second call returns at once.
    pub fn close(&self) {
        self.runtime.close();
    }
}

const DEFAULT_BROWSER_CLOSE_TIMEOUT_MS: f64 = 1_500.0;

/// The longest delay of node's timers; a longer one is 1 ms.
const LONGEST_DELAY_MS: f64 = 2_147_483_647.0;

/// What the library answers without a promise: the thread keeps its turn.
const ANSWERED_AT_ONCE: [&str; 14] = [
    "browser",
    "context",
    "defaultValue",
    "executablePath",
    "getByText",
    "isClosed",
    "isConnected",
    "locator",
    "message",
    "nth",
    "pages",
    "type",
    "url",
    "viewportSize",
];

/// The right to go on before the next waiter; it passes on when it is dropped.
type Turn = Resolver<Result<(), BrowserError>>;

thread_local! {
    /// The turn that this thread holds.
    static TURN: RefCell<Option<Turn>> = const { RefCell::new(None) };
}

fn pass_turn() {
    drop(TURN.take());
}

/// Passes the turn on at the end of a scope, whatever way it is left.
struct TurnEnds;

impl Drop for TurnEnds {
    fn drop(&mut self) {
        pass_turn();
    }
}

/// A place in the queue of those that go on together.
#[derive(Default)]
struct Place {
    before: Option<Deferred<Result<(), BrowserError>>>,
    after: Option<Turn>,
}

impl Place {
    /// `count` places in a row, the first of them free.
    fn queue(count: usize) -> Vec<Place> {
        let mut before = None;
        let mut places = Vec::new();
        for _ in 0..count {
            let (after, next) = deferred();
            places.push(Place {
                before: before.replace(next),
                after: Some(after),
            });
        }
        places
    }

    /// Waits until those before have passed their turn on, and holds the next one.
    fn enter(self) {
        if let Some(before) = self.before {
            // It is passed on by being dropped: there is no answer to look at.
            let _ = race_with_abort(before, &CancelToken::new());
        }
        drop(TURN.replace(self.after));
    }
}

/// What one waiter of a [`Promised`] gets.
struct Settled<T> {
    outcome: Result<T, BrowserError>,
    place: Place,
}

type Waiter<T> = Resolver<Result<Settled<T>, BrowserError>>;

/// A promise that several wait for, each with a [`Deferred`] of its own.
enum Promised<T> {
    Pending(Vec<Waiter<T>>),
    Settled(Result<T, BrowserError>),
}

struct Shared<T>(Mutex<Promised<T>>);

impl<T: Clone + Send + 'static> Shared<T> {
    fn new() -> Arc<Shared<T>> {
        Arc::new(Shared(Mutex::new(Promised::Pending(Vec::new()))))
    }

    fn lock(&self) -> MutexGuard<'_, Promised<T>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn then(&self) -> Deferred<Result<Settled<T>, BrowserError>> {
        let (resolver, promise) = deferred();
        match &mut *self.lock() {
            Promised::Pending(waiters) => waiters.push(resolver),
            Promised::Settled(outcome) => resolver.resolve(Ok(Settled {
                outcome: outcome.clone(),
                place: Place::default(),
            })),
        }
        promise
    }

    /// Answers the waiters; the returned turn is the one before theirs.
    fn settle(&self, outcome: Result<T, BrowserError>) -> Option<Turn> {
        let before = std::mem::replace(&mut *self.lock(), Promised::Settled(outcome.clone()));
        let Promised::Pending(waiters) = before else {
            return None;
        };
        let mut places = Place::queue(waiters.len() + 1).into_iter();
        let first = places.next().and_then(|place| place.after);
        for (waiter, place) in waiters.into_iter().zip(places) {
            waiter.resolve(Ok(Settled {
                outcome: outcome.clone(),
                place,
            }));
        }
        first
    }
}

/// `await promise`: the outcome of a promise with several waiters, in this waiter's turn. The outer
/// error is that of the race.
fn await_shared<T: Send + 'static>(
    promise: Deferred<Result<Settled<T>, BrowserError>>,
    signal: &CancelToken,
) -> Result<Result<T, BrowserError>, BrowserError> {
    pass_turn();
    let settled = race_with_abort(promise, signal)?;
    settled.place.enter();
    Ok(settled.outcome)
}

/// The side that settles a [`Shared`]: `forget` runs first (the original's `finally`), and when the
/// owner ends without an outcome its waiters get an error.
struct Owner<T: Clone + Send + 'static> {
    shared: Arc<Shared<T>>,
    forget: Option<Box<dyn FnOnce() + Send>>,
}

impl<T: Clone + Send + 'static> Owner<T> {
    fn settle(&mut self, outcome: Result<T, BrowserError>) -> Option<Turn> {
        if let Some(forget) = self.forget.take() {
            forget();
        }
        self.shared.settle(outcome)
    }
}

impl<T: Clone + Send + 'static> Drop for Owner<T> {
    fn drop(&mut self) {
        if self.forget.is_some() {
            let error = BrowserError::new("The work of the browser ended without an answer");
            drop(self.settle(Err(error)));
        }
    }
}

/// `waitForPromise(promise, timeoutMs)`, begun: the clock runs.
struct Limited<T> {
    promise: Deferred<Result<T, BrowserError>>,
    signal: CancelToken,
    timer: Scheduled,
}

impl<T: Send + 'static> Limited<T> {
    /// The answer, or `None` when the limit came first.
    fn wait(self) -> Option<T> {
        pass_turn();
        let answer = race_with_abort(self.promise, &self.signal);
        drop(self.timer);
        answer.ok()
    }
}

impl<T: Send + 'static> Limited<Settled<T>> {
    /// Whether the promise has settled within the limit, in either way.
    fn settles(self) -> bool {
        let settled = self.wait();
        settled.map(|settled| settled.place.enter()).is_some()
    }
}

/// The library as this file calls it: the first call of a thread that waits passes its turn on once
/// it is sent.
struct InTurn(Arc<dyn PlaywrightLibrary>);

impl PlaywrightLibrary for InTurn {
    fn call_in_order(
        &self,
        object: LibraryObject,
        method: &str,
        arguments: Vec<LibraryValue>,
        sent: &dyn Fn(),
    ) -> Result<LibraryValue, BrowserError> {
        if ANSWERED_AT_ONCE.contains(&method) {
            return self.0.call_in_order(object, method, arguments, sent);
        }
        let passes = || {
            pass_turn();
            sent();
        };
        self.0.call_in_order(object, method, arguments, &passes)
    }

    fn subscribe(
        &self,
        object: LibraryObject,
        event: &str,
        follow: &[&str],
        listener: LibraryListener,
    ) {
        self.0.subscribe(object, event, follow, listener);
    }

    fn dispose(&self, object: LibraryObject) {
        self.0.dispose(object);
    }
}

/// One browser process, with the library that started it.
struct ManagedBrowser {
    library: Arc<dyn PlaywrightLibrary>,
    object: LibraryObject,
    refs: PageRefs,
    /// `disconnected` has come.
    lost: AtomicBool,
}

impl ManagedBrowser {
    /// `browser.isConnected()`; a library that gives no answer has no browser any more.
    fn is_connected(&self) -> bool {
        let connected = self.library.call(self.object, "isConnected", Vec::new());
        connected == Ok(LibraryValue::Json(Value::Bool(true)))
    }
}

/// The tabs of a session and the browser they live in.
struct ManagedSession {
    browser: Arc<ManagedBrowser>,
    tabs: ManagedCdpSession,
}

impl ManagedSession {
    /// `session.close()`, on a thread that may stay behind.
    fn close(&self) {
        self.tabs.close();
        self.browser.library.dispose(self.tabs.context());
    }
}

struct PendingRequest {
    request_id: String,
    controller: CancelToken,
    session_id: String,
    turn_id: Option<String>,
}

type Creation = Shared<Arc<ManagedSession>>;

/// The fields of the original's class; what is a `Map` there is in the order of its insertions.
struct State {
    browser: Option<Arc<ManagedBrowser>>,
    closing_session_ids: HashSet<String>,
    disposed: bool,
    generation: i64,
    launch: Option<Arc<Shared<Arc<ManagedBrowser>>>>,
    pending: Vec<PendingRequest>,
    creations: Vec<(String, Arc<Creation>)>,
    sessions: Vec<(String, Arc<ManagedSession>)>,
}

fn find<T>(list: &[(String, Arc<T>)], session_id: &str) -> Option<Arc<T>> {
    let found = list.iter().find(|(id, _)| id == session_id);
    found.map(|(_, one)| Arc::clone(one))
}

fn is_same(one: &Option<Arc<ManagedBrowser>>, other: &Option<Arc<ManagedBrowser>>) -> bool {
    one.as_ref().map(Arc::as_ptr) == other.as_ref().map(Arc::as_ptr)
}

fn closed_error() -> BrowserError {
    BrowserError::new("Managed CDP browser runtime is closed")
}

fn to_port_error(error: BrowserError) -> PortError {
    PortError::named(error.name, error.message)
}

/// The class `ManagedCdpBrowserControlPort`.
struct Runtime {
    browser_id: String,
    options: ManagedCdpBrowserRuntimeOptions,
    close_timeout: Duration,
    state: Mutex<State>,
}

impl Runtime {
    fn new(options: ManagedCdpBrowserRuntimeOptions) -> Runtime {
        let asked = options.close_timeout_ms;
        let limit = asked.unwrap_or(DEFAULT_BROWSER_CLOSE_TIMEOUT_MS).trunc();
        let limit = if limit > LONGEST_DELAY_MS { 1.0 } else { limit };
        Runtime {
            browser_id: format!("cdp:{}", uuid_v4()),
            options,
            close_timeout: Duration::from_millis(limit.max(1.0) as u64),
            state: Mutex::new(State {
                browser: None,
                closing_session_ids: HashSet::new(),
                disposed: false,
                generation: 1,
                launch: None,
                pending: Vec::new(),
                creations: Vec::new(),
                sessions: Vec::new(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Runs `work` on a thread of this `kind`, in `place` or in the turn of this thread.
    fn start<T: Send + 'static>(
        &self,
        kind: &str,
        place: Option<Place>,
        work: impl FnOnce() -> Result<T, BrowserError> + Send + 'static,
    ) -> Deferred<Result<T, BrowserError>> {
        let (resolver, promise) = deferred();
        let place = place.unwrap_or_else(|| Place {
            before: None,
            after: TURN.take(),
        });
        let name = format!("browser {kind} {}", &self.browser_id[4..12]);
        registry::spawn(&name, move || {
            let _turn = TurnEnds;
            place.enter();
            let outcome = work();
            pass_turn();
            resolver.resolve(outcome);
        });
        promise
    }

    /// Gives a promise the limit of a close.
    fn limit<T>(&self, promise: Deferred<Result<T, BrowserError>>) -> Limited<T> {
        let clock = &*self.options.clock;
        let (signal, timer) = CancelToken::new().with_deadline(clock, self.close_timeout);
        Limited {
            promise,
            signal,
            timer,
        }
    }

    fn now(&self) -> i64 {
        self.options.clock.wall_ms()
    }

    fn list(
        self: &Arc<Self>,
        signal: &CancelToken,
    ) -> Result<Vec<BrowserBackendDescriptor>, BrowserError> {
        self.ensure_browser(signal)?;
        Ok(vec![self.descriptor()])
    }

    fn execute(
        self: &Arc<Self>,
        input: &BrowserControlExecuteInput,
        signal: &CancelToken,
    ) -> BrowserCommandResult {
        let started_at = self.now();
        let is_stale = input.browser_id != self.browser_id
            || input.browser_generation != self.state().generation;
        if is_stale {
            let message = format!(
                "Browser backend '{}' generation {} is stale",
                input.browser_id, input.browser_generation
            );
            let code = BrowserErrorCode::BackendUnavailable;
            return self.error_result(code, message, started_at, None);
        }

        let request_id = uuid_v4();
        let controller = signal.child();
        self.state().pending.push(PendingRequest {
            request_id: request_id.clone(),
            controller: controller.clone(),
            session_id: input.session_id.clone(),
            turn_id: input.turn_id.clone(),
        });
        let mut dispatched = false;
        let outcome = self.dispatch(input, &controller, &mut dispatched, started_at);
        let result = outcome.unwrap_or_else(|error| {
            let code = classify_error(&error);
            let is_uncertain = code == BrowserErrorCode::Cancelled
                && dispatched
                && has_side_effects(&input.command);
            let side_effect = is_uncertain.then_some(BrowserErrorSideEffect::Uncertain);
            self.error_result(code, error.message, started_at, side_effect)
        });
        let mut state = self.state();
        state.pending.retain(|one| one.request_id != request_id);
        result
    }

    /// The `try` block of `execute`.
    fn dispatch(
        self: &Arc<Self>,
        input: &BrowserControlExecuteInput,
        controller: &CancelToken,
        dispatched: &mut bool,
        started_at: i64,
    ) -> Result<BrowserCommandResult, BrowserError> {
        self.ensure_browser(controller)?;
        let session = self.ensure_session(&input.session_id)?;
        if controller.is_cancelled() {
            return Err(abort_error());
        }
        *dispatched = true;
        let work = {
            let (runtime, session) = (Arc::clone(self), Arc::clone(&session));
            let (command, signal) = (input.command.clone(), controller.clone());
            move || runtime.execute_session_command(&session, &command, &signal)
        };
        let promise = self.start("command", None, work);
        let partial = race_with_abort(promise, controller)?;
        Ok(self.with_meta(&session, &input.command, partial, started_at))
    }

    /// Cancels the pending requests that `is_meant` picks.
    fn cancel_pending(&self, is_meant: impl Fn(&PendingRequest) -> bool) {
        let meant: Vec<CancelToken> = {
            let state = self.state();
            let meant = state.pending.iter().filter(|one| is_meant(one));
            meant.map(|one| one.controller.clone()).collect()
        };
        for controller in meant {
            controller.cancel(CancelReason::User);
        }
    }

    fn turn_ended(&self, input: &BrowserControlListInput) {
        self.cancel_pending(|one| {
            one.session_id == input.session_id && one.turn_id == input.turn_id
        });
    }

    fn close_session(self: &Arc<Self>, input: &BrowserControlListInput) {
        let creating = {
            let mut state = self.state();
            state.closing_session_ids.insert(input.session_id.clone());
            find(&state.creations, &input.session_id)
        };
        self.cancel_pending(|one| one.session_id == input.session_id);
        if let Some(creating) = creating
            && !self.limit(creating.then()).settles()
        {
            // A context that comes late still has to be cleaned up after; `closing_session_ids`
            // keeps it from being registered again.
            let (runtime, late) = (Arc::clone(self), creating.then());
            drop(
                self.start("late clean-up", Some(Place::default()), move || {
                    await_shared(late, &CancelToken::new())?.ok();
                    if runtime.state().sessions.is_empty() {
                        runtime.close_browser();
                    }
                    Ok(())
                }),
            );
        }
        let session = {
            let mut state = self.state();
            let session = find(&state.sessions, &input.session_id);
            state.sessions.retain(|(id, _)| *id != input.session_id);
            session
        };
        if let Some(session) = session {
            self.limit(self.close_tabs(session, None)).wait();
        }
        let is_last = self.state().sessions.is_empty();
        if is_last {
            self.close_browser();
        }
    }

    fn close_tabs(
        &self,
        session: Arc<ManagedSession>,
        place: Option<Place>,
    ) -> Deferred<Result<(), BrowserError>> {
        self.start("close", place, move || {
            session.close();
            Ok(())
        })
    }

    fn close(self: &Arc<Self>) {
        let _turn = TurnEnds;
        let (launch, creations) = {
            let mut state = self.state();
            if state.disposed {
                return;
            }
            state.disposed = true;
            (state.launch.clone(), state.creations.clone())
        };
        self.cancel_pending(|_| true);
        {
            let mut state = self.state();
            state.pending.clear();
            state.closing_session_ids.clear();
        }
        let creations = creations.iter().map(|(_, one)| self.limit(one.then()));
        let creations: Vec<_> = creations.collect();
        for creation in creations {
            creation.settles();
        }
        let sessions = self.state().sessions.clone();
        let places = Place::queue(sessions.len());
        let closes = sessions
            .into_iter()
            .zip(places)
            .map(|((_, session), place)| self.limit(self.close_tabs(session, Some(place))));
        let closes: Vec<_> = closes.collect();
        for close in closes {
            close.wait();
        }
        self.state().sessions.clear();
        self.close_browser();
        // The launch may still be on its way to a process of its own: closing the present browser
        // alone would miss the one that comes late.
        if let Some(launch) = launch {
            let (runtime, late) = (Arc::clone(self), launch.then());
            let close = self.start("close", None, move || {
                let browser = await_shared(late, &CancelToken::new())??;
                runtime.close_browser_instance(&browser);
                Ok(())
            });
            self.limit(close).wait();
        }
    }

    fn descriptor(&self) -> BrowserBackendDescriptor {
        create_managed_cdp_descriptor(&self.browser_id, self.state().generation)
    }

    fn ensure_browser(
        self: &Arc<Self>,
        signal: &CancelToken,
    ) -> Result<Arc<ManagedBrowser>, BrowserError> {
        let launch = loop {
            let present = {
                let state = self.state();
                if state.disposed {
                    return Err(closed_error());
                }
                state.browser.clone()
            };
            if signal.is_cancelled() {
                return Err(abort_error());
            }
            if let Some(browser) = &present
                && browser.is_connected()
            {
                return Ok(Arc::clone(browser));
            }
            let mut state = self.state();
            if state.disposed || !is_same(&state.browser, &present) {
                continue;
            }
            if let Some(launch) = &state.launch {
                break launch.then();
            }
            let shared = Shared::new();
            let promise = shared.then();
            state.launch = Some(Arc::clone(&shared));
            drop(state);
            self.start_launch(shared);
            break promise;
        };
        let browser = await_shared(launch, signal)??;
        if signal.is_cancelled() {
            return Err(abort_error());
        }
        Ok(browser)
    }

    fn start_launch(self: &Arc<Self>, shared: Arc<Shared<Arc<ManagedBrowser>>>) {
        let runtime = Arc::clone(self);
        drop(self.start("launch", Some(Place::default()), move || {
            let forgets = Arc::clone(&runtime);
            let mut owner = Owner {
                shared,
                forget: Some(Box::new(move || forgets.state().launch = None)),
            };
            let outcome = runtime.launch();
            drop(owner.settle(outcome));
            Ok(())
        }));
    }

    /// The body of `#launchPromise`.
    fn launch(self: &Arc<Self>) -> Result<Arc<ManagedBrowser>, BrowserError> {
        let module = (self.options.load_playwright)().map_err(|_| {
            BrowserError::new(
                "Managed headless Chromium is unavailable: \
                 failed to load the pinned Playwright runtime.",
            )
        })?;
        let library: Arc<dyn PlaywrightLibrary> = Arc::new(InTurn(module.library));
        let own_path = || match library.call(module.chromium, "executablePath", Vec::new())? {
            LibraryValue::Json(Value::String(path)) => Ok(path),
            _ => Err(BrowserError::new("The browser library gave no path")),
        };
        let executable_path =
            resolve_installed_browser_executable(&own_path, &self.options.executable)?;
        let options = json!({
            "executablePath": executable_path,
            "headless": true,
            "args": ["--no-first-run", "--no-default-browser-check"],
        });
        let launched = library.call(module.chromium, "launch", vec![LibraryValue::Json(options)]);
        let Ok(LibraryValue::Object(object)) = launched else {
            // The library's own error may hold the temporary profile or the CDP endpoint: outside
            // only the kind of the failure is told.
            return Err(BrowserError::new(
                "Managed headless Chromium is unavailable: launch failed. \
                 Verify the browser executable and OS sandbox/runtime dependencies.",
            ));
        };
        let browser = Arc::new(ManagedBrowser {
            library: Arc::clone(&library),
            object,
            refs: PageRefs::default(),
            lost: AtomicBool::new(false),
        });
        let is_disposed = self.state().disposed;
        if is_disposed {
            self.close_browser_instance(&browser);
            return Err(closed_error());
        }
        library.subscribe(object, "disconnected", &[], self.listener(&browser));
        let replaced = self.state().browser.replace(Arc::clone(&browser));
        if let Some(replaced) = replaced {
            replaced.library.dispose(replaced.object);
        }
        // In the original nothing can come between `on` and the assignment.
        if browser.lost.load(Ordering::SeqCst) {
            self.lose(&browser);
        }
        Ok(browser)
    }

    /// The listener of `disconnected`. It holds neither the runtime nor the browser: the library
    /// that keeps it belongs to both.
    fn listener(self: &Arc<Self>, browser: &Arc<ManagedBrowser>) -> LibraryListener {
        let (runtime, browser): (Weak<Runtime>, _) =
            (Arc::downgrade(self), Arc::downgrade(browser));
        Arc::new(move |_, _, _| {
            if let (Some(runtime), Some(browser)) = (runtime.upgrade(), browser.upgrade()) {
                browser.lost.store(true, Ordering::SeqCst);
                runtime.lose(&browser);
            }
        })
    }

    /// Forgets a browser that is gone, unless it has been let go before.
    fn lose(&self, browser: &Arc<ManagedBrowser>) {
        let sessions = {
            let mut state = self.state();
            if !is_same(&state.browser, &Some(Arc::clone(browser))) {
                return;
            }
            state.browser = None;
            state.generation += 1;
            std::mem::take(&mut state.sessions)
        };
        for (_, session) in sessions {
            session.browser.library.dispose(session.tabs.context());
        }
        browser.library.dispose(browser.object);
    }

    fn ensure_session(
        self: &Arc<Self>,
        session_id: &str,
    ) -> Result<Arc<ManagedSession>, BrowserError> {
        let shared = {
            let mut state = self.state();
            if state.closing_session_ids.contains(session_id) {
                return Err(BrowserError::new(format!(
                    "Browser session '{session_id}' is closing"
                )));
            }
            if let Some(existing) = find(&state.sessions, session_id) {
                return Ok(existing);
            }
            if let Some(creating) = find(&state.creations, session_id) {
                let promise = creating.then();
                drop(state);
                return await_shared(promise, &CancelToken::new())?;
            }
            let shared = Shared::new();
            let entry = (session_id.to_string(), Arc::clone(&shared));
            state.creations.push(entry);
            shared
        };
        let (runtime, own) = (Arc::clone(self), Arc::clone(&shared));
        let mut owner = Owner {
            shared,
            forget: Some(Box::new(move || {
                let mut state = runtime.state();
                state.creations.retain(|(_, one)| !Arc::ptr_eq(one, &own));
            })),
        };
        let outcome = self.create_session(session_id);
        // The creator awaits its promise before all others.
        let first = owner.settle(outcome.clone());
        drop(TURN.replace(first));
        outcome
    }

    /// The body of the promise of a session.
    fn create_session(
        self: &Arc<Self>,
        session_id: &str,
    ) -> Result<Arc<ManagedSession>, BrowserError> {
        let browser = self.ensure_browser(&CancelToken::new())?;
        let generation = self.state().generation;
        let options = json!({
            "acceptDownloads": false,
            "viewport": { "width": 1280, "height": 720 },
        });
        let library = &browser.library;
        let options = vec![LibraryValue::Json(options)];
        let made = library.call(browser.object, "newContext", options)?;
        let LibraryValue::Object(context) = made else {
            return Err(BrowserError::new("The browser library gave no context"));
        };
        let fits = |state: &State| {
            !state.disposed
                && !state.closing_session_ids.contains(session_id)
                && is_same(&state.browser, &Some(Arc::clone(&browser)))
                && state.generation == generation
        };
        let mut refusal =
            BrowserError::new("Managed CDP browser context became unavailable during creation");
        let is_wanted = fits(&self.state());
        if is_wanted && browser.is_connected() {
            match ManagedCdpSession::new(Arc::clone(library), context) {
                Ok(tabs) => {
                    let session = Arc::new(ManagedSession {
                        browser: Arc::clone(&browser),
                        tabs,
                    });
                    let mut state = self.state();
                    if fits(&state) {
                        let entry = (session_id.to_string(), Arc::clone(&session));
                        state.sessions.push(entry);
                        return Ok(session);
                    }
                }
                // The original cannot fail here: its context answers from memory.
                Err(error) => refusal = error,
            }
        }
        let library = Arc::clone(library);
        let close = self.start("close", None, move || {
            // Whether it can be closed is nobody's question any more.
            let _ = library.call(context, "close", Vec::new());
            library.dispose(context);
            Ok(())
        });
        self.limit(close).wait();
        Err(refusal)
    }

    fn execute_session_command(
        &self,
        session: &ManagedSession,
        command: &BrowserCommand,
        signal: &CancelToken,
    ) -> Result<BrowserCommandResult, BrowserError> {
        use BrowserCommand as Command;
        let tabs = &session.tabs;
        let library = &*session.browser.library;
        let shown = |tab: ManagedCdpTab| BrowserCommandResult {
            tab: summary_of(tabs, &tab),
            ..ok_result()
        };
        match command {
            Command::List => Ok(BrowserCommandResult {
                tabs: Some(tabs.list_tabs()),
                ..ok_result()
            }),
            Command::NewTab => Ok(shown(tabs.create_tab()?)),
            Command::ActivateTab { tab_id, .. } => Ok(shown(tabs.activate_tab(tab_id)?)),
            Command::Close { tab_id, .. } => {
                tabs.close_tab(tab_id.as_deref())?;
                Ok(ok_result())
            }
            Command::BrowserViewportSet {
                tab_id,
                width,
                height,
                ..
            } => {
                let viewport = BrowserViewportSize {
                    width: *width,
                    height: *height,
                };
                tabs.set_viewport(tab_id.as_deref(), Some(viewport))?;
                Ok(ok_result())
            }
            Command::BrowserViewportReset { tab_id, .. } => {
                tabs.set_viewport(tab_id.as_deref(), None)?;
                Ok(ok_result())
            }
            Command::GetDialog { tab_id, .. } => {
                let tab = tabs.ensure_tab(tab_id.as_deref())?;
                let dialog = match tabs.dialog_for(&tab.id) {
                    Some(dialog) => shown_dialog(library, dialog)?,
                    None => None,
                };
                Ok(BrowserCommandResult {
                    dialog: dialog.map_or(Maybe::Null, Maybe::Value),
                    ..ok_result()
                })
            }
            Command::HandleDialog {
                tab_id,
                accept,
                prompt_text,
                ..
            } => {
                let tab = tabs.ensure_tab(tab_id.as_deref())?;
                let Some(dialog) = tabs.dialog_for(&tab.id) else {
                    return Err(BrowserError::new(
                        "No JavaScript dialog is pending for this tab",
                    ));
                };
                if *accept {
                    let text = match prompt_text {
                        Some(text) => LibraryValue::Json(json!(text)),
                        None => LibraryValue::Undefined,
                    };
                    library.call(dialog, "accept", vec![text])?;
                } else {
                    library.call(dialog, "dismiss", Vec::new())?;
                }
                tabs.clear_dialog(&tab.id);
                Ok(ok_result())
            }
            Command::NameSession { .. } => Ok(ok_result()),
            Command::ListUserTabs => Ok(BrowserCommandResult {
                user_tabs: Some(Vec::new()),
                ..ok_result()
            }),
            Command::BrowserVisibilityGet
            | Command::BrowserVisibilitySet { .. }
            | Command::Capabilities { .. }
            | Command::ClaimTab { .. }
            | Command::Finalize { .. }
            | Command::FinalizeTabs { .. }
            | Command::MarkDeliverable { .. }
            | Command::MarkHandoff { .. }
            | Command::TurnEnded { .. }
            | Command::CloseSession { .. }
            | Command::CancelRequest { .. } => Ok(BrowserCommandResult {
                ok: false,
                error: Some(BrowserCommandError {
                    code: BrowserErrorCode::CapabilityUnsupported,
                    message: format!(
                        "Browser command '{}' is unavailable in managed headless CDP",
                        member(command, "method").unwrap_or_default()
                    ),
                    side_effect: None,
                }),
                ..ok_result()
            }),
            _ => {
                let tab = tabs.ensure_tab(member(command, "tabId").as_deref())?;
                let page = ManagedPage {
                    library,
                    page: tab.page,
                    refs: &session.browser.refs,
                };
                execute_managed_page_command(page, command, &*self.options.clock, signal)
            }
        }
    }

    fn with_meta(
        &self,
        session: &ManagedSession,
        command: &BrowserCommand,
        partial: BrowserCommandResult,
        started_at: i64,
    ) -> BrowserCommandResult {
        let tabs = &session.tabs;
        let tab_id = member(command, "tabId").or_else(|| tabs.active_tab_id());
        let tab_id = tab_id.filter(|id| !id.is_empty());
        let active = tab_id.and_then(|id| tabs.ensure_tab(Some(&id)).ok());
        let elapsed_ms = self.now() - started_at;
        let browser_generation = self.state().generation;
        let open_tab_ids = tabs.tab_ids();
        // A page that has no address any more is no active tab.
        let active = active.and_then(|tab| {
            let url = session.browser.library.call(tab.page, "url", Vec::new());
            match url {
                Ok(LibraryValue::Json(Value::String(url))) => Some((tab.id, url)),
                _ => None,
            }
        });
        let lifecycle = active.as_ref().map(|_| BrowserResponseLifecycle::Active);
        let (tab_id, current_url) = active.unzip();
        BrowserCommandResult {
            elapsed_ms,
            meta: Some(BrowserResponseMeta {
                browser_use: BrowserUseFlag,
                backend_type: BrowserBackendType::Cdp,
                browser_id: self.browser_id.clone(),
                browser_generation,
                open_tab_ids,
                tab_id,
                current_url,
                lifecycle,
            }),
            ..partial
        }
    }

    fn error_result(
        &self,
        code: BrowserErrorCode,
        message: String,
        started_at: i64,
        side_effect: Option<BrowserErrorSideEffect>,
    ) -> BrowserCommandResult {
        BrowserCommandResult {
            ok: false,
            error: Some(BrowserCommandError {
                code,
                message,
                side_effect,
            }),
            elapsed_ms: self.now() - started_at,
            ..ok_result()
        }
    }

    fn close_browser(&self) {
        let browser = self.state().browser.take();
        if let Some(browser) = browser {
            self.close_browser_instance(&browser);
        }
    }

    fn close_browser_instance(&self, browser: &Arc<ManagedBrowser>) {
        if !browser.is_connected() {
            return;
        }
        // A page with a WebSocket or an event stream can keep the library's close from ever
        // settling. The adapter waits for a limited time only; the clean-up of the session outside
        // and the watchdog of the program go on with the rest.
        let browser = Arc::clone(browser);
        let close = self.start("close", None, move || {
            let _ = browser.library.call(browser.object, "close", Vec::new());
            browser.library.dispose(browser.object);
            Ok(())
        });
        self.limit(close).wait();
    }
}

/// A member of the command as it stands in its JSON, `None` when it is absent.
fn member(command: &BrowserCommand, name: &str) -> Option<String> {
    let command = serde_json::to_value(command).ok()?;
    command[name].as_str().map(str::to_string)
}

fn summary_of(tabs: &ManagedCdpSession, tab: &ManagedCdpTab) -> Option<BrowserTabSummary> {
    let summaries = tabs.list_tabs();
    summaries.into_iter().find(|item| item.tab_id == tab.id)
}

/// A dialog as the client is told it; one of an unknown type counts as none.
fn shown_dialog(
    library: &dyn PlaywrightLibrary,
    dialog: LibraryObject,
) -> Result<Option<BrowserDialog>, BrowserError> {
    let text = |method: &str| match library.call(dialog, method, Vec::new())? {
        LibraryValue::Json(Value::String(text)) => Ok(text),
        _ => Ok(String::new()),
    };
    let Ok(type_) = serde_json::from_value(Value::String(text("type")?)) else {
        return Ok(None);
    };
    let message = text("message")?;
    let default_prompt = match text("defaultValue")?.is_empty() {
        true => None,
        false => Some(text("defaultValue")?),
    };
    Ok(Some(BrowserDialog {
        type_,
        message,
        default_prompt,
    }))
}

/// The port as the program holds it.
struct ManagedCdpBrowserControlPort(Arc<Runtime>);

impl BrowserControlPort for ManagedCdpBrowserControlPort {
    fn implements(&self, method: BrowserControlOptionalMethod) -> bool {
        use BrowserControlOptionalMethod as Method;
        matches!(method, Method::TurnEnded | Method::CloseSession)
    }

    fn list(
        &self,
        _input: &BrowserControlListInput,
        cancel: &CancelToken,
    ) -> Result<Vec<BrowserBackendDescriptor>, PortError> {
        let _turn = TurnEnds;
        self.0.list(cancel).map_err(to_port_error)
    }

    fn execute(
        &self,
        input: &BrowserControlExecuteInput,
        cancel: &CancelToken,
    ) -> Result<BrowserCommandResult, PortError> {
        let _turn = TurnEnds;
        Ok(self.0.execute(input, cancel))
    }

    fn turn_ended(
        &self,
        input: &BrowserControlListInput,
        _cancel: &CancelToken,
    ) -> Result<(), PortError> {
        self.0.turn_ended(input);
        Ok(())
    }

    fn close_session(
        &self,
        input: &BrowserControlListInput,
        _cancel: &CancelToken,
    ) -> Result<(), PortError> {
        let _turn = TurnEnds;
        self.0.close_session(input);
        Ok(())
    }
}

/// The managed browser; it starts with the first question that needs it. An explicit path that
/// cannot be started is an error here already.
pub fn create_managed_cdp_browser_runtime(
    options: ManagedCdpBrowserRuntimeOptions,
) -> Result<ManagedCdpBrowserRuntime, BrowserError> {
    let mut options = options;
    options.executable.executable_path = validate_explicit_browser_executable(
        options.executable.executable_path.as_deref(),
        options.executable.platform.as_deref(),
    )?;
    let runtime = Arc::new(Runtime::new(options));
    Ok(ManagedCdpBrowserRuntime {
        browser_control_port: Arc::new(ManagedCdpBrowserControlPort(Arc::clone(&runtime))),
        runtime,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::thread::{self, JoinHandle};
    use std::time::Instant;

    use zc_rt::FakeClock;

    use super::super::executable::scripted::ScriptedLibrary;
    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t18/browser_index_probe.out");
    const PAGE_COMMAND_RECORD: &str =
        include_str!("../../../../lanes/t18/browser_page_command_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        let rows = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        rows.filter(|row: &Value| row["kind"] == kind).collect()
    }

    fn row_of(name: &str) -> Value {
        rows("case")
            .into_iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }

    /// Steps behind which another waiter must stand in the queue before the next step comes: the
    /// record cannot show that a caller has begun to wait. Case, operation, waiters.
    const JOINS: [(&str, &str, usize); 5] = [
        ("a launch that several wait for", "l2", 2),
        ("a waiter leaves the launch", "l2", 2),
        ("a load that comes later", "l2", 2),
        ("two first commands of one session", "n2", 1),
        ("two sessions relaunch together", "n2", 2),
    ];

    /// Cases with a step in which several threads call the library at once: there the calls are
    /// compared per waiter ([`calls_of`]), not between the waiters.
    const TOGETHER: [&str; 2] = [
        "two first commands of one session",
        "two sessions relaunch together",
    ];

    /// How long a test waits for another thread before it counts as hanging.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn until(is_there: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while !is_there() {
            if start.elapsed() > PATIENCE {
                return false;
            }
            thread::sleep(Duration::from_micros(50));
        }
        true
    }

    fn waiters<T>(promise: &Shared<T>) -> usize {
        match &*promise.0.lock().unwrap() {
            Promised::Pending(waiters) => waiters.len(),
            Promised::Settled(_) => 0,
        }
    }

    type Answers = Arc<Mutex<HashMap<String, Value>>>;

    /// A runtime over the scripted library, and what its operations have answered.
    struct Stage {
        library: Arc<ScriptedLibrary>,
        clock: Arc<FakeClock>,
        runtime: Arc<ManagedCdpBrowserRuntime>,
        signals: HashMap<String, CancelToken>,
        answers: Answers,
        threads: Vec<JoinHandle<()>>,
        /// The ids of the tabs in the order in which they were seen.
        tabs: Vec<String>,
        executable: String,
    }

    impl Stage {
        fn new(script: &Value, options: &Value) -> Stage {
            let executable = std::env::current_exe().unwrap();
            let executable = executable.to_str().unwrap().to_string();
            let own = json!(executable).to_string();
            let script = script.to_string().replace("\"EXECUTABLE\"", &own);
            // Text 0 of this record, the only one here, is text 0 of the record of `page_command`.
            let mut lines = PAGE_COMMAND_RECORD.lines();
            let texts = lines
                .find(|line| line.contains("\"kind\":\"texts\""))
                .unwrap();
            let texts: Value = serde_json::from_str(texts).unwrap();
            let first = texts["texts"][0].as_str().unwrap().to_string();
            let library = ScriptedLibrary::new(&serde_json::from_str(&script).unwrap(), &[first]);
            let clock = Arc::new(FakeClock::new(1_000_000));
            let loads = Arc::clone(&library);
            let runtime = create_managed_cdp_browser_runtime(ManagedCdpBrowserRuntimeOptions {
                executable: BrowserExecutableResolutionOptions {
                    env: Some(Default::default()),
                    executable_path: None,
                    platform: Some(options["platform"].as_str().unwrap_or("linux").to_string()),
                },
                close_timeout_ms: options["closeTimeoutMs"].as_f64(),
                load_playwright: Arc::new(move || {
                    let loaded = loads.call(loads.object("playwright"), "load", Vec::new())?;
                    let LibraryValue::Object(chromium) = loaded else {
                        panic!("the script loads no object");
                    };
                    let library: Arc<dyn PlaywrightLibrary> = loads.clone();
                    Ok(PlaywrightChromiumModule { library, chromium })
                }),
                clock: clock.clone(),
            });
            Stage {
                library,
                clock,
                runtime: Arc::new(runtime.unwrap()),
                signals: HashMap::new(),
                answers: Arc::default(),
                threads: Vec::new(),
                tabs: Vec::new(),
                executable,
            }
        }

        fn own(&self) -> &Arc<Runtime> {
            &self.runtime.runtime
        }

        fn signal(&mut self, step: &Value) -> CancelToken {
            match step["signal"].as_str() {
                Some(name) => self.signals.entry(name.to_string()).or_default().clone(),
                None => CancelToken::new(),
            }
        }

        /// Does one step; an operation runs on a thread of its own.
        fn begin(&mut self, step: &Value) {
            let signal = self.signal(step);
            let text = |name: &str| step[name].as_str().unwrap_or_default().to_string();
            match step["do"].as_str().unwrap() {
                "abort" => {
                    signal.cancel(CancelReason::User);
                }
                "letGo" => self.library.let_go(&text("name")),
                "tick" => {
                    let by = Duration::from_millis(step["ms"].as_u64().unwrap());
                    self.clock.advance(by);
                }
                "emit" => {
                    let (object, event) = (text("object"), text("event"));
                    self.library.emit(&object, &event, &step["argument"]);
                }
                "set" => self.library.set(&step["answers"]),
                operation => {
                    let operation = operation.to_string();
                    let input = BrowserControlListInput {
                        session_id: text("session"),
                        turn_id: step["turn"].as_str().map(str::to_string),
                        trace_context: None,
                    };
                    let known = step["browser"].as_str().map(str::to_string);
                    let browser_id = known.unwrap_or_else(|| self.own().browser_id.clone());
                    let command = self.known(&step["command"]);
                    let generation = step["generation"].as_i64().unwrap_or(1);
                    let (runtime, answers) = (self.runtime.clone(), self.answers.clone());
                    let as_ = text("as");
                    self.threads.push(thread::spawn(move || {
                        let port = &runtime.browser_control_port;
                        let done = |outcome: Result<(), PortError>| outcome.map(|()| Value::Null);
                        let outcome = match operation.as_str() {
                            "list" => port.list(&input, &signal).map(shown),
                            "execute" => {
                                let input = BrowserControlExecuteInput {
                                    browser_id,
                                    browser_generation: generation,
                                    session_id: input.session_id,
                                    turn_id: input.turn_id,
                                    command: serde_json::from_value(command).unwrap(),
                                    trace_context: None,
                                };
                                port.execute(&input, &signal).map(|result| json!(result))
                            }
                            "turnEnded" => done(port.turn_ended(&input, &signal)),
                            "closeSession" => done(port.close_session(&input, &signal)),
                            _ => {
                                runtime.close();
                                Ok(Value::Null)
                            }
                        };
                        let answer = match outcome {
                            Ok(value) => json!({ "value": value }),
                            Err(PortError::Failed { name, message }) => {
                                json!({ "error": { "name": name, "message": message } })
                            }
                            Err(other) => json!({ "error": other.to_string() }),
                        };
                        answers.lock().unwrap().insert(as_, answer);
                    }));
                }
            }
        }

        /// A command with the ids of this run in place of the record's `tab:1`.
        fn known(&self, command: &Value) -> Value {
            let mut command = command.clone();
            let index = command["tabId"]
                .as_str()
                .and_then(|id| id.strip_prefix("tab:"));
            let index = index.and_then(|index| index.parse::<usize>().ok());
            if let Some(id) = index.and_then(|index| self.tabs.get(index - 1)) {
                command["tabId"] = json!(id);
            }
            command
        }

        /// An answer as the record writes it.
        fn masked(&mut self, answer: &Value) -> Value {
            let text = answer
                .to_string()
                .replace(&self.own().browser_id, "BROWSER");
            let mut masked = String::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.find("tab:") {
                let id = rest.get(at..at + 40).unwrap_or_default();
                let is_id = id.len() == 40 && id.matches('-').count() == 4;
                if is_id && !self.tabs.iter().any(|known| known == id) {
                    self.tabs.push(id.to_string());
                }
                let known = self.tabs.iter().position(|known| known == id);
                masked.push_str(&rest[..at]);
                match known.filter(|_| is_id) {
                    Some(index) => {
                        masked.push_str(&format!("tab:{}", index + 1));
                        rest = &rest[at + 40..];
                    }
                    None => {
                        masked.push_str("tab:");
                        rest = &rest[at + 4..];
                    }
                }
            }
            masked.push_str(rest);
            serde_json::from_str(&masked).unwrap()
        }

        fn calls(&self) -> Vec<Value> {
            let own = json!(self.executable).to_string();
            let log = self
                .library
                .log()
                .to_string()
                .replace(&own, "\"EXECUTABLE\"");
            serde_json::from_str(&log).unwrap()
        }

        /// How many wait in a queue.
        fn waiting(&self) -> usize {
            let state = self.own().state();
            let launch = state.launch.as_ref().map_or(0, |one| waiters(one));
            let creations = state.creations.iter().map(|(_, one)| waiters(one));
            launch + creations.sum::<usize>()
        }

        /// The names of the threads of this runtime that still live.
        fn live(&self) -> Vec<String> {
            let own = &self.own().browser_id[4..12];
            let live = registry::live().into_iter();
            live.filter(|name| name.ends_with(own)).collect()
        }

        /// Ends the script and waits for every thread.
        fn finish(self) {
            self.library.finish();
            self.clock.advance(Duration::from_secs(60));
            for thread in self.threads {
                assert!(until(|| {
                    self.clock.advance(Duration::from_secs(60));
                    thread.is_finished()
                }));
                thread.join().unwrap();
            }
        }
    }

    fn shown(descriptors: Vec<BrowserBackendDescriptor>) -> Value {
        let shown = descriptors.iter().map(|one| {
            let one = json!(one);
            json!({
                "id": one["id"],
                "generation": one["generation"],
                "type": one["type"],
                "name": one["name"],
            })
        });
        shown.collect()
    }

    /// The calls that name one of the objects of one waiter, in their order.
    fn calls_of(log: &[Value], objects: &[&str]) -> Vec<Value> {
        let is_of = |one: &&Value| {
            let name = one["call"].as_str().or(one["on"].as_str()).unwrap();
            objects.contains(&name.split('.').next().unwrap())
        };
        log.iter().filter(is_of).cloned().collect()
    }

    /// The ids and addresses of the tabs in a good answer, in the order of the ids.
    fn tabs_in(answer: &Value) -> Vec<(String, String)> {
        let value = &answer["value"];
        let many = value["tabs"].as_array().into_iter().flatten();
        let all = many.chain(value.get("tab"));
        let mut tabs: Vec<_> = all
            .map(|tab| (tab["tabId"].to_string(), tab["url"].to_string()))
            .collect();
        tabs.sort();
        tabs
    }

    /// Plays the case: what is wrong in it, the calls of the library, what is disposed.
    fn play(row: &Value) -> (Vec<String>, Vec<Value>, Vec<String>) {
        let name = row["name"].as_str().unwrap();
        let mut wrong = Vec::new();
        let mut stage = Stage::new(&row["script"], &row["options"]);
        for (index, step) in row["steps"].as_array().unwrap().iter().enumerate() {
            stage.begin(step);
            let settled = step["settled"].as_array().unwrap();
            let is_settled = || {
                let answers = stage.answers.lock().unwrap();
                let is_there = |one: &Value| answers.contains_key(one[0].as_str().unwrap());
                settled.iter().all(is_there)
            };
            let calls = step["calls"].as_u64().unwrap() as usize;
            let timers = step["timers"].as_u64().unwrap() as usize;
            let joined = JOINS
                .iter()
                .find(|one| one.0 == name && step["as"] == one.1);
            // Two commands make a tab in one context: which tabs the first one sees there, which is
            // the active one, and so the count of the calls, follows the library's answers. Who
            // gets which tab follows the order of the waiters.
            let is_loose = name == TOGETHER[0] && index >= 3;
            let is_quiet = until(|| {
                is_settled()
                    && (is_loose || stage.calls().len() >= calls)
                    && stage.clock.pending_tasks() == timers
                    && joined.is_none_or(|one| stage.waiting() == one.2)
            });
            let counts = (stage.calls().len(), stage.clock.pending_tasks());
            if !is_quiet || (counts.0 != calls && !is_loose) {
                wrong.push(format!(
                    "{name}, step {index}: {counts:?}, not {calls}, {timers}"
                ));
                break;
            }
            for one in settled {
                let answer = stage
                    .answers
                    .lock()
                    .unwrap()
                    .remove(one[0].as_str().unwrap());
                let answer = stage.masked(&answer.unwrap());
                let is_equal = match is_loose {
                    true => tabs_in(&answer) == tabs_in(&one[1]),
                    false => answer == one[1],
                };
                if !is_equal {
                    wrong.push(format!("{name}, step {index}: {answer}, not {}", one[1]));
                }
            }
            let left = stage.answers.lock().unwrap().len();
            if left != 0 {
                wrong.push(format!("{name}, step {index}: {left} settled too early"));
            }
        }
        let log = stage.calls();
        let disposed = stage.library.disposed();
        stage.finish();
        (wrong, log, disposed)
    }

    fn assert_none_wrong(wrong: &[String], count: usize) {
        let first: Vec<&String> = wrong.iter().take(5).collect();
        assert!(wrong.is_empty(), "{} of {count}: {first:#?}", wrong.len());
    }

    #[test]
    fn every_case_goes_as_in_the_original() {
        let cases = rows("case");
        let mut wrong = Vec::new();
        for row in &cases {
            let (own, log, _) = play(row);
            wrong.extend(own);
            let name = row["name"].as_str().unwrap();
            let expected = row["log"].as_array().unwrap();
            if !TOGETHER.contains(&name) && log != *expected {
                let mut pairs = log.iter().zip(expected);
                let first = pairs.find(|(one, other)| one != other);
                wrong.push(format!("{name}: the calls differ, first {first:?}"));
            }
            // A wrong case may have waited its patience out.
            if wrong.len() >= 5 {
                break;
            }
        }
        assert_eq!(cases.len(), 66);
        assert_none_wrong(&wrong, cases.len());
    }

    /// The two rows with an order between waiters. The library gives its pages and contexts out in
    /// the order of the calls, so the first waiter has the first one only when its first call came
    /// first; [`play`] demands that of the answers. Behind that call the order between the waiters
    /// is not the original's (a named difference), so the calls are compared per waiter.
    ///
    /// Here threads race, and one run may pass by luck: 400 runs, 16 at once, stand behind each
    /// checkpoint of this file.
    #[test]
    fn waiters_go_on_in_the_order_in_which_they_came() {
        // The objects of each waiter; in the first case both work in one context.
        let owners: [&[&[&str]]; 2] = [&[&["b1"]], &[&["c3", "p3"], &["c4", "p4"]]];
        for (name, owners) in TOGETHER.into_iter().zip(owners) {
            let row = row_of(name);
            let (wrong, log, _) = play(&row);
            assert_none_wrong(&wrong, 1);
            let expected = row["log"].as_array().unwrap();
            for objects in owners {
                assert_eq!(calls_of(&log, objects), calls_of(expected, objects));
            }
        }
    }

    /// The rows of an abort behind the launch's answer. At a distance of 6 and 7 microtasks the
    /// original closes the browser, at all others it does not; the port never does (a named
    /// difference). Between threads a distance is only a number of turns of a loop.
    #[test]
    fn an_abort_behind_the_launch_leaves_the_browser_open() {
        let gaps = rows("gap");
        assert_eq!(gaps.len(), 13);
        let row = row_of("the only waiter leaves the launch");
        for gap in &gaps {
            let after = gap["after"].as_u64().unwrap();
            assert_eq!(gap["closed"], after == 6 || after == 7);
            let mut stage = Stage::new(&row["script"], &Value::Null);
            stage.begin(&json!({ "do": "list", "as": "l", "session": "a", "signal": "s" }));
            assert!(until(|| stage.waiting() == 1 && stage.calls().len() == 3));
            stage.begin(&json!({ "do": "letGo", "name": "launch" }));
            for _ in 0..after * 500 {
                std::hint::spin_loop();
            }
            stage.begin(&json!({ "do": "abort", "signal": "s" }));
            assert!(until(|| !stage.answers.lock().unwrap().is_empty()));
            let answer = stage.answers.lock().unwrap().remove("l").unwrap();
            let is_answered = answer["value"][0]["type"] == "cdp";
            let is_aborted = answer["error"]["name"] == "AbortError";
            assert!(is_answered || is_aborted, "{after}: {answer}");
            // The browser is there for the next one, and nobody has closed it.
            stage.begin(&json!({ "do": "list", "as": "m", "session": "a" }));
            assert!(until(|| !stage.answers.lock().unwrap().is_empty()));
            let log = stage.library.log().to_string();
            assert!(!log.contains("b1.close"), "{after}");
            assert_eq!(log.matches("chromium.launch").count(), 1);
            stage.finish();
        }
    }

    #[test]
    fn an_explicit_path_that_cannot_be_started_makes_no_runtime() {
        let rows = rows("make");
        assert_eq!(rows.len(), 2);
        for row in rows {
            let made = create_managed_cdp_browser_runtime(ManagedCdpBrowserRuntimeOptions {
                executable: BrowserExecutableResolutionOptions {
                    env: None,
                    executable_path: Some(row["executablePath"].as_str().unwrap().to_string()),
                    platform: Some("linux".to_string()),
                },
                close_timeout_ms: None,
                load_playwright: Arc::new(|| Err(BrowserError::new("not asked"))),
                clock: Arc::new(FakeClock::new(0)),
            });
            let error = made.err().unwrap();
            let error = json!({ "name": error.name, "message": error.message });
            assert_eq!(error, row["outcome"]);
        }
    }

    /// A browser whose close never settles does not hold the shutdown up; the thread of that close
    /// is what stays behind, until the library ends.
    #[test]
    fn a_close_that_never_settles_leaves_one_thread_behind() {
        let row = row_of("a browser that never closes");
        let mut stage = Stage::new(&row["script"], &Value::Null);
        stage.begin(&json!({ "do": "list", "as": "l", "session": "a" }));
        assert!(until(|| stage.answers.lock().unwrap().contains_key("l")));
        stage.begin(&json!({ "do": "close", "as": "x" }));
        assert!(until(|| stage.clock.pending_tasks() == 1));
        stage.clock.advance(Duration::from_millis(1_500));
        assert!(until(|| stage.answers.lock().unwrap().contains_key("x")));
        let name = format!("browser close {}", &stage.own().browser_id[4..12]);
        assert!(until(|| stage.live() == [name.clone()]));
        assert!(stage.library.disposed().is_empty());
        stage.library.finish();
        assert!(until(|| stage.live().is_empty()));
        assert_eq!(stage.library.disposed(), ["b1"]);
        stage.finish();
    }

    /// What is closed or lost is disposed, once each.
    #[test]
    fn closed_and_lost_objects_are_disposed() {
        let cases: [(&str, &[&str]); 4] = [
            ("a context for each session", &["c1", "c2", "b1"]),
            ("a lost browser raises the generation", &["c1", "b1"]),
            ("the shutdown while a context is made", &["c1", "b1"]),
            ("a browser lost without its event", &["b1"]),
        ];
        for (name, expected) in cases {
            let (wrong, _, disposed) = play(&row_of(name));
            assert_none_wrong(&wrong, 1);
            assert_eq!(disposed, expected, "{name}");
        }
    }

    /// Nobody hangs when an owner ends without an answer, or a waiter without a call: neither the
    /// others that wait for the same promise nor the next in the queue.
    #[test]
    fn a_panic_leaves_no_waiter_behind() {
        let shared: Arc<Shared<u8>> = Shared::new();
        let waits: Vec<_> = (0..3).map(|_| shared.then()).collect();
        let forgotten = Arc::new(AtomicBool::new(false));
        let forgets = Arc::clone(&forgotten);
        let owned = Arc::clone(&shared);
        let owner = thread::spawn(move || {
            let _owner = Owner {
                shared: owned,
                forget: Some(Box::new(move || forgets.store(true, Ordering::SeqCst))),
            };
            std::panic::resume_unwind(Box::new("the work fails"));
        });
        assert!(owner.join().is_err());
        assert!(forgotten.load(Ordering::SeqCst));
        let ended = Err(BrowserError::new(
            "The work of the browser ended without an answer",
        ));
        let mut threads = Vec::new();
        for (index, promise) in waits.into_iter().enumerate() {
            let ended = ended.clone();
            threads.push(thread::spawn(move || {
                let _turn = TurnEnds;
                assert_eq!(await_shared(promise, &CancelToken::new()), Ok(ended));
                if index == 0 {
                    std::panic::resume_unwind(Box::new("the waiter fails"));
                }
            }));
        }
        assert!(until(|| threads.iter().all(JoinHandle::is_finished)));
        let outcomes: Vec<bool> = threads.into_iter().map(|one| one.join().is_ok()).collect();
        assert_eq!(outcomes, [false, true, true]);
        // One that comes later gets the same answer, and a turn of nobody.
        assert_eq!(await_shared(shared.then(), &CancelToken::new()), Ok(ended));
        assert!(TURN.take().is_none());
    }

    /// A call that fails before it is sent passes the turn on when its thread ends.
    #[test]
    fn a_call_that_is_never_sent_passes_the_turn_on() {
        struct Refuses;
        impl PlaywrightLibrary for Refuses {
            fn call_in_order(
                &self,
                _: LibraryObject,
                _: &str,
                _: Vec<LibraryValue>,
                _: &dyn Fn(),
            ) -> Result<LibraryValue, BrowserError> {
                Err(BrowserError::new("The library is gone"))
            }
            fn subscribe(&self, _: LibraryObject, _: &str, _: &[&str], _: LibraryListener) {}
            fn dispose(&self, _: LibraryObject) {}
        }
        let mut places = Place::queue(2).into_iter();
        let (first, second) = (places.next().unwrap(), places.next().unwrap());
        let failing = thread::spawn(move || {
            let _turn = TurnEnds;
            first.enter();
            let answer = InTurn(Arc::new(Refuses)).call(1, "newPage", Vec::new());
            (answer.is_err(), TURN.with_borrow(Option::is_some))
        });
        let next = thread::spawn(move || second.enter());
        assert!(until(|| next.is_finished()));
        assert_eq!(failing.join().unwrap(), (true, true));
    }
}
