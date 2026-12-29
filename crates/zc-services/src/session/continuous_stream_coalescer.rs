//! Port of `packages/services/src/session/continuousStreamCoalescer.ts` (226 lines).
//!
//! Thousands of chunks of one to five characters become one event for each frame: adjacent chunks
//! of one task, trace, parent and message are joined, and of the usage and of the retry state only
//! the newest is kept, at the place of the first. They go on after 16 ms, 4096 UTF-16 units or 128
//! events, and before every other event, so that the order of tools, permissions and ends stays.
//! Nothing in the original calls this file but its test.
//!
//! THREADS. The original has one; here the timer has its own. What is flushed goes into one queue
//! under the lock of the state, and one thread at a time empties it, with NO lock held in `emit`:
//! - When `accept` or `flush` returns, what that call flushed has been emitted; `flush` waits for
//!   everything that was flushed before it too. While another thread emits, the caller WAITS for
//!   it, so A CALLER MUST NOT HOLD, WHILE IT CALLS `accept`, `flush` OR `dispose`, ANYTHING THAT ITS
//!   `emit` WAITS FOR. The wait takes no token; it ends when `emit` ends.
//! - The timer's thread serves the whole program and waits for nobody: if a caller is emitting, the
//!   timer leaves its batch to it, and the caller sends it before it gives up its turn. Where nobody
//!   emits, the timer's thread does, so AN `emit` THAT IS SLOW HOLDS EVERY TIMER OF THE PROGRAM FOR
//!   THAT LONG, as the original's one thread does.
//! - A call from inside `emit` is emitted at once and nested, as in the original.
//! - After `dispose` has returned nothing is emitted, unless it was called from inside `emit`: then
//!   the rest of what was already flushed goes on, as in the original.
//! - A timer that fires late flushes nothing: it knows its own number. It holds a `Weak`.
//!
//! RECORDED DEVIATIONS:
//! - `Drop` without `dispose` emits what is pending, unless the thread is panicking. The original's
//!   timer keeps that text alive and emits it a frame later.
//! - AN `emit` THAT PANICS loses the rest of its batch, as an error does in the original, and the
//!   panic goes to the caller whose batch it was; later batches go on. On the timer's thread, where
//!   the original's error is uncaught (read, not probed), the first panic is kept and raised again
//!   once, by the next `accept`, `flush` or `dispose` from outside `emit`, after that call has done
//!   its work. In `Drop` a panic is let go.
//! - A `flush` WITH NOTHING OF ITS OWN waits for what was flushed before it; the original, with its
//!   one thread, has nothing to wait for. It takes no panic of another caller's batch.
//! - A chunk that ends in half a surrogate pair cannot stand in a `String`; the original joins the
//!   halves.
//!
//! No Debug: [`ContinuousStreamCoalescerOptions`], [`ContinuousStreamCoalescer`] and what is pending
//! hold the text of a conversation or a function that is given it.
//!
//! Proven by lanes/t26/continuous_stream_coalescer_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::Duration;

use zc_json::utf16;
use zc_rt::Clock;
use zc_rt::clock::Scheduled;
use zc_shared::zcode_task_types_core::{TaskStreamMirrorableEvent, ZCodeStreamEvent};

const CONTINUOUS_CHUNK_FLUSH_DELAY_MS: u64 = 16;
const CONTINUOUS_CHUNK_MAX_CHARS: usize = 4096;
const CONTINUOUS_CHUNK_MAX_EVENTS: usize = 128;
const CONTINUOUS_CHUNK_KEY_SEPARATOR: &str = "\u{0}";

/// What [`create_continuous_stream_coalescer`] is given.
pub struct ContinuousStreamCoalescerOptions {
    /// Takes every event that goes on.
    pub emit: Arc<dyn Fn(ZCodeStreamEvent) + Send + Sync>,
    pub clock: Arc<dyn Clock>,
    /// 16 where absent; 0 (the original's "0 or less") hands every event on at once.
    pub flush_delay_ms: Option<u64>,
    /// In UTF-16 units; 4096 where absent.
    pub max_chars: Option<usize>,
    /// 128 where absent.
    pub max_events: Option<usize>,
}

enum PendingKind {
    Chunk {
        chunk_count: usize,
        char_count: usize,
    },
    State,
}

struct PendingItem {
    event: ZCodeStreamEvent,
    merge_key: String,
    kind: PendingKind,
}

