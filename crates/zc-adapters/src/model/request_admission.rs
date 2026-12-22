//! Port of `apps/zcode-cli/packages/adapters/src/model/request-admission.ts` (60 lines): the
//! process-level admission of one attempt.
//!
//! The runner calls `admit_attempt` before an attempt is sent and sends only with a ticket; the
//! attempt's end (success, failure, error, or the consumer dropping the stream) releases it, and
//! no ticket is held during a backoff sleep, so the process cap bounds the requests a provider
//! really sees in flight. The ticket is also the attempt's status sink. Without an admission
//! port the admission is empty and the runner behaves exactly as without one.
//!
//! Differences from the TypeScript: `onQueued` / `onAdmitted` are boxed callbacks; `Date.now()`
//! is the wall clock; an `acquire` failure (the abort's reason, or a port error) is an `AiError`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use zc_aisdk::error::AiError;
use zc_contracts::model::index::{
    ModelRequestAdmission, ModelRequestAdmissionTicket, ModelRequestTarget,
};
use zc_rt::CancelToken;

/// `AttemptAdmission`.
#[derive(Clone, Default)]
pub struct AttemptAdmission {
    /// The admission ticket; absent when the request has no admission port.
    pub ticket: Option<Arc<dyn ModelRequestAdmissionTicket>>,
    released: Arc<AtomicBool>,
}

impl AttemptAdmission {
    /// Returns the slot; idempotent (called both in the attempt's cleanup and before a backoff
    /// sleep).
    pub fn release(&self) {
        if self.released.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(ticket) = &self.ticket {
            ticket.release();
        }
    }
}

/// The input of [`admit_attempt`].
pub struct AdmitAttemptInput<'a> {
    /// `admission`.
    pub admission: Option<&'a Arc<dyn ModelRequestAdmission>>,
    /// `model`.
    pub model: ModelRequestTarget,
    /// `signal`.
    pub cancel: Option<&'a CancelToken>,
    /// `onQueued`.
    pub on_queued: Option<Box<dyn FnOnce() + 'a>>,
    /// `onAdmitted`.
    pub on_admitted: Option<Box<dyn FnOnce(i64) + 'a>>,
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `admitAttempt`: the synchronous fast path `tryAcquire` first; only on a miss the queued
/// `acquire`, with `onQueued` / `onAdmitted` around it. A port without a fast path cannot tell
/// queued from admitted at once, so it calls neither.
pub fn admit_attempt(input: AdmitAttemptInput<'_>) -> Result<AttemptAdmission, AiError> {
    let Some(admission) = input.admission else {
        return Ok(AttemptAdmission::default());
    };
    let has_fast_path = admission.has_try_acquire();
    let mut ticket = if has_fast_path {
        admission.try_acquire(&input.model)
    } else {
        None
    };
    if ticket.is_none() {
        let queued_at = wall_ms();
        if has_fast_path && let Some(on_queued) = input.on_queued {
            on_queued();
        }
        let never = CancelToken::new();
        let cancel = input.cancel.unwrap_or(&never);
        let acquired =
            admission
                .acquire(&input.model, cancel)
                .map_err(|error| match cancel.reason() {
                    Some(reason) => AiError::Cancelled(reason),
                    None => AiError::custom(error),
                })?;
        if has_fast_path && let Some(on_admitted) = input.on_admitted {
            on_admitted(wall_ms() - queued_at);
        }
        ticket = Some(acquired);
    }
    Ok(AttemptAdmission {
        ticket: ticket.map(Arc::from),
        released: Arc::new(AtomicBool::new(false)),
    })
}
