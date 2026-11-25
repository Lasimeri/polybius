//! Port of `packages/shared/src/usage-stats.ts`: the cross-process contract of usage statistics,
//! entitlements and plan identity, and the runtime schema of the App Usage snapshot (the real
//! statistics of the agent database).
//!
//! Differences from the TypeScript:
//! - The plain TypeScript interfaces are serde structs. Their `number` fields are typed by what
//!   they hold: timestamps are `i64` milliseconds, counts and token totals `u64`, shares, rates,
//!   scores and speeds `f64`.
//! - The types inferred from the App Usage schemas keep `f64` for every `z.number()` field (the
//!   schemas accept fractions), and the heat level union `0 | 1 | 2 | 3 | 4` is a `u8` that the
//!   schema bounds.
//! - `ZCodeProviderAccountAccess | ZCodeAccountAccess` has no name in the TypeScript; here it is
//!   [`UsageAccountAccess`], an untagged enum (the two shapes share no key besides `type`).
//! - The quota types of `usage-quota.ts` and the balance types of `provider-balance.ts` are
//!   re-exported, as the TypeScript does, so existing import paths stay valid.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, enum_, literal, number, object, string, union};

pub use super::provider_balance::*;
pub use super::usage_quota::*;
use super::zcode_protocol::index::{ZCodeAccountAccess, ZCodeProviderAccountAccess};

/// Characters per estimated token in the local statistics.
pub const ESTIMATED_TOKEN_CHAR_DIVISOR: u64 = 3;

crate::wire_string_enum! {
    /// The range of the usage statistics (`UsageStatsRange`).
    pub enum UsageStatsRange {
        /// Everything recorded.
        All = "all",
        /// The last 7 days.
        Days7 = "7d",
        /// The last 30 days.
        Days30 = "30d",
    }
}

crate::wire_string_enum! {
    /// The range of the Coding Plan usage query (`CodingPlanUsageRange`).
    pub enum CodingPlanUsageRange {
        /// Today.
        Today = "today",
        /// The last 7 days.
        Days7 = "7d",
        /// The last 30 days.
        Days30 = "30d",
        /// A custom date range.
        Custom = "custom",
    }
}

crate::wire_string_enum! {
    /// The bucket size of the Coding Plan usage series (`CodingPlanUsageGranularity`).
    pub enum CodingPlanUsageGranularity {
        /// One bucket per hour.
        Hour = "hour",
        /// One bucket per day.
        Day = "day",
    }
}

crate::wire_string_enum! {
    /// The metric of the Coding Plan usage detail (`CodingPlanUsageDetailMetric`).
    pub enum CodingPlanUsageDetailMetric {
        /// Credits.
        Credits = "credits",
        /// Usage.
        Usage = "usage",
    }
}

crate::wire_string_enum! {
    /// The subject of the Coding Plan usage detail (`CodingPlanUsageDetailSubject`).
    pub enum CodingPlanUsageDetailSubject {
        /// Model calls.
        Model = "model",
        /// Tool calls.
        Tool = "tool",
    }
}

/// The static access category of the registry or the dynamic account access context resolved at
/// the call boundary (`ZCodeProviderAccountAccess | ZCodeAccountAccess` in the TypeScript).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UsageAccountAccess {
    /// The static access category of a provider.
    Provider(ZCodeProviderAccountAccess),
    /// The resolved dynamic account access context.
    Account(ZCodeAccountAccess),
}

crate::wire_string_enum! {
    /// The data source of a usage statistics request.
    pub enum UsageStatsDataSource {
        /// The local session aggregation.
        Local = "local",
        /// The provider monitor interface.
        Monitor = "monitor",
    }
}

/// A usage statistics request (`UsageStatsRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsRequest {
    /// The range.
    pub range: UsageStatsRange,
    /// The data source of the statistics. App Usage uses the local session aggregation
    /// explicitly, Coding Plan uses the monitor interface explicitly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_source: Option<UsageStatsDataSource>,
    /// The Z.AI / BigModel source selected in the settings page, so that reading does not
    /// silently take the first provider when both are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_provider_id: Option<String>,
    /// The static access category of the registry or the dynamic account access context
    /// resolved at the call boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_access: Option<UsageAccountAccess>,
    /// A scene with a named source must hit `preferredProviderId`; falling back to another
    /// provider or to the local aggregation is not allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_preferred_provider: Option<bool>,
    /// Whether a host environment variable may override the provider key. Allowed by default;
    /// scenes with an explicit provider can turn it off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_env_api_key: Option<bool>,
    /// The statistics are bucketed in the time zone of the caller. The UI passes the current
    /// browser time zone; when it is missing the host falls back to the system time zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
}

