//! Port of `packages/rpc/src/foundation.ts` (260 lines): disposables, events, the cancellation
//! token.
//!
//! THE FORM FOR EVERY FILE THAT HOLDS OR OFFERS AN EVENT. A property `onX: Event<T>` and a method
//! `onDynamicX(id): Event<T>` of the original are both a method that answers an [`Event`]:
//!
//! ```
//! use zc_rpc::foundation::{Emitter, Event, IDisposable};
//!
//! pub trait IExampleService: Send + Sync {
//!     fn on_message(&self) -> Event<String>;
//! }
//!
//! struct ExampleService {
//!     messages: Emitter<String>,
//! }
//!
//! impl IExampleService for ExampleService {
//!     fn on_message(&self) -> Event<String> {
//!         self.messages.event()
//!     }
//! }
//!
//! let service = ExampleService { messages: Emitter::new() };
//! let handle = service.on_message().listen(|text| assert_eq!(text, "hello"));
//! service.messages.fire(&"hello".to_string());
//! handle.dispose();
//! ```
//!
//! THE RULE FOR EVERY OWNER OF A LISTENER: A LISTENER THAT NEEDS ITS OWNER CAPTURES A `Weak` OF IT
//! AND DOES NOTHING WHEN THE OWNER IS GONE; AN OWNER DISPOSES ITS HANDLES IN ITS OWN DISPOSE. A
//! handle owns the state of its emitter, and the emitter owns the listener: a listener that owned
//! the keeper of its handle would close a circle that nothing frees. The original's garbage
//! collector frees such circles, this program does not.
//!
//! What a caller can rely on, as in the original:
//! - Dropping a handle does nothing: the listener stays until `dispose` is called on the handle or
//!   on the emitter.
//! - Listeners are called in the order in which they were added. The same `Arc` added twice is one
//!   entry; [`Event::listen`] makes a new one at every call.
//! - A fire calls the listeners that stood when it began: one that is removed meanwhile is still
//!   called, one that is added meanwhile is called from the next fire on.
//! - A listener stands in the list before `on_will_add_first_listener` runs, so what that hook
//!   fires reaches it (terminalService.ts, line 343, is built on this).
//! - `on_did_remove_last_listener` runs at the first dispose of every handle that finds the list
//!   empty afterwards, also when the emitter itself was disposed before.
//! - Nothing catches a listener that panics: the rest is not called, the panic leaves `fire`, and
//!   the emitter stays usable, as after an error in the original.
//!
//! Threads: no lock is held while a listener, a hook or a dispose function runs. A listener can
//! still be called once after its `dispose` has returned on another thread; the original does the
//! same inside one fire (row `listener-removes-a-later-one`), so its callers bear it already.
//!
//! Differences:
//! - RECORDED DEVIATION: [`Event::once`] over a source that fires inside the subscription calls its
//!   listener once and disposes the handle as soon as it exists. The original throws a
//!   ReferenceError there (row `once-fired-while-subscribing`), a fault of its own: line 83 reads a
//!   variable before it is set, and the listener stays dead for every later fire. No working path
//!   of the original can rest on that answer.
//! - `Event.toPromise` answers an [`EventPromise`], whose `wait` blocks and can be cancelled.
//! - `console.warn` (line 42) is a line on stderr.
//! - A `once` that never fires and is never disposed keeps its emitter's state alive.
//!
//! [`CancellationToken`] is the original's own type and no `zc_rt::CancelToken`:
//! `is_cancellation_requested` stays false after `cancel`, and a listener added after `cancel` is
//! never called. That is THE ORIGINAL'S ANSWER BY A ROW (`token-after-cancel`), not a fault of the
//! port. Its three users in the services are files of the RPC channels, which have no port. An
//! abort signal is `zc_rt::CancelToken` everywhere.
//!
//! Proven by the 49 `case` rows of lanes/t26/foundation_probe.out, written by the original.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

use zc_rt::CancelToken;
use zc_rt::error::RtResult;

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The identity of a shared object: its data address alone. The vtable half of a fat pointer is
/// not unique for one type.
fn address<T: ?Sized>(shared: &Arc<T>) -> usize {
    Arc::as_ptr(shared).cast::<()>().addr()
}

// Disposable: how a resource is released.

/// Something that can be released.
pub trait IDisposable: Send + Sync {
    /// Releases it.
    fn dispose(&self);
}

/// A shared handle to something that can be released. Dropping it releases nothing.
pub type Disposable = Arc<dyn IDisposable>;

type DisposeFn = Box<dyn FnOnce() + Send>;

/// A function that runs at most once (the original's `once`).
struct OnceDisposable(Mutex<Option<DisposeFn>>);

impl IDisposable for OnceDisposable {
    fn dispose(&self) {
        let function = lock(&self.0).take();
        if let Some(function) = function {
            function();
        }
    }
}

/// The original's `{ dispose() {} }`.
struct NothingToDispose;

