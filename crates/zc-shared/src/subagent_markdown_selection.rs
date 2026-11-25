//! Port of `packages/shared/src/subagent-markdown-selection.ts`: the model selection fields of
//! subagent Markdown and the one-way text migration of their provider ids.
//!
//! The frontmatter is a JSON object (the parsed YAML). `encodeURIComponent` is the crate helper
//! of `custom_model_value`.

use std::sync::OnceLock;

use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_regex::{Captures, JsRegex};

use super::custom_model_value::{
    decode_custom_model_value, encode_custom_model_value, encode_uri_component,
};
use super::legacy_model_provider_identity::{
    migrate_legacy_model_provider_id, migrate_legacy_official_glm_model_id,
};
use super::model_selection::{ModelSelection, ModelSelectionOptions, parse_model_picker_value};

const INHERIT_NAMES: [&str; 5] = ["inherit", "main", "sonnet", "opus", "haiku"];

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The formal Markdown fields are always the strings `model` and `thoughtLevel`; intermediate
/// fields are not interpreted.
pub fn parse_subagent_markdown_selection(
    frontmatter: &Map<String, Value>,
) -> Option<ModelSelection> {
    let value = js_trim(frontmatter.get("model")?.as_str()?);
    if value.is_empty() || INHERIT_NAMES.contains(&value) {
        return None;
    }
    let selection = match decode_custom_model_value(value) {
        Some(custom) => {
            let provider_id = js_trim(&custom.provider_id);
            let model_name = js_trim(custom.model_name.as_deref().unwrap_or_default());
            if provider_id.is_empty() || model_name.is_empty() {
                return None;
            }
            ModelSelection {
                provider_id: provider_id.to_owned(),
                model_id: model_name.to_owned(),
                options: None,
            }
        }
        None => parse_model_picker_value(value).ok()?,
    };
    let reasoning_level = frontmatter
        .get("thoughtLevel")
        .and_then(Value::as_str)
        .map(js_trim)
        .unwrap_or_default();
    if reasoning_level.is_empty() {
        return Some(selection);
    }
    Some(ModelSelection {
        options: Some(ModelSelectionOptions {
            reasoning_level: Some(reasoning_level.to_owned()),
        }),
        ..selection
    })
}

/// Ordinary ids stay readable; a separator or the `custom:` prefix would clash with the parse
/// format, so those are stored losslessly with the existing encoding.
pub fn format_subagent_markdown_model(selection: &ModelSelection) -> String {
    if selection.provider_id.starts_with("custom:")
        || selection.provider_id.contains('/')
        || selection.model_id.contains('$')
    {
        encode_custom_model_value(&selection.provider_id, Some(&selection.model_id))
    } else {
        format!("{}/{}", selection.provider_id, selection.model_id)
    }
}

fn migrate_model_value(value: &str) -> String {
    if let Some(body) = value.strip_prefix("custom:") {
        let Some(decoded) = decode_custom_model_value(value) else {
            return value.to_owned();
        };
        let Some(model_name) = decoded
            .model_name
            .as_deref()
            .filter(|name| !name.is_empty())
        else {
            return value.to_owned();
        };
        if !decoded.provider_id.starts_with("builtin:") {
            return value.to_owned();
        }
        let Some(provider_id) = migrate_legacy_model_provider_id(&decoded.provider_id)
            .filter(|provider_id| *provider_id != decoded.provider_id)
        else {
            return value.to_owned();
        };
        // A model that was not renamed keeps its encoded original (including %24 and %2F); the
        // model name is never parsed as a picker value again.
        let model_id = migrate_legacy_official_glm_model_id(&decoded.provider_id, model_name);
        let separator = if body.starts_with("builtin:") {
            body["builtin:".len()..]
                .find(':')
                .map(|index| index + "builtin:".len())
        } else {
            body.find(':')
        };
        let Some(separator) = separator else {
            return value.to_owned();
        };
        let tail = if model_id == model_name {
            body[separator + 1..].to_owned()
        } else {
            encode_uri_component(&model_id)
        };
        return format!("custom:{}:{tail}", encode_uri_component(&provider_id));
    }
    let separator = match value.find('/') {
        Some(index) if index >= 1 => index,
        _ => return value.to_owned(),
    };
    let old_provider = &value[..separator];
    if !old_provider.starts_with("builtin:") {
        return value.to_owned();
    }
    let provider_id = migrate_legacy_model_provider_id(old_provider);
    let model_id = &value[separator + 1..];
    // In the old picker the part after $ is the level, not the model; only the plain encoding
    // is split, a $ inside the custom encoding still belongs to the model.
    let (name, suffix) = match model_id.find('$') {
        Some(index) => (&model_id[..index], &model_id[index..]),
        None => (model_id, ""),
    };
    match provider_id {
        Some(provider_id) => format!(
            "{provider_id}/{}{suffix}",
            migrate_legacy_official_glm_model_id(old_provider, name)
        ),
        None => value.to_owned(),
    }
}

