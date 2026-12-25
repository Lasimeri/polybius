//! Port of `packages/services/src/zcode-agent/agentStderrCollector.ts` (46 lines): the reader of an
//! agent's error output, line by line. That output lives apart from the protocol: when the process
//! has ended, the last diagnosis can still stand in the pipe.
//!
//! The end comes with the end of the input, with an error of it, or with the earliest limit that
//! was set; it ends every wait, and behind it no line is reported. A failure of this output alone
//! says nothing about the protocol on the other two pipes, so no error leaves this file.
//!
//! The lines are those of node's readline: LF, CR LF, CR, U+2028 and U+2029 end one; a CR at the
//! end of a chunk and an LF that comes within 100 ms are one end, an LF that comes later is an
//! empty line. A last line without an end is reported at the end of the input, but not after an
//! error. Bytes that are no UTF-8 become U+FFFD, and a character that the input's end cuts off is
//! lost, as there.
//!
//! THE READER THREAD STANDS IN ITS READ AS LONG AS THE INPUT STAYS OPEN: a limit ends the waits,
//! not the thread. It ends with its input, which a grandchild of the agent can hold open.
//!
//! Differences:
//! - Behind the limit the thread reads on and throws away what comes, so that nobody who still
//!   writes is blocked. The original pauses the stream, and a full pipe stops the writer.
//! - A line whose report began before the limit can still be in the listener's hands when a wait
//!   ends: the listener is called with no lock held.
//! - The wait blocks and takes a cancel token, which the original does not have. A cancelled wait
//!   leaves the limit that it has set. For the original's caller that sets a limit and waits for
//!   nothing (zcodeStdioTransport.ts, line 104) there is [`AgentStderrCollector::limit_drain`].
//! - All times come from the clock that is handed in, by its monotonic count; the original takes
//!   the wall clock for the limits and for the 100 ms.
//! - A listener that panics ends the reading and every wait; in the original its error ends the
//!   process. If no thread can be started, the collector has ended from the beginning.
//!
//! Read, not probed: the edge of the 100 ms (exactly 100 is within), and that the bytes C0, C1 and
//! F5 to F7 hold back what follows them at the input's end as other lead bytes do.
//!
//! No Debug: [`AgentStderrCollector`] and the reader's own types, because an agent's error output
//! can hold anything.
//!
//! Proven by the 48 `script` rows of lanes/t26/agent_stderr_collector_probe.out and the 151 `cut`
//! rows of lanes/t26/agent_stderr_cuts_probe.out (node 26.15.0; 24.14.0, which the original pins,
//! is not measured).

