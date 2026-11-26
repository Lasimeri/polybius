//! Port of `packages/shared/src/plan-identity.ts`: which plan the signed-in account has, from
//! the cached entitlement snapshots.

use crate::model_provider_family::ProviderFamilyDomain;
use crate::usage_stats::{
    PlanIdentitySnapshot, PlanIdentityStatus, UsageEntitlementSnapshot,
    UsageEntitlementUnavailableReason,
};

/// The input of [`resolve_plan_identity_snapshot`].
#[derive(Debug, Clone, Copy)]
pub struct ResolvePlanIdentitySnapshotInput<'a> {
    /// The provider family of the account.
    pub provider_family_domain: Option<ProviderFamilyDomain>,
    /// The cached Coding Plan entitlement.
    pub coding_plan_entitlement: Option<&'a UsageEntitlementSnapshot>,
    /// The cached Start Plan entitlement.
    pub start_plan_entitlement: Option<&'a UsageEntitlementSnapshot>,
    /// Now (epoch milliseconds).
    pub now: i64,
    /// How long an entitlement snapshot stays trusted.
    pub entitlement_cache_ttl_ms: i64,
}

/// The plan identity: a Coding Plan wins over a Start Plan; stale or unclear snapshots give
/// `unknown`, an explicit "no plan" on both gives `no_plan`.
pub fn resolve_plan_identity_snapshot(
    input: &ResolvePlanIdentitySnapshotInput<'_>,
) -> PlanIdentitySnapshot {
    let unknown = create_plan_identity_snapshot(input.now, PlanIdentityStatus::Unknown, "");
    if input.provider_family_domain.is_none() {
        return unknown;
    }
    match resolve_plan_entitlement_state(
        input.coding_plan_entitlement,
        input.now,
        input.entitlement_cache_ttl_ms,
    ) {
        PlanEntitlementState::Active {
            generated_at,
            plan_product_id,
        } => {
            return create_plan_identity_snapshot(
                generated_at,
                PlanIdentityStatus::CodingPlan,
                &plan_product_id,
            );
        }
        PlanEntitlementState::None => {}
        PlanEntitlementState::Unknown => return unknown,
    }
    match resolve_plan_entitlement_state(
        input.start_plan_entitlement,
        input.now,
        input.entitlement_cache_ttl_ms,
    ) {
        PlanEntitlementState::Active {
            generated_at,
            plan_product_id,
        } => create_plan_identity_snapshot(
            generated_at,
            PlanIdentityStatus::StartPlan,
            &plan_product_id,
        ),
        PlanEntitlementState::None => {
            create_plan_identity_snapshot(input.now, PlanIdentityStatus::NoPlan, "")
        }
        PlanEntitlementState::Unknown => unknown,
    }
}

fn create_plan_identity_snapshot(
    generated_at: i64,
    plan_status: PlanIdentityStatus,
    plan_product_id: &str,
) -> PlanIdentitySnapshot {
    PlanIdentitySnapshot {
        generated_at,
        plan_status,
        plan_product_id: plan_product_id.to_owned(),
    }
}

enum PlanEntitlementState {
    Active {
        generated_at: i64,
        plan_product_id: String,
    },
    None,
    Unknown,
}

fn resolve_plan_entitlement_state(
    snapshot: Option<&UsageEntitlementSnapshot>,
    now: i64,
    entitlement_cache_ttl_ms: i64,
) -> PlanEntitlementState {
    let Some(snapshot) = snapshot else {
        return PlanEntitlementState::Unknown;
    };
    if now - snapshot.generated_at > entitlement_cache_ttl_ms {
        return PlanEntitlementState::Unknown;
    }
    let reason = snapshot.unavailable_reason;
    if !snapshot.authenticated || reason == Some(UsageEntitlementUnavailableReason::Unavailable) {
        return PlanEntitlementState::Unknown;
    }
    if matches!(
        reason,
        Some(
            UsageEntitlementUnavailableReason::NotAuthenticated
                | UsageEntitlementUnavailableReason::NotConfigured
        )
    ) {
        return PlanEntitlementState::Unknown;
    }
    if reason == Some(UsageEntitlementUnavailableReason::NoPlan) {
        return PlanEntitlementState::None;
    }
    if snapshot.quota.is_some() || snapshot.subscription.is_some() || snapshot.remaining.is_some() {
        return PlanEntitlementState::Active {
            generated_at: snapshot.generated_at,
            plan_product_id: snapshot
                .subscription
                .as_ref()
                .and_then(|subscription| subscription.details.first())
                .map(|detail| detail.product_id.clone())
                .unwrap_or_default(),
        };
    }
    PlanEntitlementState::Unknown
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::model_provider_family::ModelProviderFamilyId;

    fn snapshot(value: serde_json::Value) -> UsageEntitlementSnapshot {
        serde_json::from_value(value).expect("an entitlement snapshot")
    }

    fn base(extra: serde_json::Value) -> serde_json::Value {
        let mut value = json!({"generatedAt": 1000, "authenticated": true, "provider": null,
            "remaining": null, "subscription": null, "quota": null});
        for (key, field) in extra.as_object().expect("object") {
            value[key] = field.clone();
        }
        value
    }

    #[test]
    fn coding_plan_wins_and_stale_snapshots_are_unknown() {
        let family: ProviderFamilyDomain =
            serde_json::from_value(json!("zai")).expect("a family id");
        let no_plan = snapshot(base(json!({"unavailableReason": "no_plan"})));
        let active = snapshot(base(json!({"remaining": {"count": 3, "isShow": true}})));
        let resolve = |coding: Option<&UsageEntitlementSnapshot>,
                       start: Option<&UsageEntitlementSnapshot>,
                       now: i64,
                       family: Option<ModelProviderFamilyId>| {
            resolve_plan_identity_snapshot(&ResolvePlanIdentitySnapshotInput {
                provider_family_domain: family,
                coding_plan_entitlement: coding,
                start_plan_entitlement: start,
                now,
                entitlement_cache_ttl_ms: 500,
            })
            .plan_status
        };
        assert_eq!(
            resolve(Some(&active), None, 1100, Some(family)),
            PlanIdentityStatus::CodingPlan
        );
        assert_eq!(
            resolve(Some(&no_plan), Some(&active), 1100, Some(family)),
            PlanIdentityStatus::StartPlan
        );
        assert_eq!(
            resolve(Some(&no_plan), Some(&no_plan), 1100, Some(family)),
            PlanIdentityStatus::NoPlan
        );
        assert_eq!(
            resolve(Some(&active), None, 2000, Some(family)),
            PlanIdentityStatus::Unknown
        );
        assert_eq!(
            resolve(Some(&active), None, 1100, None),
            PlanIdentityStatus::Unknown
        );
        assert_eq!(
            resolve(None, Some(&active), 1100, Some(family)),
            PlanIdentityStatus::Unknown
        );
    }
}
