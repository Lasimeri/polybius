//! Port of `packages/shared/src/provider-provisioning.ts`: the envelope that provisions
//! providers into another environment, and its result.
//!
//! [`ProviderProvisioningCredentialEntry`], [`ProviderProvisioningProviderConfigRules`] and
//! [`ProviderProvisioningModelConfigRules`] have a debug text by hand, because the entry holds a
//! credential and a rule is a free payload that can hold a key or a header: the text shows that
//! they are there and how many rules there are, never their content.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::schema::{array, boolean, enum_, literal, number, object, string, union, unknown};
use zc_schema::{PathSegment, RefineParams, Schema};

use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::provider_family_connection_selection::{
    ProviderFamilyConnectionSelectionSettings, provider_family_connection_selection_settings_schema,
};

fn non_empty_string() -> Schema {
    string().trim().min(1)
}

/// What started a provisioning run.
pub fn provider_provisioning_trigger_schema() -> Schema {
    enum_(&[
        "environment-online",
        "personal-config",
        "configured-default",
        "account-settings",
        "credential",
    ])
}

/// One value of [`provider_provisioning_trigger_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderProvisioningTrigger {
    /// `"environment-online"`
    EnvironmentOnline,
    /// `"personal-config"`
    PersonalConfig,
    /// `"configured-default"`
    ConfiguredDefault,
    /// `"account-settings"`
    AccountSettings,
    /// `"credential"`
    Credential,
}

/// The credential classes provisioning may carry across environments.
pub fn provider_provisioning_credential_scope_schema() -> Schema {
    enum_(&["oauth-session", "account-provider"])
}

/// One value of [`provider_provisioning_credential_scope_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderProvisioningCredentialScope {
    /// `"oauth-session"`
    OauthSession,
    /// `"account-provider"`
    AccountProvider,
}

/// Only for validating old schema v1 envelopes; new sources do not export, and new targets do
/// not apply, these historical keys.
pub fn is_provider_provisioning_account_credential_key(key: &str) -> bool {
    let normalized = key.trim_matches(zc_json::number::is_js_whitespace);
    normalized == key
        && normalized
            .strip_prefix("account-provider:")
            .and_then(|rest| rest.strip_suffix(":api-key"))
            .is_some_and(|middle| {
                !middle.is_empty() && !middle.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
            })
}

/// The envelope of the personal config; @zcode/provider validates the concrete fields again in
/// the target environment.
pub fn provider_provisioning_personal_config_schema() -> Schema {
    object([
        (
            "providerConfigRules",
            object([("providerRules", array(unknown()))]).strict(),
        ),
        (
            "modelConfigRules",
            object([
                ("providerModelRules", array(unknown())),
                ("manualProviderModelRules", array(unknown())),
            ])
            .strict(),
        ),
        ("providerOrder", array(non_empty_string()).optional()),
        ("defaultModelSelection", model_selection_schema().optional()),
    ])
    .strict()
}

/// The provider rules of the personal config.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderProvisioningProviderConfigRules {
    /// The provider rules.
    pub provider_rules: Vec<Value>,
}

impl std::fmt::Debug for ProviderProvisioningProviderConfigRules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { provider_rules } = self;
        f.debug_struct("ProviderProvisioningProviderConfigRules")
            .field("provider_rules", &provider_rules.len())
            .finish()
    }
}

/// The model rules of the personal config.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderProvisioningModelConfigRules {
    /// The provider model rules.
    pub provider_model_rules: Vec<Value>,
    /// The manual provider model rules.
    pub manual_provider_model_rules: Vec<Value>,
}

impl std::fmt::Debug for ProviderProvisioningModelConfigRules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            provider_model_rules,
            manual_provider_model_rules,
        } = self;
        f.debug_struct("ProviderProvisioningModelConfigRules")
            .field("provider_model_rules", &provider_model_rules.len())
            .field(
                "manual_provider_model_rules",
                &manual_provider_model_rules.len(),
            )
            .finish()
    }
}

/// The type of [`provider_provisioning_personal_config_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderProvisioningPersonalConfig {
    /// The provider rules.
    pub provider_config_rules: ProviderProvisioningProviderConfigRules,
    /// The model rules.
    pub model_config_rules: ProviderProvisioningModelConfigRules,
    /// The provider order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_order: Option<Vec<String>>,
    /// The default model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model_selection: Option<ModelSelection>,
}

/// The account settings carried along.
pub fn provider_provisioning_account_settings_schema() -> Schema {
    object([
        (
            "providerFamilyDomain",
            enum_(&["zai", "bigmodel"]).nullable(),
        ),
        (
            "providerFamilyConnectionSelections",
            provider_family_connection_selection_settings_schema(),
        ),
    ])
    .strict()
}

/// The provider family domain of the account settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderProvisioningFamilyDomain {
    /// `"zai"`
    Zai,
    /// `"bigmodel"`
    Bigmodel,
}

/// The type of [`provider_provisioning_account_settings_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderProvisioningAccountSettings {
    /// The provider family domain, `null` when none.
    pub provider_family_domain: Option<ProviderProvisioningFamilyDomain>,
    /// The connection selections.
    pub provider_family_connection_selections: ProviderFamilyConnectionSelectionSettings,
}

