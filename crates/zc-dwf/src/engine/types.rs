//! PARTIAL port of `apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts` (1068 lines).
//!
//! What stands: `ConcurrencyChangeReason` (line 379) and `ConcurrencyChange` (line 392), the two
//! types that the concurrency controller (`concurrency.rs`) needs. The rest of the original's file
//! is not ported and not read.
//!
//! Neither type has a JSON form yet: how a change goes onto the wire, where its reason is an open
//! text, is decided with the governor's events.

/// Why the cap of one key changed. The cap is a fact of the whole process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyChangeReason {
    RateLimited,
    ProviderOverloaded,
    OffpeakQueued,
    Recovered,
    IdleReset,
    /// The governor lowered the growth limit of this key (a run with a higher bound settled or was
    /// turned down), and the cap was pulled to the new limit.
    LimitLowered,
    /// The user raised the bound of a run, and the cap jumped to it.
    Seeded,
}

/// One change of the cap of a provider key, handed to every run that has a request of that key in
/// flight or waiting. One fact of the process stands in several runs on purpose: the journal of
/// each run can then say why that run became slower.
///
/// `previous`, `next`, `last_good` and `last_bad` are numbers that the original can leave at NaN,
/// and `cooldown_ms` keeps a fraction: see the header of `concurrency.rs`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcurrencyChange {
    /// The provider key, `${providerId}/${modelId}`.
    pub key: String,
    pub previous: f64,
    pub next: f64,
    pub reason: ConcurrencyChangeReason,
    pub last_good: Option<f64>,
    pub last_bad: Option<f64>,
    /// A throttle with a Retry-After: how long new requests are held, as a length of time.
    pub cooldown_ms: Option<f64>,
}
