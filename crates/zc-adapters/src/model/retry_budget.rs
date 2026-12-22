//! Port of `apps/zcode-cli/packages/adapters/src/model/retry-budget.ts` (65 lines): the retry
//! budget levels.
//!
//! "Unbounded" relaxes only the give-up condition of transient failures: the runner's attempt
//! loop and the "may it try again after a failure" gate. The backoff curve (2 s to 60 s, jitter,
//! Retry-After first), the classification of `isRetryableFailure`, no retry after
//! `emittedRetryBoundaryEvent`, the empty completion retry and the compact path are unchanged.
//!
//! "Single attempt" only lowers this request's `maxAttempts` to 1: both runner gates and the
//! empty completion retry read the same `retry.maxAttempts`, so a transient failure surfaces at
//! once; the extra attempts of auth refresh and signature repair do not use the budget.

use zc_contracts::model::index::ModelRetryBudget;

use super::retry_policy::ResolvedAiSdkModelRetryOptions;

/// The `maxAttempts` sentinel meaning "unbounded" in status events (Infinity is not
/// serializable, 0 is no legal count).
pub const UNBOUNDED_RETRY_MAX_ATTEMPTS: f64 = 0.0;
/// The total attempts (including the first) of a `single-attempt` budget.
pub const SINGLE_ATTEMPT_MAX_ATTEMPTS: f64 = 1.0;

/// `isUnboundedRetryBudget`.
pub fn is_unbounded_retry_budget(budget: Option<ModelRetryBudget>) -> bool {
    budget == Some(ModelRetryBudget::Unbounded)
}

/// `isSingleAttemptRetryBudget`.
pub fn is_single_attempt_retry_budget(budget: Option<ModelRetryBudget>) -> bool {
    budget == Some(ModelRetryBudget::SingleAttempt)
}

/// The retry options in effect for this request (`resolveRetryOptionsForBudget`). Every runner
/// entry goes through here, so the attempt loop, the failure gate, the empty completion retry and
/// the status events do not special-case the level separately.
pub fn resolve_retry_options_for_budget(
    retry: ResolvedAiSdkModelRetryOptions,
    budget: Option<ModelRetryBudget>,
) -> ResolvedAiSdkModelRetryOptions {
    if is_single_attempt_retry_budget(budget) {
        ResolvedAiSdkModelRetryOptions {
            max_attempts: SINGLE_ATTEMPT_MAX_ATTEMPTS,
            ..retry
        }
    } else {
        retry
    }
}

/// Whether one more try is allowed after a failure (`retryBudgetAllows`; always true when
/// unbounded).
pub fn retry_budget_allows(
    budget: Option<ModelRetryBudget>,
    retry_budget_attempt: f64,
    max_attempts: f64,
) -> bool {
    is_unbounded_retry_budget(budget) || retry_budget_attempt < max_attempts
}

/// Whether the attempt loop continues (`retryAttemptLoopContinues`; always true when unbounded).
pub fn retry_attempt_loop_continues(
    budget: Option<ModelRetryBudget>,
    attempt: f64,
    loop_max_attempts: f64,
) -> bool {
    is_unbounded_retry_budget(budget) || attempt <= loop_max_attempts
}

/// The `maxAttempts` written to status events and logs (`retryBudgetMaxAttempts`; the sentinel 0
/// when unbounded).
pub fn retry_budget_max_attempts(budget: Option<ModelRetryBudget>, max_attempts: f64) -> f64 {
    if is_unbounded_retry_budget(budget) {
        UNBOUNDED_RETRY_MAX_ATTEMPTS
    } else {
        max_attempts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_levels() {
        let retry = ResolvedAiSdkModelRetryOptions {
            max_attempts: 11.0,
            base_delay_ms: 2000.0,
            backoff_factor: 2.0,
            max_delay_ms: 60000.0,
            jitter: true,
        };
        let single = Some(ModelRetryBudget::SingleAttempt);
        let unbounded = Some(ModelRetryBudget::Unbounded);
        assert_eq!(
            resolve_retry_options_for_budget(retry, single).max_attempts,
            1.0
        );
        assert_eq!(
            resolve_retry_options_for_budget(retry, None).max_attempts,
            11.0
        );
        assert!(retry_budget_allows(unbounded, 99.0, 1.0));
        assert!(!retry_budget_allows(None, 1.0, 1.0));
        assert!(retry_attempt_loop_continues(None, 1.0, 1.0));
        assert_eq!(retry_budget_max_attempts(unbounded, 11.0), 0.0);
    }
}
