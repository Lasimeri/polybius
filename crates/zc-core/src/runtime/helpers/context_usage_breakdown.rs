//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/context-usage-breakdown.ts`: the
//! contributors of each context usage category.
//!
//! `extends ContextUsageMetric` and `ContextUsageMetric & {...}` hold the metric as a flattened
//! field `metric`. The `ReadonlyMap` of categories is a slice of pairs (a JavaScript `Map` is an
//! insertion-ordered list, lanes/t5/STATUS.md section 2, rule 9).

use serde::{Deserialize, Serialize};

use crate::runtime::types::{
    ContextUsageCategory, ContextUsageCategorySource, ContextUsageMessageRoleBreakdown,
    ContextUsageMetric, ContextUsageSkillDetail, ContextUsageToolDetail,
};

/// `ContextUsageContributorKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextUsageContributorKind {
    /// `"context_section"`.
    ContextSection,
    /// `"tool_schema"`.
    ToolSchema,
    /// `"skill"`.
    Skill,
    /// `"message_role"`.
    MessageRole,
}

/// `ContextUsageContributor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageContributor {
    /// The size of the contributor.
    #[serde(flatten)]
    pub metric: ContextUsageMetric,
    /// `cacheHint`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_hint: Option<String>,
    /// `categorySource`.
    pub category_source: ContextUsageCategorySource,
    /// `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// `injectionTarget`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub injection_target: Option<String>,
    /// `kind`.
    pub kind: ContextUsageContributorKind,
    /// `label`.
    pub label: String,
    /// `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `readOnly`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// `role`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// `scope`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// `serverName`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    /// `sideEffectScope`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<String>,
    /// `source`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// `ContextUsageCategoryBreakdown`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageCategoryBreakdown {
    /// The category.
    #[serde(flatten)]
    pub category: ContextUsageCategory,
    /// `contributors`.
    pub contributors: Vec<ContextUsageContributor>,
}

/// `ContextUsageSectionDetail`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageSectionDetail {
    /// The size of the section.
    #[serde(flatten)]
    pub metric: ContextUsageMetric,
    /// `cacheHint`.
    pub cache_hint: String,
    /// `injectionTarget`.
    pub injection_target: String,
    /// `name`.
    pub name: String,
    /// `source`.
    pub source: String,
}

/// `buildCategoryBreakdown`: the category of `source` with its contributors.
pub fn build_category_breakdown(
    category_by_source: &[(ContextUsageCategorySource, ContextUsageCategory)],
    source: ContextUsageCategorySource,
    contributors: Vec<ContextUsageContributor>,
) -> Option<ContextUsageCategoryBreakdown> {
    let category = category_by_source
        .iter()
        .find(|(key, _)| *key == source)
        .map(|(_, category)| category)?;
    Some(ContextUsageCategoryBreakdown {
        category: category.clone(),
        contributors,
    })
}

/// `sectionContributor`.
pub fn section_contributor(
    category_source: ContextUsageCategorySource,
    section: &ContextUsageSectionDetail,
) -> ContextUsageContributor {
    ContextUsageContributor {
        kind: ContextUsageContributorKind::ContextSection,
        category_source,
        label: section.name.clone(),
        name: Some(section.name.clone()),
        source: Some(section.source.clone()),
        injection_target: Some(section.injection_target.clone()),
        cache_hint: Some(section.cache_hint.clone()),
        metric: section.metric.clone(),
        count: None,
        path: None,
        read_only: None,
        role: None,
        scope: None,
        server_name: None,
        side_effect_scope: None,
    }
}

/// `toolContributor`.
pub fn tool_contributor(
    category_source: ContextUsageCategorySource,
    tool: &ContextUsageToolDetail,
) -> ContextUsageContributor {
    let source = match serde_json::to_value(tool.source) {
        Ok(serde_json::Value::String(source)) => Some(source),
        _ => None,
    };
    ContextUsageContributor {
        kind: ContextUsageContributorKind::ToolSchema,
        category_source,
        label: tool.name.clone(),
        name: Some(tool.name.clone()),
        source,
        server_name: tool.server_name.clone(),
        read_only: tool.read_only,
        side_effect_scope: tool.side_effect_scope.clone(),
        metric: tool.metric.clone(),
        cache_hint: None,
        count: None,
        injection_target: None,
        path: None,
        role: None,
        scope: None,
    }
}