use std::io::{ErrorKind, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use zc_rt::clock::Scheduled;
use zc_rt::error::RtResult;
use zc_rt::registry::Registry;
use zc_rt::{CancelToken, Clock};

/// How long the end of an agent's process waits for the rest of its error output.
pub const EXIT_STDERR_DRAIN_MS: u64 = 250;

/// Who hears the lines. It is called on the reader's thread, one line at a time.
pub type OnStderrLine = Box<dyn FnMut(&str) + Send>;

/// How long readline takes an LF for the second half of the CR before it.
const CR_LF_DELAY_MS: u64 = 100;

/// The longest timer of node; a longer one ends after 1 ms.
const LONGEST_TIMER_MS: u128 = i32::MAX as u128;

struct State {
    done: bool,
    deadline: Option<u64>,
    timer: Option<Scheduled>,
}

struct Shared {
    state: Mutex<State>,
    ended: Condvar,
}

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Shared {
    fn finish(&self) {
        let timer = {
            let mut state = lock(self);
            state.done = true;
            state.timer.take()
        };
        self.ended.notify_all();
        drop(timer);
    }

    /// Whether a line may still be reported. A limit that is over counts though its timer has not
    /// fired yet.
    fn is_open(&self, clock: &dyn Clock) -> bool {
        let over = {
            let state = lock(self);
            if state.done {
                return false;
            }
            state
                .deadline
                .is_some_and(|deadline| clock.now_ms() >= deadline)
        };
        if over {
            self.finish();
        }
        !over
    }
}

/// Ends the collector when the reader's thread ends, however it ends.
struct Finish(Arc<Shared>);

impl Drop for Finish {
    fn drop(&mut self) {
        self.0.finish();
    }
}

/// How many bytes at the end are the beginning of a character. As node's decoder does it, the lead
/// byte alone says how long the character is.
fn cut_off(bytes: &[u8]) -> usize {
    for (behind, byte) in bytes.iter().rev().take(3).enumerate() {
        let length = match byte {
            0x80..=0xbf => continue,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => 1,
        };
        return if behind + 1 < length { behind + 1 } else { 0 };
    }
    0
}

/// The lines of a stream of bytes, as node's readline finds them.
#[derive(Default)]
struct Lines {
    held: Vec<u8>,
    open: String,
    return_at: Option<u64>,
}

impl Lines {
    /// Takes one chunk and answers the lines that end in it.
    fn take(&mut self, chunk: &[u8], now: u64) -> Vec<String> {
        self.held.extend_from_slice(chunk);
        let tail = self.held.split_off(self.held.len() - cut_off(&self.held));
        let bytes = std::mem::replace(&mut self.held, tail);
        let text = String::from_utf8_lossy(&bytes);
        let mut text = text.as_ref();
        if self
            .return_at
            .is_some_and(|at| now.saturating_sub(at) <= CR_LF_DELAY_MS)
        {
            text = text.strip_prefix('\n').unwrap_or(text);
            self.return_at = None;
        }
        let ends_with_return = text.ends_with('\r');
        let mut lines = Vec::new();
        while let Some(at) = text.find(['\n', '\r', '\u{2028}', '\u{2029}']) {
            let (line, rest) = text.split_at(at);
            let mut line_and_open = std::mem::take(&mut self.open);
            line_and_open.push_str(line);
            lines.push(line_and_open);
            text = rest.strip_prefix("\r\n").unwrap_or_else(|| {
                let mut rest = rest.chars();
                rest.next();
                rest.as_str()
            });
        }
        if !lines.is_empty() {
            self.return_at = ends_with_return.then_some(now);
        }
        self.open.push_str(text);
        lines
    }
}

fn read_lines(
    mut input: impl Read,
    mut on_line: Option<OnStderrLine>,
    clock: &dyn Clock,
    shared: &Shared,
) {
    let mut report = |line: &str| {
        if shared.is_open(clock)
            && let Some(on_line) = &mut on_line
        {
            on_line(line);
        }
    };
    let mut lines = Lines::default();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                if shared.is_open(clock) {
                    for line in lines.take(&buffer[..count], clock.now_ms()) {
                        report(&line);
                    }
                }
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
    if !lines.open.is_empty() {
        report(&lines.open);
    }
}

/// The reader of one agent's error output.
pub struct AgentStderrCollector {
    shared: Arc<Shared>,
    clock: Arc<dyn Clock>,
}

impl AgentStderrCollector {
    /// Starts to read `input` on a thread of its own; `on_line` is called there.
    pub fn new(
        input: impl Read + Send + 'static,
        on_line: Option<OnStderrLine>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                done: false,
                deadline: None,
                timer: None,
            }),
            ended: Condvar::new(),
        });
        let finish = Finish(Arc::clone(&shared));
        let reader_clock = Arc::clone(&clock);
        // A thread that cannot be started drops what it was given, and `finish` with it.
        let _reader = Registry::global().try_spawn("agent-stderr", move || {
            read_lines(input, on_line, &*reader_clock, &finish.0);
        });
        AgentStderrCollector { shared, clock }
    }

    fn limit(&self, state: &mut State, timeout: Duration) {
        let ms = match timeout.as_millis() {
            ms if ms > LONGEST_TIMER_MS => 1,
            ms => (ms as u64).max(1),
        };
        let deadline = self.clock.now_ms().saturating_add(ms);
        if state.done || state.deadline.is_some_and(|earlier| earlier <= deadline) {
            return;
        }
        state.deadline = Some(deadline);
        let shared = Arc::downgrade(&self.shared);
        state.timer = Some(self.clock.schedule(
            Duration::from_millis(ms),
            Box::new(move || {
                if let Some(shared) = shared.upgrade() {
                    shared.finish();
                }
            }),
        ));
    }

    /// Sets a limit for the end and waits for nothing. Of several limits the earliest counts.
    pub fn limit_drain(&self, timeout: Duration) {
        self.limit(&mut lock(&self.shared), timeout);
    }

    /// Sets a limit and waits for the end, which an earlier limit or the input can bring sooner.
    /// Its only error is the cancellation.
    pub fn wait_for_drain(&self, timeout: Duration, cancel: &CancelToken) -> RtResult<()> {
        let shared = Arc::clone(&self.shared);
        let _wake = cancel.on_cancel(move |_| {
            // Under the lock, so that a wait between its check and its sleep does not miss it.
            drop(lock(&shared));
            shared.ended.notify_all();
        });
        let mut state = lock(&self.shared);
        if !state.done {
            cancel.check()?;
            self.limit(&mut state, timeout);
        }
        while !state.done {
            cancel.check()?;
            state = self
                .shared
                .ended
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io;
    use std::sync::{Condvar, mpsc};
    use std::thread;

    use serde_json::Value;
    use zc_rt::CancelReason;
    use zc_rt::clock::{FakeClock, Scheduled};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/agent_stderr_collector_probe.out");
    const CUTS: &str = include_str!("../../../../lanes/t26/agent_stderr_cuts_probe.out");
    const LIMIT: Duration = Duration::from_secs(10);

    enum Part {
        Bytes(Vec<u8>),
        Interrupted,
        Fail,
        End,
    }

    #[derive(Default)]
    struct Progress {
        parts: VecDeque<Part>,
        /// The reader stands in a read and nothing is there for it.
        idle: bool,
        /// The input is gone.
        closed: bool,
        clock_asks: usize,
        lines: Vec<String>,
        drained: Vec<String>,
    }

    /// What a test and the threads under it know of each other.
    #[derive(Default)]
    struct Stage {
        progress: Mutex<Progress>,
        changed: Condvar,
    }

    impl Stage {
        fn change<T>(&self, change: impl FnOnce(&mut Progress) -> T) -> T {
            let answer = change(&mut self.progress.lock().expect("no test panics here"));
            self.changed.notify_all();
            answer
        }

        fn push(&self, part: Part) {
            self.change(|progress| {
                progress.idle = false;
                progress.parts.push_back(part);
            });
        }

        /// Waits until `reached` holds; false when the limit of time is over.
        fn until(&self, reached: impl Fn(&Progress) -> bool) -> bool {
            let progress = self.progress.lock().expect("no test panics here");
            let (_progress, waited) = self
                .changed
                .wait_timeout_while(progress, LIMIT, |progress| !reached(progress))
                .expect("no test panics here");
            !waited.timed_out()
        }

        /// Waits until everything that was pushed is read and dealt with.
        fn settled(&self) -> bool {
            self.until(|progress| progress.closed || (progress.idle && progress.parts.is_empty()))
        }

        fn lines(&self) -> Vec<String> {
            self.change(|progress| std::mem::take(&mut progress.lines))
        }
    }

    struct Input(Arc<Stage>);

    impl Read for Input {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut progress = self.0.progress.lock().expect("no test panics here");
            if progress.parts.is_empty() {
                progress.idle = true;
                self.0.changed.notify_all();
                progress = self
                    .0
                    .changed
                    .wait_timeout_while(progress, LIMIT * 3, |progress| progress.parts.is_empty())
                    .expect("no test panics here")
                    .0;
            }
            match progress.parts.pop_front() {
                Some(Part::Bytes(bytes)) => {
                    buffer[..bytes.len()].copy_from_slice(&bytes);
                    Ok(bytes.len())
                }
                Some(Part::Interrupted) => Err(io::ErrorKind::Interrupted.into()),
                Some(Part::End) => Ok(0),
                Some(Part::Fail) | None => Err(io::Error::other("refused")),
            }
        }
    }

    impl Drop for Input {
        fn drop(&mut self) {
            self.0.change(|progress| progress.closed = true);
        }
    }

    /// A clock that the test moves and that tells the stage when it is asked.
    struct TestClock {
        fake: FakeClock,
        stage: Arc<Stage>,
        /// The timers never fire: a timer thread that is late.
        late: bool,
    }

    impl Clock for TestClock {
        fn now_ms(&self) -> u64 {
            self.stage.change(|progress| progress.clock_asks += 1);
            self.fake.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            self.fake.wall_ms()
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
            self.fake.sleep(duration, cancel)
        }

        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
            let after = if self.late {
                Duration::from_secs(1_000_000)
            } else {
                after
            };
            self.fake.schedule(after, task)
        }
    }

    struct Bench {
        stage: Arc<Stage>,
        fake: FakeClock,
        late: bool,
    }

    impl Bench {
        fn new() -> Self {
            Bench {
                stage: Arc::default(),
                fake: FakeClock::new(1_000_000),
                late: false,
            }
        }

        fn collector(&self, on_line: Option<OnStderrLine>) -> Arc<AgentStderrCollector> {
            let clock = TestClock {
                fake: self.fake.clone(),
                stage: Arc::clone(&self.stage),
                late: self.late,
            };
            let input = Input(Arc::clone(&self.stage));
            Arc::new(AgentStderrCollector::new(input, on_line, Arc::new(clock)))
        }

        fn keep_lines(&self) -> Option<OnStderrLine> {
            let stage = Arc::clone(&self.stage);
            Some(Box::new(move |line| {
                stage.change(|progress| progress.lines.push(line.to_owned()));
            }))
        }

        /// Starts a wait on a thread of its own and comes back when it stands or has ended.
        fn wait(
            &self,
            collector: &Arc<AgentStderrCollector>,
            name: &str,
            limit: u64,
            cancel: &CancelToken,
        ) -> bool {
            let asks = self.stage.change(|progress| progress.clock_asks);
            let (stage, waiter) = (Arc::clone(&self.stage), Arc::clone(collector));
            let (ended, cancel) = (name.to_owned(), cancel.clone());
            thread::spawn(move || {
                let answer = waiter.wait_for_drain(Duration::from_millis(limit), &cancel);
                let mark = if answer.is_ok() { "" } else { " cancelled" };
                stage.change(|progress| progress.drained.push(format!("{ended}{mark}")));
            });
            let stands = self.stage.until(|progress| {
                progress.clock_asks > asks
                    || progress.drained.iter().any(|done| done.starts_with(name))
            });
            // The clock is asked under the collector's lock, which a wait gives back only when it
            // stands.
            drop(lock(&collector.shared));
            stands
        }

        fn drained(&self, count: usize) -> Vec<String> {
            self.stage.until(|progress| progress.drained.len() >= count);
            let mut drained = self
                .stage
                .change(|progress| std::mem::take(&mut progress.drained));
            drained.sort();
            drained
        }
    }

    fn rows(record: &str, kind: &str) -> Vec<Value> {
        record
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
            .collect()
    }

    fn texts(value: &Value) -> Vec<&str> {
        value
            .as_array()
            .expect("a list")
            .iter()
            .map(|text| text.as_str().expect("a text"))
            .collect()
    }

    /// One script of the record; the error names the step, never a line.
    fn play(row: &Value) -> Result<(), String> {
        let bench = Bench::new();
        let mut collector = None;
        let mut standing = 0;
        for (number, answer) in row["answers"].as_array().expect("steps").iter().enumerate() {
            let step = answer["step"].as_array().expect("a step");
            let what = step[0].as_str().expect("a name");
            let failed = |why: &str| Err(format!("step {number} ({what}): {why}"));
            match what {
                "collect" => {
                    let silent = row["silent"] == true;
                    collector =
                        Some(bench.collector(if silent { None } else { bench.keep_lines() }));
                }
                "write" => bench
                    .stage
                    .push(Part::Bytes(bytes(step[1].as_str().expect("hex")))),
                "end" => bench.stage.push(Part::End),
                "error" | "destroy" => {
                    // A stream that is closed gives nothing more of what it holds.
                    bench.stage.change(|progress| progress.parts.clear());
                    bench.stage.push(Part::Fail);
                }
                "read-out" => {
                    bench.stage.change(|progress| progress.parts.clear());
                    bench.stage.push(Part::End);
                }
                "wait" => {
                    standing += 1;
                    let collector = collector.as_ref().expect("a collector");
                    let limit = step[2].as_u64().unwrap_or(EXIT_STDERR_DRAIN_MS);
                    let name = step[1].as_str().expect("a name");
                    if !bench.wait(collector, name, limit, &CancelToken::new()) {
                        return failed("the wait did not begin");
                    }
                }
                "tick" | "pause" => bench
                    .fake
                    .advance(Duration::from_millis(step[1].as_u64().expect("a time"))),
                _ => return failed("no such step"),
            }
            let Some(collector) = &collector else {
                continue;
            };
            if !bench.stage.settled() {
                return failed("the reader stands still");
            }
            let expected = texts(&answer["drained"]);
            if bench.drained(expected.len()) != expected {
                return failed("other waits ended");
            }
            standing -= expected.len();
            if standing > 0 && lock(&collector.shared).done {
                return failed("the end came early");
            }
            if bench.stage.lines() != texts(&answer["lines"]) {
                return failed("other lines");
            }
        }
        Ok(())
    }

    #[test]
    fn the_scripts_of_the_original() {
        let meta = &rows(RECORD, "meta")[0];
        assert_eq!(meta["limit"], EXIT_STDERR_DRAIN_MS);
        let scripts = rows(RECORD, "script");
        assert_eq!(scripts.len(), 48);
        let failures: Vec<String> = scripts
            .iter()
            .filter_map(|row| play(row).err().map(|why| format!("{}: {why}", row["name"])))
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn bytes_that_are_no_utf_8_at_every_cut() {
        let cuts = rows(CUTS, "cut");
        assert_eq!(cuts.len(), 151);
        let mut failures = Vec::new();
        for row in &cuts {
            let bench = Bench::new();
            for chunk in texts(&row["chunks"]) {
                bench.stage.push(Part::Bytes(bytes(chunk)));
            }
            bench.stage.push(Part::End);
            let _collector = bench.collector(bench.keep_lines());
            if !bench.stage.settled() || bench.stage.lines() != texts(&row["lines"]) {
                failures.push(row["chunks"].to_string());
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn a_wait_ends_at_its_limit_while_a_line_is_being_reported() {
        let bench = Bench::new();
        let (entered, inside) = mpsc::channel();
        let (go_on, held) = mpsc::channel::<()>();
        let collector = bench.collector(Some(Box::new(move |_| {
            entered.send(()).expect("the test listens");
            let _ = held.recv_timeout(LIMIT);
        })));
        bench.stage.push(Part::Bytes(b"a\nb\n".to_vec()));
        inside.recv_timeout(LIMIT).expect("the line is reported");
        assert!(bench.wait(&collector, "w", 100, &CancelToken::new()));
        assert!(!lock(&collector.shared).done);
        bench.fake.advance(Duration::from_millis(100));
        assert_eq!(bench.drained(1), ["w"]);
        go_on.send(()).expect("the line is still being reported");
        assert!(bench.stage.settled());
        // The second line of the same chunk came behind the limit.
        assert!(inside.try_recv().is_err());
    }

    #[test]
    fn behind_the_limit_no_line_is_reported_though_the_timer_is_late() {
        let mut bench = Bench::new();
        bench.late = true;
        let collector = bench.collector(bench.keep_lines());
        assert!(bench.wait(&collector, "w", 100, &CancelToken::new()));
        bench.fake.advance(Duration::from_millis(99));
        bench.stage.push(Part::Bytes(b"a\n".to_vec()));
        assert!(bench.stage.settled());
        assert_eq!(bench.stage.lines(), ["a"]);
        bench.fake.advance(Duration::from_millis(1));
        bench.stage.push(Part::Bytes(b"b\n".to_vec()));
        assert!(bench.stage.settled());
        assert!(bench.stage.lines().is_empty());
        assert_eq!(bench.drained(1), ["w"]);
    }

    #[test]
    fn a_cancelled_wait_leaves_the_collector_as_it_is() {
        let bench = Bench::new();
        let collector = bench.collector(bench.keep_lines());
        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        assert!(bench.wait(&collector, "before", 100, &fired));
        assert_eq!(bench.drained(1), ["before cancelled"]);
        assert_eq!(bench.fake.pending_tasks(), 0);

        let cancel = CancelToken::new();
        assert!(bench.wait(&collector, "during", 100, &cancel));
        cancel.cancel(CancelReason::User);
        assert_eq!(bench.drained(1), ["during cancelled"]);
        bench.stage.push(Part::Bytes(b"a\n".to_vec()));
        assert!(bench.stage.settled());
        assert_eq!(bench.stage.lines(), ["a"]);
        // The limit that the cancelled wait has set stands.
        bench.fake.advance(Duration::from_millis(100));
        assert!(lock(&collector.shared).done);
        // What has ended is no cancellation.
        assert!(bench.wait(&collector, "after", 100, &fired));
        assert_eq!(bench.drained(1), ["after"]);
    }

    #[test]
    fn a_limit_that_nobody_waits_for() {
        let bench = Bench::new();
        let collector = bench.collector(bench.keep_lines());
        collector.limit_drain(Duration::from_millis(100));
        assert!(bench.wait(&collector, "w", 500, &CancelToken::new()));
        bench.fake.advance(Duration::from_millis(100));
        assert_eq!(bench.drained(1), ["w"]);
        // A limit above the longest timer of node ends after 1 ms, as there.
        let bench = Bench::new();
        let collector = bench.collector(None);
        collector.limit_drain(Duration::MAX);
        bench.fake.advance(Duration::from_millis(1));
        assert!(lock(&collector.shared).done);
    }

    #[test]
    fn an_interrupted_read_goes_on_and_a_panic_of_the_listener_ends_the_wait() {
        let bench = Bench::new();
        let collector = bench.collector(bench.keep_lines());
        bench.stage.push(Part::Bytes(b"a".to_vec()));
        bench.stage.push(Part::Interrupted);
        bench.stage.push(Part::Bytes(b"b\n".to_vec()));
        assert!(bench.stage.settled());
        assert_eq!(bench.stage.lines(), ["ab"]);
        drop(collector);

        let bench = Bench::new();
        let collector = bench.collector(Some(Box::new(|_| panic!("the listener's own"))));
        assert!(bench.wait(&collector, "w", 100, &CancelToken::new()));
        bench.stage.push(Part::Bytes(b"a\n".to_vec()));
        assert_eq!(bench.drained(1), ["w"]);
        assert!(bench.stage.settled());
    }
}
