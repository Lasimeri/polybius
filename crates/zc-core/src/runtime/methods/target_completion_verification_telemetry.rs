//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/target-completion-verification-telemetry.ts`
//! (37 lines): `runTargetCompletionVerificationWithTelemetry` wraps the verification in an agent
//! telemetry scope. Not ported (PORTING.md section 7, no telemetry): the caller,
//! `target_completion_verification::verify_active_target_completion_for_continuation`, runs the
//! verification directly. The file stays for the one to one file map.