type Panic = Box<dyn Any + Send>;

struct Batch {
    ticket: u64,
    of_the_timer: bool,
    events: Vec<ZCodeStreamEvent>,
}

struct Timer {
    number: u64,
    _scheduled: Scheduled,
}

#[derive(Default)]
struct State {
    pending: Vec<PendingItem>,
    timer: Option<Timer>,
    timers: u64,
    disposed: bool,
    batches: VecDeque<Batch>,
    /// The ticket of the last batch that was queued, and of the last that was emitted.
    queued: u64,
    emitted: u64,
    emitting: Option<ThreadId>,
    /// By the ticket of the batch, until its caller takes it.
    panics: Vec<(u64, Panic)>,
    timer_panic: Option<Panic>,
}

impl State {
    fn take_pending(&mut self) -> Vec<ZCodeStreamEvent> {
        self.timer = None;
        self.pending.drain(..).map(|item| item.event).collect()
    }

    fn queue(&mut self, events: Vec<ZCodeStreamEvent>, of_the_timer: bool) {
        self.queued += 1;
        self.batches.push_back(Batch {
            ticket: self.queued,
            of_the_timer,
            events,
        });
    }
}

/// How an event is joined with those that wait.
enum Coalescible {
    Chunk(String),
    State(String),
    No,
}

fn merge_key(parts: &[&str]) -> String {
    parts.join(CONTINUOUS_CHUNK_KEY_SEPARATOR)
}

fn coalescible(event: &ZCodeStreamEvent) -> Coalescible {
    let ZCodeStreamEvent::Mirrorable(event) = event else {
        return Coalescible::No;
    };
    match event {
        TaskStreamMirrorableEvent::AgentMessageChunk(chunk) if chunk.zcode_timeline.is_none() => {
            let parent = chunk.parent_tool_use_id.value_ref();
            Coalescible::Chunk(merge_key(&[
                "agent_message_chunk",
                &chunk.task_id,
                &chunk.trace_id,
                parent.map_or("", String::as_str),
                chunk.message_id.as_deref().unwrap_or_default(),
            ]))
        }
        TaskStreamMirrorableEvent::AgentThoughtChunk(chunk) => {
            let parent = chunk.parent_tool_use_id.value_ref();
            Coalescible::Chunk(merge_key(&[
                "agent_thought_chunk",
                &chunk.task_id,
                &chunk.trace_id,
                parent.map_or("", String::as_str),
                "",
            ]))
        }
        TaskStreamMirrorableEvent::UsageUpdate(update) => Coalescible::State(merge_key(&[
            "usage_update",
            &update.task_id,
            &update.trace_id,
        ])),
        // Retries come often, but a title or a target is a change of the session: only an update of
        // the retry state alone may wait.
        TaskStreamMirrorableEvent::SessionInfoUpdate(update)
            if update.title.is_absent()
                && update.target.is_none()
                && !update.api_retry.is_absent() =>
        {
            Coalescible::State(merge_key(&[
                "session_info_update",
                &update.task_id,
                &update.trace_id,
            ]))
        }
        _ => Coalescible::No,
    }
}

fn content_mut(event: &mut ZCodeStreamEvent) -> Option<&mut String> {
    match event {
        ZCodeStreamEvent::Mirrorable(TaskStreamMirrorableEvent::AgentMessageChunk(chunk)) => {
            Some(&mut chunk.content)
        }
        ZCodeStreamEvent::Mirrorable(TaskStreamMirrorableEvent::AgentThoughtChunk(chunk)) => {
            Some(&mut chunk.content)
        }
        _ => None,
    }
}

struct Shared {
    emit: Arc<dyn Fn(ZCodeStreamEvent) + Send + Sync>,
    clock: Arc<dyn Clock>,
    flush_delay_ms: u64,
    max_chars: usize,
    max_events: usize,
    state: Mutex<State>,
    /// A batch is out, or nobody emits any more.
    turn: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.turn
            .wait(state)
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn schedule_flush(self: &Arc<Self>, state: &mut State) {
        if state.timer.is_some() || state.disposed || self.flush_delay_ms == 0 {
            return;
        }
        state.timers += 1;
        let number = state.timers;
        let shared = Arc::downgrade(self);
        let task = move || {
            if let Some(shared) = shared.upgrade() {
                shared.on_timer(number);
            }
        };
        let delay = Duration::from_millis(self.flush_delay_ms);
        state.timer = Some(Timer {
            number,
            _scheduled: self.clock.schedule(delay, Box::new(task)),
        });
    }