impl IDisposable for NothingToDispose {
    fn dispose(&self) {}
}

/// A disposable that runs `function` at its first `dispose` and does nothing afterwards.
pub fn to_disposable(function: impl FnOnce() + Send + 'static) -> Disposable {
    Arc::new(OnceDisposable(Mutex::new(Some(Box::new(function)))))
}

#[derive(Default)]
struct StoreState {
    items: Vec<Disposable>,
    is_disposed: bool,
}

/// Collects disposables and releases them together.
#[derive(Default)]
pub struct DisposableStore {
    state: Mutex<StoreState>,
}

impl DisposableStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps `item` and answers it. A store that was disposed releases the item at once.
    pub fn add(&self, item: Disposable) -> Disposable {
        {
            let mut state = lock(&self.state);
            if !state.is_disposed {
                if !state.items.iter().any(|i| address(i) == address(&item)) {
                    state.items.push(item.clone());
                }
                return item;
            }
        }
        eprintln!("Adding to a disposed DisposableStore");
        item.dispose();
        item
    }
}

impl IDisposable for DisposableStore {
    fn dispose(&self) {
        let items = {
            let mut state = lock(&self.state);
            state.is_disposed = true;
            std::mem::take(&mut state.items)
        };
        for item in &items {
            item.dispose();
        }
    }
}

// Event System.

/// A listener. The event is lent to it.
pub type Listener<T> = Arc<dyn Fn(&T) + Send + Sync>;

type Subscribe<T> = Arc<dyn Fn(Listener<T>) -> Disposable + Send + Sync>;

/// An event is a function: it takes a listener and answers the handle that unsubscribes it.
pub struct Event<T: ?Sized + 'static>(Subscribe<T>);

impl<T: ?Sized + 'static> Clone for Event<T> {
    fn clone(&self) -> Self {
        Event(self.0.clone())
    }
}

struct OnceState {
    fired: bool,
    handle: Option<Disposable>,
}

impl<T: ?Sized + 'static> Event<T> {
    /// An event made of the function that subscribes a listener.
    pub fn new(subscribe: impl Fn(Listener<T>) -> Disposable + Send + Sync + 'static) -> Self {
        Event(Arc::new(subscribe))
    }

    /// Subscribes a shared listener: the call `event(listener)` of the original.
    pub fn subscribe(&self, listener: Listener<T>) -> Disposable {
        (self.0)(listener)
    }

    /// Subscribes a closure of its own.
    pub fn listen(&self, listener: impl Fn(&T) + Send + Sync + 'static) -> Disposable {
        self.subscribe(Arc::new(listener))
    }

    /// The event that never fires (`Event.None`).
    pub fn none() -> Self {
        Event::new(|_| Arc::new(NothingToDispose))
    }

    /// The event that fires once and then unsubscribes by itself.
    pub fn once(event: &Event<T>) -> Event<T> {
        let event = event.clone();
        Event::new(move |listener| {
            let state = Arc::new(Mutex::new(OnceState {
                fired: false,
                handle: None,
            }));
            let shared = state.clone();
            let handle = event.listen(move |value| {
                let handle = {
                    let mut state = lock(&shared);
                    if state.fired {
                        return;
                    }
                    state.fired = true;
                    state.handle.take()
                };
                if let Some(handle) = handle {
                    handle.dispose();
                }
                listener(value);
            });
            let fired = {
                let mut state = lock(&state);
                if !state.fired {
                    state.handle = Some(handle.clone());
                }
                state.fired
            };
            if fired {
                handle.dispose();
            }
            handle
        })
    }

    /// Subscribes at once and answers a promise for the first event; then it unsubscribes.
    pub fn to_promise(event: &Event<T>) -> EventPromise<T>
    where
        T: Clone + Send,
    {
        let shared = Arc::new(PromiseState {
            value: Mutex::new(None),
            changed: Condvar::new(),
        });
        let state = shared.clone();
        Event::once(event).listen(move |value| {
            *lock(&state.value) = Some(value.clone());
            state.changed.notify_all();
        });
        EventPromise { shared }
    }

    /// The events for which `keep` answers true.
    pub fn filter(event: &Event<T>, keep: impl Fn(&T) -> bool + Send + Sync + 'static) -> Event<T> {
        let event = event.clone();
        let keep = Arc::new(keep);
        Event::new(move |listener| {
            let keep = keep.clone();
            event.listen(move |value| {
                if keep(value) {
                    listener(value);
                }
            })
        })
    }

    /// The events, each changed by `change`.
    pub fn map<R: 'static>(
        event: &Event<T>,
        change: impl Fn(&T) -> R + Send + Sync + 'static,
    ) -> Event<R> {
        let event = event.clone();
        let change = Arc::new(change);
        Event::new(move |listener: Listener<R>| {
            let change = change.clone();
            event.listen(move |value| listener(&change(value)))
        })
    }
}

struct PromiseState<T> {
    value: Mutex<Option<T>>,
    changed: Condvar,
}

