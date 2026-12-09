//! Port of `apps/zcode-cli/packages/core/src/plugin-reference/index.ts` (25 lines): the exit of
//! the core module of plugin references in a conversation (the @ Plugin capability hint).

pub use super::catalog::{build_plugin_reference_catalog, find_plugin_reference_catalog_entry};
pub use super::references::{
    ExtractPluginReferencesResult, MAX_PLUGIN_REFERENCES_PER_TURN, extract_plugin_references,
    is_valid_plugin_stable_id,
};
pub use super::reminder::{
    BuildPluginReferenceReminderInput, BuildPluginReferenceReminderResult, LivePluginMcpServer,
    LivePluginSkill, LivePluginSubagent, MAX_PLUGIN_REFERENCE_MCP_SERVERS,
    MAX_PLUGIN_REFERENCE_REMINDER_BYTES, MAX_PLUGIN_REFERENCE_SKILLS,
    MAX_PLUGIN_REFERENCE_SUBAGENTS, PluginReferenceReminderDiagnostics, PluginReferenceSkipReason,
    build_plugin_reference_reminder_body,
};