    fn on_timer(&self, number: u64) {
        let mut state = self.lock();
        if state
            .timer
            .as_ref()
            .is_none_or(|timer| timer.number != number)
        {
            return;
        }
        let events = state.take_pending();
        if events.is_empty() {
            return;
        }
        state.queue(events, true);
        if state.emitting.is_none() {
            drop(self.emit_queued(state));
        }
    }

    /// Takes the event in and answers what goes on now.
    fn take_in(
        self: &Arc<Self>,
        state: &mut State,
        mut event: ZCodeStreamEvent,
    ) -> Vec<ZCodeStreamEvent> {
        let full = match coalescible(&event) {
            Coalescible::No => {
                let mut events = state.take_pending();
                events.push(event);
                return events;
            }
            Coalescible::State(merge_key) => {
                let same = |item: &&mut PendingItem| {
                    matches!(item.kind, PendingKind::State) && item.merge_key == merge_key
                };
                if let Some(item) = state.pending.iter_mut().find(same) {
                    item.event = event;
                    return Vec::new();
                }
                state.pending.push(PendingItem {
                    event,
                    merge_key,
                    kind: PendingKind::State,
                });
                state.pending.len() >= self.max_events
            }
            Coalescible::Chunk(merge_key) => {
                let content = content_mut(&mut event);
                let length = content.map_or(0, |content| utf16::len(content));
                if let Some(last) = state.pending.last_mut()
                    && last.merge_key == merge_key
                    && let PendingKind::Chunk {
                        chunk_count,
                        char_count,
                    } = &mut last.kind
                {
                    if let (Some(joined), Some(content)) =
                        (content_mut(&mut last.event), content_mut(&mut event))
                    {
                        joined.push_str(content);
                    }
                    *chunk_count += 1;
                    *char_count += length;
                    if *char_count >= self.max_chars || *chunk_count >= self.max_events {
                        return state.take_pending();
                    }
                    return Vec::new();
                }
                state.pending.push(PendingItem {
                    event,
                    merge_key,
                    kind: PendingKind::Chunk {
                        chunk_count: 1,
                        char_count: length,
                    },
                });
                length >= self.max_chars || state.pending.len() >= self.max_events
            }
        };
        if full || self.flush_delay_ms == 0 {
            return state.take_pending();
        }
        self.schedule_flush(state);
        Vec::new()
    }

    /// Empties the queue as the one thread that emits.
    fn emit_queued<'a>(&'a self, mut state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        state.emitting = Some(std::thread::current().id());
        while let Some(batch) = state.batches.pop_front() {
            drop(state);
            let events = batch.events;
            let result = catch_unwind(AssertUnwindSafe(|| {
                events.into_iter().for_each(&*self.emit)
            }));
            state = self.lock();
            state.emitted = batch.ticket;
            if let Err(panic) = result {
                if batch.of_the_timer {
                    state.timer_panic.get_or_insert(panic);
                } else {
                    state.panics.push((batch.ticket, panic));
                }
            }
            self.turn.notify_all();
        }
        state.emitting = None;
        self.turn.notify_all();
        state
    }

    /// Emits `events` and, for a flush, everything that was queued before; answers the panic that
    /// the caller raises.
    fn send<'a>(
        &'a self,
        mut state: MutexGuard<'a, State>,
        events: Vec<ZCodeStreamEvent>,
        flushes: bool,
    ) -> Option<Panic> {
        if state.emitting == Some(std::thread::current().id()) {
            drop(state);
            events.into_iter().for_each(&*self.emit);
            return None;
        }
        let own = if !events.is_empty() {
            state.queue(events, false);
            Some(state.queued)
        } else if flushes {
            None
        } else {
            return state.timer_panic.take();
        };
        let ticket = state.queued;
        while state.emitted < ticket {
            state = if state.emitting.is_none() {
                self.emit_queued(state)
            } else {
                self.wait(state)
            };
        }
        // A call that queued nothing waited for the batch of another caller, whose panic it leaves.
        match state.panics.iter().position(|(of, _)| Some(*of) == own) {
            Some(index) => Some(state.panics.swap_remove(index).1),
            None => state.timer_panic.take(),
        }
    }
}

fn raise(panic: Option<Panic>) {
    if let Some(panic) = panic {
        resume_unwind(panic);
    }
}