/// The first event of a source, once it has come (the promise of `Event.toPromise`).
pub struct EventPromise<T> {
    shared: Arc<PromiseState<T>>,
}

impl<T: Clone + Send + 'static> EventPromise<T> {
    /// Blocks until the event has come. A cancellation ends the wait, not the subscription.
    pub fn wait(&self, cancel: &CancelToken) -> RtResult<T> {
        let shared = self.shared.clone();
        let _guard = cancel.on_cancel(move |_| {
            // Taken and released, so that the waiter is either before its check or asleep.
            drop(lock(&shared.value));
            shared.changed.notify_all();
        });
        let mut value = lock(&self.shared.value);
        loop {
            if let Some(value) = value.as_ref() {
                return Ok(value.clone());
            }
            cancel.check()?;
            value = self
                .shared
                .changed
                .wait(value)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

/// What an emitter does when its first listener comes and when its last one has gone: the means
/// to open a source only while somebody listens.
#[derive(Default)]
pub struct EmitterOptions {
    /// Runs when a listener was added to an empty list.
    pub on_will_add_first_listener: Option<Box<dyn Fn() + Send + Sync>>,
    /// Runs when a handle was disposed and the list is empty.
    pub on_did_remove_last_listener: Option<Box<dyn Fn() + Send + Sync>>,
}

struct EmitterState<T: ?Sized> {
    listeners: Vec<Listener<T>>,
    disposed: bool,
}

struct EmitterInner<T: ?Sized> {
    state: Mutex<EmitterState<T>>,
    options: EmitterOptions,
}

/// The source of an event. A clone is another handle to the same emitter.
pub struct Emitter<T: ?Sized + 'static> {
    inner: Arc<EmitterInner<T>>,
}

impl<T: ?Sized + 'static> Clone for Emitter<T> {
    fn clone(&self) -> Self {
        Emitter {
            inner: self.inner.clone(),
        }
    }
}

impl<T: ?Sized + 'static> Default for Emitter<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: ?Sized + 'static> Emitter<T> {
    /// An emitter without hooks.
    pub fn new() -> Self {
        Self::with_options(EmitterOptions::default())
    }

    /// An emitter with hooks.
    pub fn with_options(options: EmitterOptions) -> Self {
        Emitter {
            inner: Arc::new(EmitterInner {
                state: Mutex::new(EmitterState {
                    listeners: Vec::new(),
                    disposed: false,
                }),
                options,
            }),
        }
    }

    /// The event of this emitter.
    pub fn event(&self) -> Event<T> {
        let inner = self.inner.clone();
        Event::new(move |listener| {
            let is_first = {
                let mut state = lock(&inner.state);
                if state.disposed {
                    return Arc::new(NothingToDispose);
                }
                let is_first = state.listeners.is_empty();
                let id = address(&listener);
                if !state.listeners.iter().any(|l| address(l) == id) {
                    state.listeners.push(listener.clone());
                }
                is_first
            };
            if is_first && let Some(hook) = &inner.options.on_will_add_first_listener {
                hook();
            }
            let inner = inner.clone();
            to_disposable(move || {
                let is_empty = {
                    let mut state = lock(&inner.state);
                    // `listener` is still held here, so no closure is dropped under the lock.
                    state.listeners.retain(|l| address(l) != address(&listener));
                    state.listeners.is_empty()
                };
                if is_empty && let Some(hook) = &inner.options.on_did_remove_last_listener {
                    hook();
                }
            })
        })
    }

    /// Calls every listener that stands now, in the order of adding.
    pub fn fire(&self, event: &T) {
        let listeners = {
            let state = lock(&self.inner.state);
            if state.disposed {
                return;
            }
            state.listeners.clone()
        };
        for listener in listeners {
            listener(event);
        }
    }
}

impl<T: ?Sized + 'static> IDisposable for Emitter<T> {
    /// Forgets every listener and runs no hook. The emitter is dead from now on.
    fn dispose(&self) {
        let listeners = {
            let mut state = lock(&self.inner.state);
            state.disposed = true;
            std::mem::take(&mut state.listeners)
        };
        drop(listeners);
    }
}

/// An event whose source can be exchanged while listeners stay subscribed.
pub struct Relay<T: ?Sized + 'static> {
    emitter: Emitter<T>,
    input_disposable: Mutex<Disposable>,
}

impl<T: ?Sized + 'static> Default for Relay<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: ?Sized + 'static> Relay<T> {
    /// A relay without a source.
    pub fn new() -> Self {
        Relay {
            emitter: Emitter::new(),
            input_disposable: Mutex::new(Arc::new(NothingToDispose)),
        }
    }

    /// The event of this relay.
    pub fn event(&self) -> Event<T> {
        self.emitter.event()
    }

    /// Leaves the source of before and takes `event` (the original's `set input`).
    pub fn set_input(&self, event: &Event<T>) {
        self.dispose_input();
        let emitter = self.emitter.clone();
        let handle = event.listen(move |value| emitter.fire(value));
        *lock(&self.input_disposable) = handle;
    }

