//! [`Ctx`]: the explicit replacement for the ambient context that the TypeScript code keeps in
//! `AsyncLocalStorage` and in `AbortSignal` parameters threaded through a call chain.
//!
//! A `Ctx` carries what a unit of work needs to know about its surroundings: the trace id that
//! ties its log lines and requests together, the session it belongs to, the cancellation token
//! that stops it, and the clock it reads time from. Functions that used to read the ambient
//! store take `ctx: &Ctx`; code that starts a sub-task derives a [`Ctx::child`] so that
//! cancelling the parent stops the child and not the other way round.
//!
//! The trace id is a random UUID version 4 in lowercase hyphenated form, the same shape as the
//! `createTraceId()` of the TypeScript contracts (`crypto.randomUUID()`).

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::cancel::CancelToken;
use crate::clock::{Clock, Scheduled};
use crate::error::RtResult;

/// The context of one unit of work. Cloning copies two short strings and bumps two reference
/// counts; the clone shares the cancel token and the clock with the original.
#[derive(Clone)]
pub struct Ctx {
    /// Identifies the whole causal chain this work belongs to (a UUID string unless set).
    pub trace_id: String,
    /// The session the work runs in, if any.
    pub session_id: Option<String>,
    /// Cancelled when the work must stop; pass it to every blocking call.
    pub cancel: CancelToken,
    /// The clock for every sleep, deadline and timestamp.
    pub clock: Arc<dyn Clock>,
}

impl fmt::Debug for Ctx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ctx")
            .field("trace_id", &self.trace_id)
            .field("session_id", &self.session_id)
            .field("cancelled", &self.cancel.is_cancelled())
            .finish()
    }
}

impl Ctx {
    /// A root context: a fresh random trace id, no session, a token that is not cancelled, and
    /// `clock`.
    pub fn new(clock: Arc<dyn Clock>) -> Ctx {
        Ctx {
            trace_id: new_trace_id(),
            session_id: None,
            cancel: CancelToken::new(),
            clock,
        }
    }

    /// A context for a sub-task: the same ids and clock, and a cancel token that is cancelled
    /// when this context's token is (and can also be cancelled on its own).
    pub fn child(&self) -> Ctx {
        self.with_cancel(self.cancel.child())
    }

    /// The same context with `cancel` as its token (the old token is not linked to the new one;
    /// use [`CancelToken::any`] to combine them).
    pub fn with_cancel(&self, cancel: CancelToken) -> Ctx {
        Ctx {
            cancel,
            ..self.clone()
        }
    }

    /// The same context with `trace_id` in place of the current one.
    pub fn with_trace_id(&self, trace_id: impl Into<String>) -> Ctx {
        Ctx {
            trace_id: trace_id.into(),
            ..self.clone()
        }
    }

    /// The same context with `session_id` set.
    pub fn with_session_id(&self, session_id: impl Into<String>) -> Ctx {
        Ctx {
            session_id: Some(session_id.into()),
            ..self.clone()
        }
    }

    /// A child context whose token the clock cancels with [`crate::CancelReason::Timeout`] after
    /// `after` (the port of `AbortSignal.timeout` combined with the parent signal). Keep the
    /// returned [`Scheduled`] alive as long as the deadline applies: dropping it cancels the
    /// timer.
    pub fn with_deadline(&self, after: Duration) -> (Ctx, Scheduled) {
        let (cancel, timer) = self.cancel.with_deadline(self.clock.as_ref(), after);
        (self.with_cancel(cancel), timer)
    }

    /// `Err(RtError::Cancelled)` once the token is cancelled (see [`CancelToken::check`]).
    pub fn check(&self) -> RtResult<()> {
        self.cancel.check()
    }

    /// Sleeps on the context's clock; `Err(RtError::Cancelled)` as soon as the token fires.
    pub fn sleep(&self, duration: Duration) -> RtResult<()> {
        self.clock.sleep(duration, &self.cancel)
    }
}

/// A fresh trace id: a UUID version 4 from the operating system's random source.
fn new_trace_id() -> String {
    format_uuid_v4(random_bytes())
}

/// Sixteen random bytes from `getrandom(2)`, or a time-and-counter mix when that fails (a trace
/// id needs to be unique, not unpredictable).
fn random_bytes() -> [u8; 16] {
    let mut bytes = [0u8; 16];
    // SAFETY: `bytes` is a live, writable buffer of exactly `bytes.len()` bytes, and getrandom
    // writes at most that many.
    let got = unsafe { libc::getrandom(bytes.as_mut_ptr().cast(), bytes.len(), 0) };
    if usize::try_from(got).is_ok_and(|n| n == bytes.len()) {
        return bytes;
    }
    fallback_bytes()
}

