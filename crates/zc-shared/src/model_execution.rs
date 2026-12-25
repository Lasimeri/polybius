//! Port of `packages/shared/src/model-execution.ts`: the execution constraints of one model
//! execution.
//!
//! `requestAuth.headers` (a record) is a `BTreeMap`: header names are looked up, their order is
//! not shown anywhere.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use zc_regex::JsRegex;
use zc_schema::{Schema, array, enum_, literal, object, record, string};

use super::model_selection::{ModelSelection, model_selection_schema};

/// Why an execution selection falls back to the session selection. The initiator declares it in
/// the selectionFallback rules; the CLI only passes the reason of the matching rule through and
/// does not interpret provider error codes itself.
pub fn model_execution_selection_fallback_reason_schema() -> Schema {
    enum_(&[
        "highspeed_card_expired",
        "highspeed_request_failed",
        "highspeed_selection_unavailable",
    ])
}

fn account_scope_regex() -> JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            JsRegex::new("^[a-f0-9]{64}$", "").expect("the account scope pattern is valid")
        })
        .clone()
}

/// The execution constraints shared by sending text and attachments; credentials belong to the
/// single execution and never enter the session configuration.
pub fn model_execution_schema() -> Schema {
    object([
        ("memoryExtraction", literal("skip").optional()),
        ("selectionScope", literal("execution")),
        (
            "offPeak",
            object([
                ("executionId", string().min(1)),
                ("ticketId", string().min(1)),
                ("providerErrorCode", string().min(1)),
            ])
            .strict()
            .optional(),
        ),
        (
            "requestAuth",
            object([
                ("apiKey", string().min(1).optional()),
                ("apiKeyId", string().trim().min(1).optional()),
                (
                    "accountScope",
                    string().regex(account_scope_regex()).optional(),
                ),
                (
                    "headers",
                    record(string().min(1), string().min(1)).optional(),
                ),
            ])
            .strict()
            .optional(),
        ),
        (
            "subagents",
            object([
                ("foregroundModel", literal("submission")),
                ("background", enum_(&["deny", "allow"])),
            ])
            .strict()
            .optional(),
        ),
        // When the selection of this execution fails, fall back to the original model within the
        // same turn and finish instead of failing the whole turn. The initiator declares the
        // trigger: `providerId` matches only the provider the execution selection of this turn
        // points at; `rules` match in declaration order and the first match decides the reason;
        // an absent `providerErrorCode` means any failure of that provider (except user
        // cancellation and context overflow). The CLI hard-codes no provider id prefix, model
        // name or error text. The fallback target is `target` first (the submitted selection when
        // the initiator drew the card, i.e. the session's original model), then the resident
        // runtime session selection copied before this turn was admitted: admitting a user
        // message binds the ordinary submitted selection, but the resident selection lives only
        // in runtime memory and may be unbound in a cold-recovery race, so the initiator must
        // declare `target` (docs/highspeed/highspeed-card-spec.md section 2.2).
        (
            "selectionFallback",
            object([
                ("providerId", string().min(1)),
                (
                    "rules",
                    array(
                        object([
                            ("reason", model_execution_selection_fallback_reason_schema()),
                            ("providerErrorCode", string().min(1).optional()),
                        ])
                        .strict(),
                    )
                    .min(1),
                ),
                ("target", model_selection_schema().optional()),
            ])
            .strict()
            .optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`model_execution_selection_fallback_reason_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelExecutionSelectionFallbackReason {
    /// `"highspeed_card_expired"`
    HighspeedCardExpired,
    /// `"highspeed_request_failed"`
    HighspeedRequestFailed,
    /// `"highspeed_selection_unavailable"`
    HighspeedSelectionUnavailable,
}

/// The literal `memoryExtraction: "skip"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelExecutionMemoryExtraction {
    /// `"skip"`
    #[default]
    #[serde(rename = "skip")]
    Skip,
}

/// The literal `selectionScope: "execution"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelExecutionSelectionScope {
    /// `"execution"`
    #[default]
    #[serde(rename = "execution")]
    Execution,
}

/// The off-peak execution this execution belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelExecutionOffPeak {
    /// The off-peak execution.
    pub execution_id: String,
    /// The ticket.
    pub ticket_id: String,
    /// The provider error code that marks the off-peak window.
    pub provider_error_code: String,
}

/// The names of headers with the length of each value, for a debug text.
pub(super) struct HeaderLengths<'a>(pub(super) &'a BTreeMap<String, String>);

impl std::fmt::Debug for HeaderLengths<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut map = f.debug_map();
        for (name, value) in self.0 {
            map.entry(name, &format_args!("{} bytes", value.len()));
        }
        map.finish()
    }
}

/// The per-execution request credentials. Their debug text says of the API key only whether it
/// is there, and names the values of the headers by their lengths.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelExecutionRequestAuth {
    /// The API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// The id of the API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_id: Option<String>,
    /// The account scope (64 lower-case hex digits).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_scope: Option<String>,
    /// Extra request headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
}

