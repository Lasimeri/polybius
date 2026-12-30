//! The third and the tenth piece of the renderer, a file of the port's own: the object that threads
//! share, and its maker on a real terminal. The original has no such file; there its terminal
//! library does this.
//!
//! NOTHING IN THE PROGRAM CALLS THIS FILE YET: the command that starts the interface is not
//! ported. THE RENDERER IS PARTIAL.
//!
//! FIVE MEMBERS OF [`TuiRenderer`] ARE OWED. They answer what is true while nothing is asked of
//! the terminal and nothing can be selected:
//! - `selected_text` IS OWED BY PIECE 7, THE SELECTION: it answers none.
//! - `clear_selection` IS OWED BY PIECE 7: it does nothing.
//! - `theme_mode` IS OWED BY PIECE 8, THE QUESTIONS TO THE TERMINAL: it answers none.
//! - `wait_for_theme_mode` IS OWED BY PIECE 8: it answers at once that no mode was reported.
//! - `get_palette` IS OWED BY PIECE 8: it is an error with a fixed text.
//!
//! THE MAKER, [`create_tui_renderer_on`], takes the raw mode, then the input, then makes the
//! renderer. [`create_tui_renderer`] hands it the standard streams, and it alone reads the
//! environment of the process: `ZC_COLOR`, `COLORTERM` and `TERM`, for the colour depth.
//! - THE MODES: the alternate screen, the cursor hidden, bracketed paste and the clicks of the
//!   mouse (`MouseMode::Click`; no report of the mouse at all where `use_mouse` is false). Focus
//!   reports and the kitty keyboard stay off.
//! - WHILE THE MOUSE REPORTS, THE TERMINAL'S OWN SELECTION NEEDS SHIFT IN MOST TERMINALS, AND
//!   NOTHING CAN BE COPIED INSIDE THE PROGRAM UNTIL PIECE 7 STANDS.
//! - `zc_term::raw::RawMode` undoes every mode: when it is dropped, in its panic hook, and in its
//!   guard thread for those of SIGINT, SIGTERM and SIGHUP that are not claimed before it, behind
//!   which the process dies by that signal.
//! - A PANIC THAT IS CAUGHT ANYWHERE IN THE PROCESS ENDS THE SCREEN, in an orderly way: that hook
//!   runs for it too and puts the terminal back. The next write finds the alternate screen gone
//!   and fails, and `Destroy` is sent. A screen that is written between that question and the hook
//!   can still reach the user's own screen.
//! - NOT USED of [`TuiRendererConfig`]: `enable_mouse_movement` (only clicks and the wheel are
//!   reported, a recorded deviation); `target_fps` (`renderer_frames.rs` holds the same 30 as a
//!   constant); `stdin` and `stdout` (the descriptors are arguments); `auto_focus` (part 6b, no
//!   click does anything yet); `console_enabled` (there is no console); `exit_on_ctrl_c` (Ctrl+C
//!   is a key in raw mode). `exit_signals` is read by [`create_tui_renderer`] alone.
//! - `input` IS A LOCK OF ITS OWN, held by `start` for one `take` and never together with another.
//!   The source of the signals lies beside the input, under the same lock.
//!
//! THE SIGNALS, PIECE 9. `renderer_signals.rs` says which signal has which owner. The source is an
//! argument of [`create_tui_renderer_on`]; [`create_tui_renderer`] claims the signals of the
//! process, in front of the raw mode. `start` hands the source to the thread `tui-signals`, of
//! `zc_rt::registry`. It waits with no lock held, until a signal, a failure of the source or the
//! token `life`. Then the paint thread ends as behind the end of the input, the terminal is given
//! back and `Destroy` is sent; the thread waits for the giving back, at most the 2 seconds of
//! `destroy`, and drops the source LAST, so that a second signal finds its default again. Nobody
//! waits for the thread.
//! - ONE ORDER FOR EVERY WAY OUT: the drop of `SignalWatch` holds it, behind the wait, in a panic,
//!   and where the thread cannot be started. The interface ends then, and THE PRICE IS THAT `start`
//!   ITSELF WAITS FOR THE GIVING BACK, AT MOST THOSE 2 SECONDS.
//! - `destroy` BEFORE `start` lets the input and the source go too, behind the giving back, so that
//!   no claimed signal stays swallowed. A `start` behind it finds neither and starts no thread.
//! - A SIGNAL ENDS THE INTERFACE WITH THE ANSWER 0, as every `Destroy` does. OWED: an exit code
//!   that tells of the signal.
//! - BEHIND A STOP AND A CONTINUE the guard of the raw mode counts and sends SIGWINCH. The paint
//!   thread compares that number where it asks for the size and before each screen; where it is
//!   another one, the screen is erased and written anew. The interface is not asked for it.
//! - NOTHING GIVES THE TERMINAL BACK for SIGABRT and SIGBUS.
//! - OPEN, read and not probed: a paint thread that hangs in a write does not give the terminal
//!   back within the 2 seconds, and a second signal then ends the program with the terminal still
//!   raw; a screen that is written while the guard stops the process can reach the user's own
//!   screen; behind SIGSTOP the guard sets no mode again, it only asks for the repaint.
//! - READ AND NOT TESTED: the claim in [`create_tui_renderer`], a source that fails, a real stop
//!   and continue, a thread that cannot be started. The tests feed a source by hand.
//!
//! THE COLOURS OF THE PATCHES. `show` lets a screen's jobs wait in the shared state, and the first
//! job starts the thread `tui-patch-colours`, of `zc_rt::registry`. It runs one job at a time,
//! with no lock held, and lays the answer into the state; the paint thread then asks for a screen,
//! and the next `render` takes the answers in before it makes its tree. For each patch one job at
//! most waits and one answer at most lies there, the newest. A job without colours leaves nothing
//! and asks for nothing; one that panics counts as such, and what it carried is dropped unread.
//! Nobody waits for the thread. It ends by `destroy` or where the terminal was given back; both
//! cancel the token of the job that runs. Where it
//! cannot be started, patches stay without colours. The worker `zc-tui-highlight` below a job
//! hears no token and runs on. TWO PRICES:
//! - ONE JOB AT A TIME: a library that hangs holds the other patches back, 2.5 seconds for each
//!   job.
//! - THAT LIMIT (`HIGHLIGHT_TIMEOUT`) RUNS ON A CLOCK OF ITS OWN, not on the one handed in here.
//!
//! THE WAY OF A SCREEN. [`TuiTerminalRenderer::render`] makes the tree and its cells in the
//! caller's thread, stores the cells and returns before they are written. The paint thread writes
//! the latest cells, the difference to what stands there, in one write, and sends `Frame`.
//! THE PRICE: every `render` pays for the layout and the cells in the interface's thread, also for
//! a frame that the limiter then drops. THE REASON: the painters of `zc_term` write what they
//! learn (a list's height, its first row) back into their widgets, so a tree must stay in the
//! thread that made it; `Node` is not `Send`. `Grid` is, as the build shows. The layout tree is
//! dropped there too: what the pieces for the mouse and for the selection need of it, they take in
//! the caller's thread.
//!
//! THE THREADS, all named:
//! - `tui-paint`, of `zc_rt::registry`: started by [`TuiTerminalRenderer::start`]; it alone has
//!   the terminal. It ends by `destroy`, by a question for the size or a write that fails, or by a
//!   panic.
//! - `tui-patch-colours`, above. It never takes `parts`. Its job's token is cancelled where the
//!   terminal is given back too, not by `destroy` alone.
//! - `tui-input`, started by [`TuiTerminalRenderer::read_from`]; `renderer_input.rs` holds its
//!   loop. It ends by the token `life`, which `destroy` and the giving back cancel, by a read that
//!   fails, by the end of the input or by a panic. Nobody waits for it. On every way out its guard
//!   has the paint thread end, WITHOUT the mark of `destroy`, so that `Destroy` is sent. Behind
//!   `destroy` that changes nothing: the frames have ended and the terminal is taken already.
//! - The timer thread of the clock that is handed in: it sets a mark and wakes.
//!
//! THE EDITOR OF THE INPUT BOX is one of the parts. `render` has it follow the draft and tells the
//! application, by an event of its own, where the editor came or went: a key or a call that waits
//! in the queue before that event does not find it yet. A paste goes from `tui-input` to the
//! interface's thread as a call of the application and keeps its place among the keys.
//! - A screen rendered before `start` tells nobody that the editor came: `start` comes first.
//! - A paste is dropped while there is no application, or no input box with the focus.
//!
//! THE MOUSE. A report goes from `tui-input` to the interface's thread as a call there, in its
//! turn among the keys; that call hands it to the parts and asks for one screen where a wheel has
//! moved something. The parts take the map of the areas and their sizes behind each layout, in
//! `render`. `parts` is never locked while the application is told.
//!
//! THE LOCKS, two here, always in this order: `parts`, by `render` across the making of the tree,
//! `show` and what the parts take from the layout, so that two callers cannot swap their screens,
//! by `edit` and `read_with` for the handle of the editor alone, and by the call of a report of
//! the mouse for `on_mouse` alone; then the shared state, for a few assignments. The editor's own
//! lock is taken under `parts` while the tree is made, and never together with the state. The
//! state is never locked during a paint, a write, a question for the size, the giving back, a job,
//! a send, the start of a thread or a call of the clock. `parts` is held while the views are read,
//! and while the thread of the colours is started, and never during a send or a call of the
//! application. The first is safe because no view calls a function of the props then: counted by
//! reading, 0 calls; of `TuiOptions` they read five members, all plain data. A poisoned lock is
//! taken over.
//!
//! THE END. One guard has the terminal; its drop is the one place that gives it back, wakes
//! everybody and sends `Destroy` where nobody has called `destroy`. `destroy` waits for that,
//! except in the thread that has the terminal. No event follows it once it is back from that wait.
//! - `destroy` WAITS AT MOST 2 SECONDS OF THE CLOCK THAT IS HANDED IN. BEHIND THAT LIMIT THE
//!   TERMINAL IS NOT GIVEN BACK: the paint thread stands in a write that the terminal does not
//!   take, and nobody else may write. The user then has a terminal in the interface's modes. Where
//!   that write ends after all, the terminal is given back late.
//! - `destroy` before `start` gives it back in the caller's thread, without a limit of time.
//! - Where the paint thread cannot be started, the thread that called `start` gives it back.
//! - Where a paint thread ends by itself while somebody calls `destroy`, `Destroy` can be sent
//!   beside that call.
//!
//! ANOTHER SIZE. Cells made for another size than the terminal has are not written. The new size
//! is stored, `Resize` is sent once, and the interface's next screen is written in full. Where the
//! first question for the size fails, 80 by 24 is taken: the port's own choice.
//!
//! WHO ASKS FOR THE NEXT FRAME. `NextFrame` is sent for an animated screen when its next frame is
//! due, and for a changed background, where no newer screen waits. At most one is out between two
//! screens. RECORDED DEVIATION: with a new background the letters take the new theme too; the
//! original's terminal library paints its kept tree again, whose letters keep the old theme until
//! the next render. Before the first paint a background is stored and nothing is sent.
//!
//! What stands on a screen is a user's content: no type here has a debug text, and no error, log
//! line or panic of this file names any of it. The error of a terminal that fails is dropped;
//! `Destroy` is all that tells of it.
//!
//! NOT TESTED: a thread that cannot be started, a question for the size that fails, a poisoned
//! lock, the colours of a real highlighting, an answer behind the end, the end of the thread of the
//! colours where the paint thread failed, [`create_tui_renderer`] (one call of
//! [`create_tui_renderer_on`]: no test touches a standard stream).
//!
//! TWO DEBTS. Two handlers of a terminal session stand over `zc_term::raw::RawMode`, this one
//! and `zc_term`'s own; whether they become one is the owner's decision. The standard library
//! quotes a text in some of its own panics (a cut inside a character), and the panic hook of the
//! process prints it: that is owed by whoever owns the hook and by the port of `tui-stderr.ts`.