/// Joins the small chunks of a stream; made by [`create_continuous_stream_coalescer`].
pub struct ContinuousStreamCoalescer {
    shared: Arc<Shared>,
}

pub fn create_continuous_stream_coalescer(
    options: ContinuousStreamCoalescerOptions,
) -> ContinuousStreamCoalescer {
    let ContinuousStreamCoalescerOptions {
        emit,
        clock,
        flush_delay_ms,
        max_chars,
        max_events,
    } = options;
    ContinuousStreamCoalescer {
        shared: Arc::new(Shared {
            emit,
            clock,
            flush_delay_ms: flush_delay_ms.unwrap_or(CONTINUOUS_CHUNK_FLUSH_DELAY_MS),
            max_chars: max_chars.unwrap_or(CONTINUOUS_CHUNK_MAX_CHARS),
            max_events: max_events.unwrap_or(CONTINUOUS_CHUNK_MAX_EVENTS),
            state: Mutex::default(),
            turn: Condvar::new(),
        }),
    }
}

impl ContinuousStreamCoalescer {
    /// Holds the event back or hands it on, behind everything that waits. After `dispose` it does
    /// nothing.
    pub fn accept(&self, event: ZCodeStreamEvent) {
        let mut state = self.shared.lock();
        let events = if state.disposed {
            Vec::new()
        } else {
            self.shared.take_in(&mut state, event)
        };
        raise(self.shared.send(state, events, false));
    }

    /// Hands on what waits.
    pub fn flush(&self) {
        let mut state = self.shared.lock();
        let events = state.take_pending();
        raise(self.shared.send(state, events, true));
    }

    /// Drops what waits and ends an emission that is under way.
    pub fn dispose(&self) {
        let mut state = self.shared.lock();
        state.disposed = true;
        drop(state.take_pending());
        if state.emitting == Some(std::thread::current().id()) {
            return;
        }
        while state.emitting.is_some() {
            state = self.shared.wait(state);
        }
        let panic = state.timer_panic.take();
        drop(state);
        raise(panic);
    }
}

