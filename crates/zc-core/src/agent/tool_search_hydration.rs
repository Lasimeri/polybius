//! Port of `apps/zcode-cli/packages/core/src/agent/tool-search-hydration.ts` (29 lines): the
//! ToolSearch content, compaction discovery and announcement of a restored session.
//!
//! WAITS ON: `compact_discovery_metadata` (tool/search/history.rs, lane t2, a skeleton) and
//! `ToolSearchAnnouncement`, the type inferred from `tool_search_announcement_schema`
//! (zc-contracts tools/tool_search.rs has the schema, not the type). Written, not compiled.
//!
//! Mapping: `safeParse` is `schema.parse(&value)` followed by `zc_schema::typed::from_value`,
//! a failure of either being the original's `success: false`; `undefined` is `None`.

#[cfg(any())]
mod unverified {
    use std::sync::Arc;

    use serde_json::Value;
    use zc_contracts::compact::index::{CompactBoundaryPayload, compact_boundary_payload_schema};
    use zc_contracts::logging::logger::{LogContext, Logger};
    use zc_contracts::tools::tool_search::{
        PersistedToolSearchContentItem, ToolSearchAnnouncement,
        persisted_tool_search_content_schema, tool_search_announcement_schema,
    };

    use crate::agent::message_history::RuntimeMessageCompactBoundary;
    use crate::tool::search::history::compact_discovery_metadata;

    /// `hydrateToolSearchContent(value, logger?)`: the persisted content when it is valid; an
    /// invalid one is logged and falls back to the legacy tool result.
    pub fn hydrate_tool_search_content(
        value: Option<&Value>,
        logger: Option<&Arc<dyn Logger>>,
    ) -> Option<Vec<PersistedToolSearchContentItem>> {
        let value = value?;
        let parsed = persisted_tool_search_content_schema()
            .parse(value)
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
        let parsed: CompactBoundaryPayload = compact_boundary_payload_schema()
            .parse(value)
            .ok()
            .and_then(|parsed| zc_schema::typed::from_value(parsed).ok())?;
        Some(compact_discovery_metadata(&parsed))
    }

    /// `hydrateToolSearchAnnouncement(value)`.
    pub fn hydrate_tool_search_announcement(
        value: Option<&Value>,
    ) -> Option<ToolSearchAnnouncement> {
        let value = value?;
        tool_search_announcement_schema()
            .parse(value)
            .ok()
            .and_then(|parsed| zc_schema::typed::from_value(parsed).ok())
    }
}