use std::collections::VecDeque;
use std::io;
use std::os::fd::RawFd;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};
use std::time::Duration;

use zc_rt::registry::Registry;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_term::cell::ColorDepth;
use zc_term::diff::{DiffOptions, diff_with, full_with};
use zc_term::grid::Grid;
use zc_term::raw::seq::{SYNC_BEGIN, SYNC_END};
use zc_term::raw::{MouseMode, RawMode, resume_count};
use zc_term::size::terminal_size;

use crate::app::TuiApp;
use crate::app_keyboard::TuiKeyboardKey;
use crate::app_motion::SPINNER_FRAME_INTERVAL_MS;
use crate::app_shiki_highlighter::{ShikiHighlightLines, ShikiHighlighting};
use crate::renderer_frames::{TuiFrameStep, TuiFrames};
use crate::renderer_input::TuiTerminalInput;
use crate::renderer_screen::{TuiDiffJob, TuiScreenNode, TuiScreenParts, paint_screen};
use crate::renderer_signals::{ProcessSignals, TuiSignals, wait_for_a_signal};
use crate::theme::TerminalColors;
use crate::tui::{TuiEvents, TuiRenderer, TuiRendererConfig, TuiRendererEvent, TuiScreen};

/// The maker's error where the terminal does not take its modes. It names no cause.
const NO_TERMINAL: &str = "The terminal could not be prepared for the interface.";
/// The maker's error where the terminal cannot be read.
const NO_INPUT: &str = "The input of the terminal could not be opened.";
/// The answer of `get_palette` until the questions to the terminal stand.
const NO_PALETTE: &str = "The palette of the terminal is not known.";

/// The size before the terminal has told one: the port's own choice.
const UNKNOWN_SIZE: (u16, u16) = (80, 24);
/// How long after its paint an animated screen is due for its next frame.
const NEXT_FRAME: Duration = Duration::from_millis(SPINNER_FRAME_INTERVAL_MS as u64);
/// How long [`TuiTerminalRenderer::destroy`] waits for the paint thread, on the handed-in clock.
const DESTROY_LIMIT: Duration = Duration::from_secs(2);

/// The terminal under the renderer. Its calls come from one thread at a time.
trait TuiTerminal: Send {
    /// Its size now, columns and rows.
    fn size(&mut self) -> io::Result<(u16, u16)>;
    /// Writes all of `bytes`.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// How often the process went on behind a stop. Where that number is another one than before,
    /// nobody knows what stands on the terminal.
    fn resumes(&self) -> u64;
    /// Gives it back to who had it before the interface. Called once, and nothing after it.
    fn give_back(&mut self);
}

/// Who hears of what happens in the terminal. Never called under a lock.
type Tell = Arc<dyn Fn(TuiRendererEvent) + Send + Sync>;

/// The colours of a patch.
type Colours = Arc<ShikiHighlightLines>;

/// Asks for the colours of a patch; may take long. Never called under a lock.
type Work = Box<dyn Fn(&TuiDiffJob, &CancelToken) -> Option<Colours> + Send + Sync>;

/// The work that asks `highlighting`.
fn work_of(highlighting: Arc<ShikiHighlighting>) -> Work {
    Box::new(move |job, cancel| job.job.run(&highlighting, cancel))
}

/// A screen as cells, made in the thread that had it.
struct Frame {
    grid: Grid,
    /// The colour under it.
    background: String,
    animated: bool,
}

/// The thread that asks for the colours.
enum ColourThread {
    NotStarted,
    /// It was started, or is being started.
    Runs,
    /// Patches stay without colours.
    CannotStart,
}

/// What the threads share.
struct State {
    frames: TuiFrames<Frame>,
    size: (u16, u16),
    background: String,
    /// The background of the last frame that the paint thread took.
    painted_background: Option<String>,
    /// Here until the paint thread, or an end before it, takes it.
    terminal: Option<Box<dyn TuiTerminal>>,
    /// The thread that took it.
    holder: Option<ThreadId>,
    tell: Option<Tell>,
    /// The reading thread was started.
    reads: bool,
    ask_size: bool,
    /// A `NextFrame` was sent and no screen has come since.
    next_frame_out: bool,
    /// Something changed since the paint thread last looked.
    woken: bool,
    /// Somebody called `destroy`.
    destroyed: bool,
    given_back: bool,
    /// The patches that wait for their colours, each at most once.
    jobs: VecDeque<TuiDiffJob>,
    /// The colours that the next `render` takes in, for each patch the newest alone.
    answers: Vec<(TuiDiffJob, Colours)>,
    colour_thread: ColourThread,
}

/// What the paint thread does next.
enum Step {
    End,
    AskSize,
    Paint(Frame),
    AskForScreen,
    /// Until something changes, or this long.
    Wait(Option<Duration>),
}

impl State {
    fn is_over(&self) -> bool {
        self.destroyed || self.given_back
    }

    /// Lets `jobs` wait for the thread of the colours; a newer one takes the place of a waiting
    /// one for the same patch. Whether that thread is to be started now.
    fn queue(&mut self, jobs: Vec<TuiDiffJob>) -> bool {
        if self.is_over() || matches!(self.colour_thread, ColourThread::CannotStart) {
            return false;
        }
        for job in jobs {
            self.jobs.retain(|older| !job.is_for_the_patch_of(older));
            self.jobs.push_back(job);
        }
        let start = !self.jobs.is_empty() && matches!(self.colour_thread, ColourThread::NotStarted);
        if start {
            self.colour_thread = ColourThread::Runs;
        }
        start
    }

    /// Keeps an answer for the next `render`.
    fn answer(&mut self, job: TuiDiffJob, colours: Colours) {
        if !self.is_over() {
            self.answers
                .retain(|(older, _)| !job.is_for_the_patch_of(older));
            self.answers.push((job, colours));
        }
    }

    /// The next step at `now`; the painted screen moves on at `due`.
    fn step(&mut self, now: Duration, due: Option<Duration>) -> Step {
        if self.destroyed {
            return Step::End;
        }
        if std::mem::take(&mut self.ask_size) {
            return Step::AskSize;
        }
        match self.frames.next(now) {
            TuiFrameStep::Ended => Step::End,
            TuiFrameStep::WaitFor(rest) => Step::Wait(Some(rest)),
            TuiFrameStep::Paint(mut frame) => {
                self.painted_background = Some(std::mem::take(&mut frame.background));
                Step::Paint(frame)
            }
            TuiFrameStep::Idle if self.next_frame_out => Step::Wait(None),
            TuiFrameStep::Idle => {
                let painted = self.painted_background.as_ref();
                let other_background = painted.is_some_and(|painted| *painted != self.background);
                let colours_came = !self.answers.is_empty();
                if other_background || colours_came || due.is_some_and(|due| due <= now) {
                    self.next_frame_out = true;
                    return Step::AskForScreen;
                }
                Step::Wait(due.map(|due| due.saturating_sub(now)))
            }
        }
    }
}

/// The shared state with the clock and what is fixed.
struct Core {
    state: Mutex<State>,
    changed: Condvar,
    clock: Arc<dyn Clock>,
    options: DiffOptions,
    work: Work,
    /// Ends the wait of the job that runs; `destroy` cancels it.
    life: CancelToken,
}

impl Core {
    /// Starts the thread of the colours. Nobody waits for it.
    fn start_colours(self: &Arc<Self>) {
        let core = Arc::clone(self);
        let started =
            Registry::global().try_spawn("tui-patch-colours", move || core.ask_for_colours());
        if started.is_err() {
            self.change(|state| {
                state.colour_thread = ColourThread::CannotStart;
                state.jobs.clear();
            });
        }
    }

    /// One job after the other, until the end. No lock is held while one runs.
    fn ask_for_colours(&self) {
        while let Some(job) = self.next_job() {
            // What a panic carries is dropped unread: it could hold a text of the patch.
            let asked = catch_unwind(AssertUnwindSafe(|| (self.work)(&job, &self.life)));
            if let Some(colours) = asked.ok().flatten() {
                self.change(|state| state.answer(job, colours));
            }
        }
    }

    /// Waits for a job; `None` at the end.
    fn next_job(&self) -> Option<TuiDiffJob> {
        self.wait_while(|state| state.jobs.is_empty() && !state.is_over());
        let mut state = lock(&self.state);
        if state.is_over() {
            return None;
        }
        state.jobs.pop_front()
    }

    /// Changes the state and wakes everybody who waits; the lock is let go before the waking.
    fn change<R>(&self, work: impl FnOnce(&mut State) -> R) -> R {
        let answer = {
            let mut state = lock(&self.state);
            state.woken = true;
            work(&mut state)
        };
        self.changed.notify_all();
        answer
    }

    /// Sends `event`, unless somebody has called `destroy`.
    fn tell(&self, event: TuiRendererEvent) {
        let tell = {
            let state = lock(&self.state);
            state.tell.clone().filter(|_| !state.destroyed)
        };
        if let Some(tell) = tell {
            tell(event);
        }
    }

    /// The next step and its time. The time is younger than everything that the step knows of:
    /// where something came in while the clock was asked, it is asked again.
    fn next_step(&self, due: Option<Duration>) -> (Duration, Step) {
        loop {
            lock(&self.state).woken = false;
            let now = Duration::from_millis(self.clock.now_ms());
            let mut state = lock(&self.state);
            if !state.woken {
                return (now, state.step(now, due));
            }
        }
    }

    /// The one wait of the paint thread.
    fn wait(self: &Arc<Self>, after: Option<Duration>) {
        let timer = after.map(|after| {
            let core = Arc::clone(self);
            self.clock
                .schedule(after, Box::new(move || core.change(|_| ())))
        });
        self.wait_while(|state| !state.woken);
        drop(timer);
    }

