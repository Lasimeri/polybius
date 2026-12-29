//! Port of `packages/services/src/process/processTreeWaiter.ts` (248 lines).
//!
//! THIS FILE ASKS AND NEVER SIGNALS. It waits until a process tree that its caller ends is gone, and
//! answers the ids that are left. All it wants of a process is whether its id still answers, and it
//! asks that through [`ProcessProbe`], which is handed in; the signals are sent by the function that
//! is handed in as `terminate`. It holds no call to the system and no implementation of the probe.
//!
//! - `remaining_pids` ARE BARE IDS. The system can have given one to another process in between: one
//!   of the same user counts as still there, one of another user (EPERM) as gone, as in the original
//!   (rows `id-given-away-before-the-force-step`, `refused-with-eperm`, `one-id-refused`). NO CALLER
//!   MAY SIGNAL ONE OF THEM WITHOUT ASKING ITS IDENTITY AGAIN. The force step checks the identities
//!   anew, and its answer replaces the tracked ones.
//! - What bounds the waiting: before the force step nothing in this file (row `no-force-step-no-exit`)
//!   but the caller's token; `terminate` has to schedule that step, as processTreeTerminator.ts does in
//!   its lines 390 to 400. `wait_after_force_ms` after its answer the wait ends.
//! - No lock and no thread of its own: the caller's thread owns the state, and the exit of the child,
//!   the force step and the timers post into one mailbox.
//! - The warning and the debug line hold process ids alone. [`ProcessTreeWaitRequest`] has no Debug: it
//!   holds the options with their logger and runner.
//!
//! NOT PORTED, win32: lines 12, 13, 69 to 96, 141, 184 to 202 and 230 to 238 (the deadlines around
//! `taskkill`, the wait for a late exit event, the graceful hook), and the parameter
//! `hasWindowsTaskkillTargets` that serves them alone. This program does not run there. That the
//! graceful hook belongs to win32 alone is read, not probed.
//!
//! Recorded deviations:
//! - What happens while `terminate` runs is handled when it has returned: a question about an id
//!   comes later than in the original, never earlier.
//! - A force timer that is handed over when the wait has already settled is dropped at once. SETTLED
//!   MEANS that the tree was seen gone, or that the force step has answered and its wait is over; no
//!   tree still stands unheeded. The original lets such a timer run (row
//!   `timer-handed-over-after-the-end`: the end at 0 ms, the force step at 2000 ms). The hook can be
//!   called only inside `terminate`, by its type, but the exit can come from another thread within that
//!   call, so the drop is needed.
//! - A force step that answers after the end is not heard; the original writes its debug line and asks
//!   once more, to no effect (row `force-step-after-the-end`).
//! - A wait above 2^31-1 ms is waited in full. Node fires such a timer at once (row `node-timer`); the
//!   row `wait-above-the-limit` ran on a doubled clock and shows only the delay that is passed on.
//! - The caller's token ends the waiting alone and answers `Cancelled`. The force timer is then
//!   detached, not dropped: a tree that got its first signal still gets its force step.
//! - `terminate` cannot fail; an error of the original's leaves its listener behind (row
//!   `terminator-throws`).
//!
//! NOT TESTED: a force step that fires on the clock's thread at the moment in which the wait settles
//! can still run once, behind the answer; the original's one thread rules that out. So a caller
//! cannot take the answer for the end of all signals, and the force step itself has to check the
//! identities before it signals. The original's comment in line 100 says that its force step does;
//! that is read, not probed.
//!
//! Proven by lanes/t26/process_tree_waiter_probe.out: 29 of its 30 `case` rows, all but
//! `terminator-throws` (node 26.15.0; 24.14.0, which the original pins, is not measured). Every row
//! was taken over doubles: no process was started, signalled, asked or waited for.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use zc_rpc::foundation::{Disposable, Event};
use zc_rt::{CancelToken, Clock, Mailbox, RtResult, Scheduled, Sender, mailbox};