/// One credential of the envelope.
pub fn provider_provisioning_credential_entry_schema() -> Schema {
    object([
        ("scope", provider_provisioning_credential_scope_schema()),
        ("key", non_empty_string()),
        ("value", string()),
    ])
    .strict()
}

/// The type of [`provider_provisioning_credential_entry_schema`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderProvisioningCredentialEntry {
    /// The credential class.
    pub scope: ProviderProvisioningCredentialScope,
    /// The credential key.
    pub key: String,
    /// The credential value.
    pub value: String,
}

impl std::fmt::Debug for ProviderProvisioningCredentialEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            scope,
            key: _,
            value: _,
        } = self;
        f.debug_struct("ProviderProvisioningCredentialEntry")
            .field("scope", scope)
            .field("key", &"present")
            .field("value", &"present")
            .finish()
    }
}

/// The provisioning envelope.
pub fn provider_provisioning_envelope_schema() -> Schema {
    object([
        // In v2 a missing account key no longer means deletion; old targets must reject the
        // envelope before any write.
        ("schemaVersion", union(vec![literal(1), literal(2)])),
        ("syncId", non_empty_string()),
        (
            "personalConfig",
            provider_provisioning_personal_config_schema(),
        ),
        (
            "accountSettings",
            provider_provisioning_account_settings_schema(),
        ),
        (
            "credentials",
            array(provider_provisioning_credential_entry_schema()).max(256),
        ),
    ])
    .strict()
    .refine(
        |value| {
            value.get("schemaVersion") == Some(&Value::from(1))
                || value
                    .get("credentials")
                    .and_then(Value::as_array)
                    .is_some_and(|entries| {
                        entries.iter().all(|entry| {
                            entry.get("scope").and_then(Value::as_str) == Some("oauth-session")
                        })
                    })
        },
        RefineParams::new()
            .message("Provisioning v2 only accepts OAuth credentials")
            .path(vec![PathSegment::Key("credentials".to_owned())]),
    )
}

/// The type of [`provider_provisioning_envelope_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderProvisioningEnvelope {
    /// `1` or `2`.
    pub schema_version: u64,
    /// The sync id.
    pub sync_id: String,
    /// The personal config.
    pub personal_config: ProviderProvisioningPersonalConfig,
    /// The account settings.
    pub account_settings: ProviderProvisioningAccountSettings,
    /// The credentials.
    pub credentials: Vec<ProviderProvisioningCredentialEntry>,
}

/// Across processes only the fixed phase codes travel; free remote text must never become a
/// public diagnostic.
pub fn provider_provisioning_error_code_schema() -> Schema {
    enum_(&[
        "source-read-failed",
        "target-call-failed",
        "target-write-failed",
        "target-refresh-failed",
        "target-commit-failed",
        "target-apply-failed",
        "capability-unavailable",
        "session-unavailable",
        "host-execution-failed",
    ])
}

/// One value of [`provider_provisioning_error_code_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderProvisioningErrorCode {
    /// `"source-read-failed"`
    SourceReadFailed,
    /// `"target-call-failed"`
    TargetCallFailed,
    /// `"target-write-failed"`
    TargetWriteFailed,
    /// `"target-refresh-failed"`
    TargetRefreshFailed,
    /// `"target-commit-failed"`
    TargetCommitFailed,
    /// `"target-apply-failed"`
    TargetApplyFailed,
    /// `"capability-unavailable"`
    CapabilityUnavailable,
    /// `"session-unavailable"`
    SessionUnavailable,
    /// `"host-execution-failed"`
    HostExecutionFailed,
}

/// The result of a provisioning run.
pub fn provider_provisioning_result_schema() -> Schema {
    object([
        ("syncId", non_empty_string()),
        (
            "status",
            enum_(&[
                "applied",
                "already-applied",
                "unsupported",
                "failed",
                "rollback_failed",
            ]),
        ),
        ("personalProviderCount", number().int().nonnegative()),
        ("credentialCount", number().int().nonnegative()),
        ("configRevision", non_empty_string().optional()),
        ("errorMessage", string().optional()),
        (
            "errorCode",
            provider_provisioning_error_code_schema().optional(),
        ),
        ("rolledBack", boolean()),
    ])
    .strict()
}