    fn wait_while(&self, holds: impl Fn(&State) -> bool) {
        let mut state = lock(&self.state);
        while holds(&state) {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Waits until the terminal is given back, at most [`DESTROY_LIMIT`], and not at all in the
    /// thread that has it.
    fn wait_for_the_giving_back(self: &Arc<Self>) {
        let nothing_to_wait_for = {
            let state = lock(&self.state);
            state.given_back || state.holder == Some(thread::current().id())
        };
        if nothing_to_wait_for {
            return;
        }
        let over = Arc::new(AtomicBool::new(false));
        let timer = {
            let (core, over) = (Arc::clone(self), Arc::clone(&over));
            let task = move || core.change(|_| over.store(true, Ordering::SeqCst));
            self.clock.schedule(DESTROY_LIMIT, Box::new(task))
        };
        self.wait_while(|state| !state.given_back && !over.load(Ordering::SeqCst));
        drop(timer);
    }

    /// Takes the terminal for this thread, where nobody has it yet.
    fn take_terminal(self: &Arc<Self>) -> Option<TerminalGuard> {
        let terminal = self.change(|state| {
            let terminal = state.terminal.take()?;
            state.holder = Some(thread::current().id());
            Some(terminal)
        })?;
        Some(TerminalGuard {
            core: Arc::clone(self),
            terminal,
        })
    }
}

/// Who has the terminal has it in here: the drop is the one place that gives it back.
struct TerminalGuard {
    core: Arc<Core>,
    terminal: Box<dyn TuiTerminal>,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // This drop can run while its thread panics: a second panic would end the process.
        let _ = catch_unwind(AssertUnwindSafe(|| self.terminal.give_back()));
        self.core.change(|state| {
            state.frames.end();
            state.given_back = true;
        });
        // Where the terminal failed nobody has ended the reading thread yet.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.core.life.cancel(CancelReason::Shutdown);
        }));
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.core.tell(TuiRendererEvent::Destroy);
        }));
    }
}

/// The paint thread's own.
struct Painter {
    held: TerminalGuard,
    /// What stands on the terminal; none where that is not known.
    shown: Option<Grid>,
    /// When the painted screen is due for its next frame.
    due: Option<Duration>,
}

impl Painter {
    /// Until the end, or until the terminal fails.
    fn run(mut self) -> io::Result<()> {
        let core = Arc::clone(&self.held.core);
        let mut resumes = self.held.terminal.resumes();
        loop {
            let (now, step) = core.next_step(self.due);
            // Asked before a write, so that a continue during the write is seen by the next step.
            let mut continued = |painter: &Painter| {
                let number = painter.held.terminal.resumes();
                std::mem::replace(&mut resumes, number) != number
            };
            match step {
                Step::End => return Ok(()),
                Step::AskSize => {
                    let continued = continued(&self);
                    self.ask_size()?;
                    // Taken out, so that it is written in full; none is there for another size.
                    if continued && let Some(grid) = self.shown.take() {
                        self.write(grid)?;
                    }
                }
                Step::Paint(frame) => {
                    if continued(&self) {
                        self.shown = None;
                    }
                    let size = self.ask_size()?;
                    self.due = None;
                    // A frame for another size is not written: `Resize` is out, a new one comes.
                    if frame.grid.size() == size {
                        self.due = frame.animated.then_some(now + NEXT_FRAME);
                        self.write(frame.grid)?;
                        core.tell(TuiRendererEvent::Frame);
                    }
                }
                Step::AskForScreen => {
                    self.due = None;
                    core.tell(TuiRendererEvent::NextFrame);
                }
                Step::Wait(after) => core.wait(after),
            }
        }
    }

    /// The size now. Another one than before is stored and told; what stands on the terminal is
    /// not known then.
    fn ask_size(&mut self) -> io::Result<(u16, u16)> {
        let size = self.held.terminal.size()?;
        let before = std::mem::replace(&mut lock(&self.held.core.state).size, size);
        if before != size {
            self.shown = None;
            self.held.core.tell(TuiRendererEvent::Resize);
        }
        Ok(size)
    }

    /// Turns what stands on the terminal into `grid`, in one write.
    fn write(&mut self, grid: Grid) -> io::Result<()> {
        let options = &self.held.core.options;
        let mut bytes = SYNC_BEGIN.to_vec();
        match &self.shown {
            Some(shown) => diff_with(shown, &grid, &mut bytes, options),
            None => full_with(&grid, &mut bytes, options),
        }
        if bytes.len() > SYNC_BEGIN.len() {
            bytes.extend_from_slice(SYNC_END);
            self.held.terminal.write(&bytes)?;
        }
        self.shown = Some(grid);
        Ok(())
    }
}

/// The reading thread's own. Its drop stands on every way out of that thread, a panic and a start
/// that failed too: it has the paint thread end, whose guard gives the terminal back and sends
/// `Destroy`. Behind `destroy` it changes nothing, because all of that has happened or is under way.
struct EndOfInput(Arc<Core>);

impl Drop for EndOfInput {
    fn drop(&mut self) {
        // This drop can run while its thread panics: a second panic would end the process.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.0.change(|state| state.frames.end());
            // Only where the paint thread has not taken it yet.
            drop(self.0.take_terminal());
        }));
    }
}

impl Core {
    /// Asks for a screen where only what the parts keep has changed, once until one comes.
    fn ask_for_a_screen(&self) {
        let first = self.change(|state| {
            state.tell.is_some() && !std::mem::replace(&mut state.next_frame_out, true)
        });
        if first {
            self.tell(TuiRendererEvent::NextFrame);
        }
    }
}

/// The renderer of the interface. Every call may come from any thread.
pub struct TuiTerminalRenderer {
    parts: Arc<Mutex<TuiScreenParts>>,
    core: Arc<Core>,
    /// The input of the terminal and the signals beside it, until `start` takes both.
    input: Mutex<Option<Sources>>,
}

/// What comes from outside: the input of the terminal, and the signals where somebody gives them.
type Sources = (TuiTerminalInput, Option<Box<dyn TuiSignals>>);

/// The real terminal. Its descriptors belong to the caller of the maker.
struct ProcessTerminal {
    /// None once it is given back.
    raw: Option<RawMode>,
}

impl ProcessTerminal {
    /// Switches the modes on. Where one is refused, the drop of `raw` undoes those before it.
    fn open(in_fd: RawFd, out_fd: RawFd, mouse: bool) -> io::Result<ProcessTerminal> {
        let mut raw = RawMode::enter_split(in_fd, out_fd)?;
        raw.set_alt_screen(true)?;
        raw.set_cursor_visible(false)?;
        raw.set_bracketed_paste(true)?;
        if mouse {
            raw.set_mouse(MouseMode::Click)?;
        }
        Ok(ProcessTerminal { raw: Some(raw) })
    }

    fn raw(&self) -> io::Result<&RawMode> {
        let gone = || io::Error::from(io::ErrorKind::NotConnected);
        self.raw.as_ref().ok_or_else(gone)
    }
}

impl TuiTerminal for ProcessTerminal {
    fn size(&mut self) -> io::Result<(u16, u16)> {
        Ok(terminal_size(self.raw()?.output_fd()))
    }

    /// Fails where the alternate screen is gone: the panic hook of the process has put the
    /// terminal back then, and what is written now would stand on the user's own screen.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let raw = self.raw()?;
        let [alternate_screen, ..] = raw.enabled();
        if !alternate_screen {
            return Err(io::ErrorKind::NotConnected.into());
        }
        raw.write(bytes)
    }

    /// The guard thread of the raw mode counts them for the whole process.
    fn resumes(&self) -> u64 {
        resume_count()
    }

    fn give_back(&mut self) {
        drop(self.raw.take());
    }
}

/// The renderer of the terminal that is read from `in_fd` and written to `out_fd`, both open for
/// as long as the renderer lives, with the colours of `depth`. The terminal has the interface's
/// modes when this returns; behind an error it is as it was. The error is a fixed text.
///
/// `signals` end the interface; one that comes before `start` waits in there. Those of the process
/// are claimed before this call, because the raw mode takes what it finds at its default.
pub fn create_tui_renderer_on(
    in_fd: RawFd,
    out_fd: RawFd,
    depth: ColorDepth,
    config: TuiRendererConfig,
    clock: Arc<dyn Clock>,
    highlighting: Arc<ShikiHighlighting>,
    signals: Option<Box<dyn TuiSignals>>,
) -> Result<Arc<dyn TuiRenderer>, String> {
    let terminal = ProcessTerminal::open(in_fd, out_fd, config.use_mouse)
        .map_err(|_| NO_TERMINAL.to_string())?;
    // Behind an error here the drop of `terminal` undoes the modes.
    let input = TuiTerminalInput::new(in_fd).map_err(|_| NO_INPUT.to_string())?;
    let options = DiffOptions { color: depth };
    let mut renderer = TuiTerminalRenderer::new(Box::new(terminal), clock, options, highlighting);
    renderer.input = Mutex::new(Some((input, signals)));
    renderer.set_background_color(config.background_color);
    Ok(Arc::new(renderer))
}

/// The renderer of the terminal of this process, on its standard input and output, with the colour
/// depth that the environment of the process names. It alone claims the signals of the process.
/// NO TEST CALLS IT: it would change the terminal and the signals of whoever runs the tests.
pub fn create_tui_renderer(
    config: TuiRendererConfig,
    clock: Arc<dyn Clock>,
    highlighting: Arc<ShikiHighlighting>,
) -> Result<Arc<dyn TuiRenderer>, String> {
    // Before the raw mode: its guard leaves alone what is not at its default any more.
    let claimed =
        ProcessSignals::claim(config.exit_signals).map_err(|_| NO_TERMINAL.to_string())?;
    create_tui_renderer_on(
        libc::STDIN_FILENO,
        libc::STDOUT_FILENO,
        ColorDepth::detect(),
        config,
        clock,
        highlighting,
        claimed.map(|signals| Box::new(signals) as Box<dyn TuiSignals>),
    )
}

impl TuiTerminalRenderer {
    /// From now on a signal of `signals` ends the interface, as the end of the input does.
    fn watch(&self, signals: Box<dyn TuiSignals>) {
        let mut watch = SignalWatch::new(&self.core, signals);
        // Where the thread cannot be started, `watch` is dropped here with what it was to run.
        let _ = Registry::global().try_spawn("tui-signals", move || watch.wait());
    }
}

/// What the thread of the signals has. Its drop is the one order for every way out: behind the wait,
/// where the thread cannot be started, and in a panic.
struct SignalWatch {
    /// None once the drop has begun.
    end: Option<EndOfInput>,
    core: Arc<Core>,
    /// Dropped by the compiler behind the body of `drop`, so LAST: from there on a second signal
    /// does what it does by default.
    signals: Box<dyn TuiSignals>,
}

impl Drop for SignalWatch {
    fn drop(&mut self) {
        drop(self.end.take());
        // As in `EndOfInput`: a second panic would end the process.
        let _ = catch_unwind(AssertUnwindSafe(|| self.core.wait_for_the_giving_back()));
    }
}

impl SignalWatch {
    fn new(core: &Arc<Core>, signals: Box<dyn TuiSignals>) -> SignalWatch {
        SignalWatch {
            end: Some(EndOfInput(Arc::clone(core))),
            core: Arc::clone(core),
            signals,
        }
    }

    /// Until a signal, a failure of the source or the end of the renderer.
    fn wait(&mut self) {
        wait_for_a_signal(self.signals.as_mut(), &self.core.life);
    }
}

/// Six members are the functions of the same name. The other five are OWED, see the header.
impl TuiRenderer for TuiTerminalRenderer {
    fn start(&self, events: TuiEvents) {
        TuiTerminalRenderer::start(self, events);
        // A statement of its own: the lock is let go before the reading begins.
        let sources = lock(&self.input).take();
        if let Some((input, signals)) = sources {
            self.read_from(input);
            if let Some(signals) = signals {
                self.watch(signals);
            }
        }
    }

