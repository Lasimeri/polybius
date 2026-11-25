//! Port of `packages/provider/src/config-overlay.ts`: the overlay semantics shared by every
//! sparse configuration layer and the issue protocol of configuration validation.
//!
//! Differences from the TypeScript: the abstract base class `ConfigOverlay<TSelf>` is a trait;
//! its two protected helpers are the free functions [`overlay_value`] (for `x?: T`, an
//! `Option<T>`), [`overlay_maybe`] (for a plain value `x?: T | null`, a `zc_json::Maybe<T>`) and
//! [`overlay_config`] (for a nested configuration `x?: C | null`). The optional `path` parameter
//! of `validateComplete` is a slice (`&[]` for the TypeScript default).

use serde::{Deserialize, Serialize};
use zc_json::Maybe;

/// The kind of a configuration issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConfigValidationIssueCode {
    /// `"required-field-missing"`
    #[serde(rename = "required-field-missing")]
    RequiredFieldMissing,
    /// `"duplicate-key"`
    #[serde(rename = "duplicate-key")]
    DuplicateKey,
    /// `"duplicate-model"`
    #[serde(rename = "duplicate-model")]
    DuplicateModel,
    /// `"invalid-option-spec"`
    #[serde(rename = "invalid-option-spec")]
    InvalidOptionSpec,
    /// `"invalid-config"`
    #[serde(rename = "invalid-config")]
    InvalidConfig,
    /// `"invalid-reasoning-mapping"`
    #[serde(rename = "invalid-reasoning-mapping")]
    InvalidReasoningMapping,
    /// `"invalid-pattern"`
    #[serde(rename = "invalid-pattern")]
    InvalidPattern,
    /// `"invalid-url"`
    #[serde(rename = "invalid-url")]
    InvalidUrl,
    /// `"missing-template"`
    #[serde(rename = "missing-template")]
    MissingTemplate,
}

impl ConfigValidationIssueCode {
    /// The wire name of the code.
    pub fn as_str(self) -> &'static str {
        match self {
            ConfigValidationIssueCode::RequiredFieldMissing => "required-field-missing",
            ConfigValidationIssueCode::DuplicateKey => "duplicate-key",
            ConfigValidationIssueCode::DuplicateModel => "duplicate-model",
            ConfigValidationIssueCode::InvalidOptionSpec => "invalid-option-spec",
            ConfigValidationIssueCode::InvalidConfig => "invalid-config",
            ConfigValidationIssueCode::InvalidReasoningMapping => "invalid-reasoning-mapping",
            ConfigValidationIssueCode::InvalidPattern => "invalid-pattern",
            ConfigValidationIssueCode::InvalidUrl => "invalid-url",
            ConfigValidationIssueCode::MissingTemplate => "missing-template",
        }
    }
}

/// One problem of a configuration: what kind, where (the key path) and the message shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigValidationIssue {
    /// The kind of problem.
    pub code: ConfigValidationIssueCode,
    /// The key path of the offending value.
    pub path: Vec<String>,
    /// The message shown to the user.
    pub message: String,
}

/// A sparse configuration layer and the configuration that results from overlaying share one
/// type.
///
/// Implementations list their fields explicitly; this trait only unifies the semantics "absent
/// inherits, a nested configuration overlays recursively, every other value replaces as a
/// whole".
pub trait ConfigOverlay: Sized {
    /// `self` overlaid by `next`.
    fn overlay(&self, next: &Self) -> Self;

    /// The problems that keep this configuration from being complete (`path` prefixes every
    /// issue path).
    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue>;
}

/// `overlayValue(base, next)` for a field `x?: T`: `next` unless it is absent.
pub fn overlay_value<T: Clone>(base: &Option<T>, next: &Option<T>) -> Option<T> {
    match next {
        None => base.clone(),
        Some(_) => next.clone(),
    }
}

/// `overlayValue(base, next)` for a plain field `x?: T | null`: `next` unless it is absent
/// (`null` replaces like any value).
pub fn overlay_maybe<T: Clone>(base: &Maybe<T>, next: &Maybe<T>) -> Maybe<T> {
    next.clone().or(base.clone())
}

/// `overlayConfig(base, next)` for a nested configuration `x?: C | null`: absent inherits, `null`
/// clears, and two configurations overlay recursively.
pub fn overlay_config<T: ConfigOverlay + Clone>(base: &Maybe<T>, next: &Maybe<T>) -> Maybe<T> {
    match (base, next) {
        (_, Maybe::Absent) => base.clone(),
        (Maybe::Value(base), Maybe::Value(next)) => Maybe::Value(base.overlay(next)),
        _ => next.clone(),
    }
}

/// The issue of a required field that is missing.
pub fn required_field_issue(path: &[String], field: &str) -> ConfigValidationIssue {
    let full: Vec<String> = path
        .iter()
        .cloned()
        .chain(std::iter::once(field.to_string()))
        .collect();
    let joined = full.join(".");
    ConfigValidationIssue {
        code: ConfigValidationIssueCode::RequiredFieldMissing,
        path: full,
        message: format!("缺少必填配置 {joined}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Clone, PartialEq)]
    struct Layer(Vec<&'static str>);

    impl ConfigOverlay for Layer {
        fn overlay(&self, next: &Self) -> Self {
            let mut merged = self.0.clone();
            merged.extend(next.0.iter().copied());
            Layer(merged)
        }

        fn validate_complete(&self, _path: &[String]) -> Vec<ConfigValidationIssue> {
            Vec::new()
        }
    }

    #[test]
    fn overlay_value_inherits_only_when_absent() {
        assert_eq!(overlay_value(&Some(1), &None), Some(1));
        assert_eq!(overlay_value(&Some(1), &Some(2)), Some(2));
        assert_eq!(overlay_maybe(&Maybe::Value(1), &Maybe::Null), Maybe::Null);
        assert_eq!(
            overlay_maybe(&Maybe::Value(1), &Maybe::Absent),
            Maybe::Value(1)
        );
    }

    #[test]
    fn overlay_config_recurses_and_null_clears() {
        let base = Maybe::Value(Layer(vec!["a"]));
        let next = Maybe::Value(Layer(vec!["b"]));
        assert_eq!(
            overlay_config(&base, &next),
            Maybe::Value(Layer(vec!["a", "b"]))
        );
        assert_eq!(overlay_config(&base, &Maybe::Null), Maybe::Null);
        assert_eq!(overlay_config(&base, &Maybe::Absent), base);
        assert_eq!(overlay_config(&Maybe::Null, &next), next);
    }

    #[test]
    fn required_field_issue_names_the_full_path() {
        let issue = required_field_issue(&["providers".to_string(), "p".to_string()], "api");
        assert_eq!(
            serde_json::to_value(&issue).expect("an issue serializes"),
            json!({
                "code": "required-field-missing",
                "path": ["providers", "p", "api"],
                "message": "缺少必填配置 providers.p.api"
            })
        );
    }
}