/// A Coding Plan usage request (`CodingPlanUsageRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanUsageRequest {
    /// The range.
    pub range: CodingPlanUsageRange,
    /// The custom date range. Only used when `range` is `custom`; read as natural days of the
    /// caller, at most 30 days.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub custom_start_date: zc_json::Maybe<String>,
    /// The end of the custom date range.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub custom_end_date: zc_json::Maybe<String>,
    /// The provider to query.
    pub preferred_provider_id: String,
    /// The static access category of the registry, or the dynamic account access context bound
    /// to this Team query.
    pub account_access: UsageAccountAccess,
    /// The time zone of the caller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
}

/// Highspeed reads only the regular Pro/Max decode TPS and does not trigger the full Coding Plan
/// usage aggregation (`CodingPlanRegularTpsRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanRegularTpsRequest {
    /// The provider to query.
    pub preferred_provider_id: String,
    /// The static access category of the registry or the dynamic account access context
    /// resolved at the call boundary.
    ///
    /// Cause of the earlier bug: this request carried only organizationId/projectId and the
    /// host guessed the account from the provider at request time. Since the provider rework,
    /// Coding Plan authorization is resolved from accountAccess alone (the Team scope is part
    /// of it); without it the authorization resolves to null and the time saved is silently
    /// not shown.
    pub account_access: UsageAccountAccess,
    /// The time zone of the caller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
}

/// An entitlement request (`UsageEntitlementRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementRequest {
    /// After a purchase or a claim, invalidates the short cache of the Start Plan balance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalidate_balance_cache: Option<bool>,
    /// A hint kept for older callers; Coding Plan entitlements must query the subscription and
    /// return its summary, inferring the entitlement from the quota alone is no longer allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_subscription: Option<bool>,
    /// The built-in provider selected in the chat input, so that BigModel/Z.AI usage follows
    /// the model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_provider_id: Option<String>,
    /// The static access category of the named account provider, or the dynamic account access
    /// context resolved at the call boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_access: Option<UsageAccountAccess>,
    /// When the current model explicitly selects this built-in provider, its key may be read
    /// even if the provider is hidden in the provider list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_disabled_preferred_provider: Option<bool>,
    /// A scene with a named source must hit `preferredProviderId`; falling back to another
    /// provider is not allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_preferred_provider: Option<bool>,
    /// Whether a host environment variable may override the provider key. Allowed by default;
    /// scenes with an explicit provider can turn it off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_env_api_key: Option<bool>,
}

crate::wire_string_enum! {
    /// Why an entitlement snapshot has no data.
    pub enum UsageEntitlementUnavailableReason {
        /// The user is not signed in.
        NotAuthenticated = "not_authenticated",
        /// The provider is not configured.
        NotConfigured = "not_configured",
        /// There is no plan.
        NoPlan = "no_plan",
        /// The service is unavailable.
        Unavailable = "unavailable",
    }
}

crate::wire_string_enum! {
    /// Why a team subscription is explicitly unavailable.
    pub enum TeamPlanUnavailableReason {
        /// The subscription expired.
        Expired = "expired",
        /// The member has no seat.
        Unassigned = "unassigned",
    }
}

/// An entitlement snapshot (`UsageEntitlementSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementSnapshot {
    /// When the snapshot was made (milliseconds).
    pub generated_at: i64,
    /// The server time of the current quota response (milliseconds); kept apart from the local
    /// snapshot time `generatedAt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_time: Option<i64>,
    /// Whether the user is signed in.
    pub authenticated: bool,
    /// Why there is no data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<UsageEntitlementUnavailableReason>,
    /// When no Start Plan is usable, keeps the explicit expiry reason for display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_plan_expired: Option<bool>,
    /// Why the team subscription is explicitly unavailable; only returned with `no_plan`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_plan_unavailable_reason: Option<TeamPlanUnavailableReason>,
    /// The personal / team context of this entitlement query, used by the settings page to
    /// decide the connection method.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub context: zc_json::Maybe<UsageEntitlementContext>,
    /// The model provider used for the quota query.
    pub provider: Option<UsageEntitlementProviderInfo>,
    /// The remaining count.
    pub remaining: Option<UsageEntitlementRemaining>,
    /// The subscription summary.
    pub subscription: Option<UsageEntitlementSubscription>,
    /// The quota.
    pub quota: Option<UsageQuotaSnapshot>,
    /// The call quota of the official ZCode server MCP (`/api/v1/mcp/usage`). Sent in the same
    /// snapshot as `quota` to inherit the cache, in-flight merging and TTL of the entitlement;
    /// null whenever the fetch failed, no Coding Plan is active, or the quota does not belong to
    /// the connection of this query (an optional data plane).
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub mcp_quota: zc_json::Maybe<UsageMcpQuotaSnapshot>,
}

crate::wire_string_enum! {
    /// The scope of an entitlement context.
    pub enum UsageEntitlementScope {
        /// A personal plan.
        Personal = "personal",
        /// A team plan.
        Team = "team",
    }
}

