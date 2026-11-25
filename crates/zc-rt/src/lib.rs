//! `zc-rt`: the threading and cancellation primitives of the ZCodium Rust port.
//!
//! The port uses OS threads and channels, no async runtime. This crate fixes the primitives so
//! that every crate above uses the same ones (see docs/PORTING.md, "Concurrency"):
//!
//! | TypeScript | Here |
//! |---|---|
//! | `AbortController`, `AbortSignal`, `signal.reason` | [`CancelToken`], [`CancelReason`] |
//! | `AbortSignal.any`, `AbortSignal.timeout` | [`CancelToken::any`], [`CancelToken::with_deadline`] |
//! | `setTimeout` / `clearTimeout`, `Date.now()`, fake timers | [`Clock`], [`SystemClock`], [`FakeClock`], [`Scheduled`] |
//! | awaiting several event sources, `Promise.race` | [`Mailbox`], [`Sender`] |

pub mod cancel;
pub mod clock;
pub mod error;
pub mod mailbox;

pub use cancel::{CancelGuard, CancelToken};
pub use clock::{Clock, FakeClock, Scheduled, SystemClock};
pub use error::{CancelReason, RtError, RtResult};
pub use mailbox::{Mailbox, Sender, mailbox};

// Wave F lanes f01 and f02 (see docs/FOUNDATIONS.md).
pub mod child;
pub mod ctx;
pub mod latch;
pub mod par;
pub mod poll;
pub mod pty;
pub mod registry;
pub mod signal;

pub use ctx::Ctx;
pub use latch::{Deferred, Latch, Resolver, deferred};
