//! Port of `apps/zcode-cli/packages/core/src/runtime/off-peak/lifecycle.ts` (242 lines): the
//! off-peak ownership and ticket lifetime of one execution.
//!
//! Off-peak execution is a Z.ai account feature (docs/PORTING.md section 7): its types are kept
//! as plain data, its behaviour is not ported. Kept: the re-exported state and outcome types,
//! [`OffPeakWorkSnapshot`], the [`OffPeakLifecycle`] state and its three getters (`state`,
//! `ownedByUser`, `terminal`, which the runtime reads). Not ported: `OffPeakLifecycleError`,
//! `TicketWaiter`, the constructor's dependencies and every transition (`retainIdleModelRound`,
//! `mainEnded`, `workChanged`, `ticketExpired`, `replaceTicket`, `waitForTicket`, `takeOver`,
//! `cancel` and the private helpers); nothing in the port creates a lifecycle, so no
//! `OffPeakLifecycle` value exists at run time. `OffPeakLifecycleEvent` has no Rust type in
//! `zc_shared` (only its schema); it is not re-exported.

pub use zc_shared::off_peak_execution::{OffPeakLifecycleState, OffPeakOutcome};

/// The work facts come from the runtime registry, the CommandInbox and the notification queue;
/// no copy is kept here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OffPeakWorkSnapshot {
    /// `mainRunning`.
    pub main_running: bool,
    /// `backgroundRunning`.
    pub background_running: bool,
    /// `pendingNotifications`.
    pub pending_notifications: bool,
    /// `pendingInputs`.
    pub pending_inputs: bool,
}

/// Manages only the off-peak ownership and the ticket lifetime; it schedules no model, Bash or
/// Agent. The state only (behaviour not ported, see the module text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffPeakLifecycle {
    phase: OffPeakLifecycleState,
    user_owned: bool,
}

impl OffPeakLifecycle {
    /// `get state()`.
    pub fn state(&self) -> OffPeakLifecycleState {
        self.phase
    }

    /// `get ownedByUser()`.
    pub fn owned_by_user(&self) -> bool {
        self.user_owned
    }

    /// `get terminal()`.
    pub fn terminal(&self) -> bool {
        matches!(
            self.phase,
            OffPeakLifecycleState::Completed | OffPeakLifecycleState::Cancelled
        )
    }
}
