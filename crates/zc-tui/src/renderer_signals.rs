//! The ninth piece of the renderer, a file of the port's own: the signals that end the interface.
//! The original has no such file; there its terminal library does this.
//!
//! ONE OWNER FOR EACH SIGNAL:
//! - OURS: SIGINT, SIGTERM, SIGQUIT and SIGHUP, of the names that the interface gives as its
//!   `exit_signals`, each only where its disposition is the default. One that was ignored before
//!   (`nohup` does that to SIGHUP) stays ignored.
//! - THE GUARD'S, the thread of `zc_term::raw::RawMode`: SIGTSTP and SIGCONT. It also asks for
//!   SIGINT, SIGTERM and SIGHUP, and leaves them alone where they are ours already: so ours are
//!   claimed BEFORE the raw mode.
//! - NOBODY'S: SIGABRT and SIGBUS, a recorded deviation; SIGBREAK, which has no number here.
//!
//! WHAT A SIGNAL DOES: it ends the interface in an orderly way, as a terminal that hangs up does.
//! `renderer.rs` has the thread that waits: the terminal is given back, `Destroy` is sent, and the
//! source is dropped last, also where that thread cannot be started. A `destroy` before `start`
//! drops the source too, behind the giving back. The drop of [`ProcessSignals`] sets the default
//! again, so that a second signal ends a program whose own stop hangs.
//!
//! OWED: AN EXIT CODE THAT TELLS OF THE SIGNAL. The interface answers 0 for every `Destroy`, also
//! for this one.
//!
//! This file holds no `unsafe`, takes no lock and starts no thread. A failure of the source is a
//! fixed text, and it ends the interface as a signal does.
//!
//! READ AND NOT TESTED: [`ProcessSignals`], its claim, its wait and its drop. No test sends a
//! signal or installs a handler; the tests feed a source by hand.

use std::ffi::c_int;
use std::io;
use std::sync::Arc;

use zc_rt::CancelToken;
use zc_rt::poll::{Interest, Ready, Waker, poll_fds};
use zc_rt::signal::{SignalPipe, signal_number};

/// The signals that this file may claim; no other name is ever watched.
const OURS: [&str; 4] = ["SIGINT", "SIGTERM", "SIGQUIT", "SIGHUP"];

/// Where the signals come from that end the interface. Its waits come from one thread.
pub trait TuiSignals: Send {
    /// Waits for the next signal and answers its number; `None` where the waker was called.
    fn next(&mut self) -> io::Result<Option<c_int>>;
    /// What ends the wait of this call and of every later one, from any thread.
    fn waker(&self) -> Box<dyn FnOnce() + Send>;
}

/// The signals of this process. The drop gives them back their default.
pub(crate) struct ProcessSignals {
    pipe: SignalPipe,
    waker: Arc<Waker>,
}

impl ProcessSignals {
    /// Takes those of `names` that are ours; `None` where there is nothing to watch.
    pub(crate) fn claim<S: AsRef<str>>(names: &[S]) -> io::Result<Option<ProcessSignals>> {
        let watched = exit_signals(names, zc_term::raw::is_default);
        if watched.is_empty() {
            return Ok(None);
        }
        let failed = |_| io::Error::other("the signals could not be watched");
        Ok(Some(ProcessSignals {
            waker: Arc::new(Waker::new().map_err(failed)?),
            pipe: SignalPipe::install(&watched).map_err(failed)?,
        }))
    }
}

impl TuiSignals for ProcessSignals {
    fn next(&mut self) -> io::Result<Option<c_int>> {
        loop {
            let watched = [self.waker.fd(), self.pipe.fd()];
            let ready = poll_fds(&watched.map(|fd| (fd, Interest::Read)), None)
                .map_err(|_| io::Error::other("the wait for a signal failed"))?;
            let ready_at = |index: usize| ready.iter().find(|ready| ready.index == index);
            if ready_at(0).is_some() {
                return Ok(None);
            }
            let Some(pipe) = ready_at(1) else {
                continue;
            };
            // A pipe that is broken is ready for ever and can never be read.
            if !Ready::can_read(pipe) {
                return Err(io::Error::other("the signals cannot be read"));
            }
            if let Some(signal) = self.pipe.drain().into_iter().next() {
                return Ok(Some(signal));
            }
        }
    }

    fn waker(&self) -> Box<dyn FnOnce() + Send> {
        let waker = Arc::clone(&self.waker);
        Box::new(move || waker.wake())
    }
}

/// The numbers of those of `names` that are ours and for which `is_default` holds.
fn exit_signals<S: AsRef<str>>(names: &[S], is_default: impl Fn(c_int) -> bool) -> Vec<c_int> {
    names
        .iter()
        .map(AsRef::as_ref)
        .filter(|name| OURS.contains(name))
        .filter_map(signal_number)
        .filter(|signal| is_default(*signal))
        .collect()
}

/// Waits until a signal comes, until the source fails or until `life` ends.
pub(crate) fn wait_for_a_signal(signals: &mut dyn TuiSignals, life: &CancelToken) {
    let wake = signals.waker();
    let _wakes_at_the_end = life.on_cancel(move |_| wake());
    // Each of the three answers is the end, and nobody asks which one it was.
    let _ = signals.next();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_become_numbers_and_an_ignored_one_is_left_out() {
        let names = [
            "SIGINT", "SIGTERM", "SIGQUIT", "SIGABRT", "SIGHUP", "SIGBREAK", "SIGBUS",
        ];
        let ours = [libc::SIGINT, libc::SIGTERM, libc::SIGQUIT, libc::SIGHUP];
        assert_eq!(exit_signals(&names, |_| true), ours, "all at their default");
        let behind_nohup = exit_signals(&names, |signal| signal != libc::SIGHUP);
        assert_eq!(behind_nohup, ours[..3], "SIGHUP is ignored");
        let one = exit_signals(&["SIGTERM"], |_| true);
        assert_eq!(one, [libc::SIGTERM], "one name");
    }
}