/// The personal or team context of an entitlement query (`UsageEntitlementContext`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementContext {
    /// Personal or team.
    pub scope: UsageEntitlementScope,
    /// The organization of a team plan.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub organization_id: zc_json::Maybe<String>,
    /// The project of a team plan.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub project_id: zc_json::Maybe<String>,
    /// The display name.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub display_name: zc_json::Maybe<String>,
    /// The product.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub product_id: zc_json::Maybe<String>,
}

crate::wire_string_enum! {
    /// The plan identity of the account (`PlanIdentityStatus`).
    pub enum PlanIdentityStatus {
        /// A Coding Plan.
        CodingPlan = "coding_plan",
        /// A Start Plan.
        StartPlan = "start_plan",
        /// No plan.
        NoPlan = "no_plan",
        /// Not known.
        Unknown = "unknown",
    }
}

/// The plan identity snapshot (`PlanIdentitySnapshot`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanIdentitySnapshot {
    /// When the snapshot was made (milliseconds).
    pub generated_at: i64,
    /// The plan status.
    pub plan_status: PlanIdentityStatus,
    /// The product of the plan.
    pub plan_product_id: String,
}

/// The remaining count of an entitlement (`UsageEntitlementRemaining`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementRemaining {
    /// The remaining count.
    pub count: u64,
    /// Whether the count is shown.
    pub is_show: bool,
    /// The remaining share in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percentage: Option<f64>,
    /// The next reset (milliseconds).
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub next_reset_time: zc_json::Maybe<i64>,
}

/// The provider of an entitlement or of remote usage (`UsageEntitlementProviderInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementProviderInfo {
    /// The provider id.
    pub id: String,
    /// The display name.
    pub name: String,
}

crate::wire_string_enum! {
    /// The kind of identity a subscription is bound to.
    pub enum UsageEntitlementIdentityType {
        /// An email address.
        Email = "email",
        /// A phone number.
        PhoneNumber = "phoneNumber",
        /// Not known.
        Unknown = "unknown",
    }
}

/// The subscription summary of an entitlement (`UsageEntitlementSubscription`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementSubscription {
    /// The kind of identity.
    pub identity_type: UsageEntitlementIdentityType,
    /// The masked identity.
    pub identity_masked: Option<String>,
    /// The subscriptions.
    pub details: Vec<UsageEntitlementSubscriptionDetail>,
}

/// One entitlement of a Start Plan balance subscription.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementSubscriptionEntitlement {
    /// The entitlement id.
    pub entitlement_id: String,
    /// The `show_name` of the server entitlement, used by the pending-activation hint.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub show_name: zc_json::Maybe<String>,
    /// When the entitlement takes effect.
    pub effective_time: Option<String>,
}

/// One subscription (`UsageEntitlementSubscriptionDetail`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntitlementSubscriptionDetail {
    /// The product id.
    pub product_id: String,
    /// The product name.
    pub product_name: String,
    /// When it was bought.
    pub purchase_time: Option<String>,
    /// When it began.
    pub begin_time: Option<String>,
    /// The billing cycle.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub billing_cycle: zc_json::Maybe<String>,
    /// When it renews.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub renew_time: zc_json::Maybe<String>,
    /// When it expires.
    pub expire_time: Option<String>,
    /// When the entitlements of a Start Plan balance take effect; other subscription types may
    /// leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entitlements: Option<Vec<UsageEntitlementSubscriptionEntitlement>>,
}

crate::wire_string_enum! {
    /// The data source of a usage statistics snapshot.
    pub enum UsageStatsSource {
        /// The BigModel monitor interface.
        BigmodelMonitor = "bigmodel-monitor",
        /// The local session aggregation.
        Local = "local",
    }
}

/// A usage statistics snapshot (`UsageStatsSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsSnapshot {
    /// The range.
    pub range: UsageStatsRange,
    /// When the snapshot was made (milliseconds).
    pub generated_at: i64,
    /// The time zone of the buckets.
    pub time_zone: String,
    /// Characters per estimated token.
    pub estimated_token_char_divisor: u64,
    /// The summary.
    pub summary: UsageStatsSummary,
    /// The daily series with every date filled in (empty dates are zero), ready for the trend
    /// chart.
    pub daily: Vec<UsageStatsDaySummary>,
    /// The heat map.
    pub heatmap: UsageStatsHeatmap,
    /// The usage per model.
    pub models: Vec<UsageStatsModelUsage>,
    /// Where the data comes from: the provider monitor interface or the local session
    /// aggregation. App Usage reads the local aggregation explicitly; Coding Plan reads the
    /// monitor of the current provider explicitly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<UsageStatsSource>,
    /// The provider of remote usage, used to show BigModel / Z.AI as the source.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub source_provider: zc_json::Maybe<UsageEntitlementProviderInfo>,
    /// The tool call dimension (only the BigModel tool-usage interface has it; the local
    /// aggregation leaves it out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<UsageStatsToolUsage>>,
}

