//! Port of `packages/shared/src/zcode-protocol-v4/wire-fault.ts`: the classification of V4
//! physical assembly faults as deterministic content failures or transient failures.
//!
//! Spec: docs/v4-refactor/04-sync-and-recovery.md closed rule 11, and the "client rules" of
//! docs/v4-refactor/05-transport-and-backpressure.md.
//!
//! The recovery ladder treats a fault as transient by default: first a same-subscription resync
//! (the server may answer with resume), escalate to forceSnapshot when the gap remains, and fail
//! closed when that fails too. That escalation is right for lost fragments, timeouts and checksum
//! mismatches, where one more delivery will likely work. It is wrong for a **schema rejection**:
//! the bytes already passed the four gates of length, checksum, UTF-8 and JSON, so the rejection
//! means this side cannot read the **content** the peer sent, and a resume only delivers the same
//! deltas again, which are rejected the same way.
//!
//! The incident of 2026-09-21 (sess_4142de31) was exactly this: a tool card payload carried two
//! extra keys, the recovery ladder burned three frames on the same content and failed closed,
//! the user pressed "reconnect" twice, each burning three more frames, and the session never
//! opened again.
//!
//! This module only answers "is this reason code a deterministic content failure"; it does not
//! decide what to do. The handling lives in the two stores (conversationProjectionStore and
//! sessionsIndexStore).

/// The reason code of a frame whose content passed checksum and JSON but failed the schema.
///
/// A constant instead of literals at each site: the classifying side and the producing side
/// (wire-assembler, wire-reassembly) must always use the same word; a divergence between them is
/// exactly the kind of silent mismatch this module fixes.
pub const WIRE_FAULT_INVALID_PAYLOAD: &str = "proto.frameAssemblyInvalidPayload";

/// Whether the fault is a deterministic failure, "delivering the same content again is certain
/// to be rejected again".
///
/// Today only the schema rejection is. `proto.frameAssemblyInvalidJson` is deliberately **not**
/// counted: invalid JSON can come from the assembly path itself (fragment joining, encoding
/// boundaries), where a new delivery can differ; misjudging a transient fault as deterministic
/// would leave a self-healing gap stuck, a worse failure than one useless retry. Codes are added
/// one by one on evidence, never widened by guessing.
pub fn is_deterministic_content_fault(reason_code: Option<&str>) -> bool {
    reason_code == Some(WIRE_FAULT_INVALID_PAYLOAD)
}

/// The terminal client code when a deterministic content failure runs all the way through
/// (`fault.subscription.*` is the vocabulary of 04-sync).
///
/// Keeping it apart from `fault.subscription.recoveryFailed` is a useful distinction, not naming
/// pedantry: that one means "the link did not recover" and reconnecting makes sense; this one
/// means "this side cannot read what the peer sent", and reconnecting is certain to give the same
/// result. Telemetry aggregates by code, and mixing the two would read one version mismatch as a
/// wave of network jitter.
pub const SUBSCRIPTION_CONTENT_REJECTED: &str = "fault.subscription.contentRejected";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_schema_rejection_is_deterministic() {
        assert!(is_deterministic_content_fault(Some(
            WIRE_FAULT_INVALID_PAYLOAD
        )));
        assert!(!is_deterministic_content_fault(Some(
            "proto.frameAssemblyInvalidJson"
        )));
        assert!(!is_deterministic_content_fault(None));
    }
}
