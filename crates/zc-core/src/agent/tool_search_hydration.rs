//! Port of `apps/zcode-cli/packages/core/src/agent/tool-search-hydration.ts` (29 lines): the
//! ToolSearch content, compaction discovery and announcement of a restored session.
//!
//! Mapping: `safeParse` is `schema.parse(&value)` followed by `zc_schema::typed::from_value`,
//! a failure of either being the original's `success: false`; `undefined` is `None`. The type
//! inferred from `ToolSearchAnnouncementSchema` (the contracts have the schema, not a type) is
//! the runtime metadata's [`RuntimeToolSearchAnnouncement`], the same three name lists.

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::compact::index::{CompactBoundaryPayload, compact_boundary_payload_schema};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::tools::tool_search::{
    PersistedToolSearchContentItem, persisted_tool_search_content_schema,
    tool_search_announcement_schema,
};

use crate::agent::message_history::{RuntimeMessageCompactBoundary, RuntimeToolSearchAnnouncement};
use crate::tool::search::history::compact_discovery_metadata;

/// `hydrateToolSearchContent(value, logger?)`: the persisted content when it is valid; an
/// invalid one is logged and falls back to the legacy tool result.
pub fn hydrate_tool_search_content(
    value: Option<&Value>,
    logger: Option<&Arc<dyn Logger>>,
) -> Option<Vec<PersistedToolSearchContentItem>> {
    let value = value?;
    let parsed = zc_schema::zod3::parse(&persisted_tool_search_content_schema(), value)
        .ok()
        .and_then(|parsed| zc_schema::typed::from_value(parsed).ok());
    if parsed.is_some() {
        return parsed;
    }
    if let Some(logger) = logger {
        logger.warn(
            "Invalid persisted ToolSearch content; using legacy tool result",
            Some(&LogContext {
                event: Some("session.tool_search.invalid_content".to_string()),
                module: Some("core.session".to_string()),
                ..LogContext::default()
            }),
        );
    }
    None
}

/// `hydrateCompactDiscovery(value)`.
pub fn hydrate_compact_discovery(value: &Value) -> Option<RuntimeMessageCompactBoundary> {
    let parsed: CompactBoundaryPayload =
        zc_schema::zod3::parse(&compact_boundary_payload_schema(), value)
            .ok()
            .and_then(|parsed| zc_schema::typed::from_value(parsed).ok())?;
    Some(compact_discovery_metadata(&parsed))
}

/// `hydrateToolSearchAnnouncement(value)`.
pub fn hydrate_tool_search_announcement(
    value: Option<&Value>,
) -> Option<RuntimeToolSearchAnnouncement> {
    let value = value?;
    zc_schema::zod3::parse(&tool_search_announcement_schema(), value)
        .ok()
        .and_then(|parsed| zc_schema::typed::from_value(parsed).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Pinned by `lanes/t5/part2_probe.ts` (section `tool search hydration`): valid and invalid
    /// inputs of the three functions.
    #[test]
    fn the_hydration_reads_as_the_original() {
        assert_eq!(hydrate_tool_search_content(None, None), None);
        assert_eq!(hydrate_tool_search_content(Some(&json!("x")), None), None);
        assert_eq!(hydrate_tool_search_announcement(None), None);
        assert_eq!(hydrate_tool_search_announcement(Some(&json!(7))), None);
        assert_eq!(hydrate_compact_discovery(&json!({})), None);
        let cases = [
            (
                json!({ "added": ["A"], "removed": [], "unchanged": ["B"] }),
                None,
            ),
            (
                json!({ "addedNames": ["A", "B"], "removedNames": ["C"], "readdedNames": ["B"] }),
                Some(r#"{"addedNames":["A","B"],"removedNames":["C"],"readdedNames":["B"]}"#),
            ),
            (
                json!({ "addedNames": ["A"], "removedNames": [], "readdedNames": ["B"] }),
                None,
            ),
        ];
        for (announcement, expected) in cases {
            assert_eq!(
                hydrate_tool_search_announcement(Some(&announcement))
                    .map(|parsed| serde_json::to_string(&parsed).expect("serializes")),
                expected.map(str::to_string),
                "{announcement}"
            );
        }
    }
}