/// The ranges of App Usage (the real statistics of the agent database).
pub const APP_USAGE_RANGES: [AppUsageRange; 3] = [
    UsageStatsRange::All,
    UsageStatsRange::Days7,
    UsageStatsRange::Days30,
];

/// The range of App Usage (`AppUsageRange`); the same values as [`APP_USAGE_RANGES`].
pub type AppUsageRange = UsageStatsRange;

/// The schema of the favorite model of App Usage.
pub fn app_usage_favorite_model_schema() -> Schema {
    object([
        ("modelId", string().nullable()),
        ("totalTokens", number()),
        ("share", number()),
    ])
}

/// The schema of the App Usage summary.
pub fn app_usage_summary_schema() -> Schema {
    object([
        ("totalTokens", number()),
        ("inputTokens", number()),
        ("outputTokens", number()),
        ("reasoningTokens", number()),
        ("cacheCreationTokens", number()),
        ("cacheReadTokens", number()),
        ("cacheHitRate", number()),
        ("totalSessions", number()),
        ("totalTurns", number()),
        ("toolCallCount", number()),
        ("toolErrorRate", number()),
        ("modelErrorRate", number()),
        ("avgTimeToFirstTokenMs", number().nullable()),
        ("avgTurnDurationMs", number().nullable()),
        ("activeDays", number()),
        ("currentStreakDays", number()),
        ("longestSessionMs", number()),
        ("longestStreakDays", number()),
        ("peakDayTokens", number()),
        (
            "favoriteModel",
            app_usage_favorite_model_schema().nullable(),
        ),
    ])
}

/// The schema of one heat map cell of App Usage.
pub fn app_usage_heatmap_cell_schema() -> Schema {
    object([
        ("date", string()),
        (
            "level",
            union(vec![
                literal(0),
                literal(1),
                literal(2),
                literal(3),
                literal(4),
            ]),
        ),
        ("totalTokens", number()),
        ("turnCount", number()),
        ("toolCallCount", number()),
    ])
}

/// The schema of one heat map week of App Usage.
pub fn app_usage_heatmap_week_schema() -> Schema {
    object([
        ("weekIndex", number()),
        ("days", array(app_usage_heatmap_cell_schema().nullable())),
    ])
}

/// The schema of the App Usage heat map.
pub fn app_usage_heatmap_schema() -> Schema {
    object([
        ("startDate", string().nullable()),
        ("endDate", string().nullable()),
        ("maxTokens", number()),
        ("weeks", array(app_usage_heatmap_week_schema())),
    ])
}

/// The schema of one model item of the App Usage daily series.
pub fn app_usage_daily_model_item_schema() -> Schema {
    object([("modelId", string().nullable()), ("totalTokens", number())])
}

/// The schema of one day of the App Usage daily model series.
pub fn app_usage_daily_model_usage_schema() -> Schema {
    object([
        ("date", string()),
        ("models", array(app_usage_daily_model_item_schema())),
    ])
}

/// The schema of the App Usage usage of one model.
pub fn app_usage_model_usage_schema() -> Schema {
    object([
        ("modelId", string().nullable()),
        ("totalTokens", number()),
        ("inputTokens", number()),
        ("outputTokens", number()),
        ("requestCount", number()),
        ("share", number()),
    ])
}

/// The schema of the App Usage usage of one tool.
pub fn app_usage_tool_usage_schema() -> Schema {
    object([
        ("toolName", string()),
        ("callCount", number()),
        ("errorCount", number()),
        ("errorRate", number()),
        ("avgDurationMs", number().nullable()),
    ])
}

/// The schema of the App Usage snapshot.
pub fn app_usage_snapshot_schema() -> Schema {
    object([
        ("range", enum_(&APP_USAGE_RANGES.map(AppUsageRange::as_str))),
        ("generatedAt", number()),
        ("timeZone", string()),
        ("source", literal("agent-db")),
        ("summary", app_usage_summary_schema()),
        ("heatmap", app_usage_heatmap_schema()),
        (
            "dailyModelUsage",
            array(app_usage_daily_model_usage_schema()),
        ),
        ("models", array(app_usage_model_usage_schema())),
        ("tools", array(app_usage_tool_usage_schema())),
    ])
}