use super::process_tree_types::{
    ProcessIdentity, ProcessTreeOwnershipResolution, ProcessTreeTerminationResult,
    ProcessTreeTerminatorWaitOptions,
};

const DEFAULT_FORCE_AFTER_MS: u64 = 2_000;
const DEFAULT_WAIT_AFTER_FORCE_MS: u64 = 250;
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The child whose tree is waited for.
pub trait WaitedChild: Send + Sync {
    /// Its process id; `None` when it never started.
    fn pid(&self) -> Option<u32>;
    /// Whether it was seen to exit. This is true before [`WaitedChild::on_exit`] fires.
    fn has_exited(&self) -> bool;
    /// Fires when it exits.
    fn on_exit(&self) -> Event<()>;
}

/// Asks the system about a process id and changes nothing.
pub trait ProcessProbe: Send + Sync {
    /// Whether a signal could be sent to the id: false when there is no such process, and false when
    /// it belongs to another user.
    fn can_signal(&self, pid: u32) -> bool;
}

/// What the force step answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForceCleanupResult {
    /// The processes that it found to belong to the tree still. They replace the tracked ones.
    pub identities: Vec<ProcessIdentity>,
    /// The child's id, when the child is still owned but its identity could not be read.
    pub unverified_root_pid: Option<u32>,
}

/// Hears what the force step answers; it can be called from any thread.
pub type ForceCleanupListener = Arc<dyn Fn(ForceCleanupResult) + Send + Sync>;

/// What the function that ends the tree is given.
pub struct ProcessTreeWaitRequest {
    /// The caller's options, with `force_after_ms` set and `keep_force_timer_ref` on.
    pub options: ProcessTreeTerminatorWaitOptions,
    /// Every process known to have belonged to the tree.
    pub known_identities: Vec<ProcessIdentity>,
    /// Which processes belong to the tree now.
    pub resolved_ownership: ProcessTreeOwnershipResolution,
    /// Called with the answer of the force step.
    pub on_force_cleanup: ForceCleanupListener,
    force_timers: RefCell<Vec<Scheduled>>,
}

impl ProcessTreeWaitRequest {
    /// Hands over the timer of the force step: it is cancelled when the wait has settled.
    pub fn on_force_timer_scheduled(&self, timer: Scheduled) {
        self.force_timers.borrow_mut().push(timer);
    }
}

/// Ends a process tree: signals it now and schedules the force step.
pub type TerminateProcessTree<'a> = dyn Fn(&dyn WaitedChild, &ProcessTreeWaitRequest) + 'a;

enum Happened {
    Exit,
    ForceCleanup(ForceCleanupResult),
    Poll,
    ForceWaitOver,
}

/// The listener of the child's exit, removed when the wait ends.
struct ExitListener(Disposable);

impl Drop for ExitListener {
    fn drop(&mut self) {
        self.0.dispose();
    }
}

struct TreeWait<'a> {
    child: &'a dyn WaitedChild,
    options: &'a ProcessTreeTerminatorWaitOptions,
    probe: &'a dyn ProcessProbe,
    clock: &'a dyn Clock,
    sender: Sender<Happened>,
    happened: Mailbox<Happened>,
    exit_listener: Option<ExitListener>,
    tracked: Vec<ProcessIdentity>,
    unverified_root_pid: Option<u32>,
    force_timers: Vec<Scheduled>,
    force_wait_timer: Option<Scheduled>,
    poll_timer: Option<Scheduled>,
    settled: Option<Vec<u32>>,
}