    fn render(&self, screen: TuiScreen<'_>) {
        TuiTerminalRenderer::render(self, screen);
    }

    fn edit(&self, key: &TuiKeyboardKey, app: &TuiApp) {
        TuiTerminalRenderer::edit(self, key, app);
    }

    fn terminal_width(&self) -> f64 {
        TuiTerminalRenderer::terminal_width(self)
    }

    fn set_background_color(&self, color: &str) {
        TuiTerminalRenderer::set_background_color(self, color);
    }

    /// OWED, piece 7: nothing can be selected yet.
    fn selected_text(&self) -> Option<String> {
        None
    }

    /// OWED, piece 7: there is no selection to end.
    fn clear_selection(&self) {}

    fn destroy(&self) {
        TuiTerminalRenderer::destroy(self);
    }

    /// OWED, piece 8: the terminal was not asked and has reported no mode.
    fn theme_mode(&self) -> Option<String> {
        None
    }

    /// OWED, piece 8: nothing was asked, so nothing is waited for.
    fn wait_for_theme_mode(&self, _timeout: Duration) -> Result<Option<String>, String> {
        Ok(None)
    }

    /// OWED, piece 8: nothing was asked, so there is no palette to give.
    fn get_palette(&self, _size: usize, _timeout: Duration) -> Result<TerminalColors, String> {
        Err(NO_PALETTE.to_string())
    }
}

impl TuiTerminalRenderer {
    /// From now on what comes from `input` is sent to where `start` sends its events. A second
    /// call, one before `start` and one behind the end do nothing.
    fn read_from(&self, input: TuiTerminalInput) {
        self.read_with(Box::new(input));
    }

    fn read_with(&self, mut input: Box<dyn crate::renderer_input::TuiInput>) {
        let parts = Arc::clone(&self.parts);
        let first = {
            let mut state = lock(&self.core.state);
            let first = state.tell.is_some() && !state.is_over() && !state.reads;
            state.reads |= first;
            first
        };
        if !first {
            return;
        }
        let editor = lock(&self.parts).editor().clone();
        let end = EndOfInput(Arc::clone(&self.core));
        // Where the thread cannot be started, `end` is dropped with what it was to run.
        let _ = Registry::global().try_spawn("tui-input", move || {
            let core = &end.0;
            let tell = |event| core.tell(event);
            // The editor hears of it in the interface's thread, in its turn among the keys.
            let paste = |text: String| {
                let editor = editor.clone();
                core.tell(TuiRendererEvent::App(Box::new(move |app| {
                    editor.paste(&text, app);
                })));
            };
            // The parts hear of it there too; the application itself has nothing to do with it.
            let mouse = |event| {
                let (parts, told) = (Arc::clone(&parts), Arc::clone(core));
                core.tell(TuiRendererEvent::App(Box::new(move |_| {
                    let moved = lock(&parts).on_mouse(event);
                    if moved {
                        told.ask_for_a_screen();
                    }
                })));
            };
            let size_changed = || core.change(|state| state.ask_size = true);
            // What failed is told by `Destroy` alone.
            let _ = crate::renderer_input::read_input(
                input.as_mut(),
                &core.life,
                &tell,
                &paste,
                &mouse,
                &size_changed,
            );
        });
    }

    /// The renderer of `terminal`, which is asked for its size here. It has no input yet.
    fn new(
        terminal: Box<dyn TuiTerminal>,
        clock: Arc<dyn Clock>,
        options: DiffOptions,
        highlighting: Arc<ShikiHighlighting>,
    ) -> TuiTerminalRenderer {
        TuiTerminalRenderer::with_work(terminal, clock, options, work_of(highlighting))
    }

    /// The same with any work in the place of the highlighting.
    fn with_work(
        mut terminal: Box<dyn TuiTerminal>,
        clock: Arc<dyn Clock>,
        options: DiffOptions,
        work: Work,
    ) -> TuiTerminalRenderer {
        let size = terminal.size().unwrap_or(UNKNOWN_SIZE);
        TuiTerminalRenderer {
            input: Mutex::new(None),
            parts: Arc::default(),
            core: Arc::new(Core {
                state: Mutex::new(State {
                    frames: TuiFrames::default(),
                    size,
                    background: String::new(),
                    painted_background: None,
                    terminal: Some(terminal),
                    holder: None,
                    tell: None,
                    reads: false,
                    ask_size: false,
                    next_frame_out: false,
                    woken: false,
                    destroyed: false,
                    given_back: false,
                    jobs: VecDeque::new(),
                    answers: Vec::new(),
                    colour_thread: ColourThread::NotStarted,
                }),
                changed: Condvar::new(),
                clock,
                options,
                work,
                life: CancelToken::new(),
            }),
        }
    }

    /// From now on screens are painted and what happens in the terminal is sent to `events`. A
    /// second call, and one behind the end, does nothing.
    pub fn start(&self, events: TuiEvents) {
        self.begin(Arc::new(move |event| events.send(event)));
    }

    fn begin(&self, tell: Tell) {
        let first = self.core.change(|state| {
            let first = state.terminal.is_some() && state.tell.is_none();
            if first {
                state.tell = Some(tell);
            }
            first
        });
        if !first {
            return;
        }
        // An editor that came before anybody listened: no screen has to follow.
        let owed = {
            let mut parts = lock(&self.parts);
            let change = parts.take_editor_change();
            change.map(|there| there.then(|| parts.editor().handle()))
        };
        if let Some(editor) = owed {
            self.core.tell(TuiRendererEvent::App(Box::new(move |app| {
                app.set_editor(editor);
            })));
        }
        let core = Arc::clone(&self.core);
        let started = Registry::global().try_spawn("tui-paint", move || {
            if let Some(held) = core.take_terminal() {
                let painter = Painter {
                    held,
                    shown: None,
                    due: None,
                };
                // What failed is told by `Destroy` alone.
                let _ = painter.run();
            }
        });
        if started.is_err() {
            drop(self.core.take_terminal());
        }
    }

    /// Has `screen` painted and returns before it.
    pub fn render(&self, screen: TuiScreen<'_>) {
        self.draw(|parts, rows, now_ms| parts.node(&screen, rows, now_ms));
    }

    /// Takes in the colours that have come, then has `make`'s screen painted. `make` gets the
    /// parts, the number of rows and the time.
    fn draw(&self, make: impl FnOnce(&mut TuiScreenParts, u16, f64) -> TuiScreenNode) {
        let now_ms = self.core.clock.now_ms() as f64;
        let mut parts = lock(&self.parts);
        let (rows, answers) = {
            let mut state = lock(&self.core.state);
            (state.size.1, std::mem::take(&mut state.answers))
        };
        for (job, colours) in answers {
            parts.settle_diff(&job, Some(colours));
        }
        let tree = self.show(make(&mut parts, rows, now_ms));
        parts.laid_out(&tree);
        // Where nobody listens yet, the parts keep the change for a later screen.
        let listened = lock(&self.core.state).tell.is_some();
        let change = listened.then(|| parts.take_editor_change()).flatten();
        let editor = parts.editor().clone();
        drop(parts);
        // As a call of its own: a screen is made under the lock of the application's state.
        if let Some(there) = change {
            self.core.tell(TuiRendererEvent::App(Box::new(move |app| {
                app.set_editor(there.then(|| editor.handle()));
            })));
        }
    }

    /// A key that the application did not use up, for the editor of the input box. Where only its
    /// cursor or its selection moved, a new screen is asked for, once until one comes.
    pub fn edit(&self, key: &crate::app_keyboard::TuiKeyboardKey, app: &crate::app::TuiApp) {
        let editor = lock(&self.parts).editor().clone();
        if editor.edit(key, app) {
            self.core.ask_for_a_screen();
        }
    }

    /// Turns a made screen into cells and hands them to the paint thread, and its jobs to the
    /// thread of the colours. The answer says where each element is, for the caller's thread.
    fn show(&self, screen: TuiScreenNode) -> zc_term::layout::LayoutTree {
        let (size, background) = {
            let state = lock(&self.core.state);
            (state.size, state.background.clone())
        };
        let painted = paint_screen(screen.node, size, &background);
        let tree = painted.tree;
        let frame = Frame {
            grid: painted.grid,
            background,
            animated: screen.animated,
        };
        let start_colours = self.core.change(|state| {
            state.next_frame_out = false;
            state.frames.put(frame);
            state.queue(screen.diff_jobs)
        });
        if start_colours {
            self.core.start_colours();
        }
        tree
    }

    /// The width in columns.
    pub fn terminal_width(&self) -> f64 {
        f64::from(lock(&self.core.state).size.0)
    }

    /// The colour under everything, a `#rrggbb` text; any other text is the terminal's own.
    pub fn set_background_color(&self, color: &str) {
        self.core
            .change(|state| state.background = color.to_string());
    }

    /// The terminal may have another size: it is asked, and `Resize` is sent where it has one.
    pub fn size_changed(&self) {
        self.core.change(|state| state.ask_size = true);
    }

    /// Gives the terminal back. A second call does nothing but wait for the first one's end.
    pub fn destroy(&self) {
        self.core.change(|state| {
            state.destroyed = true;
            state.frames.end();
        });
        self.core.life.cancel(CancelReason::Shutdown);
        drop(self.core.take_terminal());
        self.core.wait_for_the_giving_back();
        // Where no `start` has taken them: the claimed signals find their default again. A
        // statement of its own, so that the lock is let go before they are dropped.
        let sources = lock(&self.input).take();
        drop(sources);
    }
}