/// The type inferred from [`app_usage_summary_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageSummary {
    /// Total tokens.
    pub total_tokens: f64,
    /// Input tokens.
    pub input_tokens: f64,
    /// Output tokens.
    pub output_tokens: f64,
    /// Reasoning tokens.
    pub reasoning_tokens: f64,
    /// Cache creation tokens.
    pub cache_creation_tokens: f64,
    /// Cache read tokens.
    pub cache_read_tokens: f64,
    /// The cache hit rate.
    pub cache_hit_rate: f64,
    /// Sessions.
    pub total_sessions: f64,
    /// Turns.
    pub total_turns: f64,
    /// Tool calls.
    pub tool_call_count: f64,
    /// The tool error rate.
    pub tool_error_rate: f64,
    /// The model error rate.
    pub model_error_rate: f64,
    /// The mean time to the first token.
    pub avg_time_to_first_token_ms: Option<f64>,
    /// The mean turn duration.
    pub avg_turn_duration_ms: Option<f64>,
    /// Active days.
    pub active_days: f64,
    /// The current streak.
    pub current_streak_days: f64,
    /// The longest session.
    pub longest_session_ms: f64,
    /// The longest streak.
    pub longest_streak_days: f64,
    /// The tokens of the busiest day.
    pub peak_day_tokens: f64,
    /// The most used model.
    pub favorite_model: Option<AppUsageFavoriteModel>,
}

/// The type inferred from [`app_usage_heatmap_cell_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageHeatmapCell {
    /// The date.
    pub date: String,
    /// The heat level, 0 to 4.
    pub level: u8,
    /// Total tokens.
    pub total_tokens: f64,
    /// Turns.
    pub turn_count: f64,
    /// Tool calls.
    pub tool_call_count: f64,
}

/// The type inferred from [`app_usage_heatmap_week_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageHeatmapWeek {
    /// The week number.
    pub week_index: f64,
    /// The days; `null` outside the range.
    pub days: Vec<Option<AppUsageHeatmapCell>>,
}

/// The type inferred from [`app_usage_heatmap_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageHeatmap {
    /// The first date.
    pub start_date: Option<String>,
    /// The last date.
    pub end_date: Option<String>,
    /// The highest day total.
    pub max_tokens: f64,
    /// The weeks.
    pub weeks: Vec<AppUsageHeatmapWeek>,
}

/// The type inferred from [`app_usage_daily_model_item_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageDailyModelItem {
    /// The model.
    pub model_id: Option<String>,
    /// Total tokens.
    pub total_tokens: f64,
}

/// The type inferred from [`app_usage_daily_model_usage_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageDailyModelUsage {
    /// The date.
    pub date: String,
    /// The models of the day.
    pub models: Vec<AppUsageDailyModelItem>,
}

/// The type inferred from [`app_usage_model_usage_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageModelUsage {
    /// The model.
    pub model_id: Option<String>,
    /// Total tokens.
    pub total_tokens: f64,
    /// Input tokens.
    pub input_tokens: f64,
    /// Output tokens.
    pub output_tokens: f64,
    /// Requests.
    pub request_count: f64,
    /// The share of all tokens.
    pub share: f64,
}

/// The type inferred from [`app_usage_tool_usage_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageToolUsage {
    /// The tool.
    pub tool_name: String,
    /// Calls.
    pub call_count: f64,
    /// Failed calls.
    pub error_count: f64,
    /// The error rate.
    pub error_rate: f64,
    /// The mean duration.
    pub avg_duration_ms: Option<f64>,
}

/// The type inferred from [`app_usage_favorite_model_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageFavoriteModel {
    /// The model.
    pub model_id: Option<String>,
    /// Total tokens.
    pub total_tokens: f64,
    /// The share of all tokens.
    pub share: f64,
}

crate::wire_string_enum! {
    /// The source of an App Usage snapshot (always the agent database).
    pub enum AppUsageSource {
        /// The agent database.
        AgentDb = "agent-db",
    }
}

/// The type inferred from [`app_usage_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageSnapshot {
    /// The range.
    pub range: AppUsageRange,
    /// When the snapshot was made (milliseconds).
    pub generated_at: f64,
    /// The time zone of the buckets.
    pub time_zone: String,
    /// Always `agent-db`.
    pub source: AppUsageSource,
    /// The summary.
    pub summary: AppUsageSummary,
    /// The heat map.
    pub heatmap: AppUsageHeatmap,
    /// The daily usage per model.
    pub daily_model_usage: Vec<AppUsageDailyModelUsage>,
    /// The usage per model.
    pub models: Vec<AppUsageModelUsage>,
    /// The usage per tool.
    pub tools: Vec<AppUsageToolUsage>,
}

/// An App Usage request (`AppUsageRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsageRequest {
    /// The range.
    pub range: AppUsageRange,
    /// The time zone of the caller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
}

