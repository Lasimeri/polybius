//! The second piece of the renderer, a file of the port's own: how often a screen is painted. The
//! original has no such file; there the terminal library limits its frames itself.
//!
//! A screen that comes while another one waits takes its place, so a screen may never be shown, but
//! the latest always is. That is enough for the interface: what it does when a frame has been
//! painted, it does behind the first one alone.
//!
//! There is no thread and no clock here. The time is handed in, as the time since any fixed start.
//! Whoever paints asks [`TuiFrames::next`], and waits as long as the answer says or until another
//! screen is put in.
//!
//! What stands on a screen is a user's content: no type here has a debug text.
//!
//! `renderer.rs` alone calls this file, and nothing in the program calls that one until the maker
//! of the renderer is written.

use std::time::Duration;

/// The shortest time between two paints: a thirtieth of a second, rounded up, so that no second
/// holds more than 30 paints.
const INTERVAL: Duration = Duration::from_nanos(33_333_334);

/// What whoever paints does next.
pub enum TuiFrameStep<S> {
    /// Paint this screen now. It is handed out once.
    Paint(S),
    /// A screen waits. Ask again after this time.
    WaitFor(Duration),
    /// No screen waits. Ask again when one has been put in.
    Idle,
    /// Nothing is painted any more.
    Ended,
}

/// The screen that waits for its paint, and when the last one was painted.
pub struct TuiFrames<S> {
    waiting: Option<S>,
    last_paint: Option<Duration>,
    ended: bool,
}

impl<S> Default for TuiFrames<S> {
    fn default() -> Self {
        Self {
            waiting: None,
            last_paint: None,
            ended: false,
        }
    }
}

impl<S> TuiFrames<S> {
    /// Takes a screen in, in the place of one that still waits. Behind the end it is dropped.
    pub fn put(&mut self, screen: S) {
        if !self.ended {
            self.waiting = Some(screen);
        }
    }

    /// Says what is to be done at the time `now`. A screen that is handed out counts as painted at
    /// that time.
    pub fn next(&mut self, now: Duration) -> TuiFrameStep<S> {
        if self.ended {
            return TuiFrameStep::Ended;
        }
        if self.waiting.is_some()
            && let Some(wait) = self.wait_at(now)
        {
            return TuiFrameStep::WaitFor(wait);
        }
        match self.waiting.take() {
            Some(screen) => {
                self.last_paint = Some(now);
                TuiFrameStep::Paint(screen)
            }
            None => TuiFrameStep::Idle,
        }
    }

    /// Ends the painting: a screen that waits is dropped, and no other is taken in.
    pub fn end(&mut self) {
        self.ended = true;
        self.waiting = None;
    }

    /// How long a screen still has to wait at the time `now`, or none where it is due. A time that
    /// lies before the last paint is taken for that paint's time, so that the wait is one interval
    /// and does not begin again with the next question.
    fn wait_at(&mut self, now: Duration) -> Option<Duration> {
        let last = self.last_paint?;
        let Some(elapsed) = now.checked_sub(last) else {
            self.last_paint = Some(now);
            return Some(INTERVAL);
        };
        INTERVAL.checked_sub(elapsed).filter(|wait| !wait.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    /// What a step says, with a number in the place of a screen and nanoseconds for the wait.
    #[derive(Debug, PartialEq)]
    enum Told {
        Paint(u64),
        Wait(u64),
        Idle,
        Ended,
    }

    enum Act {
        Put(u64),
        /// The time in nanoseconds, and what must be said.
        Ask(u64, Told),
        End,
    }

    use Act::{Ask, End, Put};
    use Told::{Ended, Idle, Paint, Wait};

    const SECOND: u64 = 1_000_000_000;

    fn told(step: TuiFrameStep<u64>) -> Told {
        match step {
            TuiFrameStep::Paint(screen) => Paint(screen),
            TuiFrameStep::WaitFor(time) => Wait(u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)),
            TuiFrameStep::Idle => Idle,
            TuiFrameStep::Ended => Ended,
        }
    }

    /// Plays the rows on one state and fails with the first five that differ.
    fn play(rows: Vec<Act>) {
        let mut frames = TuiFrames::default();
        let mut differ = Vec::new();
        for (index, act) in rows.into_iter().enumerate() {
            match act {
                Put(screen) => frames.put(screen),
                End => frames.end(),
                Ask(at, expected) => {
                    let said = told(frames.next(Duration::from_nanos(at)));
                    if said != expected {
                        differ.push(format!("row {index}: {said:?}, not {expected:?}"));
                    }
                }
            }
        }
        let first = &differ[..differ.len().min(5)];
        assert!(
            differ.is_empty(),
            "{} differ, first {first:?}",
            differ.len()
        );
    }

    #[test]
    fn the_latest_screen_takes_the_place_of_one_that_waits() {
        play(vec![
            Ask(0, Idle),
            Put(1),
            Put(2),
            Ask(0, Paint(2)),
            Put(3),
            Put(4),
            Put(5),
            Ask(SECOND, Paint(5)),
            Ask(SECOND, Idle),
            Ask(2 * SECOND, Idle),
        ]);
    }

    #[test]
    fn the_last_screen_is_painted_after_its_wait() {
        play(vec![
            Put(1),
            Ask(0, Paint(1)),
            Put(2),
            Ask(1_000_000, Wait(32_333_334)),
            Ask(33_333_333, Wait(1)),
            Ask(33_333_334, Paint(2)),
            Ask(33_333_335, Idle),
        ]);
    }

    #[test]
    fn no_second_holds_more_than_thirty_paints() {
        let mut rows = vec![Put(0), Ask(0, Paint(0))];
        for screen in 1..=30 {
            let due = screen * 33_333_334;
            rows.push(Put(screen));
            rows.push(Ask(due - 1, Wait(1)));
            rows.push(Ask(due, Paint(screen)));
        }
        // A long rest saves up no paints.
        rows.push(Put(31));
        rows.push(Ask(10 * SECOND, Paint(31)));
        rows.push(Put(32));
        rows.push(Ask(10 * SECOND + 1, Wait(33_333_333)));
        play(rows);
    }

    #[test]
    fn nothing_is_painted_behind_the_end() {
        play(vec![
            Put(1),
            Ask(0, Paint(1)),
            Put(2),
            End,
            Ask(SECOND, Ended),
            Put(3),
            Ask(2 * SECOND, Ended),
            End,
            Ask(3 * SECOND, Ended),
        ]);
    }

    #[test]
    fn the_end_drops_every_screen() {
        let screen = Rc::new(());
        let mut frames = TuiFrames::default();
        frames.put(Rc::clone(&screen));
        let waits = Rc::strong_count(&screen);
        frames.end();
        let ended = Rc::strong_count(&screen);
        frames.put(Rc::clone(&screen));
        let late = Rc::strong_count(&screen);
        assert_eq!((waits, ended, late), (2, 1, 1));
    }

    #[test]
    fn a_time_that_goes_backwards_waits_one_interval() {
        play(vec![
            Put(1),
            Ask(10 * SECOND, Paint(1)),
            Put(2),
            Ask(5 * SECOND, Wait(33_333_334)),
            Ask(5 * SECOND + 33_333_333, Wait(1)),
            Ask(5 * SECOND + 33_333_334, Paint(2)),
            Put(3),
            Ask(u64::MAX, Paint(3)),
            Put(4),
            Ask(u64::MAX, Wait(33_333_334)),
            Ask(0, Wait(33_333_334)),
            Ask(33_333_334, Paint(4)),
        ]);
    }
}