/// `skillContributor`.
pub fn skill_contributor(
    category_source: ContextUsageCategorySource,
    skill: &ContextUsageSkillDetail,
) -> ContextUsageContributor {
    ContextUsageContributor {
        kind: ContextUsageContributorKind::Skill,
        category_source,
        label: skill.name.clone(),
        name: Some(skill.name.clone()),
        source: Some(skill.source.clone()),
        scope: Some(skill.scope.clone()),
        path: Some(skill.path.clone()),
        metric: skill.metric.clone(),
        cache_hint: None,
        count: None,
        injection_target: None,
        read_only: None,
        role: None,
        server_name: None,
        side_effect_scope: None,
    }
}

/// `messageRoleContributor`.
pub fn message_role_contributor(
    message: &ContextUsageMessageRoleBreakdown,
) -> ContextUsageContributor {
    ContextUsageContributor {
        kind: ContextUsageContributorKind::MessageRole,
        category_source: ContextUsageCategorySource::Messages,
        label: message.role.clone(),
        role: Some(message.role.clone()),
        count: Some(message.count),
        metric: message.metric.clone(),
        cache_hint: None,
        injection_target: None,
        name: None,
        path: None,
        read_only: None,
        scope: None,
        server_name: None,
        side_effect_scope: None,
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn metric() -> Value {
        json!({"chars": 10, "tokens": 3, "tokenMethod": "estimated", "confidence": "high", "tokenizer": "o200k"})
    }

    fn with_metric(extra: Value) -> Value {
        let mut value = metric();
        if let (Value::Object(base), Value::Object(extra)) = (&mut value, extra) {
            base.extend(extra);
        }
        value
    }

    fn parse<T: serde::de::DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("a context usage value")
    }

    fn json_of<T: Serialize>(value: &T) -> Value {
        serde_json::to_value(value).expect("serializes")
    }

    // Every expected value below is printed by the original: lanes/t6/batch2_probe.ts.

    #[test]
    fn category_breakdown() {
        let category: ContextUsageCategory = parse(with_metric(
            json!({"name": "Skills", "percentTokens": 12.5, "source": "skills"}),
        ));
        let categories = [(ContextUsageCategorySource::Skills, category)];
        let hit =
            build_category_breakdown(&categories, ContextUsageCategorySource::Skills, Vec::new());
        assert_eq!(
            json_of(&hit),
            json!({"chars": 10, "tokens": 3, "tokenMethod": "estimated", "confidence": "high", "tokenizer": "o200k",
                   "name": "Skills", "percentTokens": 12.5, "source": "skills", "contributors": []})
        );
        assert_eq!(
            build_category_breakdown(
                &categories,
                ContextUsageCategorySource::Messages,
                Vec::new()
            ),
            None
        );
    }

    #[test]
    fn contributors() {
        let section: ContextUsageSectionDetail = parse(with_metric(
            json!({"cacheHint": "stable", "injectionTarget": "system", "name": "env", "source": "runtime"}),
        ));
        assert_eq!(
            json_of(&section_contributor(
                ContextUsageCategorySource::SystemPrompt,
                &section
            )),
            with_metric(
                json!({"kind": "context_section", "categorySource": "system_prompt", "label": "env", "name": "env",
                               "source": "runtime", "injectionTarget": "system", "cacheHint": "stable"})
            )
        );
        let tool: ContextUsageToolDetail = parse(with_metric(
            json!({"name": "mcp__x__y", "readOnly": true, "serverName": "x", "sideEffectScope": "none", "source": "mcp_tool"}),
        ));
        assert_eq!(
            json_of(&tool_contributor(
                ContextUsageCategorySource::McpToolSchemas,
                &tool
            )),
            with_metric(
                json!({"kind": "tool_schema", "categorySource": "mcp_tool_schemas", "label": "mcp__x__y", "name": "mcp__x__y",
                               "source": "mcp_tool", "serverName": "x", "readOnly": true, "sideEffectScope": "none"})
            )
        );
        let skill: ContextUsageSkillDetail = parse(with_metric(
            json!({"name": "pdf", "path": "/s/pdf", "scope": "user", "source": "skill"}),
        ));
        assert_eq!(
            json_of(&skill_contributor(
                ContextUsageCategorySource::Skills,
                &skill
            )),
            with_metric(
                json!({"kind": "skill", "categorySource": "skills", "label": "pdf", "name": "pdf", "source": "skill",
                               "scope": "user", "path": "/s/pdf"})
            )
        );
        let role: ContextUsageMessageRoleBreakdown =
            parse(with_metric(json!({"count": 4, "role": "user"})));
        assert_eq!(
            json_of(&message_role_contributor(&role)),
            with_metric(
                json!({"kind": "message_role", "categorySource": "messages", "label": "user", "role": "user", "count": 4})
            )
        );
    }
}