/// A Coding Plan usage snapshot (`CodingPlanUsageSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanUsageSnapshot {
    /// The range.
    pub range: CodingPlanUsageRange,
    /// The first date of the range.
    pub range_start_date: String,
    /// The last date of the range.
    pub range_end_date: String,
    /// When the snapshot was made (milliseconds).
    pub generated_at: i64,
    /// The provider of the data.
    pub source_provider: UsageEntitlementProviderInfo,
    /// The quota.
    pub quota: Option<UsageQuotaSnapshot>,
    /// The activity.
    pub activity: CodingPlanActivitySnapshot,
    /// The usage detail.
    pub detail: CodingPlanUsageDetailSnapshot,
    /// The model usage.
    pub model_usage: CodingPlanModelUsageSnapshot,
    /// The tool usage.
    pub tool_usage: CodingPlanToolUsageSnapshot,
    /// The service health.
    pub health: CodingPlanHealthSnapshot,
}

/// The Coding Plan activity (`CodingPlanActivitySnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanActivitySnapshot {
    /// The summary.
    pub summary: CodingPlanActivitySummary,
    /// The heat map.
    pub heatmap: AppUsageHeatmap,
}

/// The Coding Plan activity summary (`CodingPlanActivitySummary`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanActivitySummary {
    /// Total tokens.
    pub total_tokens: u64,
    /// The tokens of the busiest day.
    pub peak_daily_tokens: u64,
    /// The busiest day.
    pub peak_daily_tokens_date: Option<String>,
    /// The total usage duration.
    pub total_usage_duration_ms: u64,
    /// The current streak.
    pub current_streak_days: u64,
    /// The longest streak.
    pub longest_streak_days: u64,
    /// The most used model.
    pub favorite_model_name: Option<String>,
}

/// The Coding Plan usage detail (`CodingPlanUsageDetailSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanUsageDetailSnapshot {
    /// The model calls.
    pub model: CodingPlanUsageDetailSummary,
    /// The tool calls.
    pub tool: CodingPlanUsageDetailSummary,
}

/// One Coding Plan usage detail summary (`CodingPlanUsageDetailSummary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanUsageDetailSummary {
    /// The cache hit rate.
    pub cache_hit_rate: Option<f64>,
    /// The trend of the cache hit rate.
    pub cache_hit_rate_trend: Option<f64>,
    /// Total credits.
    pub total_credits: f64,
    /// The trend of the total credits.
    pub total_credits_trend: Option<f64>,
    /// Mean credits per day.
    pub average_daily_credits: f64,
    /// The trend of the mean credits per day.
    pub average_daily_credits_trend: Option<f64>,
}

/// The Coding Plan model usage (`CodingPlanModelUsageSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanModelUsageSnapshot {
    /// The bucket labels.
    pub x_time: Vec<String>,
    /// The bucket size.
    pub granularity: CodingPlanUsageGranularity,
    /// Model calls.
    pub total_model_call_count: u64,
    /// Total tokens.
    pub total_tokens_usage: u64,
    /// The series per model.
    pub model_data_list: Vec<CodingPlanModelData>,
    /// The totals per model.
    pub model_summary_list: Vec<CodingPlanModelSummary>,
}

/// The series of one model (`CodingPlanModelData`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanModelData {
    /// The model.
    pub model_name: String,
    /// The sort position.
    pub sort_order: i64,
    /// Tokens per bucket.
    pub tokens_usage: Vec<f64>,
    /// Credits per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits_usage: Option<Vec<f64>>,
    /// Cached input tokens per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens_usage: Option<Vec<f64>>,
    /// Uncached input tokens per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncached_input_tokens_usage: Option<Vec<f64>>,
    /// Output tokens per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens_usage: Option<Vec<f64>>,
    /// Cached input credits per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input_credits_usage: Option<Vec<f64>>,
    /// Uncached input credits per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncached_input_credits_usage: Option<Vec<f64>>,
    /// Output credits per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_credits_usage: Option<Vec<f64>>,
    /// Total tokens.
    pub total_tokens: f64,
    /// Total credits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_credits: Option<f64>,
}

/// The totals of one model (`CodingPlanModelSummary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanModelSummary {
    /// The model.
    pub model_name: String,
    /// Total tokens.
    pub total_tokens: f64,
    /// Total credits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_credits: Option<f64>,
    /// The sort position.
    pub sort_order: i64,
}

/// The Coding Plan tool usage (`CodingPlanToolUsageSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanToolUsageSnapshot {
    /// The bucket labels.
    pub x_time: Vec<String>,
    /// The bucket size.
    pub granularity: CodingPlanUsageGranularity,
    /// The series per tool.
    pub tool_data_list: Vec<CodingPlanToolData>,
    /// The totals per tool.
    pub tool_summary_list: Vec<CodingPlanToolSummary>,
}

/// The series of one tool (`CodingPlanToolData`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanToolData {
    /// The tool code.
    pub tool_code: String,
    /// The tool name.
    pub tool_name: String,
    /// The sort position.
    pub sort_order: i64,
    /// Calls per bucket.
    pub usage_count: Vec<f64>,
    /// Credits per bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits_usage: Option<Vec<f64>>,
    /// Total calls.
    pub total_usage_count: f64,
    /// Total credits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_credits: Option<f64>,
}