impl std::fmt::Debug for ModelExecutionRequestAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelExecutionRequestAuth")
            .field("api_key", &super::remote_target::presence(&self.api_key))
            .field("api_key_id", &self.api_key_id)
            .field("account_scope", &self.account_scope)
            .field("headers", &self.headers.as_ref().map(HeaderLengths))
            .finish()
    }
}

/// The literal `foregroundModel: "submission"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelExecutionForegroundModel {
    /// `"submission"`
    #[default]
    #[serde(rename = "submission")]
    Submission,
}

/// Whether background subagents are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelExecutionBackgroundSubagents {
    /// `"deny"`
    Deny,
    /// `"allow"`
    Allow,
}

/// The subagent constraints of the execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelExecutionSubagents {
    /// Foreground subagents use the submitted model.
    pub foreground_model: ModelExecutionForegroundModel,
    /// Whether background subagents are allowed.
    pub background: ModelExecutionBackgroundSubagents,
}

/// One fallback rule (`ModelExecutionSelectionFallback["rules"][number]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelExecutionSelectionFallbackRule {
    /// The reason reported when the rule matches.
    pub reason: ModelExecutionSelectionFallbackReason,
    /// The provider error code the rule matches; absent means any failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_error_code: Option<String>,
}

/// The fallback of a failing execution selection
/// (`NonNullable<ModelExecution["selectionFallback"]>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelExecutionSelectionFallback {
    /// The provider the rules apply to.
    pub provider_id: String,
    /// The rules, in matching order (at least one).
    pub rules: Vec<ModelExecutionSelectionFallbackRule>,
    /// The selection to fall back to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ModelSelection>,
}

/// The type inferred from [`model_execution_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelExecution {
    /// `"skip"` skips memory extraction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_extraction: Option<ModelExecutionMemoryExtraction>,
    /// Always `"execution"`.
    pub selection_scope: ModelExecutionSelectionScope,
    /// The off-peak execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_peak: Option<ModelExecutionOffPeak>,
    /// The per-execution credentials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_auth: Option<ModelExecutionRequestAuth>,
    /// The subagent constraints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<ModelExecutionSubagents>,
    /// The fallback of a failing selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_fallback: Option<ModelExecutionSelectionFallback>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From test/offPeakExecution.test.ts (the model execution case).
    #[test]
    fn accepts_an_off_peak_execution_with_subagents() {
        let value = json!({
            "selectionScope": "execution",
            "offPeak": {"executionId": "run", "ticketId": "ticket", "providerErrorCode": "3102"},
            "subagents": {"foregroundModel": "submission", "background": "allow"}
        });
        let parsed = model_execution_schema().parse(&value).expect("valid");
        let typed: ModelExecution = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }

    #[test]
    fn full_execution_round_trips_and_rejects_bad_fields() {
        let value = json!({
            "memoryExtraction": "skip",
            "selectionScope": "execution",
            "requestAuth": {
                "apiKey": "k", "apiKeyId": "id", "accountScope": "a".repeat(64),
                "headers": {"x-a": "1"}
            },
            "selectionFallback": {
                "providerId": "p",
                "rules": [{"reason": "highspeed_card_expired", "providerErrorCode": "1"}],
                "target": {"providerId": "p", "modelId": "m"}
            }
        });
        let parsed = model_execution_schema().parse(&value).expect("valid");
        let typed: ModelExecution = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let mut bad_scope = value.clone();
        bad_scope["requestAuth"]["accountScope"] = json!("A".repeat(64));
        let mut no_rules = value.clone();
        no_rules["selectionFallback"]["rules"] = json!([]);
        let mut wrong_scope = value;
        wrong_scope["selectionScope"] = json!("session");
        for bad in [bad_scope, no_rules, wrong_scope] {
            assert!(!model_execution_schema().safe_parse(&bad).success);
        }
    }

    /// No original has this text: a failure names the case, never the invented secret.
    #[test]
    fn the_debug_texts_of_an_execution_auth_hold_no_secret() {
        let auth = ModelExecutionRequestAuth {
            api_key: Some("invented-key".to_string()),
            api_key_id: Some("key-id".to_string()),
            account_scope: Some("scope".to_string()),
            headers: Some(BTreeMap::from([(
                "x-invented".to_string(),
                "invented-header".to_string(),
            )])),
        };
        let bare = format!("{auth:?}");
        let execution = ModelExecution {
            memory_extraction: None,
            selection_scope: ModelExecutionSelectionScope::Execution,
            off_peak: None,
            request_auth: Some(auth),
            subagents: None,
            selection_fallback: None,
        };
        let held = format!("{execution:?}");
        let none = format!("{:?}", ModelExecutionRequestAuth::default());
        let expected = "ModelExecutionRequestAuth { api_key: \"present\", \
                        api_key_id: Some(\"key-id\"), account_scope: Some(\"scope\"), \
                        headers: Some({\"x-invented\": 15 bytes}) }";
        let cases = [
            ("the key", !bare.contains("invented-key")),
            ("a header's value", !bare.contains("invented-header")),
            ("the key in its holder", !held.contains("invented-key")),
            (
                "the header in its holder",
                !held.contains("invented-header"),
            ),
            ("the whole text", bare == expected),
            ("an absent key", none.contains("api_key: \"absent\"")),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}