    fn dispose_input(&self) {
        let input = lock(&self.input_disposable).clone();
        input.dispose();
    }
}

impl<T: ?Sized + 'static> IDisposable for Relay<T> {
    fn dispose(&self) {
        self.dispose_input();
        self.emitter.dispose();
    }
}

/// Several events as one.
pub struct EventMultiplexer<T: ?Sized + 'static> {
    emitter: Emitter<T>,
    disposables: Mutex<Vec<Disposable>>,
}

impl<T: ?Sized + 'static> Default for EventMultiplexer<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: ?Sized + 'static> EventMultiplexer<T> {
    /// A multiplexer without sources.
    pub fn new() -> Self {
        EventMultiplexer {
            emitter: Emitter::new(),
            disposables: Mutex::new(Vec::new()),
        }
    }

    /// The event of all sources.
    pub fn event(&self) -> Event<T> {
        self.emitter.event()
    }

    /// Adds a source; the handle takes it out again.
    pub fn add(&self, event: &Event<T>) -> Disposable {
        let emitter = self.emitter.clone();
        let handle = event.listen(move |value| emitter.fire(value));
        lock(&self.disposables).push(handle.clone());
        handle
    }
}

impl<T: ?Sized + 'static> IDisposable for EventMultiplexer<T> {
    fn dispose(&self) {
        let disposables = lock(&self.disposables).clone();
        for disposable in disposables {
            disposable.dispose();
        }
        self.emitter.dispose();
    }
}

// CancellationToken.

/// The original's cancellation token. The header says how it differs from an abort signal.
pub struct CancellationToken {
    is_cancellation_requested: bool,
    on_cancellation_requested: Event<()>,
}

impl CancellationToken {
    /// The token that is never cancelled (`CancellationToken.None`).
    pub fn none() -> Self {
        CancellationToken {
            is_cancellation_requested: false,
            on_cancellation_requested: Event::none(),
        }
    }

    /// What the token was made with: false, also after its source was cancelled.
    pub fn is_cancellation_requested(&self) -> bool {
        self.is_cancellation_requested
    }

    /// Fires when the source is cancelled.
    pub fn on_cancellation_requested(&self) -> Event<()> {
        self.on_cancellation_requested.clone()
    }
}

/// Makes one token and cancels it.
#[derive(Default)]
pub struct CancellationTokenSource {
    token: OnceLock<Arc<CancellationToken>>,
    emitter: Emitter<()>,
    is_cancelled: Mutex<bool>,
}

impl CancellationTokenSource {
    /// A source that is not cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// The token of this source, the same at every call.
    pub fn token(&self) -> Arc<CancellationToken> {
        self.token
            .get_or_init(|| {
                Arc::new(CancellationToken {
                    is_cancellation_requested: false,
                    on_cancellation_requested: self.emitter.event(),
                })
            })
            .clone()
    }

    /// Fires the token's event, at the first call alone.
    pub fn cancel(&self) {
        let was_cancelled = std::mem::replace(&mut *lock(&self.is_cancelled), true);
        if !was_cancelled {
            self.emitter.fire(&());
        }
    }
}

impl IDisposable for CancellationTokenSource {
    fn dispose(&self) {
        self.emitter.dispose();
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::mpsc;
    use std::time::Duration;

    use serde_json::Value;
    use zc_rt::error::{CancelReason, RtError};

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/foundation_probe.out");

    /// What a case called and saw, in order.
    #[derive(Clone, Default)]
    struct Trace(Arc<Mutex<Vec<String>>>);

    impl Trace {
        fn say(&self, text: impl Into<String>) {
            lock(&self.0).push(text.into());
        }

        fn lines(&self) -> Vec<String> {
            lock(&self.0).clone()
        }

        /// A function without arguments that says `text`.
        fn saying(&self, text: &str) -> impl Fn() + Send + Sync + use<> {
            let (trace, text) = (self.clone(), text.to_string());
            move || trace.say(text.as_str())
        }

        /// A listener that says its name and the event.
        fn hears(&self, name: &str) -> impl Fn(&i64) + Send + Sync + 'static {
            let (trace, name) = (self.clone(), name.to_string());
            move |value| trace.say(format!("{name}:{value}"))
        }

        fn attempt(&self, name: &str, run: impl FnOnce()) {
            match catch_unwind(AssertUnwindSafe(run)) {
                Ok(()) => self.say(format!("{name}:ok")),
                Err(error) => {
                    let error = error.downcast_ref::<&str>().expect("a thrown name");
                    self.say(format!("{name}:throws {error}"));
                }
            }
        }

        fn emitter(&self, first: &str, last: &str) -> Emitter<i64> {
            Emitter::with_options(EmitterOptions {
                on_will_add_first_listener: Some(Box::new(self.saying(first))),
                on_did_remove_last_listener: Some(Box::new(self.saying(last))),
            })
        }

        fn hooked(&self) -> Emitter<i64> {
            self.emitter("first", "last")
        }
    }

