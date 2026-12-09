//! Port of `apps/zcode-cli/packages/core/src/runtime/off-peak/model-binding.ts` (156 lines): the
//! off-peak model binding of a request's dependencies.
//!
//! Off-peak execution is a Z.ai account feature (docs/PORTING.md section 7): types kept, no
//! behaviour. Kept: the [`OffPeakModelBinding`] interface and [`get_off_peak_model_binding`].
//! The original's module `WeakMap` of bindings is filled only by `OffPeakTicketAuthority`, which
//! is not ported (dynamic credentials, ticket renewal, the per-request ticket record), so the
//! map is always empty and the lookup always answers `None`.

use std::sync::Arc;

use zc_contracts::model::invocation_context::ModelRequestDependencies;
use zc_contracts::model::model::Model;

/// `OffPeakModelBinding`.
pub trait OffPeakModelBinding: Send + Sync {
    /// `requestDependencies`.
    fn request_dependencies(&self) -> &ModelRequestDependencies;
    /// `wrap(model)`.
    fn wrap(&self, model: Arc<dyn Model>) -> Arc<dyn Model>;
    /// `release()`.
    fn release(&self);
}

/// `OffPeakTicketAuthority`: the ticket and the provider attribution of one off-peak execution,
/// kept as plain data (docs/PORTING.md section 7). The dynamic credentials (`requestAuth`,
/// `initial.requestAuth`, `initial.requestAuthSource`) and the per-attempt ticket record are
/// account behaviour and are not held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffPeakTicketAuthority {
    /// `ticketId` (private in the original; read through [`OffPeakTicketAuthority::ticket_id`]).
    ticket_id: String,
    /// `initial.providerId`.
    provider_id: String,
    /// `initial.providerErrorCode`.
    provider_error_code: String,
}

impl OffPeakTicketAuthority {
    /// `new OffPeakTicketAuthority(lifecycle, initial)` without the lifecycle and the
    /// credentials (module text).
    pub fn new(ticket_id: String, provider_id: String, provider_error_code: String) -> Self {
        Self {
            ticket_id,
            provider_id,
            provider_error_code,
        }
    }

    /// The current ticket.
    pub fn ticket_id(&self) -> &str {
        &self.ticket_id
    }

    /// `initial.providerId`.
    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }

    /// `initial.providerErrorCode`.
    pub fn provider_error_code(&self) -> &str {
        &self.provider_error_code
    }
}

// `createBinding()` and `replaceTicket(renewalId, ticketId, auth)`: every line of both runs a
// lifecycle transition (`retainIdleModelRound`, `waitForTicket`, `replaceTicket`,
// `ticketExpired`) or resolves a dynamic credential, none of which is ported (PORTING section 7,
// lifecycle.rs module text), so neither method exists in the port and no stand-in is written.
// Their caller `title_generation_sidecar::retain_title_model_context` stays gated on this
// (request R-T5-21 in lanes/t5/REQUESTS.md).

/// `getOffPeakModelBinding(dependencies?)`: the binding registered for these dependencies. No
/// binding is ever registered in the port (module text), so the answer is `None`.
pub fn get_off_peak_model_binding(
    dependencies: Option<&ModelRequestDependencies>,
) -> Option<Arc<dyn OffPeakModelBinding>> {
    let _ = dependencies;
    None
}