/// The totals of one tool (`CodingPlanToolSummary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanToolSummary {
    /// The tool code.
    pub tool_code: String,
    /// The tool name.
    pub tool_name: String,
    /// Total calls.
    pub total_usage_count: f64,
    /// Total credits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_credits: Option<f64>,
    /// The sort position.
    pub sort_order: i64,
}

/// The Coding Plan service health (`CodingPlanHealthSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanHealthSnapshot {
    /// The bucket labels.
    pub x_time: Vec<String>,
    /// The Pro/Max decode speed per bucket.
    pub pro_max_decode_speed: Vec<f64>,
    /// The Lite decode speed per bucket.
    pub lite_decode_speed: Vec<f64>,
}

/// The calls of one tool (`UsageStatsToolUsage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsToolUsage {
    /// The internal tool code: search-prime / web-reader / zread / search-mcp and so on.
    pub tool_code: String,
    /// The human-readable name for display.
    pub display_name: String,
    /// Total calls.
    pub total_calls: u64,
    /// Calls per day, as long as `daily`, for the trend chart.
    pub daily_calls: Vec<u64>,
}

/// The usage statistics summary (`UsageStatsSummary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsSummary {
    /// Sessions.
    pub total_sessions: u64,
    /// Messages.
    pub total_messages: u64,
    /// Characters.
    pub total_characters: u64,
    /// Estimated tokens.
    pub total_estimated_tokens: u64,
    /// Active days.
    pub active_days: u64,
    /// The busiest day.
    pub most_active_day: Option<UsageStatsDaySummary>,
    /// The most used model.
    pub favorite_model: Option<UsageStatsFavoriteModel>,
    /// The longest session.
    pub longest_session_ms: u64,
    /// The longest streak.
    pub longest_streak_days: u64,
    /// The current streak.
    pub current_streak_days: u64,
    /// The first active date.
    pub first_activity_date: Option<String>,
    /// The last active date.
    pub last_activity_date: Option<String>,
    /// The busiest hour.
    pub peak_hour: Option<UsageStatsPeakHour>,
}

/// The busiest hour (`UsageStatsPeakHour`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsPeakHour {
    /// The hour, 0 to 23.
    pub hour: u8,
    /// Estimated tokens.
    pub total_estimated_tokens: u64,
    /// Messages.
    pub message_count: u64,
}

/// The most used model (`UsageStatsFavoriteModel`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsFavoriteModel {
    /// The model.
    pub model_id: Option<String>,
    /// Characters.
    pub total_characters: u64,
    /// Estimated tokens.
    pub total_estimated_tokens: u64,
    /// The share of all characters.
    pub share: f64,
}

/// The statistics of one day (`UsageStatsDaySummary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsDaySummary {
    /// The date.
    pub date: String,
    /// The display label.
    pub label: String,
    /// Characters.
    pub total_characters: u64,
    /// Estimated tokens.
    pub total_estimated_tokens: u64,
    /// Sessions.
    pub session_count: u64,
    /// Messages.
    pub message_count: u64,
    /// The activity score.
    pub activity_score: f64,
}

/// The heat map of the local statistics (`UsageStatsHeatmap`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsHeatmap {
    /// The first date.
    pub start_date: Option<String>,
    /// The last date.
    pub end_date: Option<String>,
    /// The highest activity score.
    pub max_activity_score: f64,
    /// The weeks.
    pub weeks: Vec<UsageStatsHeatmapWeek>,
    /// The month labels.
    pub month_labels: Vec<UsageStatsHeatmapMonthLabel>,
}

/// One heat map week (`UsageStatsHeatmapWeek`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsHeatmapWeek {
    /// The week number.
    pub week_index: u64,
    /// The days; `null` outside the range.
    pub days: Vec<Option<UsageStatsHeatmapCell>>,
}

/// One heat map month label (`UsageStatsHeatmapMonthLabel`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsHeatmapMonthLabel {
    /// The week the label stands over.
    pub week_index: u64,
    /// The date.
    pub date: String,
}

/// One heat map cell (`UsageStatsHeatmapCell`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsHeatmapCell {
    /// The date.
    pub date: String,
    /// The heat level, 0 to 4.
    pub level: u8,
    /// Characters.
    pub total_characters: u64,
    /// Estimated tokens.
    pub total_estimated_tokens: u64,
    /// Sessions.
    pub session_count: u64,
    /// Messages.
    pub message_count: u64,
    /// The activity score.
    pub activity_score: f64,
}

