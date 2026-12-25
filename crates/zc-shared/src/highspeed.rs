//! Port of `packages/shared/src/highspeed.ts` (a Z.ai account feature: the highspeed card):
//! data shapes only.
//!
//! docs/PORTING.md section 7 and the lane brief keep no behaviour of Z.ai account features: the
//! constants, the wire schemas and the types other files or the message data need are here; the
//! provider id helpers (`resolveHighspeedProviderId`, `isHighspeedProviderId`,
//! `resolveHighspeedDrawProviderId`) and the private lookup map behind them are not ported.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, literal, number, object, string};

use super::model_execution::{
    ModelExecutionSelectionFallback, ModelExecutionSelectionFallbackReason,
    model_execution_selection_fallback_reason_schema,
};
use super::model_selection::ModelSelection;

/// The business error code the acceleration gateway returns when the card expires during a
/// turn (HTTP 400, provider_code=3402). See docs/highspeed/highspeed-card-spec.md: on it the
/// context is kept and the turn finishes on the original model.
pub const HIGHSPEED_CARD_EXPIRED_PROVIDER_ERROR_CODE: &str = "3402";

/// The hidden built-in providers of the highspeed card per account family
/// (`HIGHSPEED_PROVIDER_IDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighspeedProviderIds {
    /// `"account:zai-highspeed-card"`
    pub zai: &'static str,
    /// `"account:bigmodel-highspeed-card"`
    pub bigmodel: &'static str,
}

/// The hidden built-in providers of the highspeed card; endpoints and model lists come from the
/// ZCode built-in provider config (config/provider/zcode-builtin.json), only the ids referenced
/// across layers live here. Split by account family like off-peak: a card draws on the coding
/// plan entitlement of the current account and never migrates silently across families.
pub const HIGHSPEED_PROVIDER_IDS: HighspeedProviderIds = HighspeedProviderIds {
    zai: "account:zai-highspeed-card",
    bigmodel: "account:bigmodel-highspeed-card",
};

/// The provider contract values of the draw body (`HIGHSPEED_DRAW_PROVIDER_IDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighspeedDrawProviderIds {
    /// `"builtin:zai-coding-plan"`
    pub zai: &'static str,
    /// `"builtin:bigmodel-coding-plan"`
    pub bigmodel: &'static str,
}

/// The provider contract values of the draw body: the server highspeed whitelist knows only the
/// builtin coding plan identities (confirmed with the server on 2026-09-17; the "zai" of the
/// design document example is an abbreviation, not a live value). Start plan, off-peak, API key
/// and custom providers are not whitelisted and must resolve to null and fall back, never be
/// mapped and sent.
pub const HIGHSPEED_DRAW_PROVIDER_IDS: HighspeedDrawProviderIds = HighspeedDrawProviderIds {
    zai: "builtin:zai-coding-plan",
    bigmodel: "builtin:bigmodel-coding-plan",
};

/// A card of the server API.
pub fn highspeed_card_schema() -> Schema {
    object([
        ("card_id", string().min(1)),
        ("task_id", string().min(1)),
        ("provider", string().min(1)),
        ("model", string().min(1)),
        ("issued_at", number().int().nonnegative()),
        ("expires_at", number().int().nonnegative()),
    ])
}

/// The protocol-level card snapshot written into message.data. The version field keeps later
/// extensions able to read old messages leniently.
pub fn highspeed_message_meta_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("cardId", string().min(1)),
        ("taskId", string().min(1)),
        ("provider", string().min(1)),
        ("model", string().min(1)),
        ("issuedAt", number().int().nonnegative()),
        ("expiresAt", number().int().nonnegative()),
        ("regularTps", number().positive().optional()),
        ("outputTokens", number().int().nonnegative().optional()),
        ("durationMs", number().nonnegative().optional()),
        ("highspeedTps", number().positive().optional()),
        ("savedDurationMs", number().nonnegative().optional()),
        ("modelDurationMs", number().nonnegative().optional()),
        ("toolDurationMs", number().nonnegative().optional()),
        ("otherDurationMs", number().nonnegative().optional()),
        ("fallbackAt", number().int().nonnegative().optional()),
        (
            "fallbackReason",
            model_execution_selection_fallback_reason_schema().optional(),
        ),
    ])
    .strict()
}

/// The body of a draw request.
pub fn highspeed_draw_request_schema() -> Schema {
    object([
        ("task_id", string().min(1)),
        ("provider", string().min(1)),
        ("model", string().min(1)),
    ])
}

/// The answer to a draw request.
pub fn highspeed_draw_response_schema() -> Schema {
    object([
        ("code", number().int()),
        ("msg", string()),
        (
            "data",
            object([
                ("card", highspeed_card_schema().nullable()),
                ("next_draw_at", number().int().nonnegative()),
            ]),
        ),
    ])
}