impl Drop for ContinuousStreamCoalescer {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        let events = state.take_pending();
        state.disposed = true;
        if !std::thread::panicking() {
            let send = AssertUnwindSafe(|| self.shared.send(state, events, true));
            drop(catch_unwind(send));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{OnceLock, Weak};
    use std::time::Instant;

    use serde_json::{Value, json};
    use zc_json::js_parse::js_json_parse;
    use zc_rt::FakeClock;

    use super::*;

    const RECORD: &str =
        include_str!("../../../../lanes/t26/continuous_stream_coalescer_probe.out");
    const LIMIT: Duration = Duration::from_secs(20);

    fn event(value: &Value) -> ZCodeStreamEvent {
        serde_json::from_value(value.clone()).expect("a recorded event has the wire form")
    }

    fn limit(options: &Value, name: &str) -> Option<usize> {
        options[name].as_u64().map(|limit| limit as usize)
    }

    fn run(coalescer: &ContinuousStreamCoalescer, clock: &FakeClock, step: &Value) {
        match step["op"].as_str() {
            Some("accept") => {
                for _ in 0..step["times"].as_u64().unwrap_or(1) {
                    coalescer.accept(event(&step["event"]));
                }
            }
            Some("flush") => coalescer.flush(),
            Some("dispose") => coalescer.dispose(),
            _ => clock.advance(Duration::from_millis(step["ms"].as_u64().unwrap_or(0))),
        }
    }

    /// What each step emitted, whether it failed, and how many timers stood after it.
    type Log = Vec<(Vec<Value>, bool, usize)>;

    fn play(row: &Value) -> Log {
        let clock = Arc::new(FakeClock::new(0));
        let emitted: Arc<Mutex<(Vec<Value>, u64)>> = Arc::default();
        let itself: Arc<OnceLock<Weak<ContinuousStreamCoalescer>>> = Arc::default();
        let emit = {
            let (clock, emitted, itself) = (clock.clone(), emitted.clone(), itself.clone());
            let inside = row["inside"].clone();
            move |event: ZCodeStreamEvent| {
                let count = {
                    let mut emitted = emitted.lock().unwrap_or_else(|p| p.into_inner());
                    let event = serde_json::to_value(event).expect("an event is JSON");
                    emitted.0.push(event);
                    emitted.1 += 1;
                    emitted.1
                };
                if inside["at"].as_u64() != Some(count) {
                    return;
                }
                assert!(inside["fails"] != true, "planted");
                if let Some(coalescer) = itself.get().and_then(Weak::upgrade) {
                    run(&coalescer, &clock, &inside["step"]);
                }
            }
        };
        let options = &row["options"];
        let coalescer = Arc::new(create_continuous_stream_coalescer(
            ContinuousStreamCoalescerOptions {
                emit: Arc::new(emit),
                clock: clock.clone(),
                flush_delay_ms: options["flushDelayMs"].as_u64(),
                max_chars: limit(options, "maxChars"),
                max_events: limit(options, "maxEvents"),
            },
        ));
        let _ = itself.set(Arc::downgrade(&coalescer));
        let steps = row["steps"].as_array().expect("a script has steps");
        let mut log = Log::new();
        for step in steps {
            let failed = catch_unwind(AssertUnwindSafe(|| run(&coalescer, &clock, step))).is_err();
            let mut emitted = emitted.lock().unwrap_or_else(|p| p.into_inner());
            log.push((
                std::mem::take(&mut emitted.0),
                failed,
                clock.pending_tasks(),
            ));
        }
        log
    }

    /// Case by case; the texts stay out of the failure.
    #[test]
    fn the_scripts_run_as_in_the_original() {
        let mut wrong = Vec::new();
        let mut seen = 0;
        for line in RECORD.lines() {
            let row = js_json_parse(line).expect("a row is JSON");
            if row["kind"] != "script" {
                continue;
            }
            seen += 1;
            let mut expected = Log::new();
            for step in row["log"].as_array().expect("a script has a log") {
                expected.push((
                    step["emitted"].as_array().cloned().unwrap_or_default(),
                    step["failed"] == true,
                    step["timers"].as_array().map_or(0, Vec::len),
                ));
            }
            // The timer's failure is kept for the next call of a caller (a recorded deviation).
            if row["case"] == "fails-in-the-timer" {
                assert!(expected[2].1 && !expected[3].1, "the row stands");
                expected[2].1 = false;
                expected[3].1 = true;
            }
            if play(&row) != expected {
                wrong.push(row["case"].as_str().unwrap_or_default().to_string());
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
        assert_eq!(seen, 43);
    }

    /// A coalescer whose `emit` writes the texts down, stops at "hold" until the test opens it, and
    /// panics at "bad". A text of its own message is never joined with another.
    struct Bench {
        coalescer: Arc<ContinuousStreamCoalescer>,
        clock: Arc<FakeClock>,
        texts: Arc<Mutex<Vec<String>>>,
        held: Receiver<()>,
        open: Sender<()>,
    }

    impl Bench {
        fn new() -> Self {
            let clock = Arc::new(FakeClock::new(0));
            let texts: Arc<Mutex<Vec<String>>> = Arc::default();
            let (hold, held) = channel();
            let (open, opened) = channel::<()>();
            let (hold, opened) = (Mutex::new(hold), Mutex::new(opened));
            let log = texts.clone();
            let note = move |text: &str| {
                let mut log = log.lock().unwrap_or_else(|p| p.into_inner());
                log.push(text.to_string());
            };
            let emit = move |mut event: ZCodeStreamEvent| {
                let text = content_mut(&mut event).map(std::mem::take);
                let text = text.unwrap_or_default();
                note(&text);
                assert!(text != "bad", "planted");
                if text == "hold" {
                    let _ = hold.lock().unwrap_or_else(|p| p.into_inner()).send(());
                    let opened = opened.lock().unwrap_or_else(|p| p.into_inner());
                    opened
                        .recv_timeout(LIMIT)
                        .expect("the test opens the latch");
                    note("held");
                }
            };
            let coalescer = create_continuous_stream_coalescer(ContinuousStreamCoalescerOptions {
                emit: Arc::new(emit),
                clock: clock.clone(),
                flush_delay_ms: None,
                max_chars: None,
                max_events: None,
            });
            Self {
                coalescer: Arc::new(coalescer),
                clock,
                texts,
                held,
                open,
            }
        }

        fn accept(&self, text: &str) {
            self.coalescer.accept(event(&json!({
                "type": "agent_message_chunk", "taskId": "t", "traceId": "r",
                "messageId": text, "content": text,
            })));
        }

        fn texts(&self) -> Vec<String> {
            let texts = self.texts.lock().unwrap_or_else(|p| p.into_inner());
            texts.clone()
        }

        fn frame(&self) {
            self.clock.advance(Duration::from_millis(16));
        }

        /// Runs `call` on a thread; the answer is whether it panicked and the texts at its return.
        fn beside(&self, call: fn(&ContinuousStreamCoalescer)) -> Receiver<(bool, Vec<String>)> {
            let (coalescer, texts) = (self.coalescer.clone(), self.texts.clone());
            let (answer, answers) = channel();
            std::thread::spawn(move || {
                let failed = catch_unwind(AssertUnwindSafe(|| call(&coalescer))).is_err();
                let texts = texts.lock().unwrap_or_else(|p| p.into_inner()).clone();
                let _ = answer.send((failed, texts));
            });
            answers
        }

        /// A thread that stands inside `emit`.
        fn hold(&self) -> Receiver<(bool, Vec<String>)> {
            self.accept("hold");
            let answer = self.beside(ContinuousStreamCoalescer::flush);
            self.held.recv_timeout(LIMIT).expect("emit is reached");
            answer
        }

        /// Waits until the state says that a call stands where the test needs it.
        fn until(&self, stands: fn(&State) -> bool) {
            let end = Instant::now() + LIMIT;
            while !stands(&self.coalescer.shared.lock()) {
                assert!(Instant::now() < end, "the state is reached in time");
                std::thread::yield_now();
            }
        }

        /// A thread whose `flush` has nothing of its own and waits. All that it changes in the
        /// state is the timer, which it clears under the lock that its wait gives back: the test
        /// puts one there.
        fn flush_nothing(&self) -> Receiver<(bool, Vec<String>)> {
            let far = Duration::from_secs(3600);
            let timer = Timer {
                number: 0,
                _scheduled: self.clock.schedule(far, Box::new(|| {})),
            };
            self.coalescer.shared.lock().timer = Some(timer);
            let answer = self.beside(ContinuousStreamCoalescer::flush);
            self.until(|state| state.timer.is_none());
            answer
        }
    }

    fn answer(of: &Receiver<(bool, Vec<String>)>) -> (bool, Vec<String>) {
        of.recv_timeout(LIMIT).expect("the call returns")
    }

    #[test]
    fn a_flush_with_nothing_of_its_own_returns_when_what_was_flushed_before_it_is_out() {
        let bench = Bench::new();
        let first = bench.hold();
        let second = bench.flush_nothing();
        bench.open.send(()).expect("the latch stands");
        assert_eq!(answer(&second), (false, vec!["hold".into(), "held".into()]));
        assert!(!answer(&first).0, "the first");
    }

    #[test]
    fn a_flush_with_nothing_of_its_own_takes_no_panic_of_another_caller() {
        let bench = Bench::new();
        bench.accept("hold");
        bench.accept("bad");
        let owner = bench.beside(ContinuousStreamCoalescer::flush);
        bench.held.recv_timeout(LIMIT).expect("emit is reached");
        let other = bench.flush_nothing();
        // Behind the batch that panics stands the timer's: its owner gives the lock back to emit
        // it before it takes its panic, and the other caller wakes.
        bench.accept("hold");
        bench.frame();
        assert_eq!(bench.coalescer.shared.lock().batches.len(), 1);
        bench.open.send(()).expect("the latch stands");
        bench.held.recv_timeout(LIMIT).expect("emit is reached");
        assert!(!answer(&other).0, "the other caller has no panic");
        bench.open.send(()).expect("the latch stands");
        assert!(answer(&owner).0, "the owner has its panic");
    }

    #[test]
    fn a_flush_returns_when_its_batch_is_out_and_the_batches_keep_their_order() {
        let bench = Bench::new();
        let first = bench.hold();
        bench.accept("b");
        let second = bench.beside(ContinuousStreamCoalescer::flush);
        // The batch is queued under the lock that the wait gives back: the call waits now.
        bench.until(|state| state.batches.len() == 1);
        assert!(second.try_recv().is_err(), "it waits");
        assert_eq!(bench.texts(), ["hold"]);
        bench.open.send(()).expect("the latch stands");
        assert_eq!(
            answer(&second),
            (false, vec!["hold".into(), "held".into(), "b".into()])
        );
        assert!(!answer(&first).0, "the first");
    }

    #[test]
    fn a_dispose_ends_the_emission_under_way_and_nothing_follows() {
        let bench = Bench::new();
        let first = bench.hold();
        bench.accept("lost");
        let dispose = bench.beside(ContinuousStreamCoalescer::dispose);
        bench.until(|state| state.disposed);
        assert!(dispose.try_recv().is_err(), "it waits");
        bench.open.send(()).expect("the latch stands");
        let expected = vec!["hold".to_string(), "held".to_string()];
        assert_eq!(answer(&dispose), (false, expected.clone()));
        assert!(!answer(&first).0, "the first");
        bench.accept("late");
        bench.coalescer.flush();
        bench.frame();
        assert_eq!(bench.texts(), expected);
    }

    #[test]
    fn a_timer_leaves_its_batch_to_the_caller_that_emits() {
        let bench = Bench::new();
        let first = bench.hold();
        bench.accept("b");
        bench.frame();
        assert_eq!(
            bench.texts(),
            ["hold"],
            "the timer came back without waiting"
        );
        assert_eq!(bench.coalescer.shared.lock().batches.len(), 1);
        bench.open.send(()).expect("the latch stands");
        assert_eq!(
            answer(&first),
            (false, vec!["hold".into(), "held".into(), "b".into()])
        );
    }

    #[test]
    fn a_timer_that_is_too_late_flushes_nothing() {
        let bench = Bench::new();
        bench.accept("a");
        let late = bench.coalescer.shared.lock().timers;
        bench.coalescer.flush();
        bench.accept("b");
        bench.coalescer.shared.on_timer(late);
        assert_eq!(bench.texts(), ["a"]);
        bench.frame();
        assert_eq!(bench.texts(), ["a", "b"]);
    }

    #[test]
    fn a_panic_goes_to_the_caller_whose_batch_it_was() {
        let bench = Bench::new();
        let first = bench.hold();
        bench.accept("bad");
        let second = bench.beside(ContinuousStreamCoalescer::flush);
        bench.until(|state| state.batches.len() == 1);
        bench.accept("c");
        let third = bench.beside(ContinuousStreamCoalescer::flush);
        bench.until(|state| state.batches.len() == 2);
        bench.open.send(()).expect("the latch stands");
        assert!(answer(&second).0, "the second");
        assert!(!answer(&first).0, "the first");
        let all = ["hold", "held", "bad", "c"].map(str::to_string).to_vec();
        assert_eq!(answer(&third), (false, all));
    }

    #[test]
    fn a_panic_on_the_timers_thread_is_raised_once_by_the_next_call() {
        type Call = (&'static str, fn(&Bench));
        let calls: [Call; 3] = [
            ("accept", |bench| bench.accept("c")),
            ("flush", |bench| bench.coalescer.flush()),
            ("dispose", |bench| bench.coalescer.dispose()),
        ];
        for (name, call) in calls {
            let bench = Bench::new();
            bench.accept("bad");
            bench.frame();
            let raised = catch_unwind(AssertUnwindSafe(|| call(&bench)));
            let payload = raised.expect_err(name);
            assert!(
                payload.downcast_ref() == Some(&"planted"),
                "{name}: payload"
            );
            let again = catch_unwind(AssertUnwindSafe(|| call(&bench)));
            assert!(again.is_ok(), "{name}: once");
            // The event of the call that raised was not lost.
            bench.frame();
            let kept = bench.texts().iter().any(|text| text.starts_with('c'));
            assert_eq!(kept, name == "accept", "{name}: event");
        }
    }

    #[test]
    fn a_drop_emits_what_is_pending_once_unless_disposed() {
        let dropped = |prepare: fn(&Bench)| {
            let bench = Bench::new();
            prepare(&bench);
            let Bench {
                coalescer,
                clock,
                texts,
                ..
            } = bench;
            drop(coalescer);
            clock.advance(Duration::from_millis(100));
            texts.lock().unwrap_or_else(|p| p.into_inner()).clone()
        };
        assert_eq!(dropped(|bench| bench.accept("a")), ["a"], "pending");
        let disposed = dropped(|bench| {
            bench.accept("a");
            bench.coalescer.dispose();
        });
        assert!(disposed.is_empty(), "disposed");
        assert_eq!(
            dropped(|bench| bench.accept("bad")),
            ["bad"],
            "its own panic"
        );
        let kept = dropped(|bench| {
            bench.accept("bad");
            bench.frame();
        });
        assert_eq!(kept, ["bad"], "a kept panic");
    }
}