/// The usage of one model (`UsageStatsModelUsage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsModelUsage {
    /// The model.
    pub model_id: Option<String>,
    /// Characters.
    pub total_characters: u64,
    /// Estimated tokens.
    pub total_estimated_tokens: u64,
    /// Input characters.
    pub input_characters: u64,
    /// Estimated input tokens.
    pub input_estimated_tokens: u64,
    /// Output characters.
    pub output_characters: u64,
    /// Estimated output tokens.
    pub output_estimated_tokens: u64,
    /// Sessions.
    pub session_count: u64,
    /// Messages.
    pub message_count: u64,
    /// The share of all characters.
    pub share: f64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn snapshot() -> serde_json::Value {
        json!({
            "range": "7d",
            "generatedAt": 1,
            "timeZone": "UTC",
            "source": "agent-db",
            "summary": {
                "totalTokens": 10, "inputTokens": 6, "outputTokens": 4, "reasoningTokens": 0,
                "cacheCreationTokens": 0, "cacheReadTokens": 2, "cacheHitRate": 0.5,
                "totalSessions": 1, "totalTurns": 2, "toolCallCount": 3, "toolErrorRate": 0,
                "modelErrorRate": 0, "avgTimeToFirstTokenMs": null, "avgTurnDurationMs": 12.5,
                "activeDays": 1, "currentStreakDays": 1, "longestSessionMs": 5,
                "longestStreakDays": 1, "peakDayTokens": 10,
                "favoriteModel": {"modelId": null, "totalTokens": 10, "share": 1}
            },
            "heatmap": {
                "startDate": "2026-11-01", "endDate": null, "maxTokens": 10,
                "weeks": [{"weekIndex": 0, "days": [null, {
                    "date": "2026-11-02", "level": 4, "totalTokens": 10, "turnCount": 2,
                    "toolCallCount": 3
                }]}]
            },
            "dailyModelUsage": [{"date": "2026-11-02", "models": [{"modelId": "m", "totalTokens": 10}]}],
            "models": [{
                "modelId": "m", "totalTokens": 10, "inputTokens": 6, "outputTokens": 4,
                "requestCount": 2, "share": 1
            }],
            "tools": [{
                "toolName": "Bash", "callCount": 3, "errorCount": 0, "errorRate": 0,
                "avgDurationMs": null
            }]
        })
    }

    #[test]
    fn the_app_usage_snapshot_round_trips() {
        let input = snapshot();
        let parsed = app_usage_snapshot_schema()
            .parse(&input)
            .expect("a valid snapshot");
        let typed: AppUsageSnapshot = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.range, UsageStatsRange::Days7);
        assert_eq!(
            typed.heatmap.weeks[0].days[1].as_ref().map(|d| d.level),
            Some(4)
        );
        let back = serde_json::to_value(&typed).expect("serialises");
        let keys = |value: &serde_json::Value| -> Vec<String> {
            value
                .as_object()
                .map(|map| map.keys().cloned().collect())
                .unwrap_or_default()
        };
        assert_eq!(keys(&back), keys(&input));
        assert_eq!(keys(&back["summary"]), keys(&input["summary"]));
        let again: AppUsageSnapshot = serde_json::from_value(back).expect("reads back");
        assert_eq!(again, typed);
    }

    #[test]
    fn the_app_usage_snapshot_rejects_bad_literals() {
        let mut input = snapshot();
        input["source"] = json!("local");
        assert!(!app_usage_snapshot_schema().safe_parse(&input).success);
        let mut input = snapshot();
        input["range"] = json!("today");
        assert!(!app_usage_snapshot_schema().safe_parse(&input).success);
        let mut input = snapshot();
        input["heatmap"]["weeks"][0]["days"][1]["level"] = json!(5);
        assert!(!app_usage_snapshot_schema().safe_parse(&input).success);
        assert_eq!(
            APP_USAGE_RANGES.map(AppUsageRange::as_str),
            ["all", "7d", "30d"]
        );
    }

    #[test]
    fn request_shapes_use_the_wire_names() {
        let request = UsageStatsRequest {
            range: UsageStatsRange::All,
            data_source: Some(UsageStatsDataSource::Monitor),
            preferred_provider_id: None,
            account_access: None,
            require_preferred_provider: Some(true),
            allow_env_api_key: None,
            time_zone: None,
        };
        assert_eq!(
            serde_json::to_string(&request).expect("serialises"),
            r#"{"range":"all","dataSource":"monitor","requirePreferredProvider":true}"#
        );
        let request: CodingPlanUsageRequest = serde_json::from_value(json!({
            "range": "custom", "customStartDate": null, "preferredProviderId": "p",
            "accountAccess": {
                "type": "zhipu-account", "accountType": "zai", "mode": "highspeed",
                "entitled": true
            }
        }))
        .expect("a request");
        assert!(request.custom_start_date.is_null());
        assert!(request.custom_end_date.is_absent());
        assert!(matches!(
            request.account_access,
            UsageAccountAccess::Provider(_)
        ));
    }
}