/// The answer to a healthy usage request.
pub fn highspeed_healthy_response_schema() -> Schema {
    object([
        ("code", number().int()),
        ("msg", string()),
        (
            "data",
            object([
                ("card_id", string().min(1)),
                ("prompt_tokens", number().int().nonnegative()),
                ("completion_tokens", number().int().nonnegative()),
                ("duration_seconds", number().int().nonnegative()),
            ]),
        ),
    ])
}

/// The type inferred from [`highspeed_card_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighspeedCardApi {
    /// The card.
    pub card_id: String,
    /// The task.
    pub task_id: String,
    /// The provider.
    pub provider: String,
    /// The model.
    pub model: String,
    /// When it was issued.
    pub issued_at: u64,
    /// When it expires.
    pub expires_at: u64,
}

/// The type inferred from [`highspeed_message_meta_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedMessageMeta {
    /// Always 1.
    pub schema_version: i64,
    /// The card.
    pub card_id: String,
    /// The task.
    pub task_id: String,
    /// The provider.
    pub provider: String,
    /// The model.
    pub model: String,
    /// When the card was issued.
    pub issued_at: u64,
    /// When it expires.
    pub expires_at: u64,
    /// The regular decode TPS sampled when the turn was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regular_tps: Option<f64>,
    /// Output tokens of the finished turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    /// Duration of the finished turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    /// The card-level average completion TPS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed_tps: Option<f64>,
    /// The time saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_duration_ms: Option<f64>,
    /// Model time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_duration_ms: Option<f64>,
    /// Tool time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_duration_ms: Option<f64>,
    /// Other time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_duration_ms: Option<f64>,
    /// When the turn fell back to the regular model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_at: Option<u64>,
    /// Why it fell back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<ModelExecutionSelectionFallbackReason>,
}

/// The type inferred from [`highspeed_draw_request_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighspeedDrawRequest {
    /// The task.
    pub task_id: String,
    /// The whitelisted provider.
    pub provider: String,
    /// The model.
    pub model: String,
}

/// The `data` of a draw response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighspeedDrawResponseData {
    /// The card, `null` on a miss.
    pub card: Option<HighspeedCardApi>,
    /// When the next draw is allowed.
    pub next_draw_at: u64,
}

/// The type inferred from [`highspeed_draw_response_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighspeedDrawResponse {
    /// The business code.
    pub code: i64,
    /// The message.
    pub msg: String,
    /// The data.
    pub data: HighspeedDrawResponseData,
}

/// The `data` of a healthy usage response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighspeedHealthyResponseData {
    /// The card.
    pub card_id: String,
    /// Prompt tokens.
    pub prompt_tokens: u64,
    /// Completion tokens.
    pub completion_tokens: u64,
    /// Duration in seconds.
    pub duration_seconds: u64,
}

/// The type inferred from [`highspeed_healthy_response_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighspeedHealthyResponse {
    /// The business code.
    pub code: i64,
    /// The message.
    pub msg: String,
    /// The data.
    pub data: HighspeedHealthyResponseData,
}

/// The usage of a card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedCardUsage {
    /// The card.
    pub card_id: String,
    /// Prompt tokens.
    pub prompt_tokens: u64,
    /// Completion tokens.
    pub completion_tokens: u64,
    /// Duration in seconds.
    pub duration_seconds: u64,
}

/// A card snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedCardSnapshot {
    /// The card.
    pub card_id: String,
    /// The task.
    pub task_id: String,
    /// The provider.
    pub provider: String,
    /// The model.
    pub model: String,
    /// When it was issued.
    pub issued_at: i64,
    /// When it expires.
    pub expires_at: i64,
    /// The regular decode TPS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regular_tps: Option<f64>,
}

/// Why a turn is not accelerated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HighspeedPrepareFallbackReason {
    /// `"automation"`
    Automation,
    /// `"cooldown"`
    Cooldown,
    /// `"draw-miss"`
    DrawMiss,
    /// `"draw-timeout"`
    DrawTimeout,
    /// `"expired"`
    Expired,
    /// `"foreign-card"`
    ForeignCard,
    /// `"no-coding-plan"`
    NoCodingPlan,
    /// `"unavailable"`
    Unavailable,
}

/// The parameters of preparing a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedPrepareTurnParams {
    /// The task.
    pub task_id: String,
    /// The provider id of the session's model selection (resolved to the whitelist value by
    /// the service layer before sending).
    pub provider_id: String,
    /// The session's current model.
    pub model: String,
    /// The session's current reasoning level (omitted when the model has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_level: Option<String>,
    /// Set only when an automation dispatched this turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation_id: Option<String>,
    /// How long to wait for a draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_budget_ms: Option<i64>,
}