struct MigrationPatterns {
    frontmatter: JsRegex,
    model_line: JsRegex,
    scalar: JsRegex,
}

fn migration_patterns() -> &'static MigrationPatterns {
    static PATTERNS: OnceLock<MigrationPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| MigrationPatterns {
        frontmatter: JsRegex::new(
            r"^(?:﻿)?---[ \t]*\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)",
            "u",
        )
        .expect("the frontmatter pattern is valid"),
        model_line: JsRegex::new(r"^(model[ \t]*:[ \t]*)([^\r\n]*)", "gmu")
            .expect("the model line pattern is valid"),
        scalar: JsRegex::new(
            r#"^("(?:\\.|[^"\\])*"|'(?:''|[^'])*'|[^#]*?)([ \t]+#.*|[ \t]*)$"#,
            "u",
        )
        .expect("the scalar pattern is valid"),
    })
}

fn migrate_model_line(captures: &Captures<'_>) -> String {
    let patterns = migration_patterns();
    let line = captures.whole().as_str();
    let prefix = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
    let raw = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
    let Some(scalar) = patterns.scalar.captures(raw) else {
        return line.to_owned();
    };
    let token = scalar.get(1).map(|m| m.as_str()).unwrap_or_default();
    let trailer = scalar.get(2).map(|m| m.as_str()).unwrap_or_default();
    let value = if token.starts_with('"') {
        match serde_json::from_str::<String>(token) {
            Ok(value) => value,
            Err(_) => return line.to_owned(),
        }
    } else if token.starts_with('\'') {
        let inner = token
            .get(1..token.len().saturating_sub(1).max(1))
            .unwrap_or_default();
        inner.replace("''", "'")
    } else {
        token.to_owned()
    };
    let next = migrate_model_value(&value);
    if next == value {
        return line.to_owned();
    }
    let encoded = if token.starts_with('"') {
        zc_json::stringify::quote(&next)
    } else if token.starts_with('\'') {
        format!("'{}'", next.replace('\'', "''"))
    } else {
        next
    };
    format!("{prefix}{encoded}{trailer}")
}