    /// Unwinds as the original throws, without the message of the panic hook.
    fn throw() {
        resume_unwind(Box::new("RangeError"));
    }

    /// A disposable that runs its function at every call, as an object literal does.
    struct Plain<F>(F);

    impl<F: Fn() + Send + Sync> IDisposable for Plain<F> {
        fn dispose(&self) {
            (self.0)();
        }
    }

    fn plain(function: impl Fn() + Send + Sync + 'static) -> Disposable {
        Arc::new(Plain(function))
    }

    /// A handle that a listener reads before it is known.
    #[derive(Clone, Default)]
    struct Later(Arc<Mutex<Option<Disposable>>>);

    impl Later {
        fn set(&self, handle: Disposable) {
            *lock(&self.0) = Some(handle);
        }

        fn dispose(&self) {
            let handle = lock(&self.0).clone().expect("the handle is set");
            handle.dispose();
        }
    }

    /// An emitter whose first hook fires 7.
    fn firing_first(t: &Trace) -> Emitter<i64> {
        let slot: Arc<OnceLock<Emitter<i64>>> = Arc::new(OnceLock::new());
        let (trace, own) = (t.clone(), slot.clone());
        let emitter = Emitter::with_options(EmitterOptions {
            on_will_add_first_listener: Some(Box::new(move || {
                trace.say("first");
                own.get().expect("the emitter is set").fire(&7);
            })),
            on_did_remove_last_listener: Some(Box::new(t.saying("last"))),
        });
        assert!(slot.set(emitter.clone()).is_ok());
        emitter
    }

    fn run_disposables(name: &str, t: &Trace) -> bool {
        let store = Arc::new(DisposableStore::new());
        match name {
            "test-to-disposable-once" => {
                let d = to_disposable(t.saying("fn"));
                d.dispose();
                d.dispose();
            }
            "test-store-disposes-all" => {
                store.add(to_disposable(t.saying("1")));
                store.add(to_disposable(t.saying("2")));
                store.dispose();
            }
            "test-store-add-after-dispose" => {
                store.dispose();
                store.add(to_disposable(t.saying("fn")));
                t.say("added");
            }
            "disposable-throws" => {
                let say = t.saying("fn");
                let d = to_disposable(move || {
                    say();
                    throw();
                });
                t.attempt("one", || d.dispose());
                t.attempt("two", || d.dispose());
            }
            "store-same-item-twice" => {
                let item = plain(t.saying("item"));
                store.add(item.clone());
                store.add(item);
                store.dispose();
                store.dispose();
            }
            "store-add-answers-the-item" => {
                let item = plain(t.saying("item"));
                let same = address(&store.add(item.clone())) == address(&item);
                t.say(format!("same:{same}"));
            }
            "store-item-throws" => {
                let say = t.saying("2");
                store.add(plain(t.saying("1")));
                store.add(plain(move || {
                    say();
                    throw();
                }));
                store.add(plain(t.saying("3")));
                t.attempt("one", || store.dispose());
                t.attempt("two", || store.dispose());
            }
            "store-add-during-dispose" => {
                let (own, trace) = (Arc::downgrade(&store), t.clone());
                store.add(plain(move || {
                    trace.say("1 begins");
                    let store = own.upgrade().expect("the store stands");
                    store.add(plain(trace.saying("late")));
                    trace.say("1 ends");
                }));
                store.add(plain(t.saying("2")));
                store.dispose();
            }
            _ => return false,
        }
        true
    }