impl<'a> TreeWait<'a> {
    /// Ends the tree and looks at it for the first time. `None`: the child never started.
    fn begin(
        child: &'a dyn WaitedChild,
        options: &'a ProcessTreeTerminatorWaitOptions,
        initial: &ProcessTreeOwnershipResolution,
        terminate: &TerminateProcessTree<'_>,
        probe: &'a dyn ProcessProbe,
        clock: &'a dyn Clock,
    ) -> Option<Self> {
        let pid = child.pid()?;
        let (sender, happened) = mailbox();
        let has_verified_root = initial.current_identities.iter().any(|id| id.pid == pid);
        let on_exit = sender.clone();
        let exit_listener = Event::once(&child.on_exit()).listen(move |()| {
            let _ = on_exit.send(Happened::Exit);
        });
        let mut wait = TreeWait {
            child,
            options,
            probe,
            clock,
            sender,
            happened,
            exit_listener: Some(ExitListener(exit_listener)),
            tracked: initial.current_identities.clone(),
            unverified_root_pid: (initial.child_still_owned && !has_verified_root).then_some(pid),
            force_timers: Vec::new(),
            force_wait_timer: None,
            poll_timer: None,
            settled: None,
        };
        let request = wait.request(initial);
        terminate(child, &request);
        wait.force_timers = request.force_timers.into_inner();
        wait.drain();
        wait.settle_if_tree_exited();
        if wait.settled.is_none() && child.has_exited() {
            wait.start_polling();
        }
        Some(wait)
    }

    fn request(&self, initial: &ProcessTreeOwnershipResolution) -> ProcessTreeWaitRequest {
        let mut options = self.options.clone();
        options
            .terminator
            .force_after_ms
            .get_or_insert(DEFAULT_FORCE_AFTER_MS);
        options.terminator.keep_force_timer_ref = Some(true);
        let on_force_cleanup = self.sender.clone();
        ProcessTreeWaitRequest {
            options,
            known_identities: initial.known_identities.clone(),
            resolved_ownership: initial.clone(),
            on_force_cleanup: Arc::new(move |result| {
                let _ = on_force_cleanup.send(Happened::ForceCleanup(result));
            }),
            force_timers: RefCell::new(Vec::new()),
        }
    }

    /// Handles what has been posted so far, without waiting.
    fn drain(&mut self) {
        while self.settled.is_none()
            && let Some(event) = self.happened.try_recv()
        {
            self.handle(event);
        }
    }

    fn handle(&mut self, event: Happened) {
        match event {
            // The exit of the child does not say that what it started is gone too.
            Happened::Exit => {
                self.unverified_root_pid = None;
                self.settle_if_tree_exited();
                self.start_polling();
            }
            Happened::ForceCleanup(result) => self.force_cleanup(result),
            Happened::Poll => {
                self.poll_timer = None;
                self.settle_if_tree_exited();
                self.start_polling();
            }
            Happened::ForceWaitOver => {
                let remaining = self.collect_remaining_pids();
                if !remaining.is_empty() {
                    self.warn_of(&remaining);
                }
                self.settle(remaining);
            }
        }
    }

    fn force_cleanup(&mut self, result: ForceCleanupResult) {
        self.debug_force_cleanup(&result);
        // Replaced, not merged: an identity of the old snapshot can have become void, and a new
        // process with its id would be taken for a leftover.
        self.tracked = result.identities;
        self.unverified_root_pid = result.unverified_root_pid;
        self.settle_if_tree_exited();
        self.start_polling();
        self.schedule_force_wait();
    }

    fn unverified_root_left(&self) -> Option<u32> {
        self.unverified_root_pid
            .filter(|pid| !self.child.has_exited() && self.probe.can_signal(*pid))
    }

    /// The tracked ids are asked up to the first that is there; the child's own id is asked in any
    /// case, as in the original.
    fn tree_gone(&self) -> bool {
        let mut tracked = self.tracked.iter();
        let tracked_left = tracked.any(|identity| self.probe.can_signal(identity.pid));
        let root_left = self.unverified_root_left().is_some();
        !tracked_left && !root_left
    }

    fn settle_if_tree_exited(&mut self) {
        if self.settled.is_none() && self.tree_gone() {
            self.settle(Vec::new());
        }
    }

    fn collect_remaining_pids(&self) -> Vec<u32> {
        let mut remaining: Vec<u32> = self
            .tracked
            .iter()
            .map(|identity| identity.pid)
            .filter(|pid| self.probe.can_signal(*pid))
            .collect();
        remaining.extend(self.unverified_root_left());
        remaining
    }