/// Replaces only the provider value of the single-line frontmatter `model`; the YAML, the body
/// and unrelated formatting are never rebuilt.
pub fn migrate_subagent_markdown_provider(content: &str) -> String {
    let patterns = migration_patterns();
    let Some(frontmatter) = patterns.frontmatter.captures(content) else {
        return content.to_owned();
    };
    let Some(body) = frontmatter.get(1) else {
        return content.to_owned();
    };
    let migrated = patterns
        .model_line
        .replace_with(body.as_str(), migrate_model_line);
    let whole = frontmatter.whole().as_str();
    let offset = whole.find('\n').map(|index| index + 1).unwrap_or_default();
    format!(
        "{}{migrated}{}",
        &content[..offset],
        &content[offset + body.as_str().len()..]
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn frontmatter(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("an object")
    }

    fn selection(provider_id: &str, model_id: &str, level: Option<&str>) -> ModelSelection {
        ModelSelection {
            provider_id: provider_id.to_owned(),
            model_id: model_id.to_owned(),
            options: level.map(|level| ModelSelectionOptions {
                reasoning_level: Some(level.to_owned()),
            }),
        }
    }

    // From test/subagentMarkdownSelection.test.ts.
    #[test]
    fn reads_only_model_and_thought_level() {
        assert_eq!(
            parse_subagent_markdown_selection(&frontmatter(json!({
                "modelSelection": {"providerId": "p", "modelId": "m"}
            }))),
            None
        );
        assert_eq!(
            parse_subagent_markdown_selection(&frontmatter(json!({
                "model": {"providerId": "p", "modelId": "m"}
            }))),
            None
        );
        assert_eq!(
            parse_subagent_markdown_selection(&frontmatter(json!({
                "model": "p/m",
                "thoughtLevel": "high",
                "modelSelection": {"providerId": "wrong", "modelId": "wrong"}
            }))),
            Some(selection("p", "m", Some("high")))
        );
    }

    #[test]
    fn model_ids_and_provider_ids_round_trip() {
        for model_id in ["plain", "vendor/model", "model$variant", "模型:% /x"] {
            let original = selection(
                "account:bigmodel-individual-coding-plan",
                model_id,
                Some("high"),
            );
            assert_eq!(
                parse_subagent_markdown_selection(&frontmatter(json!({
                    "model": format_subagent_markdown_model(&original),
                    "thoughtLevel": "high"
                }))),
                Some(original),
                "{model_id}"
            );
        }
        for provider_id in ["custom:my-provider", "vendor/provider"] {
            let original = selection(provider_id, "model", None);
            assert_eq!(
                parse_subagent_markdown_selection(&frontmatter(json!({
                    "model": format_subagent_markdown_model(&original)
                }))),
                Some(original),
                "{provider_id}"
            );
        }
        assert_eq!(
            parse_subagent_markdown_selection(&frontmatter(json!({
                "model": "builtin:bigmodel-coding-plan/GLM"
            })))
            .map(|selection| selection.provider_id),
            Some("builtin:bigmodel-coding-plan".to_owned())
        );
    }

    #[test]
    fn migration_changes_only_the_identity() {
        let cases = [
            (
                "builtin:zai-start-plan/glm-5.3-flash",
                "account:zai-start-plan/GLM-5.3-Flash",
            ),
            (
                "custom:builtin%3Abigmodel-coding-plan:glm-5.3",
                "custom:account%3Abigmodel-individual-coding-plan:GLM-5.3",
            ),
            (
                "builtin:bigmodel-coding-plan/glm-5.3$high",
                "account:bigmodel-individual-coding-plan/GLM-5.3$high",
            ),
            (
                "builtin:bigmodel-coding-plan/GLM/vendor",
                "account:bigmodel-individual-coding-plan/GLM/vendor",
            ),
            (
                "custom:builtin%3Azai-coding-plan:model%24variant",
                "custom:account%3Azai-individual-coding-plan:model%24variant",
            ),
            (
                "custom:builtin:bigmodel-coding-plan:GLM%2Fx",
                "custom:account%3Abigmodel-individual-coding-plan:GLM%2Fx",
            ),
        ];
        for (before, after) in cases {
            let content = format!(
                "\u{feff}---\r\nname: helper\r\n# 备注\r\nmodel: '{before}' # 保留\r\nthoughtLevel: high\r\nextra: 123\r\n---\r\n正文 {before}\r\n"
            );
            let expected = content.replacen(
                &format!("model: '{before}'"),
                &format!("model: '{after}'"),
                1,
            );
            assert_eq!(
                migrate_subagent_markdown_provider(&content),
                expected,
                "{before}"
            );
            assert_eq!(migrate_subagent_markdown_provider(&expected), expected);
        }
    }

    #[test]
    fn leaves_other_content_unchanged() {
        let contents = [
            "model: builtin:bigmodel-coding-plan/GLM",
            "---\nmodelSelection: {\"providerId\":\"builtin:bigmodel-coding-plan\",\"modelId\":\"GLM\"}\n---\nbody",
            "---\nmodel: inherit\n---\nbody",
            "---\nmodel: builtin:unknown/GLM\n---\nbody",
        ];
        for content in contents {
            assert_eq!(migrate_subagent_markdown_provider(content), content);
        }
        assert_eq!(
            migrate_subagent_markdown_provider("---\nmodel: \"builtin:zai/glm-x\"\n---\n"),
            "---\nmodel: \"zai-api/glm-x\"\n---\n"
        );
    }
}