    fn run_emitter(name: &str, t: &Trace) -> bool {
        let quiet = |_: &i64| {};
        match name {
            "test-emitter-multiple-listeners" => {
                let emitter = Emitter::new();
                emitter.event().listen(t.hears("a"));
                emitter.event().listen(t.hears("b"));
                emitter.fire(&1);
            }
            "test-emitter-unsubscribe" => {
                let emitter = Emitter::new();
                let d = emitter.event().listen(t.hears("a"));
                emitter.fire(&1);
                d.dispose();
                emitter.fire(&2);
            }
            "test-emitter-fire-after-dispose" => {
                let emitter = Emitter::new();
                emitter.event().listen(t.hears("a"));
                emitter.dispose();
                emitter.fire(&1);
            }
            "test-emitter-hooks" => {
                let emitter = t.hooked();
                let d1 = emitter.event().listen(quiet);
                t.say("one");
                let d2 = emitter.event().listen(quiet);
                t.say("two");
                d1.dispose();
                t.say("one left");
                d2.dispose();
            }
            "ignored-handle-keeps-listener" => {
                let emitter = Emitter::new();
                emitter.event().listen(t.hears("a"));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "order-after-removal" => {
                let emitter = Emitter::new();
                let a: Listener<i64> = Arc::new(t.hears("a"));
                let d = emitter.event().subscribe(a.clone());
                emitter.event().listen(t.hears("b"));
                emitter.fire(&1);
                d.dispose();
                emitter.event().subscribe(a);
                emitter.fire(&2);
            }
            "same-listener-twice" => {
                let emitter = t.hooked();
                let a: Listener<i64> = Arc::new(t.hears("a"));
                let d1 = emitter.event().subscribe(a.clone());
                let d2 = emitter.event().subscribe(a);
                emitter.fire(&1);
                d1.dispose();
                emitter.fire(&2);
                d2.dispose();
                t.say("end");
            }
            "stale-handle-removes-the-same-listener" => {
                let emitter = t.hooked();
                let a: Listener<i64> = Arc::new(t.hears("a"));
                let d1 = emitter.event().subscribe(a.clone());
                let d2 = emitter.event().subscribe(a.clone());
                d1.dispose();
                emitter.event().subscribe(a);
                emitter.fire(&1);
                d2.dispose();
                emitter.fire(&2);
            }
            "listener-removes-itself" => {
                let emitter = t.hooked();
                let d = Later::default();
                let (own, hears) = (d.clone(), t.hears("a"));
                d.set(emitter.event().listen(move |v| {
                    hears(v);
                    own.dispose();
                }));
                emitter.event().listen(t.hears("b"));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "only-listener-removes-itself" => {
                let emitter = t.hooked();
                let d = Later::default();
                let (own, begins, ends) = (d.clone(), t.hears("a begins"), t.hears("a ends"));
                d.set(emitter.event().listen(move |v| {
                    begins(v);
                    own.dispose();
                    ends(v);
                }));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "listener-removes-a-later-one" => {
                let emitter = Emitter::new();
                let later = Later::default();
                let (other, hears) = (later.clone(), t.hears("a"));
                emitter.event().listen(move |v| {
                    hears(v);
                    other.dispose();
                });
                later.set(emitter.event().listen(t.hears("b")));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "listener-adds-another" => {
                let emitter = Emitter::new();
                let (own, trace, hears) = (emitter.clone(), t.clone(), t.hears("a"));
                emitter.event().listen(move |v| {
                    hears(v);
                    if *v == 1 {
                        own.event().listen(trace.hears("new"));
                    }
                });
                emitter.event().listen(t.hears("b"));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "listener-fires-again" => {
                let emitter = Emitter::new();
                let (own, hears) = (emitter.clone(), t.hears("a"));
                emitter.event().listen(move |v| {
                    hears(v);
                    if *v == 1 {
                        own.fire(&2);
                    }
                });
                emitter.event().listen(t.hears("b"));
                emitter.fire(&1);
            }
            "listener-disposes-the-emitter" => {
                let emitter = t.hooked();
                let (own, hears) = (emitter.clone(), t.hears("a"));
                emitter.event().listen(move |v| {
                    hears(v);
                    own.dispose();
                });
                emitter.event().listen(t.hears("b"));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "listener-throws" => {
                let emitter = Emitter::new();
                let hears = t.hears("b");
                emitter.event().listen(t.hears("a"));
                emitter.event().listen(move |v| {
                    hears(v);
                    if *v == 1 {
                        throw();
                    }
                });
                emitter.event().listen(t.hears("c"));
                t.attempt("fire 1", || emitter.fire(&1));
                t.attempt("fire 2", || emitter.fire(&2));
            }
            "first-again-after-last" => {
                let emitter = t.hooked();
                emitter.event().listen(quiet).dispose();
                emitter.event().listen(quiet).dispose();
            }
            "handle-disposed-twice" => {
                let emitter = t.hooked();
                let d = emitter.event().listen(quiet);
                d.dispose();
                d.dispose();
                t.say("end");
            }
            "handle-after-emitter-dispose" => {
                let emitter = t.hooked();
                let d1 = emitter.event().listen(quiet);
                let d2 = emitter.event().listen(quiet);
                emitter.dispose();
                t.say("emitter disposed");
                d1.dispose();
                t.say("one");
                d2.dispose();
                t.say("two");
            }
            "listen-after-emitter-dispose" => {
                let emitter = t.hooked();
                emitter.dispose();
                let d = emitter.event().listen(t.hears("a"));
                emitter.fire(&1);
                d.dispose();
                t.say("end");
            }
            "first-hook-fires" => {
                firing_first(t).event().listen(t.hears("a"));
                t.say("end");
            }
            "first-hook-throws" => {
                let say = t.saying("first");
                let emitter = Emitter::with_options(EmitterOptions {
                    on_will_add_first_listener: Some(Box::new(move || {
                        say();
                        throw();
                    })),
                    on_did_remove_last_listener: None,
                });
                t.attempt("one", || drop(emitter.event().listen(t.hears("a"))));
                t.attempt("two", || drop(emitter.event().listen(t.hears("b"))));
                emitter.fire(&1);
            }
            _ => return false,
        }
        true
    }

    fn run_event(name: &str, t: &Trace) -> bool {
        match name {
            "test-event-once" => {
                let emitter = Emitter::new();
                Event::once(&emitter.event()).listen(t.hears("a"));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "test-event-to-promise" => {
                let emitter = t.hooked();
                let promise = Event::to_promise(&emitter.event());
                t.say("made");
                emitter.fire(&1);
                emitter.fire(&2);
                // Cancelled already: a value that has come is answered all the same, and one that
                // has not come cannot block the test.
                let cancel = CancelToken::new();
                cancel.cancel(CancelReason::Timeout);
                match promise.wait(&cancel) {
                    Ok(value) => t.say(format!("value:{value}")),
                    Err(error) => t.say(format!("no value: {error:?}")),
                }
            }
            "test-event-filter" => {
                let emitter = Emitter::new();
                Event::filter(&emitter.event(), |n| *n > 2).listen(t.hears("a"));
                for v in [1, 3, 2, 5] {
                    emitter.fire(&v);
                }
            }
            "test-event-map" => {
                let emitter = Emitter::<i64>::new();
                let trace = t.clone();
                Event::map(&emitter.event(), |n| format!("val:{n}"))
                    .listen(move |v| trace.say(v.as_str()));
                emitter.fire(&1);
                emitter.fire(&2);
            }
            "none" => {
                let d = Event::<i64>::none().listen(t.hears("called"));
                d.dispose();
                d.dispose();
                t.say("end");
            }
            "once-order-and-hooks" => {
                let emitter = t.hooked();
                let d = Event::once(&emitter.event()).listen(t.hears("a"));
                emitter.fire(&1);
                t.say("fired");
                d.dispose();
                t.say("end");
            }
            "once-disposed-before-the-fire" => {
                let emitter = t.hooked();
                Event::once(&emitter.event()).listen(t.hears("a")).dispose();
                emitter.fire(&1);
            }
            "once-listener-fires-again" => {
                let emitter = Emitter::new();
                let (own, hears) = (emitter.clone(), t.hears("a"));
                Event::once(&emitter.event()).listen(move |v| {
                    hears(v);
                    if *v == 1 {
                        own.fire(&2);
                    }
                });
                emitter.fire(&1);
            }
            "once-fired-while-subscribing" => {
                let emitter = firing_first(t);
                t.attempt("subscribe", || {
                    Event::once(&emitter.event()).listen(t.hears("a"));
                });
                t.attempt("fire", || emitter.fire(&8));
            }
            "filter-and-map-pass-the-handle" => {
                let emitter = t.hooked();
                let filtered = Event::filter(&emitter.event(), |n| *n != 2);
                let d = Event::map(&filtered, |n| n * 10).listen(t.hears("a"));
                for v in [1, 2, 3] {
                    emitter.fire(&v);
                }
                d.dispose();
                emitter.fire(&4);
            }
            _ => return false,
        }
        true
    }

    fn run_combined(name: &str, t: &Trace) -> bool {
        let one = t.emitter("one first", "one last");
        let two = t.emitter("two first", "two last");
        match name {
            "test-relay-switch" => {
                let (one, two, relay) = (Emitter::new(), Emitter::new(), Relay::new());
                relay.event().listen(t.hears("a"));
                relay.set_input(&one.event());
                one.fire(&1);
                relay.set_input(&two.event());
                one.fire(&2);
                two.fire(&3);
            }
            "test-multiplexer" => {
                let (one, two) = (Emitter::new(), Emitter::new());
                let mux = EventMultiplexer::new();
                mux.add(&one.event());
                mux.add(&two.event());
                mux.event().listen(t.hears("a"));
                one.fire(&1);
                two.fire(&2);
            }
            "relay-hooks-of-the-inputs" => {
                let relay = Relay::new();
                relay.set_input(&one.event());
                relay.set_input(&two.event());
                relay.event().listen(t.hears("a"));
                two.fire(&1);
                relay.dispose();
                two.fire(&2);
                t.say("disposed");
                relay.set_input(&one.event());
                one.fire(&3);
            }
            "multiplexer-hooks-of-the-sources" => {
                let three = t.emitter("three first", "three last");
                let mux = EventMultiplexer::new();
                mux.event().listen(t.hears("a"));
                let d = mux.add(&one.event());
                mux.add(&two.event());
                d.dispose();
                one.fire(&1);
                two.fire(&2);
                mux.dispose();
                t.say("disposed");
                mux.add(&three.event());
                three.fire(&3);
            }
            "multiplexer-disposed-twice" => {
                let mux = EventMultiplexer::<i64>::new();
                let trace = t.clone();
                mux.add(&Event::new(move |_| plain(trace.saying("source"))));
                mux.dispose();
                mux.dispose();
            }
            _ => return false,
        }
        true
    }

    fn run_cancellation(name: &str, t: &Trace) -> bool {
        let source = CancellationTokenSource::new();
        let requested =
            |token: &CancellationToken| format!("requested:{}", token.is_cancellation_requested());
        let calls = |text: &str| {
            let say = t.saying(text);
            move |_: &()| say()
        };
        match name {
            "test-cancel-once" => {
                let event = source.token().on_cancellation_requested();
                event.listen(calls("cancelled"));
                source.cancel();
                source.cancel();
            }
            "token-none" => {
                let none = CancellationToken::none();
                t.say(requested(&none));
                none.on_cancellation_requested()
                    .listen(calls("called"))
                    .dispose();
            }
            "token-after-cancel" => {
                let token = source.token();
                t.say(requested(&token));
                let (trace, own) = (t.clone(), Arc::downgrade(&token));
                token.on_cancellation_requested().listen(move |()| {
                    let token = own.upgrade().expect("the token stands");
                    trace.say(format!("called, {}", requested(&token)));
                });
                source.cancel();
                t.say(requested(&token));
                token.on_cancellation_requested().listen(calls("late"));
                t.say(format!("same:{}", Arc::ptr_eq(&source.token(), &token)));
            }
            "token-first-asked-after-cancel" => {
                source.cancel();
                t.say(requested(&source.token()));
                let event = source.token().on_cancellation_requested();
                event.listen(calls("late"));
                source.cancel();
            }
            "source-disposed-then-cancelled" => {
                let event = source.token().on_cancellation_requested();
                event.listen(calls("called"));
                source.dispose();
                source.cancel();
                t.say("end");
            }
            _ => return false,
        }
        true
    }

    fn run(name: &str) -> Vec<String> {
        let t = Trace::default();
        let runners = [
            run_disposables,
            run_emitter,
            run_event,
            run_combined,
            run_cancellation,
        ];
        assert!(
            runners.iter().any(|runner| runner(name, &t)),
            "no case is named {name}"
        );
        t.lines()
    }

    fn recorded_cases() -> Vec<(String, Vec<String>)> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "case")
            .map(|row| {
                let trace = row["trace"].as_array().expect("a trace");
                let trace = trace
                    .iter()
                    .map(|t| t.as_str().expect("a text").to_string());
                let name = row["name"].as_str().expect("a name").to_string();
                (name, trace.collect())
            })
            .collect()
    }

    /// The one case whose answer differs on purpose; the next test holds it.
    const DEVIATION: &str = "once-fired-while-subscribing";

    #[test]
    fn every_recorded_case_leaves_the_trace_of_the_original() {
        let cases = recorded_cases();
        assert_eq!(cases.len(), 49);
        let wrong: Vec<String> = cases
            .iter()
            .filter(|(name, _)| name != DEVIATION)
            .filter_map(|(name, expected)| {
                let got = run(name);
                (got != *expected).then(|| format!("{name}: {got:?}, original {expected:?}"))
            })
            .collect();
        assert!(
            wrong.is_empty(),
            "{} wrong:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn once_hears_an_event_that_is_fired_while_it_subscribes() {
        // What the original does: row `once-fired-while-subscribing`, a ReferenceError.
        let cases = recorded_cases();
        let (_, original) = cases
            .iter()
            .find(|(name, _)| name == DEVIATION)
            .expect("the row stands");
        assert_eq!(
            original[..],
            ["first", "subscribe:throws ReferenceError", "fire:ok"]
        );
        // What this port does, a recorded deviation.
        assert_eq!(
            run(DEVIATION),
            ["first", "a:7", "last", "subscribe:ok", "fire:ok"]
        );
    }

    #[test]
    fn a_shared_listener_added_twice_is_one_entry() {
        // Beside it stands the original's row `same-listener-twice`.
        let t = Trace::default();
        let emitter = Emitter::new();
        let shared: Listener<i64> = Arc::new(t.hears("a"));
        emitter.event().subscribe(shared.clone());
        emitter.event().subscribe(shared);
        emitter.event().listen(t.hears("b"));
        emitter.fire(&1);
        assert_eq!(t.lines(), ["a:1", "b:1"]);
    }

    #[test]
    fn a_promise_waits_for_a_later_event_and_ends_with_its_token() {
        let emitter = Emitter::new();
        let limit = Duration::from_secs(10);
        for fires in [true, false] {
            let promise = Event::to_promise(&emitter.event());
            let cancel = CancelToken::new();
            let (sender, answer) = mpsc::channel();
            let token = cancel.clone();
            let waiter = std::thread::spawn(move || sender.send(promise.wait(&token)));
            if fires {
                emitter.fire(&5_i64);
            } else {
                cancel.cancel(CancelReason::User);
            }
            let got = answer.recv_timeout(limit);
            // Frees the waiter whatever came, so that the join below ends.
            cancel.cancel(CancelReason::Timeout);
            assert!(waiter.join().is_ok());
            match got.expect("an answer within the limit") {
                Ok(value) => assert!(fires && value == 5),
                Err(RtError::Cancelled(reason)) => {
                    assert!(!fires && matches!(reason, CancelReason::User));
                }
                Err(error) => panic!("{error:?}"),
            }
        }
    }
}