/// splitmix64 over the wall-clock nanoseconds, the process id and a process-wide counter, so two
/// calls never produce the same bytes even within one clock tick.
fn fallback_bytes() -> [u8; 16] {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_nanos() as u64)
        .unwrap_or(0);
    let tick = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut state =
        nanos ^ (u64::from(std::process::id()) << 32) ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut bytes = [0u8; 16];
    for chunk in bytes.chunks_mut(8) {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        chunk.copy_from_slice(&z.to_le_bytes()[..chunk.len()]);
    }
    bytes
}

/// Formats 16 bytes as a UUID version 4: sets the version nibble (4) and the variant bits
/// (`10`), then writes lowercase hex with hyphens after bytes 4, 6, 8 and 10.
fn format_uuid_v4(mut bytes: [u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut out = String::with_capacity(36);
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{FakeClock, SystemClock};
    use crate::error::{CancelReason, RtError};
    use std::collections::HashSet;

    fn fake_ctx() -> (FakeClock, Ctx) {
        let clock = FakeClock::new(1_000);
        let ctx = Ctx::new(Arc::new(clock.clone()));
        (clock, ctx)
    }

    fn is_uuid_v4(text: &str) -> bool {
        let bytes = text.as_bytes();
        bytes.len() == 36
            && bytes.iter().enumerate().all(|(at, &b)| match at {
                8 | 13 | 18 | 23 => b == b'-',
                14 => b == b'4',
                19 => matches!(b, b'8' | b'9' | b'a' | b'b'),
                _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
            })
    }

    #[test]
    fn uuid_formatting_matches_known_vectors() {
        assert_eq!(
            format_uuid_v4([0; 16]),
            "00000000-0000-4000-8000-000000000000"
        );
        assert_eq!(
            format_uuid_v4([0xff; 16]),
            "ffffffff-ffff-4fff-bfff-ffffffffffff"
        );
        let counting: [u8; 16] = std::array::from_fn(|at| at as u8 * 0x11);
        assert_eq!(
            format_uuid_v4(counting),
            "00112233-4455-4677-8899-aabbccddeeff"
        );
    }

    #[test]
    fn new_trace_ids_are_well_formed_and_unique() {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let mut seen = HashSet::new();
        for _ in 0..2000 {
            let ctx = Ctx::new(Arc::clone(&clock));
            assert!(is_uuid_v4(&ctx.trace_id), "bad trace id {}", ctx.trace_id);
            assert!(seen.insert(ctx.trace_id));
        }
    }

    #[test]
    fn the_fallback_generator_is_well_formed_and_never_repeats() {
        let mut seen = HashSet::new();
        for _ in 0..2000 {
            let bytes = fallback_bytes();
            assert!(is_uuid_v4(&format_uuid_v4(bytes)));
            assert!(seen.insert(bytes));
        }
        assert_ne!(fallback_bytes(), [0u8; 16]);
    }

    #[test]
    fn a_root_context_has_no_session_and_a_live_token() {
        let (clock, ctx) = fake_ctx();
        assert_eq!(ctx.session_id, None);
        assert!(ctx.check().is_ok());
        assert!(!ctx.cancel.is_cancelled());
        assert_eq!(ctx.clock.wall_ms(), 1_000);
        clock.advance(Duration::from_millis(5));
        assert_eq!(ctx.clock.wall_ms(), 1_005);
    }

    #[test]
    fn a_child_shares_ids_and_clock_and_follows_but_does_not_lead_its_parent() {
        let (_clock, root) = fake_ctx();
        let root = root.with_session_id("sess_1");
        let child = root.child();
        assert_eq!(child.trace_id, root.trace_id);
        assert_eq!(child.session_id.as_deref(), Some("sess_1"));
        assert!(Arc::ptr_eq(&child.clock, &root.clock));

        // Cancelling the child leaves the parent alone.
        let sibling = root.child();
        child.cancel.cancel(CancelReason::Superseded);
        assert!(child.check().unwrap_err().is_cancelled());
        assert!(root.check().is_ok());
        assert!(sibling.check().is_ok());

        // Cancelling the parent cancels every child, grandchildren included.
        let grandchild = sibling.child();
        root.cancel.cancel(CancelReason::User);
        assert_eq!(sibling.cancel.reason(), Some(CancelReason::User));
        assert_eq!(grandchild.cancel.reason(), Some(CancelReason::User));
    }

    #[test]
    fn with_cancel_swaps_only_the_token() {
        let (_clock, root) = fake_ctx();
        let root = root.with_session_id("sess_2");
        let token = CancelToken::new();
        let swapped = root.with_cancel(token.clone());
        assert_eq!(
            (swapped.trace_id.as_str(), swapped.session_id.as_deref()),
            (root.trace_id.as_str(), Some("sess_2"))
        );
        assert!(Arc::ptr_eq(&swapped.clock, &root.clock));
        token.cancel(CancelReason::Shutdown);
        assert!(swapped.check().unwrap_err().is_cancelled());
        assert!(
            root.check().is_ok(),
            "the original context keeps its own token"
        );
    }

    #[test]
    fn id_setters_leave_the_original_untouched() {
        let (_clock, root) = fake_ctx();
        let original = root.trace_id.clone();
        let named = root
            .with_trace_id("trace-fixed")
            .with_session_id(String::from("sess_3"));
        assert_eq!(named.trace_id, "trace-fixed");
        assert_eq!(named.session_id.as_deref(), Some("sess_3"));
        assert_eq!(root.trace_id, original);
        assert_eq!(root.session_id, None);
        // The token is shared by plain clones and by the setters: cancelling one is seen by all.
        named.cancel.cancel(CancelReason::User);
        assert!(root.check().is_err());
    }

    #[test]
    fn a_clone_shares_the_cancel_token() {
        let (_clock, ctx) = fake_ctx();
        let copy = ctx.clone();
        copy.cancel.cancel(CancelReason::Timeout);
        assert_eq!(ctx.cancel.reason(), Some(CancelReason::Timeout));
        assert!(matches!(
            ctx.check(),
            Err(RtError::Cancelled(CancelReason::Timeout))
        ));
    }

    #[test]
    fn with_deadline_cancels_only_the_derived_context_when_the_clock_reaches_it() {
        let (clock, ctx) = fake_ctx();
        let (limited, timer) = ctx.with_deadline(Duration::from_millis(500));
        assert_eq!(limited.trace_id, ctx.trace_id);
        clock.advance(Duration::from_millis(499));
        assert!(limited.check().is_ok());
        clock.advance(Duration::from_millis(1));
        assert_eq!(limited.cancel.reason(), Some(CancelReason::Timeout));
        assert!(ctx.check().is_ok());
        drop(timer);

        // Dropping the timer handle before the deadline cancels the timer.
        let (second, timer) = ctx.with_deadline(Duration::from_millis(100));
        drop(timer);
        clock.advance(Duration::from_secs(1));
        assert!(second.check().is_ok());
        assert_eq!(clock.pending_tasks(), 0);

        // A cancelled parent cancels the derived context at once, with the parent's reason.
        let (third, _timer) = ctx.with_deadline(Duration::from_secs(60));
        ctx.cancel.cancel(CancelReason::User);
        assert_eq!(third.cancel.reason(), Some(CancelReason::User));
    }

    #[test]
    fn sleep_uses_the_context_clock_and_stops_on_cancel() {
        let (clock, ctx) = fake_ctx();
        ctx.sleep(Duration::ZERO).unwrap();

        let sleeper = ctx.child();
        let remote = sleeper.clone();
        let worker = std::thread::spawn(move || remote.sleep(Duration::from_secs(3600)));
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(clock.now_ms(), 0, "a fake clock does not move by itself");
        sleeper.cancel.cancel(CancelReason::User);
        assert!(worker.join().unwrap().unwrap_err().is_cancelled());
        assert!(
            sleeper
                .sleep(Duration::from_millis(1))
                .unwrap_err()
                .is_cancelled()
        );
    }

    #[test]
    fn debug_shows_ids_and_cancellation_but_not_the_clock() {
        let (_clock, ctx) = fake_ctx();
        let ctx = ctx.with_trace_id("t-1").with_session_id("s-1");
        assert_eq!(
            format!("{ctx:?}"),
            "Ctx { trace_id: \"t-1\", session_id: Some(\"s-1\"), cancelled: false }"
        );
        ctx.cancel.cancel(CancelReason::User);
        assert!(format!("{ctx:?}").ends_with("cancelled: true }"));
    }
}
