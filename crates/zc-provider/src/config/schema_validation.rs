//! Port of `packages/provider/src/config/schema-validation.ts`: the translation of schema issues
//! into the configuration issue protocol (`ConfigValidationIssue`).
//!
//! The file also holds [`ProviderConfigError`], the error of every throwing function of the
//! `config` modules. The TypeScript has no error class for them: constructors and `parse*`
//! functions throw a bare `Error` or the `ZodError` of a failed parse, and the enum keeps those
//! two apart.

use std::fmt;

use serde_json::Value;
use zc_rt::{CancelReason, RtError};
use zc_schema::{IssueCode, PathSegment, Schema, SchemaError};

use crate::config_overlay::{ConfigValidationIssue, ConfigValidationIssueCode};

/// What the throwing functions of the crate fail with (the `config` modules, the sources and
/// the services built on them).
#[derive(Debug, Clone, PartialEq)]
pub enum ProviderConfigError {
    /// A schema rejected a value (the `ZodError` of the TypeScript).
    Schema(SchemaError),
    /// A plain `Error` of the TypeScript, with its message.
    Failed(String),
    /// The caller's cancel token fired (an `AbortError`); never logged or shown as a failure.
    Cancelled(CancelReason),
}

impl fmt::Display for ProviderConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProviderConfigError::Schema(error) => write!(f, "{error}"),
            ProviderConfigError::Failed(message) => f.write_str(message),
            ProviderConfigError::Cancelled(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for ProviderConfigError {}

impl From<SchemaError> for ProviderConfigError {
    fn from(error: SchemaError) -> Self {
        ProviderConfigError::Schema(error)
    }
}

impl From<RtError> for ProviderConfigError {
    fn from(error: RtError) -> Self {
        match error {
            RtError::Cancelled(reason) => ProviderConfigError::Cancelled(reason),
            other => ProviderConfigError::Failed(other.to_string()),
        }
    }
}

/// Translates the issues of an existing schema; no second list of field or content checks is
/// kept.
pub fn validate_config_schema(
    schema: &Schema,
    value: &Value,
    path: &[String],
    option_spec: bool,
) -> Vec<ConfigValidationIssue> {
    let result = schema.safe_parse(value);
    if result.success {
        return Vec::new();
    }
    let Some(error) = result.error else {
        return Vec::new();
    };
    error
        .issues
        .iter()
        .map(|issue| {
            let issue_path: Vec<String> = path
                .iter()
                .cloned()
                .chain(issue.path.iter().map(ToString::to_string))
                .collect();
            let mut field_value = Some(value);
            for key in &issue.path {
                field_value = match field_value {
                    Some(Value::Object(map)) => match key {
                        PathSegment::Key(name) => map.get(name),
                        PathSegment::Index(index) => map.get(&index.to_string()),
                    },
                    Some(Value::Array(items)) => match key {
                        PathSegment::Index(index) => items.get(*index),
                        PathSegment::Key(name) => name
                            .parse::<usize>()
                            .ok()
                            .and_then(|index| items.get(index)),
                    },
                    _ => None,
                };
            }
            // A literal or enum that is absent is `invalid_value` in zod 4, and must still be
            // classified as a missing field, as before.
            let value_is_nullish = matches!(field_value, None | Some(Value::Null));
            let missing = (matches!(issue.code, IssueCode::InvalidType | IssueCode::InvalidValue)
                && value_is_nullish)
                || (issue.code == IssueCode::Custom
                    && issue
                        .extra
                        .get("params")
                        .and_then(|params| params.get("configIssueCode"))
                        .and_then(Value::as_str)
                        == Some("required-field-missing"));
            let invalid_url = issue.code == IssueCode::InvalidFormat
                && issue.extra.get("format").and_then(Value::as_str) == Some("url");
            let names_option_spec = issue
                .path
                .iter()
                .any(|segment| matches!(segment, PathSegment::Key(name) if name == "optionSpecs"));
            let joined = issue_path.join(".");
            ConfigValidationIssue {
                code: if missing {
                    ConfigValidationIssueCode::RequiredFieldMissing
                } else if invalid_url {
                    ConfigValidationIssueCode::InvalidUrl
                } else if option_spec || names_option_spec {
                    ConfigValidationIssueCode::InvalidOptionSpec
                } else {
                    ConfigValidationIssueCode::InvalidConfig
                },
                path: issue_path,
                message: if missing {
                    format!("缺少必填配置 {joined}")
                } else if invalid_url {
                    format!("配置 {joined} 必须是有效 URL")
                } else {
                    issue.message.clone()
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::provider_data_schema::complete_provider_config_data_schema;
    use serde_json::json;

    fn issues(value: Value) -> String {
        let issues = validate_config_schema(
            &complete_provider_config_data_schema(),
            &value,
            &["p".to_string()],
            false,
        );
        serde_json::to_string(&issues).expect("issues encode")
    }

    #[test]
    fn missing_fields_and_invalid_urls_are_classified() {
        // Pinned from the original: `./x js lanes/q3/probe_provider.ts`.
        assert_eq!(
            issues(json!({})),
            r#"[{"code":"required-field-missing","path":["p","group"],"message":"缺少必填配置 p.group"},{"code":"required-field-missing","path":["p","access"],"message":"缺少必填配置 p.access"},{"code":"required-field-missing","path":["p","api"],"message":"缺少必填配置 p.api"}]"#
        );
        assert_eq!(
            issues(json!({
                "group": "standard-personal",
                "access": {"type": "api-key", "apiKey": "  "},
                "api": {"type": "openai-chat-completions", "baseUrl": "not a url"}
            })),
            r#"[{"code":"required-field-missing","path":["p","access","apiKey"],"message":"缺少必填配置 p.access.apiKey"},{"code":"invalid-url","path":["p","api","baseUrl"],"message":"配置 p.api.baseUrl 必须是有效 URL"}]"#
        );
    }
}