/// The outcome of a provisioning run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderProvisioningStatus {
    /// `"applied"`
    #[serde(rename = "applied")]
    Applied,
    /// `"already-applied"`
    #[serde(rename = "already-applied")]
    AlreadyApplied,
    /// `"unsupported"`
    #[serde(rename = "unsupported")]
    Unsupported,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"rollback_failed"`
    #[serde(rename = "rollback_failed")]
    RollbackFailed,
}

/// The type of [`provider_provisioning_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderProvisioningResult {
    /// The sync id.
    pub sync_id: String,
    /// The outcome.
    pub status: ProviderProvisioningStatus,
    /// How many personal providers were provisioned.
    pub personal_provider_count: u64,
    /// How many credentials were provisioned.
    pub credential_count: u64,
    /// The resulting config revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_revision: Option<String>,
    /// The error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// The fixed error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<ProviderProvisioningErrorCode>,
    /// Whether the run was rolled back.
    pub rolled_back: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // The result half of test/providerProvisioning.test.ts (the host message half belongs to
    // zcode_protocol).
    #[test]
    fn result_accepts_only_fixed_error_codes() {
        let schema = provider_provisioning_result_schema();
        let mut result = json!({"syncId": "fixture", "status": "failed",
            "personalProviderCount": 0, "credentialCount": 0, "rolledBack": true});
        assert!(schema.safe_parse(&result).success);
        result["errorCode"] = json!("target-refresh-failed");
        let parsed = schema.parse(&result).expect("accepted");
        let typed: ProviderProvisioningResult =
            zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), result);
        result["errorCode"] = json!("token=fixture-secret");
        assert!(!schema.safe_parse(&result).success);
    }

    #[test]
    fn v2_envelopes_carry_only_oauth_credentials() {
        let envelope = |version: u64, scope: &str| {
            json!({
                "schemaVersion": version, "syncId": "s",
                "personalConfig": {
                    "providerConfigRules": {"providerRules": []},
                    "modelConfigRules": {"providerModelRules": [], "manualProviderModelRules": []}
                },
                "accountSettings": {"providerFamilyDomain": null,
                    "providerFamilyConnectionSelections": {}},
                "credentials": [{"scope": scope, "key": "k", "value": "v"}]
            })
        };
        let schema = provider_provisioning_envelope_schema();
        assert!(schema.safe_parse(&envelope(1, "account-provider")).success);
        assert!(schema.safe_parse(&envelope(2, "oauth-session")).success);
        let rejected = schema.safe_parse(&envelope(2, "account-provider"));
        assert!(!rejected.success);
        let issue = &rejected.error.expect("an error").issues[0];
        assert_eq!(
            issue.message,
            "Provisioning v2 only accepts OAuth credentials"
        );
        let typed: ProviderProvisioningEnvelope = zc_schema::typed::from_value(
            schema
                .parse(&envelope(2, "oauth-session"))
                .expect("accepted"),
        )
        .expect("typed");
        assert_eq!(
            typed.credentials[0].scope,
            ProviderProvisioningCredentialScope::OauthSession
        );
    }

    #[test]
    fn the_debug_text_of_an_envelope_holds_no_credential_and_no_rule() {
        let marks = [
            ("the key of an entry", "marked-entry-key"),
            ("the value of an entry", "marked-entry-value"),
            ("a provider rule", "marked-provider-rule"),
            ("a model rule", "marked-model-rule"),
            ("a manual model rule", "marked-manual-rule"),
        ];
        let [entry_key, entry_value, provider, model, manual] = marks.map(|(_, mark)| mark);
        let wire = json!({
            "schemaVersion": 2, "syncId": "s",
            "personalConfig": {
                "providerConfigRules": {"providerRules": [{"apiKey": provider}]},
                "modelConfigRules": {
                    "providerModelRules": [{"headers": {"x": model}}, {}],
                    "manualProviderModelRules": [{"apiKey": manual}, {}, {}]
                }
            },
            "accountSettings": {"providerFamilyDomain": null,
                "providerFamilyConnectionSelections": {}},
            "credentials": [{"scope": "oauth-session", "key": entry_key, "value": entry_value}]
        });
        let envelope: ProviderProvisioningEnvelope =
            zc_schema::typed::from_value(wire.clone()).expect("typed");

        // Only the names of the cases are printed when this fails, never a text of the envelope.
        let text = format!("{envelope:?}");
        let printed: Vec<&str> = marks
            .iter()
            .filter(|(_, mark)| text.contains(mark))
            .map(|(case, _)| *case)
            .collect();
        assert_eq!(printed, Vec::<&str>::new(), "the debug text holds a mark");
        let missing: Vec<&str> = [
            "scope: OauthSession",
            "key: \"present\"",
            "value: \"present\"",
            "provider_rules: 1",
            "provider_model_rules: 2",
            "manual_provider_model_rules: 3",
        ]
        .into_iter()
        .filter(|part| !text.contains(part))
        .collect();
        assert_eq!(missing, Vec::<&str>::new(), "the debug text lacks a part");

        // The wire is as it was: it holds every mark.
        let written = serde_json::to_value(&envelope).expect("serializes");
        assert!(written == wire, "the wire form of the envelope changed");
        let written = written.to_string();
        let lost: Vec<&str> = marks
            .iter()
            .filter(|(_, mark)| !written.contains(mark))
            .map(|(case, _)| *case)
            .collect();
        assert_eq!(lost, Vec::<&str>::new(), "the wire form lost a mark");
    }

    #[test]
    fn account_credential_keys() {
        assert!(is_provider_provisioning_account_credential_key(
            "account-provider:zai:api-key"
        ));
        assert!(!is_provider_provisioning_account_credential_key(
            " account-provider:zai:api-key"
        ));
        assert!(!is_provider_provisioning_account_credential_key(
            "account-provider::api-key"
        ));
        assert!(!is_provider_provisioning_account_credential_key(
            "oauth:zai"
        ));
    }
}