/// The dynamic credentials of an accelerated turn. Their debug text says of the API key only that
/// it is there, and names the values of the headers by their lengths.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedRequestAuth {
    /// The API key.
    pub api_key: String,
    /// Extra headers.
    pub headers: BTreeMap<String, String>,
}

impl std::fmt::Debug for HighspeedRequestAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let headers = super::model_execution::HeaderLengths(&self.headers);
        f.debug_struct("HighspeedRequestAuth")
            .field("api_key", &"present")
            .field("headers", &headers)
            .finish()
    }
}

/// The execution material of one accelerated turn: which model this turn uses and the dynamic
/// credentials of this execution; no provider definitions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedTurnExecution {
    /// The model selection.
    pub model_selection: ModelSelection,
    /// The credentials.
    pub request_auth: HighspeedRequestAuth,
    /// The fallback to the original model.
    pub selection_fallback: ModelExecutionSelectionFallback,
}

/// The result of preparing a turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum HighspeedPrepareTurnResult {
    /// `kind: "accelerated"`
    #[serde(rename = "accelerated")]
    Accelerated {
        /// The card.
        card: HighspeedCardSnapshot,
        /// When the next draw is allowed.
        next_draw_at: i64,
        /// The execution material (absent in the mock).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        execution: Option<Box<HighspeedTurnExecution>>,
    },
    /// `kind: "fallback"`
    #[serde(rename = "fallback")]
    Fallback {
        /// Why.
        reason: HighspeedPrepareFallbackReason,
        /// The card.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<HighspeedCardSnapshot>,
        /// When the next draw is allowed.
        next_draw_at: Option<i64>,
    },
}

/// A snapshot of the highspeed service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedServiceSnapshot {
    /// The card.
    pub card: Option<HighspeedCardSnapshot>,
    /// When the next draw is allowed.
    pub next_draw_at: Option<i64>,
    /// Whether a draw is running.
    pub drawing: bool,
}

/// The scenarios of the highspeed mock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HighspeedMockScenario {
    /// `"hit-fast"`
    HitFast,
    /// `"miss"`
    Miss,
    /// `"hit-after-timeout"`
    HitAfterTimeout,
    /// `"hit-invalid-model"`
    HitInvalidModel,
    /// `"hit-queue-edit"`
    HitQueueEdit,
    /// `"existing-foreign-task-card"`
    ExistingForeignTaskCard,
    /// `"expired-card"`
    ExpiredCard,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn message_meta_and_draw_response_round_trip() {
        let meta = json!({
            "schemaVersion": 1, "cardId": "c", "taskId": "t", "provider": "p", "model": "m",
            "issuedAt": 1, "expiresAt": 2, "regularTps": 30.5, "fallbackAt": 3,
            "fallbackReason": "highspeed_card_expired"
        });
        let parsed = highspeed_message_meta_schema().parse(&meta).expect("valid");
        let typed: HighspeedMessageMeta =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let response = json!({"code": 200, "msg": "ok", "data": {"card": null, "next_draw_at": 5}});
        let parsed = highspeed_draw_response_schema()
            .parse(&response)
            .expect("valid");
        let typed: HighspeedDrawResponse =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert_eq!(
            HIGHSPEED_PROVIDER_IDS.bigmodel,
            "account:bigmodel-highspeed-card"
        );
        assert_eq!(HIGHSPEED_DRAW_PROVIDER_IDS.zai, "builtin:zai-coding-plan");
    }

    /// No original has this text: a failure names the case, never the invented secret.
    #[test]
    fn the_debug_texts_of_a_highspeed_auth_hold_no_secret() {
        let execution: HighspeedTurnExecution = serde_json::from_value(json!({
            "modelSelection": {"providerId": "p", "modelId": "m"},
            "requestAuth": {
                "apiKey": "invented-key",
                "headers": {"x-invented": "invented-header"}
            },
            "selectionFallback": {
                "providerId": "p",
                "rules": [{"reason": "highspeed_card_expired", "providerErrorCode": "1"}],
                "target": {"providerId": "p", "modelId": "m"}
            }
        }))
        .expect("an execution");
        let bare = format!("{:?}", execution.request_auth);
        let held = format!("{execution:?}");
        let expected = "HighspeedRequestAuth { api_key: \"present\", \
                        headers: {\"x-invented\": 15 bytes} }";
        let cases = [
            ("the key", !bare.contains("invented-key")),
            ("a header's value", !bare.contains("invented-header")),
            ("the key in its holder", !held.contains("invented-key")),
            (
                "the header in its holder",
                !held.contains("invented-header"),
            ),
            ("the whole text", bare == expected),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}