    fn settle(&mut self, remaining: Vec<u32>) {
        self.settled = Some(remaining);
        self.exit_listener = None;
        self.force_timers.clear();
        self.force_wait_timer = None;
        self.poll_timer = None;
    }

    fn post_after(&self, after: Duration, event: Happened) -> Scheduled {
        let sender = self.sender.clone();
        self.clock.schedule(
            after,
            Box::new(move || {
                let _ = sender.send(event);
            }),
        )
    }

    fn start_polling(&mut self) {
        if self.settled.is_none() && self.poll_timer.is_none() {
            self.poll_timer = Some(self.post_after(POLL_INTERVAL, Happened::Poll));
        }
    }

    fn schedule_force_wait(&mut self) {
        if self.settled.is_some() || self.force_wait_timer.is_some() {
            return;
        }
        let wait_ms = self
            .options
            .wait_after_force_ms
            .unwrap_or(DEFAULT_WAIT_AFTER_FORCE_MS);
        if wait_ms == 0 {
            let remaining = self.collect_remaining_pids();
            self.settle(remaining);
            return;
        }
        let timer = self.post_after(Duration::from_millis(wait_ms), Happened::ForceWaitOver);
        self.force_wait_timer = Some(timer);
    }

    /// Ends the waiting for a cancelled caller. The force step stays scheduled.
    fn give_up(mut self) {
        for timer in self.force_timers.drain(..) {
            timer.detach();
        }
    }

    fn warn_of(&self, remaining: &[u32]) {
        if let Some(log) = &self.options.terminator.log {
            let pids: Vec<String> = remaining.iter().map(u32::to_string).collect();
            // Line 179: "what is left of the runtime's process tree after the cleanup by force".
            let message = format!(
                "runtime \u{8fdb}\u{7a0b}\u{6811}\u{5f3a}\u{5236}\u{56de}\u{6536}\u{540e}\u{4ecd}\u{6709}\u{6b8b}\u{7559} pid={}",
                pids.join(",")
            );
            log.warn(self.options.terminator.trace_id.as_deref(), &[&message]);
        }
    }

    /// The original writes this line on every platform, whatever its text says.
    fn debug_force_cleanup(&self, result: &ForceCleanupResult) {
        if let Some(log) = &self.options.terminator.log {
            let pids: Vec<u32> = result.identities.iter().map(|id| id.pid).collect();
            let mut context = serde_json::json!({ "trackedPids": pids });
            if let Some(pid) = result.unverified_root_pid {
                context["unverifiedRootPid"] = pid.into();
            }
            log.debug(
                self.options.terminator.trace_id.as_deref(),
                &[
                    // Line 204, "process tree" in Chinese.
                    "Windows runtime \u{8fdb}\u{7a0b}\u{6811} force cleanup completed",
                    &context.to_string(),
                ],
            );
        }
    }
}