impl Drop for TuiTerminalRenderer {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, OnceLock, Weak, mpsc};
    use std::thread::{self, ThreadId};
    use std::time::Duration;

    use zc_rt::{CancelToken, FakeClock, RtResult, Scheduled};
    use zc_term::diff::{diff, full};
    use zc_term::grid::Grid;
    use zc_term::node::Node;
    use zc_term::raw::seq::{SYNC_BEGIN, SYNC_END};
    use zc_term::wrap::Span;

    use super::*;
    use crate::app_shiki_highlighter::ShikiHighlightSegment;
    use crate::app_startup::{tui_startup_screen, tui_startup_screen_node};
    use crate::renderer_input::{TuiInput, TuiRead};
    use crate::renderer_screen::paint_screen;
    use crate::renderer_screen::tests::node_of_patches;
    use crate::types::tests::tui_options;

    /// How long a test waits for something before it says what did not come.
    const WATCHDOG: Duration = Duration::from_secs(5);
    const SIZE: (u16, u16) = (20, 4);
    /// The limit of `destroy`, as the accepted lines have it.
    const LIMIT: Duration = Duration::from_secs(2);

    /// What the doubles saw. No debug text: it holds the bytes of a screen.
    #[derive(PartialEq)]
    enum Seen {
        Size,
        Wrote(Vec<u8>),
        GaveBack(ThreadId),
        Event(&'static str),
        Timer(Duration),
        /// The test lets a held write go.
        Opened,
        Returned(ThreadId),
    }

    fn wrote(seen: &Seen) -> bool {
        matches!(seen, Seen::Wrote(_))
    }

    fn gave_back(seen: &Seen) -> bool {
        matches!(seen, Seen::GaveBack(_))
    }

    fn returned(seen: &Seen) -> bool {
        matches!(seen, Seen::Returned(_))
    }

    fn event(name: &'static str) -> impl Fn(&Seen) -> bool {
        move |seen| *seen == Seen::Event(name)
    }

    fn timer(delay: Duration) -> impl Fn(&Seen) -> bool {
        move |seen| *seen == Seen::Timer(delay)
    }

    /// One ordered list of all that the doubles saw.
    #[derive(Default)]
    struct Tape {
        seen: Mutex<Vec<Seen>>,
        more: Condvar,
    }

    impl Tape {
        fn add(&self, seen: Seen) {
            lock(&self.seen).push(seen);
            self.more.notify_all();
        }

        fn count(&self, of: impl Fn(&Seen) -> bool) -> usize {
            lock(&self.seen).iter().filter(|seen| of(seen)).count()
        }

        /// Waits until `count` of them are there.
        fn until(&self, what: &str, count: usize, of: impl Fn(&Seen) -> bool) {
            let too_few =
                |seen: &mut Vec<Seen>| seen.iter().filter(|seen| of(seen)).count() < count;
            let (seen, waited) = self
                .more
                .wait_timeout_while(lock(&self.seen), WATCHDOG, too_few)
                .unwrap_or_else(PoisonError::into_inner);
            drop(seen);
            assert!(
                !waited.timed_out(),
                "not within 5 s: {what}, number {count}"
            );
        }

        /// The names of what happened, in order, without the questions for the size and the timers.
        fn story(&self) -> Vec<&'static str> {
            let seen = lock(&self.seen);
            seen.iter()
                .filter_map(|seen| match seen {
                    Seen::Size | Seen::Timer(_) => None,
                    Seen::Wrote(_) => Some("write"),
                    Seen::GaveBack(_) => Some("given back"),
                    Seen::Event(name) => Some(*name),
                    Seen::Opened => Some("opened"),
                    Seen::Returned(_) => Some("returned"),
                })
                .collect()
        }

        fn writes(&self) -> Vec<Vec<u8>> {
            let seen = lock(&self.seen);
            seen.iter()
                .filter_map(|seen| match seen {
                    Seen::Wrote(bytes) => Some(bytes.clone()),
                    _ => None,
                })
                .collect()
        }
    }

    /// A clock that moves only where a test moves it, and tells when a timer stands.
    struct TestClock {
        inner: FakeClock,
        tape: Arc<Tape>,
    }

    impl Clock for TestClock {
        fn now_ms(&self) -> u64 {
            self.inner.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            self.inner.wall_ms()
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
            self.inner.sleep(duration, cancel)
        }

        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
            let scheduled = self.inner.schedule(after, task);
            self.tape.add(Seen::Timer(after));
            scheduled
        }
    }

    /// A terminal that is none. `act` is what a write does once its bytes are on the tape.
    struct Double<A> {
        size: Arc<Mutex<(u16, u16)>>,
        tape: Arc<Tape>,
        act: A,
    }

    impl<A: FnMut(&Tape) -> io::Result<()> + Send> TuiTerminal for Double<A> {
        fn size(&mut self) -> io::Result<(u16, u16)> {
            self.tape.add(Seen::Size);
            Ok(*lock(&self.size))
        }

        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.tape.add(Seen::Wrote(bytes.to_vec()));
            (self.act)(&self.tape)
        }

        /// As many as the test has put on the tape.
        fn resumes(&self) -> u64 {
            self.tape.count(event("resumed")) as u64
        }

        fn give_back(&mut self) {
            self.tape.add(Seen::GaveBack(thread::current().id()));
        }
    }

    /// Signals that are none: the test sends a number by hand, the waker sends none.
    struct Fed {
        tape: Arc<Tape>,
        hand: mpsc::Sender<Option<std::ffi::c_int>>,
        sent: mpsc::Receiver<Option<std::ffi::c_int>>,
    }

    impl TuiSignals for Fed {
        fn next(&mut self) -> io::Result<Option<std::ffi::c_int>> {
            let late = |_| io::Error::from(io::ErrorKind::TimedOut);
            let came = self.sent.recv_timeout(WATCHDOG).map_err(late)?;
            let name = if came.is_some() { "signal" } else { "woken" };
            self.tape.add(Seen::Event(name));
            Ok(came)
        }

        fn waker(&self) -> Box<dyn FnOnce() + Send> {
            let hand = self.hand.clone();
            Box::new(move || {
                let _ = hand.send(None);
            })
        }
    }

    impl Drop for Fed {
        fn drop(&mut self) {
            self.tape.add(Seen::Event("source dropped"));
        }
    }

    /// Has the renderer of `stage` watch a source; the answer sends it a signal.
    fn watched(stage: &Stage) -> impl Fn() + use<> {
        let source = fed(stage);
        let hand = source.hand.clone();
        stage.renderer.watch(Box::new(source));
        move || {
            let _ = hand.send(Some(libc::SIGTERM));
        }
    }

    fn fed(stage: &Stage) -> Fed {
        let (hand, sent) = mpsc::channel();
        Fed {
            tape: Arc::clone(&stage.tape),
            hand,
            sent,
        }
    }

    /// What `start` does where the thread of the signals cannot be started.
    #[test]
    fn a_watch_that_never_ran_lets_the_signals_go_behind_the_giving_back() {
        let stage = Stage::begun(write_held);
        stage.show("one", false);
        stage.tape.until("the held write", 1, wrote);
        let watch = SignalWatch::new(&stage.renderer.core, Box::new(fed(&stage)));
        // In a thread of its own, because the drop waits for a terminal that is held.
        thread::spawn(move || drop(watch));
        let (waits, let_go) = (timer(DESTROY_LIMIT), event("source dropped"));
        stage.tape.until("the wait or the source", 1, |seen| {
            waits(seen) || let_go(seen)
        });
        assert_eq!(stage.tape.count(&let_go), 0, "too early");
        stage.tape.add(Seen::Opened);
        stage.tape.until("the source", 1, &let_go);
        let story = stage.tape.story();
        let at = |name| story.iter().position(|seen| *seen == name);
        assert!(at("given back").is_some(), "the giving back");
        assert!(at("given back") < at("source dropped"), "the order");
        stage.end();
    }

    #[test]
    fn a_signal_gives_the_terminal_back_and_ends_the_interface_once() {
        let stage = Stage::begun(write_well);
        let send = watched(&stage);
        stage.show("one", false);
        stage.tape.until("the frame", 1, event("Frame"));
        assert_eq!(stage.tape.count(gave_back), 0, "before the signal");
        send();
        stage.tape.until("the end", 1, event("Destroy"));
        stage.end();
        assert_eq!(stage.tape.count(gave_back), 1, "given back once");
        assert_eq!(stage.tape.count(event("Destroy")), 1, "told once");
    }

    #[test]
    fn the_signals_are_let_go_behind_the_giving_back() {
        let stage = Stage::begun(write_held);
        let send = watched(&stage);
        stage.show("one", false);
        stage.tape.until("the held write", 1, wrote);
        send();
        // The thread of the signals waits now for a terminal that is held.
        stage
            .tape
            .until("the limit of the wait", 1, timer(DESTROY_LIMIT));
        assert_eq!(stage.tape.count(event("source dropped")), 0, "too early");
        stage.tape.add(Seen::Opened);
        stage.tape.until("the source", 1, event("source dropped"));
        let story = stage.tape.story();
        let at = |name| story.iter().position(|seen| *seen == name);
        assert!(at("given back") < at("source dropped"), "the order");
        stage.end();
    }

    #[test]
    fn destroy_ends_the_thread_of_the_signals() {
        let stage = Stage::begun(write_well);
        let _send = watched(&stage);
        stage.end();
        stage.tape.until("the waker", 1, event("woken"));
        stage.tape.until("the source", 1, event("source dropped"));
        assert_eq!(stage.tape.count(event("Destroy")), 0, "nothing is told");
    }

    #[test]
    fn a_continue_writes_the_same_screen_again_in_full() {
        let stage = Stage::begun(write_well);
        stage.show("one", false);
        stage.tape.until("the frame", 1, event("Frame"));
        stage.tape.add(Seen::Event("resumed"));
        stage.renderer.size_changed();
        stage.tape.until("the second write", 2, wrote);
        stage.end();
        let one = bytes(None, &grid("one", SIZE, ""));
        let expected = [one.clone(), one];
        assert!(stage.tape.writes() == expected, "the same screen in full");
        assert_eq!(stage.tape.count(event("Frame")), 1, "no frame is told");
        assert_eq!(stage.tape.count(event("NextFrame")), 0, "none is asked for");
    }

    #[test]
    fn a_new_screen_behind_a_continue_is_written_in_full() {
        let stage = Stage::begun(write_well);
        stage.show("one", false);
        stage.tape.until("the frame", 1, event("Frame"));
        stage.advance(100);
        stage.tape.add(Seen::Event("resumed"));
        stage.show("two", false);
        stage.tape.until("the second frame", 2, event("Frame"));
        stage.end();
        let expected = ["one", "two"].map(|text| bytes(None, &grid(text, SIZE, "")));
        assert!(stage.tape.writes() == expected, "both screens in full");
    }

    #[test]
    fn the_same_number_of_continues_writes_nothing() {
        let stage = Stage::new(write_well);
        // One from before the interface.
        stage.tape.add(Seen::Event("resumed"));
        stage.begin();
        stage.show("one", false);
        stage.tape.until("the frame", 1, event("Frame"));
        let asked = stage.tape.count(|seen| *seen == Seen::Size);
        stage.renderer.size_changed();
        stage
            .tape
            .until("the size", asked + 1, |seen| *seen == Seen::Size);
        stage.end();
        assert_eq!(stage.tape.count(wrote), 1, "one write");
    }

    /// A write that ends at once.
    fn write_well(_: &Tape) -> io::Result<()> {
        Ok(())
    }

    /// A write that the terminal does not take before the test opens it.
    fn write_held(tape: &Tape) -> io::Result<()> {
        tape.until("the held write is let go", 1, |seen| *seen == Seen::Opened);
        Ok(())
    }

    struct Stage {
        tape: Arc<Tape>,
        clock: Arc<TestClock>,
        size: Arc<Mutex<(u16, u16)>>,
        renderer: Arc<TuiTerminalRenderer>,
    }

    impl Drop for Stage {
        /// A test that failed leaves its renderer: its end could wait for a clock nobody moves.
        fn drop(&mut self) {
            if thread::panicking() {
                std::mem::forget(Arc::clone(&self.renderer));
            }
        }
    }

    impl Stage {
        fn new(act: impl FnMut(&Tape) -> io::Result<()> + Send + 'static) -> Stage {
            Stage::with(SIZE, act, |_, _, _| None)
        }

        /// A terminal of this size, and `work` in the place of the library of the colours.
        fn with(
            size: (u16, u16),
            act: impl FnMut(&Tape) -> io::Result<()> + Send + 'static,
            work: impl Fn(&Tape, &TuiDiffJob, &CancelToken) -> Option<Colours> + Send + Sync + 'static,
        ) -> Stage {
            let tape = Arc::new(Tape::default());
            let clock = Arc::new(TestClock {
                inner: FakeClock::new(0),
                tape: Arc::clone(&tape),
            });
            let size = Arc::new(Mutex::new(size));
            let double = Double {
                size: Arc::clone(&size),
                tape: Arc::clone(&tape),
                act,
            };
            let handed: Arc<dyn Clock> = clock.clone();
            let seen = Arc::clone(&tape);
            let renderer = TuiTerminalRenderer::with_work(
                Box::new(double),
                handed,
                DiffOptions::default(),
                Box::new(move |job, cancel| work(&seen, job, cancel)),
            );
            Stage {
                tape,
                clock,
                size,
                renderer: Arc::new(renderer),
            }
        }

        fn begun(act: impl FnMut(&Tape) -> io::Result<()> + Send + 'static) -> Stage {
            let stage = Stage::new(act);
            stage.begin();
            stage
        }

        fn begin(&self) {
            let tape = Arc::clone(&self.tape);
            self.renderer.begin(Arc::new(move |event| {
                tape.add(Seen::Event(match event {
                    TuiRendererEvent::Frame => "Frame",
                    TuiRendererEvent::Resize => "Resize",
                    TuiRendererEvent::NextFrame => "NextFrame",
                    TuiRendererEvent::Destroy => "Destroy",
                    _ => "another event",
                }));
            }));
        }

        fn show(&self, text: &str, animated: bool) {
            self.renderer.show(TuiScreenNode {
                node: node(text),
                diff_jobs: Vec::new(),
                animated,
            });
        }

        fn advance(&self, ms: u64) {
            self.clock.inner.advance(Duration::from_millis(ms));
        }

        /// Calls `destroy` in a thread of its own, which tells when it is back.
        fn destroy_elsewhere(&self) {
            let (renderer, tape) = (Arc::clone(&self.renderer), Arc::clone(&self.tape));
            thread::spawn(move || {
                renderer.destroy();
                tape.add(Seen::Returned(thread::current().id()));
            });
        }

        /// The end, waited for: behind it the tape is complete.
        fn end(&self) {
            let before = self.tape.count(returned);
            self.destroy_elsewhere();
            self.tape.until("destroy is back", before + 1, returned);
        }
    }

    fn node(text: &str) -> Node {
        Node::text(vec![Span::plain(text)])
    }

    fn grid(text: &str, size: (u16, u16), background: &str) -> Grid {
        paint_screen(node(text), size, background).grid
    }

    /// The one write that turns `before` into `next`; without `before` the whole screen.
    fn bytes(before: Option<&Grid>, next: &Grid) -> Vec<u8> {
        let mut out = SYNC_BEGIN.to_vec();
        match before {
            Some(before) => diff(before, next, &mut out),
            None => full(next, &mut out),
        }
        out.extend_from_slice(SYNC_END);
        out
    }

    #[test]
    fn the_bytes_go_out_and_then_the_frame() {
        let stage = Stage::begun(write_well);
        stage.show("one", false);
        stage.tape.until("the frame", 1, event("Frame"));
        stage.end();
        let story = ["write", "Frame", "given back", "returned"];
        assert_eq!(stage.tape.story(), story);
        let expected = [bytes(None, &grid("one", SIZE, ""))];
        assert!(stage.tape.writes() == expected, "the bytes of the screen");
    }

    #[test]
    fn a_screen_of_the_interface_is_made_and_painted() {
        let stage = Stage::begun(write_well);
        assert_eq!(stage.renderer.terminal_width(), 20.0);
        let screen = TuiScreen::Startup(tui_startup_screen(&tui_options()));
        stage.renderer.render(screen);
        stage.tape.until("the frame", 1, event("Frame"));
        let view = tui_startup_screen(&tui_options());
        let painted = paint_screen(tui_startup_screen_node(&view), SIZE, "").grid;
        let expected = [bytes(None, &painted)];
        assert!(stage.tape.writes() == expected, "the startup screen");
        stage.end();
    }

    #[test]
    fn an_editor_that_came_before_the_start_is_told_once_behind_it() {
        let stage = Stage::with((100, 40), write_well, |_, _, _| None);
        let app = crate::renderer_screen::tests::app();
        let draw = || app.view(|props| stage.renderer.render(TuiScreen::App(props)));
        draw();
        let (sender, events) = mpsc::channel();
        stage
            .renderer
            .begin(Arc::new(move |event| drop(sender.send(event))));
        draw();
        draw();
        stage.end();
        let told = |event: &TuiRendererEvent| matches!(event, TuiRendererEvent::App(_));
        assert_eq!(events.try_iter().filter(told).count(), 1, "told once");
    }

    #[test]
    fn the_start_itself_tells_of_an_editor_that_came_before_it() {
        let stage = Stage::with((100, 40), write_well, |_, _, _| None);
        let app = crate::renderer_screen::tests::app();
        let draw = || app.view(|props| stage.renderer.render(TuiScreen::App(props)));
        draw();
        let (sender, events) = mpsc::channel();
        stage
            .renderer
            .begin(Arc::new(move |event| drop(sender.send(event))));
        let told = |event: &TuiRendererEvent| matches!(event, TuiRendererEvent::App(_));
        assert_eq!(events.try_iter().filter(told).count(), 1, "at the start");
        draw();
        stage.end();
        assert_eq!(events.try_iter().filter(told).count(), 0, "nothing more");
    }

    /// Something is sent once; then the input waits for its waker.
    struct Pasted {
        bytes: Option<Vec<u8>>,
        wake: mpsc::Sender<()>,
        woken: mpsc::Receiver<()>,
    }

    impl TuiInput for Pasted {
        fn read(&mut self, _: Option<Duration>, bytes: &mut Vec<u8>) -> io::Result<TuiRead> {
            if let Some(sent) = self.bytes.take() {
                *bytes = sent;
                return Ok(TuiRead::Bytes);
            }
            let _ = self.woken.recv_timeout(WATCHDOG);
            Ok(TuiRead::Woken)
        }
        fn waker(&self) -> Box<dyn FnOnce() + Send> {
            let wake = self.wake.clone();
            Box::new(move || {
                let _ = wake.send(());
            })
        }
    }

    /// Seen to fail where the reading thread drops a report, where the parts keep the map of an
    /// older screen, and where a wheel that moves nothing asks for a screen.
    #[test]
    fn the_wheel_leaves_the_reading_thread_and_scrolls_the_transcript() {
        /// The compiler says here that what crosses to the interface's thread may cross.
        fn crosses<T: Send>() {}
        crosses::<zc_term::event::MouseEvent>();
        crosses::<Arc<Mutex<TuiScreenParts>>>();

        let stage = Stage::with((100, 40), write_well, |_, _, _| None);
        let (sender, events) = mpsc::channel();
        stage
            .renderer
            .begin(Arc::new(move |event| drop(sender.send(event))));
        let lines: Vec<String> = (0..30).map(|line| format!("line {line}")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let draw = || {
            let make = |parts: &mut TuiScreenParts, rows, now_ms| {
                node_of_patches(parts, &lines, rows, now_ms)
            };
            stage.renderer.draw(make);
        };
        draw();
        const UP: &str = "\x1b[<64;5;5M";
        const DOWN: &str = "\x1b[<65;5;5M";
        const PRESS: &str = "\x1b[<0;5;5M";
        let (wake, woken) = mpsc::channel();
        let sent = [UP, UP, PRESS, DOWN, DOWN, DOWN, UP].concat();
        stage.renderer.read_with(Box::new(Pasted {
            bytes: Some(sent.into_bytes()),
            wake,
            woken,
        }));
        let mut calls = Vec::new();
        while calls.len() < 7 {
            match events.recv_timeout(WATCHDOG) {
                Ok(TuiRendererEvent::App(call)) => calls.push(call),
                Ok(_) => {}
                Err(_) => panic!("not within 5 s: call {} of the mouse", calls.len()),
            }
        }
        let mut app = crate::renderer_screen::tests::app();
        let mut calls = calls.into_iter();
        // How often a new screen is asked for by the next calls.
        let mut asked = |count: usize| {
            for call in calls.by_ref().take(count) {
                call(&mut app);
            }
            let asks = |event: &TuiRendererEvent| match event {
                TuiRendererEvent::App(_) => panic!("more than one call for a report"),
                event => matches!(event, TuiRendererEvent::NextFrame),
            };
            events.try_iter().filter(asks).count()
        };
        assert_eq!(asked(2), 1, "two wheels up before one screen");
        draw();
        assert_eq!(asked(1), 0, "a press");
        assert_eq!(asked(2), 1, "two wheels down to the end");
        draw();
        assert_eq!(asked(1), 0, "a wheel down at the end");
        let startup = tui_startup_screen(&tui_options());
        stage.renderer.render(TuiScreen::Startup(startup));
        assert_eq!(asked(1), 0, "a wheel up where no transcript shows any more");
        stage.end();
    }

    #[test]
    fn a_paste_leaves_the_reading_thread_and_reaches_the_editor() {
        use crate::app_keyboard::TuiKeyboardKey;
        use crate::app_selection_keyboard::TuiKeyEvent;
        use crate::renderer_screen::tests::app;

        let stage = Stage::with((100, 40), write_well, |_, _, _| None);
        let (sender, events) = mpsc::channel();
        stage
            .renderer
            .begin(Arc::new(move |event| drop(sender.send(event))));
        let next_call = || loop {
            match events.recv_timeout(WATCHDOG) {
                Ok(TuiRendererEvent::App(call)) => break call,
                Ok(_) => {}
                Err(_) => panic!("not within 5 s: a call of the application"),
            }
        };
        let mut app = app();
        app.view(|props| stage.renderer.render(TuiScreen::App(props)));
        next_call()(&mut app);
        let (wake, woken) = mpsc::channel();
        stage.renderer.read_with(Box::new(Pasted {
            bytes: Some(b"\x1b[200~one\r\ntwo\x1b[201~".to_vec()),
            wake,
            woken,
        }));
        let paste = next_call();
        let draft = |app: &crate::app::TuiApp| app.view(|props| props.draft.to_string());
        assert!(draft(&app).is_empty(), "nothing before its turn");
        paste(&mut app);
        assert!(draft(&app) == "one\ntwo", "the draft");
        let editor = lock(&stage.renderer.parts).editor().handle();
        assert!(editor.plain_text().is_ok_and(|text| text == "one\ntwo"));
        let left = TuiKeyboardKey {
            key: TuiKeyEvent::named("left"),
            ..TuiKeyboardKey::default()
        };
        stage.renderer.edit(&left, &app);
        stage.renderer.edit(&left, &app);
        assert!(editor.cursor_offset() == Ok(5), "two keys to the left");
        stage.end();
        let asked = |event: &TuiRendererEvent| matches!(event, TuiRendererEvent::NextFrame);
        assert_eq!(events.try_iter().filter(asked).count(), 1, "one question");
    }

    #[test]
    fn the_second_screen_is_a_difference_and_a_new_size_a_whole_paint() {
        let stage = Stage::begun(write_well);
        stage.show("one", false);
        stage.tape.until("the first frame", 1, event("Frame"));
        stage.advance(34);
        stage.show("two", false);
        stage.tape.until("the second frame", 2, event("Frame"));
        *lock(&stage.size) = (30, 5);
        stage.advance(34);
        stage.show("three", false);
        stage.tape.until("the new size", 1, event("Resize"));
        assert_eq!(stage.renderer.terminal_width(), 30.0);
        stage.advance(34);
        stage.show("two", false);
        stage.tape.until("the third frame", 3, event("Frame"));
        *lock(&stage.size) = (31, 6);
        stage.renderer.size_changed();
        stage.tape.until("the next size", 2, event("Resize"));
        assert_eq!(stage.renderer.terminal_width(), 31.0);
        stage.end();
        let (one, two) = (grid("one", SIZE, ""), grid("two", SIZE, ""));
        let expected = [
            bytes(None, &one),
            bytes(Some(&one), &two),
            bytes(None, &grid("two", (30, 5), "")),
        ];
        assert!(stage.tape.writes() == expected, "whole, difference, whole");
        let story = [
            "write",
            "Frame",
            "write",
            "Frame",
            "Resize",
            "write",
            "Frame",
            "Resize",
            "given back",
            "returned",
        ];
        assert_eq!(stage.tape.story(), story);
    }

    #[test]
    fn two_threads_at_destroy_return_behind_the_giving_back() {
        let stage = Stage::begun(write_held);
        stage.show("one", false);
        stage.tape.until("the held write", 1, wrote);
        stage.destroy_elsewhere();
        stage.destroy_elsewhere();
        stage.tape.until("both wait", 2, timer(LIMIT));
        stage.tape.add(Seen::Opened);
        stage.tape.until("both are back", 2, returned);
        stage.show("two", false);
        let story = ["write", "opened", "given back", "returned", "returned"];
        assert_eq!(stage.tape.story(), story);
        assert_eq!(stage.tape.count(gave_back), 1);
    }

    /// What lies between two frames of an animation, as the original's spinner has it.
    const MOVES: Duration = Duration::from_millis(80);

    #[test]
    fn an_animated_screen_asks_for_its_next_frame_once() {
        let stage = Stage::begun(write_well);
        stage.show("one", true);
        stage.tape.until("the first wait", 1, timer(MOVES));
        assert_eq!(stage.tape.count(event("NextFrame")), 0);
        stage.advance(80);
        stage.tape.until("the first", 1, event("NextFrame"));
        stage.show("two", true);
        stage.tape.until("the second wait", 2, timer(MOVES));
        stage.advance(80);
        stage.tape.until("the second", 2, event("NextFrame"));
        stage.end();
        let story = [
            "write",
            "Frame",
            "NextFrame",
            "write",
            "Frame",
            "NextFrame",
            "given back",
            "returned",
        ];
        assert_eq!(stage.tape.story(), story);
    }

    #[test]
    fn a_newer_screen_takes_the_place_of_the_next_frame() {
        let stage = Stage::begun(write_well);
        stage.show("one", true);
        stage.tape.until("the wait", 1, timer(MOVES));
        stage.show("two", false);
        let limiter = Duration::from_nanos(33_333_334);
        stage.tape.until("the limiter", 1, timer(limiter));
        stage.advance(80);
        stage.tape.until("the second frame", 2, event("Frame"));
        stage.end();
        let story = ["write", "Frame", "write", "Frame", "given back", "returned"];
        assert_eq!(stage.tape.story(), story);
    }

    #[test]
    fn nothing_wakes_the_thread_where_nothing_moves() {
        let stage = Stage::begun(write_well);
        stage.show("one", false);
        stage.tape.until("the frame", 1, event("Frame"));
        for (count, size) in [(1, (30, 5)), (2, (31, 6))] {
            *lock(&stage.size) = size;
            stage.renderer.size_changed();
            stage.tape.until("the new size", count, event("Resize"));
        }
        stage.end();
        let timers = |seen: &Seen| matches!(seen, Seen::Timer(delay) if *delay != LIMIT);
        assert_eq!(stage.tape.count(timers), 0);
        assert_eq!(stage.tape.count(event("NextFrame")), 0);
    }

    #[test]
    fn three_screens_in_one_interval_are_one_paint_of_the_last() {
        let stage = Stage::begun(write_well);
        stage.show("first", false);
        stage.tape.until("the first frame", 1, event("Frame"));
        let waits = |seen: &Seen| matches!(seen, Seen::Timer(_));
        for (count, text) in [(1, "two"), (2, "three"), (3, "four")] {
            stage.show(text, false);
            stage.tape.until("the limiter", count, waits);
        }
        stage.advance(34);
        stage.tape.until("the second frame", 2, event("Frame"));
        stage.end();
        let (first, last) = (grid("first", SIZE, ""), grid("four", SIZE, ""));
        let expected = [bytes(None, &first), bytes(Some(&first), &last)];
        assert!(stage.tape.writes() == expected, "the first and the last");
    }

    #[test]
    fn destroy_out_of_the_paint_thread_does_not_wait_for_itself() {
        let own: Arc<OnceLock<Weak<TuiTerminalRenderer>>> = Arc::default();
        let inside = Arc::clone(&own);
        let stage = Stage::new(move |tape| {
            if let Some(renderer) = inside.get().and_then(Weak::upgrade) {
                renderer.destroy();
                tape.add(Seen::Returned(thread::current().id()));
            }
            Ok(())
        });
        assert!(own.set(Arc::downgrade(&stage.renderer)).is_ok());
        stage.begin();
        stage.show("one", false);
        stage.tape.until("the giving back", 1, gave_back);
        stage.end();
        let story = ["write", "returned", "given back", "returned"];
        assert_eq!(stage.tape.story(), story);
    }

    /// A paint thread that ends by itself gives the terminal back and says so, once.
    fn ends_by_itself(act: impl FnMut(&Tape) -> io::Result<()> + Send + 'static) {
        let stage = Stage::begun(act);
        stage.show("one", false);
        stage.tape.until("the end", 1, event("Destroy"));
        stage.show("two", true);
        stage.end();
        stage.end();
        let story = ["write", "given back", "Destroy", "returned", "returned"];
        assert_eq!(stage.tape.story(), story);
    }

    #[test]
    fn a_failed_write_gives_the_terminal_back() {
        ends_by_itself(|_| Err(io::Error::other("the double refuses")));
    }

    #[test]
    fn a_panic_gives_the_terminal_back() {
        ends_by_itself(|_| panic!("the double panics, as its test asks"));
    }

    #[test]
    fn destroy_goes_behind_its_limit_without_the_terminal() {
        let stage = Stage::begun(write_held);
        stage.show("one", false);
        stage.tape.until("the held write", 1, wrote);
        stage.destroy_elsewhere();
        stage.tape.until("the limit of 2 s", 1, timer(LIMIT));
        stage.advance(2000);
        stage.tape.until("destroy is back", 1, returned);
        assert_eq!(stage.tape.count(gave_back), 0);
        stage.tape.add(Seen::Opened);
        stage.tape.until("the late giving back", 1, gave_back);
        let story = ["write", "returned", "opened", "given back"];
        assert_eq!(stage.tape.story(), story);
    }

    #[test]
    fn destroy_before_the_start_gives_back_in_its_own_thread() {
        let stage = Stage::new(write_well);
        stage.end();
        stage.begin();
        stage.show("one", false);
        stage.end();
        assert_eq!(stage.tape.story(), ["given back", "returned", "returned"]);
        let seen = lock(&stage.tape.seen);
        let by = seen.iter().find_map(|seen| match seen {
            Seen::GaveBack(by) => Some(*by),
            _ => None,
        });
        let first = seen.iter().find_map(|seen| match seen {
            Seen::Returned(by) => Some(*by),
            _ => None,
        });
        assert!(by.is_some() && by == first, "another thread gave it back");
    }

    #[test]
    fn a_changed_background_asks_for_a_screen_once() {
        let stage = Stage::begun(write_well);
        stage.renderer.set_background_color("#101010");
        stage.show("one", false);
        stage.tape.until("the first frame", 1, event("Frame"));
        stage.renderer.set_background_color("#101010");
        *lock(&stage.size) = (30, 5);
        stage.renderer.size_changed();
        stage.tape.until("the new size", 1, event("Resize"));
        stage.renderer.set_background_color("#202020");
        stage.tape.until("the question", 1, event("NextFrame"));
        stage.advance(34);
        stage.show("one", false);
        stage.tape.until("the second frame", 2, event("Frame"));
        stage.end();
        let story = [
            "write",
            "Frame",
            "Resize",
            "NextFrame",
            "write",
            "Frame",
            "given back",
            "returned",
        ];
        assert_eq!(stage.tape.story(), story);
        let expected = [
            bytes(None, &grid("one", SIZE, "#101010")),
            bytes(None, &grid("one", (30, 5), "#202020")),
        ];
        assert!(stage.tape.writes() == expected, "each in its colour");
    }

    type Meanwhile = Box<dyn FnOnce(&FakeClock) + Send>;

    /// A clock whose answer is old when it arrives: `meanwhile` runs once behind the reading.
    struct OvertakenClock {
        inner: FakeClock,
        meanwhile: Mutex<Option<Meanwhile>>,
    }

    impl Clock for OvertakenClock {
        fn now_ms(&self) -> u64 {
            let now = self.inner.now_ms();
            let meanwhile = lock(&self.meanwhile).take();
            if let Some(meanwhile) = meanwhile {
                meanwhile(&self.inner);
            }
            now
        }

        fn wall_ms(&self) -> i64 {
            self.inner.wall_ms()
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
            self.inner.sleep(duration, cancel)
        }

        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
            self.inner.schedule(after, task)
        }
    }

    /// No paint thread runs here: the test itself asks for the steps.
    #[test]
    fn a_screen_that_comes_while_the_clock_is_asked_has_the_time_asked_again() {
        let clock = Arc::new(OvertakenClock {
            inner: FakeClock::new(0),
            meanwhile: Mutex::default(),
        });
        let double = Double {
            size: Arc::new(Mutex::new(SIZE)),
            tape: Arc::default(),
            act: write_well,
        };
        let handed: Arc<dyn Clock> = clock.clone();
        let renderer = Arc::new(TuiTerminalRenderer::with_work(
            Box::new(double),
            handed,
            DiffOptions::default(),
            Box::new(|_, _| None),
        ));
        let screen = |text: &str| TuiScreenNode {
            node: node(text),
            diff_jobs: Vec::new(),
            animated: false,
        };
        renderer.show(screen("one"));
        let (now, step) = renderer.core.next_step(None);
        let painted = matches!(step, Step::Paint(_));
        assert!(painted && now == Duration::ZERO, "the first screen");

        let late = Arc::clone(&renderer);
        *lock(&clock.meanwhile) = Some(Box::new(move |inner| {
            inner.advance(Duration::from_millis(34));
            late.show(screen("two"));
        }));
        let (now, step) = renderer.core.next_step(None);
        let painted = matches!(step, Step::Paint(_));
        let younger = Duration::from_millis(34);
        assert!(painted && now == younger, "the step has the old time");
    }

    /// The compiler says here that what crosses to the thread of the colours may cross.
    const _: fn() = || {
        fn crosses<T: Send>() {}
        crosses::<TuiDiffJob>();
        crosses::<Colours>();
        crosses::<State>();
    };

    /// A terminal on which a patch has its rows.
    const WIDE: (u16, u16) = (100, 40);

    /// One colour for the first rows of a patch.
    fn colours() -> Colours {
        let segment = ShikiHighlightSegment {
            color: Some("#112233".to_string()),
            font_style: None,
            text: "one".to_string(),
        };
        Arc::new(vec![vec![segment]; 3])
    }

    /// The jobs of a transcript that shows a patch for each of these lines, after `parts` has
    /// shown what it has shown.
    fn jobs(parts: &mut TuiScreenParts, lines: &[&str]) -> Vec<TuiDiffJob> {
        node_of_patches(parts, lines, WIDE.1, 0.0).diff_jobs
    }

    impl Stage {
        fn draw_patches(&self, lines: &[&str]) {
            self.renderer
                .draw(|parts, rows, now_ms| node_of_patches(parts, lines, rows, now_ms));
        }

        fn state(&self) -> MutexGuard<'_, State> {
            lock(&self.renderer.core.state)
        }
    }

    #[test]
    fn colours_that_arrive_stand_on_the_next_screen() {
        let stage = Stage::with(WIDE, write_well, |_, _, _| Some(colours()));
        stage.begin();
        stage.draw_patches(&["one"]);
        stage.tape.until("the question", 1, event("NextFrame"));
        stage.advance(34);
        stage.draw_patches(&["one"]);
        stage.tape.until("the second frame", 2, event("Frame"));
        stage.end();

        let mut parts = TuiScreenParts::default();
        let plain = node_of_patches(&mut parts, &["one"], WIDE.1, 0.0);
        for job in &plain.diff_jobs {
            parts.settle_diff(job, Some(colours()));
        }
        let plain = paint_screen(plain.node, WIDE, "").grid;
        let coloured = node_of_patches(&mut parts, &["one"], WIDE.1, 0.0).node;
        let coloured = paint_screen(coloured, WIDE, "").grid;
        assert!(bytes(None, &plain) != bytes(None, &coloured), "one look");
        let expected = [bytes(None, &plain), bytes(Some(&plain), &coloured)];
        assert!(stage.tape.writes() == expected, "plain, then coloured");
        assert_eq!(stage.tape.count(event("NextFrame")), 1);
    }

    /// No paint thread runs here: the test itself asks for the steps.
    #[test]
    fn answers_between_two_screens_are_one_question() {
        let stage = Stage::new(write_well);
        stage.show("one", false);
        let step = || stage.renderer.core.next_step(None).1;
        assert!(matches!(step(), Step::Paint(_)), "the screen");
        let mut asked = jobs(&mut TuiScreenParts::default(), &["one", "two"]).into_iter();
        let mut answer = || {
            let job = asked.next().expect("a job for each patch");
            stage.state().answer(job, colours());
        };
        answer();
        assert!(matches!(step(), Step::AskForScreen), "the first answer");
        answer();
        assert!(matches!(step(), Step::Wait(None)), "the second answer");
    }

    #[test]
    fn a_job_that_panics_leaves_its_thread_alive() {
        let stage = Stage::with(WIDE, write_well, |tape, _, _| {
            tape.add(Seen::Event("job"));
            assert!(tape.count(event("job")) > 1, "the first job panics");
            Some(colours())
        });
        stage.begin();
        stage.draw_patches(&["one", "two"]);
        stage.tape.until("the question", 1, event("NextFrame"));
        stage.end();
        assert_eq!(stage.tape.count(event("job")), 2);
    }

    #[test]
    fn destroy_ends_the_wait_of_a_job_and_does_not_wait_for_it() {
        let stage = Stage::with(WIDE, write_well, |tape, _, cancel| {
            let (tell, told) = mpsc::channel();
            let _guard = cancel.on_cancel(move |_| {
                let _ = tell.send(());
            });
            tape.add(Seen::Event("job"));
            told.recv_timeout(WATCHDOG).ok()?;
            tape.until("destroy is back before the job", 1, returned);
            tape.add(Seen::Event("cancelled"));
            Some(colours())
        });
        stage.begin();
        stage.draw_patches(&["one"]);
        stage.tape.until("the job", 1, event("job"));
        stage.end();
        stage
            .tape
            .until("the end of the job", 1, event("cancelled"));
        assert_eq!(stage.tape.count(event("NextFrame")), 0);
    }

    #[test]
    fn a_job_without_colours_leaves_no_answer() {
        let stage = Stage::with(WIDE, write_well, |tape, _, _| {
            tape.add(Seen::Event("job"));
            None
        });
        stage.draw_patches(&["one", "two"]);
        // The second job begins behind all that the first one leaves.
        stage.tape.until("the second job", 2, event("job"));
        assert!(stage.state().answers.is_empty(), "an empty answer");
    }

    #[test]
    fn the_first_patch_starts_the_thread_of_the_colours() {
        let stage = Stage::with(WIDE, write_well, |tape, _, _| {
            tape.add(Seen::Event("job"));
            None
        });
        stage.show("one", false);
        let not_started = matches!(stage.state().colour_thread, ColourThread::NotStarted);
        assert!(not_started, "a screen without a patch");
        stage.draw_patches(&["one"]);
        stage.tape.until("the job", 1, event("job"));
    }

    #[test]
    fn a_patch_waits_once_and_has_one_answer() {
        let stage = Stage::with(WIDE, write_well, |tape, _, _| {
            tape.add(Seen::Event("job"));
            tape.until("the held job is let go", 1, |seen| *seen == Seen::Opened);
            None
        });
        stage.draw_patches(&["one"]);
        stage.tape.until("the held job", 1, event("job"));
        stage.draw_patches(&["two"]);
        stage.draw_patches(&["three"]);
        let mut parts = TuiScreenParts::default();
        let mut asked = Vec::new();
        for line in ["one", "two", "three"] {
            asked.extend(jobs(&mut parts, &[line]));
        }
        let newest = asked.last().expect("a job for each text");
        {
            let state = stage.state();
            let waiting: Vec<_> = state.jobs.iter().map(|job| &job.job).collect();
            assert!(waiting == [&newest.job], "the newest one alone waits");
        }
        stage.tape.add(Seen::Opened);
        for job in asked {
            stage.state().answer(job, colours());
        }
        assert_eq!(stage.state().answers.len(), 1);
    }

    /// The reading thread, over an input that is none.
    mod reading {
        use std::sync::mpsc::{Receiver, Sender, channel};

        use super::*;
        use crate::renderer_input::{TuiInput, TuiRead};

        /// Its read waits until it is woken, or until the test lets it go; then it does `act`.
        struct Latched<A> {
            tape: Arc<Tape>,
            /// `true` lets a read go, `false` wakes it.
            go: Sender<bool>,
            gate: Receiver<bool>,
            act: A,
        }

        impl<A: FnMut(&mut Vec<u8>) -> io::Result<TuiRead> + Send> TuiInput for Latched<A> {
            fn read(&mut self, _: Option<Duration>, bytes: &mut Vec<u8>) -> io::Result<TuiRead> {
                self.tape.add(Seen::Event("waits"));
                match self.gate.recv_timeout(WATCHDOG) {
                    Ok(true) => (self.act)(bytes),
                    Ok(false) => Ok(TuiRead::Woken),
                    Err(_) => {
                        self.tape.add(Seen::Event("never woken"));
                        Ok(TuiRead::Woken)
                    }
                }
            }

            fn waker(&self) -> Box<dyn FnOnce() + Send> {
                let go = self.go.clone();
                Box::new(move || {
                    let _ = go.send(false);
                })
            }
        }

        /// The input goes with its thread, or with a call that starts none.
        impl<A> Drop for Latched<A> {
            fn drop(&mut self) {
                self.tape.add(Seen::Event("input gone"));
            }
        }

        fn read(
            stage: &Stage,
            act: impl FnMut(&mut Vec<u8>) -> io::Result<TuiRead> + Send + 'static,
        ) -> Sender<bool> {
            let (go, gate) = channel();
            stage.renderer.read_with(Box::new(Latched {
                tape: Arc::clone(&stage.tape),
                go: go.clone(),
                gate,
                act,
            }));
            go
        }

        fn a_letter(bytes: &mut Vec<u8>) -> io::Result<TuiRead> {
            *bytes = b"a".to_vec();
            Ok(TuiRead::Bytes)
        }

        /// The end of the reading thread and of the renderer: how often the terminal was given
        /// back, `Destroy` was sent, and a read was never woken.
        fn ended(stage: &Stage) -> [usize; 3] {
            let tape = &stage.tape;
            tape.until("the input goes with its thread", 1, event("input gone"));
            stage.end();
            [
                tape.count(gave_back),
                tape.count(event("Destroy")),
                tape.count(event("never woken")),
            ]
        }

        #[test]
        fn destroy_ends_a_read_that_waits() {
            let stage = Stage::begun(write_well);
            let go = read(&stage, a_letter);
            go.send(true).expect("the read waits");
            stage.tape.until("the key", 1, event("another event"));
            stage.tape.until("the next read", 2, event("waits"));
            stage.end();
            assert_eq!(ended(&stage), [1, 0, 0]);
        }

        #[test]
        fn a_read_that_fails_gives_the_terminal_back_and_sends_destroy() {
            let stage = Stage::begun(write_well);
            let go = read(&stage, |_| Err(io::ErrorKind::UnexpectedEof.into()));
            go.send(true).expect("the read waits");
            stage.tape.until("the end is told", 1, event("Destroy"));
            assert_eq!(ended(&stage), [1, 1, 0]);
        }

        #[test]
        fn a_panic_in_a_read_gives_the_terminal_back_and_sends_destroy() {
            let stage = Stage::begun(write_well);
            let go = read(&stage, |_| panic!("planted by the test"));
            go.send(true).expect("the read waits");
            stage.tape.until("the end is told", 1, event("Destroy"));
            assert_eq!(ended(&stage), [1, 1, 0]);
        }

        #[test]
        fn a_terminal_that_fails_ends_the_read_that_waits() {
            let stage = Stage::begun(|_| Err(io::Error::other("planted by the test")));
            let _go = read(&stage, a_letter);
            stage.tape.until("the read", 1, event("waits"));
            stage.show("x", false);
            stage.tape.until("the end is told", 1, event("Destroy"));
            assert_eq!(ended(&stage), [1, 1, 0]);
        }

        #[test]
        fn one_thread_reads_and_none_before_the_start_or_behind_the_end() {
            let stage = Stage::new(write_well);
            drop(read(&stage, a_letter));
            assert_eq!(stage.tape.count(event("input gone")), 1, "before the start");
            stage.begin();
            let _go = read(&stage, a_letter);
            stage.tape.until("the first read", 1, event("waits"));
            drop(read(&stage, a_letter));
            assert_eq!(stage.tape.count(event("input gone")), 2, "a second call");
            stage.end();
            stage.tape.until("the input goes", 3, event("input gone"));
            drop(read(&stage, a_letter));
            assert_eq!(stage.tape.count(event("input gone")), 4, "behind the end");
            assert_eq!(stage.tape.count(event("waits")), 1);
        }
    }
}