/// Ends a process tree through `terminate` and waits until it is gone, or until what the force step
/// left has had its time. Answers the ids that are still there; see the header for what they are not.
/// A child that never started is not ended, and nothing is left of it.
///
/// # Errors
///
/// `Cancelled` when `cancel` fires first: the waiting ends, the force step does not.
pub fn wait_for_process_tree_termination(
    child: &dyn WaitedChild,
    options: &ProcessTreeTerminatorWaitOptions,
    initial_ownership: &ProcessTreeOwnershipResolution,
    terminate: &TerminateProcessTree<'_>,
    probe: &dyn ProcessProbe,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> RtResult<ProcessTreeTerminationResult> {
    let Some(mut wait) =
        TreeWait::begin(child, options, initial_ownership, terminate, probe, clock)
    else {
        return Ok(ProcessTreeTerminationResult::default());
    };
    loop {
        if let Some(remaining_pids) = wait.settled.take() {
            return Ok(ProcessTreeTerminationResult { remaining_pids });
        }
        match wait.happened.recv(cancel) {
            Ok(event) => wait.handle(event),
            Err(error) => {
                wait.give_up();
                return Err(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use serde_json::Value;
    use zc_rpc::foundation::Emitter;
    use zc_rt::{CancelReason, FakeClock, RtError};

    use super::*;
    use crate::process::process_tree_types::{
        ProcessTreeTerminatorLogger, ProcessTreeTerminatorOptions,
    };

    const RECORD: &str = include_str!("../../../../lanes/t26/process_tree_waiter_probe.out");
    const LIMIT: Duration = Duration::from_secs(5);
    const ROOT: u32 = 4_001;

    struct Child {
        pid: Option<u32>,
        exited: AtomicBool,
        exits: Emitter<()>,
    }

    impl Child {
        fn new(pid: Option<u32>, exited: bool) -> Child {
            Child {
                pid,
                exited: AtomicBool::new(exited),
                exits: Emitter::new(),
            }
        }

        fn exit(&self) {
            self.exited.store(true, Ordering::SeqCst);
            self.exits.fire(&());
        }
    }

    impl WaitedChild for Child {
        fn pid(&self) -> Option<u32> {
            self.pid
        }

        fn has_exited(&self) -> bool {
            self.exited.load(Ordering::SeqCst)
        }

        fn on_exit(&self) -> Event<()> {
            self.exits.event()
        }
    }

    /// The table of invented processes: what it was asked, and when.
    struct Table {
        clock: FakeClock,
        there: Mutex<HashMap<u32, bool>>,
        asked: Mutex<Vec<(u64, u32, bool)>>,
        announce: Option<mpsc::Sender<()>>,
    }

    impl Table {
        fn new(clock: &FakeClock, there: &[(u32, bool)]) -> Table {
            Table {
                clock: clock.clone(),
                there: Mutex::new(there.iter().copied().collect()),
                asked: Mutex::new(Vec::new()),
                announce: None,
            }
        }

        fn set(&self, pid: u32, there: bool) {
            self.there.lock().unwrap().insert(pid, there);
        }

        fn asked(&self) -> Vec<(u64, u32, bool)> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl ProcessProbe for Table {
        fn can_signal(&self, pid: u32) -> bool {
            let there = self.there.lock().unwrap().get(&pid).copied() == Some(true);
            let now = self.clock.now_ms();
            self.asked.lock().unwrap().push((now, pid, there));
            if let Some(announce) = &self.announce {
                let _ = announce.send(());
            }
            there
        }
    }

    /// A line of the log: its level, its trace and its texts.
    type Line = (String, Option<String>, Vec<String>);

    #[derive(Default)]
    struct Log(Mutex<Vec<Line>>);

    impl Log {
        fn add(&self, level: &str, trace_id: Option<&str>, args: &[&str]) {
            self.0.lock().unwrap().push((
                level.to_string(),
                trace_id.map(str::to_string),
                args.iter().map(ToString::to_string).collect(),
            ));
        }
    }

    impl ProcessTreeTerminatorLogger for Log {
        fn debug(&self, trace_id: Option<&str>, args: &[&str]) {
            self.add("debug", trace_id, args);
        }

        fn warn(&self, trace_id: Option<&str>, args: &[&str]) {
            self.add("warn", trace_id, args);
        }
    }

    fn identity(pid: u32) -> ProcessIdentity {
        ProcessIdentity {
            parent_pid: 4_000,
            pid,
            process_group_id: Some(ROOT),
            start_time: format!("invented-{pid}"),
        }
    }

    fn owned(pids: &[u32]) -> ProcessTreeOwnershipResolution {
        let identities: Vec<ProcessIdentity> = pids.iter().copied().map(identity).collect();
        ProcessTreeOwnershipResolution {
            child_still_owned: true,
            current_identities: identities.clone(),
            known_identities: identities,
        }
    }

    fn number(value: &Value) -> Option<u32> {
        value.as_u64().map(|n| u32::try_from(n).unwrap())
    }

    fn numbers(value: &Value) -> Vec<u32> {
        let list = value.as_array().unwrap();
        list.iter().map(|entry| number(entry).unwrap()).collect()
    }

    fn items(value: &Value) -> &[Value] {
        value.as_array().map_or(&[], Vec::as_slice)
    }

    fn force_result(value: &Value) -> ForceCleanupResult {
        ForceCleanupResult {
            identities: numbers(&value["pids"]).into_iter().map(identity).collect(),
            unverified_root_pid: number(&value["root"]),
        }
    }

    /// The times at which the force step ran.
    type Forced = Arc<Mutex<Vec<u64>>>;

    fn schedule_force(
        clock: &FakeClock,
        forced: &Forced,
        request: &ProcessTreeWaitRequest,
        result: ForceCleanupResult,
    ) {
        let after = Duration::from_millis(request.options.terminator.force_after_ms.unwrap());
        let (now, forced) = (clock.clone(), forced.clone());
        let answer = request.on_force_cleanup.clone();
        request.on_force_timer_scheduled(clock.schedule(
            after,
            Box::new(move || {
                forced.lock().unwrap().push(now.now_ms());
                answer(result);
            }),
        ));
    }

    fn act(action: &Value, child: &Child, table: &Table, answer: Option<&ForceCleanupListener>) {
        if let Some(set) = action["set"].as_array() {
            table.set(number(&set[0]).unwrap(), set[1] == "yes");
        } else if action["exit"] == true {
            child.exit();
        } else if action["force"].is_object() {
            answer.unwrap()(force_result(&action["force"]));
        } else {
            panic!("an action that the test does not know");
        }
    }

    /// Runs one case of the record and answers which parts differ.
    fn differences(row: &Value) -> Vec<&'static str> {
        let input = &row["input"];
        let clock = FakeClock::new(1_700_000_000_000);
        let child = Child::new(number(&input["pid"]), input["exited"] == true);
        let there: Vec<(u32, bool)> = items(&input["table"])
            .iter()
            .map(|entry| (number(&entry[0]).unwrap(), entry[1] == "yes"))
            .collect();
        let table = Table::new(&clock, &there);
        let log = Arc::new(Log::default());
        let options = ProcessTreeTerminatorWaitOptions {
            terminator: ProcessTreeTerminatorOptions {
                trace_id: Some("trace-1".to_string()),
                log: Some(log.clone()),
                force_after_ms: input["forceAfterMs"].as_u64(),
                ..ProcessTreeTerminatorOptions::default()
            },
            snapshot: None,
            wait_after_force_ms: input["waitAfterForceMs"].as_u64(),
        };
        let ownership = ProcessTreeOwnershipResolution {
            child_still_owned: input["owned"] == true,
            ..owned(&numbers(&input["current"]))
        };
        let forced = Forced::default();
        let terminated = RefCell::new(Vec::new());
        let hook: RefCell<Option<ForceCleanupListener>> = RefCell::new(None);
        let terminate = |_: &dyn WaitedChild, request: &ProcessTreeWaitRequest| {
            let known: Vec<u32> = request.known_identities.iter().map(|id| id.pid).collect();
            terminated.borrow_mut().push(serde_json::json!({
                "forceAfterMs": request.options.terminator.force_after_ms,
                "waitAfterForceMs": request.options.wait_after_force_ms,
                "keepForceTimerRef": request.options.terminator.keep_force_timer_ref,
                "known": known,
                "sameOwnership": request.resolved_ownership == ownership,
                "traceId": request.options.terminator.trace_id,
            }));
            *hook.borrow_mut() = Some(request.on_force_cleanup.clone());
            for action in items(&input["inside"]) {
                if action["schedule"].is_object() {
                    schedule_force(&clock, &forced, request, force_result(&action["schedule"]));
                } else {
                    act(action, &child, &table, Some(&request.on_force_cleanup));
                }
            }
        };

        let mut ended: Option<(u64, Vec<u32>)> = None;
        let mut wait = TreeWait::begin(&child, &options, &ownership, &terminate, &table, &clock);
        if wait.is_none() {
            ended = Some((0, Vec::new()));
        }
        // Handles what was posted, and ends the wait as the blocking function does.
        let look = |wait: &mut Option<TreeWait<'_>>, ended: &mut Option<(u64, Vec<u32>)>| {
            if let Some(standing) = wait {
                standing.drain();
                if let Some(remaining) = standing.settled.take() {
                    *ended = Some((clock.now_ms(), remaining));
                    *wait = None;
                }
            }
        };
        look(&mut wait, &mut ended);
        clock.advance(Duration::ZERO);
        look(&mut wait, &mut ended);
        let mut steps = items(&input["steps"]).iter().peekable();
        for now in 1..=input["until"].as_u64().unwrap() {
            // A step runs before a timer of the same time: the table is set 1 ms ahead, when no
            // question can come any more.
            while let Some(step) = steps.next_if(|step| step["at"] == now && step["set"].is_array())
            {
                act(step, &child, &table, None);
            }
            clock.advance(Duration::from_millis(1));
            while let Some(step) = steps.next_if(|step| step["at"] == now) {
                act(step, &child, &table, hook.borrow().as_ref());
            }
            look(&mut wait, &mut ended);
        }

        let end_of_row = row["ended"]["at"].as_u64();
        let heard = |time: &Value| end_of_row.is_none_or(|end| time.as_u64().unwrap() <= end);
        let asked: Vec<(u64, u32, bool)> = items(&row["asked"])
            .iter()
            .filter(|entry| heard(&entry[0]))
            .map(|entry| {
                let time = entry[0].as_u64().unwrap();
                (time, number(&entry[1]).unwrap(), entry[2] == "yes")
            })
            .collect();
        let lines: Vec<Vec<Value>> = items(&row["log"])
            .iter()
            .filter(|line| heard(&line[1]))
            .map(|line| {
                let mut line = line.as_array().unwrap().clone();
                line.remove(1);
                line
            })
            .collect();
        let written: Vec<Vec<Value>> = log
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(level, trace_id, args)| {
                let mut line = vec![Value::from(level.as_str()), Value::from(trace_id.clone())];
                line.push(Value::from(args[0].as_str()));
                line.extend(args.get(1).map(|text| serde_json::from_str(text).unwrap()));
                line
            })
            .collect();
        let row_end = end_of_row.map(|at| (at, numbers(&row["ended"]["value"]["remainingPids"])));
        // The recorded deviation: the port drops the timer that comes behind the end.
        let row_forced = if row["name"] == "timer-handed-over-after-the-end" {
            Vec::new()
        } else {
            numbers(&row["forced"])
        };
        let ran: Vec<u32> = forced
            .lock()
            .unwrap()
            .iter()
            .map(|time| u32::try_from(*time).unwrap())
            .collect();
        let handed: Vec<Value> = [row["handed"].clone()]
            .into_iter()
            .filter(|handed| !handed.is_null())
            .collect();
        [
            ("the end", ended == row_end),
            ("the questions", table.asked() == asked),
            ("the log", written == lines),
            ("the force step", ran == row_forced),
            ("what terminate is given", *terminated.borrow() == handed),
            (
                "a timer behind the end",
                ended.is_none() || clock.pending_tasks() == 0,
            ),
        ]
        .into_iter()
        .filter(|(_, equal)| !equal)
        .map(|(part, _)| part)
        .collect()
    }

    #[test]
    fn every_case_of_the_record_ends_asks_and_reports_as_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| zc_json::js_parse::js_json_parse(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "case" && row["name"] != "terminator-throws")
            .collect();
        assert_eq!(rows.len(), 29, "the count of the cases");
        let failures: Vec<String> = rows
            .iter()
            .map(|row| (row["name"].as_str().unwrap(), differences(row)))
            .filter(|(_, parts)| !parts.is_empty())
            .map(|(name, parts)| format!("{name}: {}", parts.join(", ")))
            .collect();
        assert!(
            failures.is_empty(),
            "{} differ: {failures:#?}",
            failures.len()
        );
    }

    #[test]
    fn no_question_is_asked_before_terminate_has_returned() {
        let clock = FakeClock::new(0);
        let child = Child::new(Some(ROOT), false);
        let table = Table::new(&clock, &[(ROOT, true)]);
        let asked_within = RefCell::new(Vec::new());
        let terminate = |_: &dyn WaitedChild, request: &ProcessTreeWaitRequest| {
            asked_within.borrow_mut().push(table.asked().len());
            table.set(ROOT, false);
            child.exit();
            (request.on_force_cleanup)(ForceCleanupResult {
                identities: vec![identity(ROOT)],
                unverified_root_pid: None,
            });
            asked_within.borrow_mut().push(table.asked().len());
        };
        let options = ProcessTreeTerminatorWaitOptions::default();
        let wait = TreeWait::begin(
            &child,
            &options,
            &owned(&[ROOT]),
            &terminate,
            &table,
            &clock,
        );
        assert_eq!(*asked_within.borrow(), [0, 0], "asked while it ran");
        assert_eq!(table.asked(), [(0, ROOT, false)], "asked behind it");
        assert_eq!(wait.and_then(|wait| wait.settled), Some(Vec::new()));
    }

    #[test]
    fn a_cancel_ends_the_waiting_and_leaves_the_force_step() {
        let clock = FakeClock::new(0);
        let child = Child::new(Some(ROOT), false);
        let table = Table::new(&clock, &[(ROOT, true)]);
        let forced = Forced::default();
        let cancel = CancelToken::new();
        let terminate = |_: &dyn WaitedChild, request: &ProcessTreeWaitRequest| {
            let left = ForceCleanupResult {
                identities: vec![identity(ROOT)],
                unverified_root_pid: None,
            };
            schedule_force(&clock, &forced, request, left);
            child.exit();
            cancel.cancel(CancelReason::User);
        };
        let answer = wait_for_process_tree_termination(
            &child,
            &ProcessTreeTerminatorWaitOptions::default(),
            &owned(&[ROOT]),
            &terminate,
            &table,
            &clock,
            &cancel,
        );
        assert!(
            matches!(answer, Err(RtError::Cancelled(CancelReason::User))),
            "the answer is not the cancellation"
        );
        let asked = table.asked();
        assert!(!asked.is_empty(), "the tree was never looked at");
        clock.advance(Duration::from_secs(10));
        assert_eq!(*forced.lock().unwrap(), [2_000], "the force step");
        assert_eq!(table.asked(), asked, "asked behind the cancellation");
        assert_eq!(clock.pending_tasks(), 0, "a timer is left");
    }

    #[test]
    fn a_blocked_wait_wakes_for_the_exit_and_for_a_cancel() {
        for cancelled in [false, true] {
            let clock = FakeClock::new(0);
            let child = Child::new(Some(ROOT), false);
            let (announce, announced) = mpsc::channel();
            let table = Table {
                announce: Some(announce),
                ..Table::new(&clock, &[(ROOT, true)])
            };
            let cancel = CancelToken::new();
            let (answer, answered) = mpsc::channel();
            let (looked, result) = std::thread::scope(|scope| {
                scope.spawn(|| {
                    let result = wait_for_process_tree_termination(
                        &child,
                        &ProcessTreeTerminatorWaitOptions::default(),
                        &owned(&[ROOT]),
                        &|_, _| {},
                        &table,
                        &clock,
                        &cancel,
                    );
                    let _ = answer.send(result);
                });
                let looked = announced.recv_timeout(LIMIT).is_ok();
                if cancelled {
                    cancel.cancel(CancelReason::User);
                } else {
                    table.set(ROOT, false);
                    child.exit();
                }
                let result = answered.recv_timeout(LIMIT);
                // Whatever came, the thread must end.
                cancel.cancel(CancelReason::Shutdown);
                (looked, result)
            });
            assert!(
                looked,
                "cancelled {cancelled}: the tree was never looked at"
            );
            let result = result.expect("the wait answers in time");
            let right = match result {
                Ok(left) => !cancelled && left.remaining_pids.is_empty(),
                Err(error) => cancelled && matches!(error, RtError::Cancelled(CancelReason::User)),
            };
            assert!(right, "cancelled {cancelled}: another answer");
        }
    }
}
