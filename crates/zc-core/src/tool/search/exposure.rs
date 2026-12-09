//! Port of `apps/zcode-cli/packages/core/src/tool/search/exposure.ts` (220 lines): the
//! resolution of the tool search mode, the tools a request exposes, and the ToolSearch
//! announcement attachment.
//!
//! Differences from the original:
//! - `resolveToolSearchMode` throws; here it returns [`ToolSearchModeError`] (its `Display` is the
//!   thrown message), and [`build_tool_exposure`] / [`build_tool_search_announcement`], which call
//!   it, return that error too.
//! - The contracts' `ResolvedToolSearchMode` lives in another crate, so its name (`"off" |
//!   "local" | "native"`) comes from the trait [`ResolvedToolSearchModeName`] (`as_str`).
//! - `ToolExposureInput.registry` (`Pick<ToolRegistry, "get">`) is `Option<&dyn ToolRegistry>`.
//! - The returned `loadedToolCallIds` and the context's `discovered` are `HashSet`s, as
//!   `project_tool_references` and the contracts' `ToolSearchExecutionContext` hold them.
//! - `summarizeToolNames` sorts groups with `localeCompare`; [`locale_compare`] reproduces the
//!   root collation for the names tools have (punctuation before digits before letters, letters
//!   compared without case first, lowercase before uppercase on a tie); it is not a full ICU
//!   collation. Name lists are sorted with `Array.prototype.sort`, which for these ASCII names
//!   is byte order (`sort` of `String`).
//! - The private `resolveToolSearchCatalog` and the mode resolution take the two model facts
//!   they read ([`ToolSearchModelFacts`]) so that they are testable without a model.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::fmt;

use zc_contracts::model::Model;
use zc_contracts::model::index::ModelToolContract;
use zc_contracts::tools::deferred_tool_call::DEFERRED_TOOL_CALL_NAME;
use zc_contracts::tools::tool_search::{
    ResolvedToolSearchMode, TOOL_SEARCH_NAME, ToolSearchCandidate, ToolSearchCandidateMcp,
    ToolSearchCapability, ToolSearchExecutionContext, ToolSearchMode,
};

use crate::agent::message_history::{
    RuntimeAttachmentEntry, RuntimeAttachmentEntryKind, RuntimeMessageEntry,
    RuntimeToolSearchAnnouncement, system_reminder_runtime_metadata,
};
use crate::system_reminder::source::SystemReminderSource;
use crate::tool::registry::ToolRegistry;
use crate::tool::search::description::LOCAL_TOOL_SEARCH_DESCRIPTION;
use crate::tool::search::history::{collect_tool_search_history, project_tool_references};
use crate::tool::types::ToolMetadata;

const MAX_REMOVED_NAME_LINES: usize = 30;
const AMBIENT_CONTEXT_NOTICE: &str = "This is ambient context \u{2014} do not narrate it to the \
                                      user unless they ask or it is directly relevant to their \
                                      request.";

fn added_tools_notice() -> String {
    format!(
        "The following deferred tools are now available via {TOOL_SEARCH_NAME}. Their schemas \
         are NOT loaded \u{2014} calling them directly will fail with InputValidationError. Use \
         {TOOL_SEARCH_NAME} with query \"select:<name>[,<name>...]\" to load tool schemas before \
         calling them:"
    )
}

fn local_added_tools_notice() -> String {
    format!(
        "The following deferred tools are available via {TOOL_SEARCH_NAME}. Use query \
         \"select:<name>[,<name>...]\" to load their complete schemas, then call them through \
         {DEFERRED_TOOL_CALL_NAME} with {{name, input}}. Call resident tools directly:"
    )
}

/// The name of a resolved mode (`"off" | "local" | "native"`).
pub trait ResolvedToolSearchModeName {
    /// The original's string value.
    fn as_str(&self) -> &'static str;
}

impl ResolvedToolSearchModeName for ResolvedToolSearchMode {
    fn as_str(&self) -> &'static str {
        match self {
            ResolvedToolSearchMode::Off => "off",
            ResolvedToolSearchMode::Local => "local",
            ResolvedToolSearchMode::Native => "native",
        }
    }
}

/// What `resolveToolSearchMode` throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSearchModeError {
    /// The thrown message.
    pub message: String,
}

impl fmt::Display for ToolSearchModeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ToolSearchModeError {}

/// The two facts of a `Model` the mode resolution reads: `requestCapabilities?.toolSearch` and
/// `properties.supportsToolCall`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolSearchModelFacts {
    /// `model.requestCapabilities?.toolSearch`
    pub capability: Option<ToolSearchCapability>,
    /// `model.properties.supportsToolCall`
    pub supports_tool_call: bool,
}

impl ToolSearchModelFacts {
    /// The facts of `model`.
    pub fn of(model: &dyn Model) -> Self {
        ToolSearchModelFacts {
            capability: model
                .request_capabilities()
                .and_then(|capabilities| capabilities.tool_search),
            supports_tool_call: model.properties().supports_tool_call,
        }
    }
}

/// `resolveToolSearchMode(model, mode = "off")`.
pub fn resolve_tool_search_mode(
    model: &dyn Model,
    mode: Option<ToolSearchMode>,
) -> Result<ResolvedToolSearchMode, ToolSearchModeError> {
    resolve_tool_search_mode_for(ToolSearchModelFacts::of(model), mode)
}

/// [`resolve_tool_search_mode`] over the model's facts.
pub fn resolve_tool_search_mode_for(
    facts: ToolSearchModelFacts,
    mode: Option<ToolSearchMode>,
) -> Result<ResolvedToolSearchMode, ToolSearchModeError> {
    let mode = mode.unwrap_or(ToolSearchMode::Off);
    let capability = facts.capability;
    let protocol_supported = capability.is_some_and(|capability| capability.protocol_supported);
    if mode == ToolSearchMode::Off {
        return Ok(ResolvedToolSearchMode::Off);
    }
    if mode == ToolSearchMode::Native {
        if !protocol_supported {
            return Err(ToolSearchModeError {
                message: "--toolsearch-mode native requires an Anthropic Messages provider."
                    .to_string(),
            });
        }
        return Ok(ResolvedToolSearchMode::Native);
    }
    if mode == ToolSearchMode::Auto
        && protocol_supported
        && capability.is_some_and(|capability| capability.default_enabled)
    {
        return Ok(ResolvedToolSearchMode::Native);
    }
    if facts.supports_tool_call {
        return Ok(ResolvedToolSearchMode::Local);
    }
    if mode == ToolSearchMode::Local {
        return Err(ToolSearchModeError {
            message: "--toolsearch-mode local requires a provider that supports tool calls."
                .to_string(),
        });
    }
    Ok(ResolvedToolSearchMode::Off)
}

/// `isDeferredTool(tool, metadata?)`.
pub fn is_deferred_tool(tool: &ModelToolContract, metadata: Option<&ToolMetadata>) -> bool {
    tool.name != TOOL_SEARCH_NAME
        && tool.name != DEFERRED_TOOL_CALL_NAME
        && tool.provider_native.is_none()
        && metadata.and_then(|metadata| metadata.always_load) != Some(true)
        && (metadata.and_then(|metadata| metadata.should_defer) == Some(true)
            || metadata.is_some_and(|metadata| metadata.mcp_presentation.is_some()))
}

/// `ToolExposureInput`.
#[derive(Clone, Copy)]
pub struct BuildToolExposureInput<'a> {
    /// `model`
    pub model: &'a dyn Model,
    /// `mode?`
    pub mode: Option<ToolSearchMode>,
    /// `tools`
    pub tools: &'a [ModelToolContract],
    /// `registry?` (`Pick<ToolRegistry, "get">`)
    pub registry: Option<&'a dyn ToolRegistry>,
    /// `entries`
    pub entries: &'a [RuntimeMessageEntry],
}

/// The original's name of [`BuildToolExposureInput`].
pub type ToolExposureInput<'a> = BuildToolExposureInput<'a>;

/// Why tool search is on or off (`reason` of `buildToolExposure`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolExposureReason {
    /// `"native"`
    Native,
    /// `"local"`
    Local,
    /// `"provider_disabled"`
    ProviderDisabled,
    /// `"no_deferred_tools"`
    NoDeferredTools,
    /// `"tool_unavailable"`
    ToolUnavailable,
}

impl ToolExposureReason {
    /// The original's string value.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolExposureReason::Native => "native",
            ToolExposureReason::Local => "local",
            ToolExposureReason::ProviderDisabled => "provider_disabled",
            ToolExposureReason::NoDeferredTools => "no_deferred_tools",
            ToolExposureReason::ToolUnavailable => "tool_unavailable",
        }
    }
}

struct ToolSearchCatalog {
    catalog: Vec<ToolSearchCandidate>,
    deferred: HashSet<String>,
    /// The deferred names in catalog order (the original's `Set` iteration order).
    deferred_order: Vec<String>,
    enabled: bool,
    mode: ResolvedToolSearchMode,
    reason: ToolExposureReason,
}

/// The parts of [`BuildToolExposureInput`] the catalog reads, with the model reduced to its facts.
#[derive(Clone, Copy)]
struct CatalogInput<'a> {
    facts: ToolSearchModelFacts,
    mode: Option<ToolSearchMode>,
    tools: &'a [ModelToolContract],
    registry: Option<&'a dyn ToolRegistry>,
}

impl<'a> CatalogInput<'a> {
    fn of(input: &BuildToolExposureInput<'a>) -> Self {
        CatalogInput {
            facts: ToolSearchModelFacts::of(input.model),
            mode: input.mode,
            tools: input.tools,
            registry: input.registry,
        }
    }
}

fn resolve_tool_search_catalog(
    input: CatalogInput<'_>,
    pre_compact_discovered_tools: &HashSet<String>,
) -> Result<ToolSearchCatalog, ToolSearchModeError> {
    let requested_mode = resolve_tool_search_mode_for(input.facts, input.mode)?;
    let mut has_configured_deferred = false;
    let catalog: Vec<ToolSearchCandidate> = input
        .tools
        .iter()
        .filter(|tool| {
            requested_mode == ResolvedToolSearchMode::Local || tool.name != DEFERRED_TOOL_CALL_NAME
        })
        .map(|tool| {
            let entry = input.registry.and_then(|registry| registry.get(&tool.name));
            let metadata = entry.as_ref().map(|entry| &entry.metadata);
            let configured_deferred = is_deferred_tool(tool, metadata);
            has_configured_deferred |= configured_deferred;
            ToolSearchCandidate {
                name: tool.name.clone(),
                // `ToolEntry.aliases?`: an entry without aliases holds an empty list here.
                aliases: entry
                    .as_ref()
                    .filter(|entry| !entry.aliases.is_empty())
                    .map(|entry| entry.aliases.clone()),
                description: tool.description.clone(),
                search_hint: metadata.and_then(|metadata| metadata.search_hint.clone()),
                mcp: metadata
                    .and_then(|metadata| metadata.mcp_presentation.as_ref())
                    .map(|mcp| ToolSearchCandidateMcp {
                        server_name: mcp.server_name.clone(),
                        tool_name: mcp.tool_name.clone(),
                    }),
                deferred: configured_deferred
                    && !(requested_mode == ResolvedToolSearchMode::Local
                        && pre_compact_discovered_tools.contains(&tool.name)),
            }
        })
        .collect();
    let deferred_order: Vec<String> = catalog
        .iter()
        .filter(|tool| tool.deferred)
        .map(|tool| tool.name.clone())
        .collect();
    let deferred: HashSet<String> = deferred_order.iter().cloned().collect();
    let controls_available = catalog.iter().any(|tool| tool.name == TOOL_SEARCH_NAME)
        && (requested_mode != ResolvedToolSearchMode::Local
            || catalog
                .iter()
                .any(|tool| tool.name == DEFERRED_TOOL_CALL_NAME));
    // After every tool is promoted the control entry still handles later catalog changes; the
    // remaining deferred count must not switch Local off.
    let enabled = requested_mode != ResolvedToolSearchMode::Off
        && has_configured_deferred
        && controls_available;
    let mode = if enabled {
        requested_mode
    } else {
        ResolvedToolSearchMode::Off
    };
    let reason = if enabled {
        match mode {
            ResolvedToolSearchMode::Native => ToolExposureReason::Native,
            _ => ToolExposureReason::Local,
        }
    } else if requested_mode == ResolvedToolSearchMode::Off {
        ToolExposureReason::ProviderDisabled
    } else if !has_configured_deferred {
        ToolExposureReason::NoDeferredTools
    } else {
        ToolExposureReason::ToolUnavailable
    };
    Ok(ToolSearchCatalog {
        catalog,
        deferred,
        deferred_order,
        enabled,
        mode,
        reason,
    })
}

/// What [`build_tool_exposure`] returns.
#[derive(Clone)]
pub struct ToolExposure {
    /// `tools`: the contracts the request sends.
    pub tools: Vec<ModelToolContract>,
    /// `entries`: the projected history.
    pub entries: Vec<RuntimeMessageEntry>,
    /// `loadedToolCallIds`
    pub loaded_tool_call_ids: HashSet<String>,
    /// `enabled`
    pub enabled: bool,
    /// `context`
    pub context: ToolSearchExecutionContext,
    /// `reason`
    pub reason: ToolExposureReason,
}

/// `buildToolExposure(input)`.
pub fn build_tool_exposure(
    input: BuildToolExposureInput<'_>,
) -> Result<ToolExposure, ToolSearchModeError> {
    build_tool_exposure_parts(CatalogInput::of(&input), input.entries)
}

fn build_tool_exposure_parts(
    input: CatalogInput<'_>,
    entries: &[RuntimeMessageEntry],
) -> Result<ToolExposure, ToolSearchModeError> {
    let history = collect_tool_search_history(entries);
    let ToolSearchCatalog {
        catalog,
        deferred,
        enabled,
        mode,
        reason,
        ..
    } = resolve_tool_search_catalog(input, &history.pre_compact_discovered_tools)?;
    let tools: Vec<ModelToolContract> = input
        .tools
        .iter()
        .filter(|tool| {
            if tool.name == TOOL_SEARCH_NAME {
                return enabled;
            }
            if tool.name == DEFERRED_TOOL_CALL_NAME {
                return mode == ResolvedToolSearchMode::Local;
            }
            mode == ResolvedToolSearchMode::Off
                || !deferred.contains(&tool.name)
                || (mode == ResolvedToolSearchMode::Native
                    && history.discovered.contains(&tool.name))
        })
        .map(|tool| {
            let mut contract = tool.clone();
            contract.defer_loading = None;
            if mode == ResolvedToolSearchMode::Local && tool.name == TOOL_SEARCH_NAME {
                contract.description = Some(LOCAL_TOOL_SEARCH_DESCRIPTION.to_string());
                return contract;
            }
            if mode == ResolvedToolSearchMode::Native && deferred.contains(&tool.name) {
                contract.defer_loading = Some(true);
            }
            contract
        })
        .collect();
    // Local uses the whole catalog, and the resident control tools override the original text
    // with the definitions actually sent.
    let projection_tools: Vec<ModelToolContract> = if mode == ResolvedToolSearchMode::Local {
        input.tools.iter().chain(tools.iter()).cloned().collect()
    } else {
        tools.clone()
    };
    let projection = project_tool_references(entries, mode, &projection_tools, Some(&deferred));
    Ok(ToolExposure {
        tools,
        entries: projection.entries,
        loaded_tool_call_ids: projection.loaded_tool_call_ids,
        enabled,
        context: ToolSearchExecutionContext {
            mode,
            enabled,
            catalog,
            discovered: history.discovered,
        },
        reason,
    })
}

/// `buildToolSearchAnnouncement(input, compactDiscoveredTools?)`: called only by the normal
/// reminder collection and the compaction rebuild, after the history is committed.
pub fn build_tool_search_announcement(
    input: BuildToolExposureInput<'_>,
    compact_discovered_tools: Option<&HashSet<String>>,
) -> Result<Option<RuntimeMessageEntry>, ToolSearchModeError> {
    build_tool_search_announcement_parts(
        CatalogInput::of(&input),
        input.entries,
        compact_discovered_tools,
    )
}

fn build_tool_search_announcement_parts(
    input: CatalogInput<'_>,
    entries: &[RuntimeMessageEntry],
    compact_discovered_tools: Option<&HashSet<String>>,
) -> Result<Option<RuntimeMessageEntry>, ToolSearchModeError> {
    // Off needs no announcement and no promotion facts: the off path does not scan the history.
    if resolve_tool_search_mode_for(input.facts, input.mode)? == ResolvedToolSearchMode::Off {
        return Ok(None);
    }
    // State is restored only from the announcement facts kept in the history; a restore notice
    // is not a full listing, so names whose listing was compacted away are listed again.
    let mut announced: HashSet<String> = HashSet::new();
    let mut listed: HashSet<String> = HashSet::new();
    let mut pre_compact_discovered_tools: HashSet<String> =
        compact_discovered_tools.cloned().unwrap_or_default();
    for entry in entries {
        let metadata = match entry {
            RuntimeMessageEntry::Attachment(entry) => Some(&entry.metadata),
            RuntimeMessageEntry::Message(entry) => entry.metadata.as_ref(),
        };
        let Some(metadata) = metadata else {
            continue;
        };
        if let Some(names) = metadata
            .compact_boundary
            .as_ref()
            .and_then(|boundary| boundary.pre_compact_discovered_tools.as_ref())
        {
            pre_compact_discovered_tools.extend(names.iter().cloned());
        }
        let Some(delta) = metadata.tool_search_announcement.as_ref() else {
            continue;
        };
        let readded: HashSet<&String> = delta.readded_names.iter().collect();
        for name in &delta.added_names {
            announced.insert(name.clone());
            if !readded.contains(name) {
                listed.insert(name.clone());
            }
        }
        for name in &delta.removed_names {
            announced.remove(name);
        }
    }
    let catalog = resolve_tool_search_catalog(input, &pre_compact_discovered_tools)?;
    if !catalog.enabled {
        return Ok(None);
    }
    let mut names = catalog.deferred_order.clone();
    names.sort();
    let added_names: Vec<String> = names
        .iter()
        .filter(|name| !announced.contains(*name) || !listed.contains(*name))
        .cloned()
        .collect();
    let readded_names: Vec<String> = names
        .iter()
        .filter(|name| !announced.contains(*name) && listed.contains(*name))
        .cloned()
        .collect();
    // A deferred tool switched to alwaysLoad is still available: removal is checked against the
    // whole current scoped catalog.
    let available: HashSet<&str> = input.tools.iter().map(|tool| tool.name.as_str()).collect();
    let mut removed_names: Vec<String> = announced
        .iter()
        .filter(|name| !available.contains(name.as_str()))
        .cloned()
        .collect();
    removed_names.sort();
    if added_names.is_empty() && removed_names.is_empty() {
        return Ok(None);
    }
    let readded: HashSet<&String> = readded_names.iter().collect();
    let listed_names: Vec<&str> = added_names
        .iter()
        .filter(|name| !readded.contains(name))
        .map(String::as_str)
        .collect();
    let mut paragraphs: Vec<String> = Vec::new();
    if !listed_names.is_empty() {
        let notice = if catalog.mode == ResolvedToolSearchMode::Local {
            local_added_tools_notice()
        } else {
            added_tools_notice()
        };
        paragraphs.push(format!("{notice}\n{}", listed_names.join("\n")));
    }
    // A catalog change only proves current availability; it says nothing about the MCP
    // connection state or another cause of the change.
    if !readded_names.is_empty() {
        paragraphs.push(format!(
            "{} deferred tool{} available again (names announced earlier in this conversation): \
             {}. Load via {TOOL_SEARCH_NAME} as before.",
            readded_names.len(),
            if readded_names.len() == 1 {
                " is"
            } else {
                "s are"
            },
            summarize_tool_names(&readded_names)
        ));
    }
    if !removed_names.is_empty() {
        // The names stay whole in the metadata; only the model-visible text groups by server so
        // that a large removal does not flood the context.
        paragraphs.push(if removed_names.len() > MAX_REMOVED_NAME_LINES {
            format!(
                "{} deferred tools are no longer available: {}. Do not search for them \u{2014} \
                 {TOOL_SEARCH_NAME} will return no match.",
                removed_names.len(),
                summarize_tool_names(&removed_names)
            )
        } else {
            format!(
                "The following deferred tools are no longer available. Do not search for them \
                 \u{2014} {TOOL_SEARCH_NAME} will return no match:\n{}",
                removed_names.join("\n")
            )
        });
        paragraphs.push(AMBIENT_CONTEXT_NOTICE.to_string());
    }
    let mut metadata =
        system_reminder_runtime_metadata(SystemReminderSource::ToolSearchAnnouncement);
    metadata.tool_search_announcement = Some(RuntimeToolSearchAnnouncement {
        added_names,
        removed_names,
        readded_names,
    });
    Ok(Some(RuntimeMessageEntry::Attachment(
        RuntimeAttachmentEntry {
            kind: RuntimeAttachmentEntryKind::Attachment,
            content: paragraphs.join("\n\n"),
            cache_control: None,
            metadata,
        },
    )))
}

fn summarize_tool_names(names: &[String]) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for name in names {
        let group = if name.starts_with("mcp__") {
            let parts: Vec<&str> = name.split("__").take(2).collect();
            format!("{}__*", parts.join("__"))
        } else {
            name.clone()
        };
        *counts.entry(group).or_insert(0) += 1;
    }
    let mut groups: Vec<(String, usize)> = counts.into_iter().collect();
    groups.sort_by(|(a, _), (b, _)| locale_compare(a, b));
    groups
        .into_iter()
        .map(|(name, count)| {
            if count > 1 {
                format!("{name} ({count})")
            } else {
                name
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The ASCII punctuation and symbols in the order `localeCompare` (en-US, ICU) sorts them,
/// printed by `lanes/t8/step18_probe.ts` (no two of them tie).
const ASCII_PUNCTUATION_ORDER: &[u8; 32] = b"_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// `ASCII_PUNCTUATION_ORDER` inverted at compile time: a byte's rank, or `u8::MAX`.
const ASCII_PUNCTUATION_RANK: [u8; 128] = {
    let mut rank = [u8::MAX; 128];
    let mut index = 0;
    while index < ASCII_PUNCTUATION_ORDER.len() {
        rank[ASCII_PUNCTUATION_ORDER[index] as usize] = index as u8;
        index += 1;
    }
    rank
};

/// The primary weight of a character in the root collation, for tool names: ASCII
/// punctuation and symbols first (in the pinned ICU order), then any other non-alphanumeric
/// character (by code point; not pinned), then digits, then letters without case.
fn primary_weight(character: char) -> (u8, u32) {
    let code = character as u32;
    if character.is_ascii_digit() {
        (2, code)
    } else if character.is_alphabetic() {
        (
            3,
            character.to_lowercase().next().unwrap_or(character) as u32,
        )
    } else {
        match ASCII_PUNCTUATION_RANK.get(code as usize) {
            Some(&rank) if rank != u8::MAX => (0, u32::from(rank)),
            _ => (1, code),
        }
    }
}

/// `a.localeCompare(b)` for tool names (see the module notes). Pinned (test
/// `locale_compare_matches_the_original`, probe `lanes/t8/step18_probe.ts`, en-US) on the 32
/// ASCII punctuation and symbol characters and on these names: `mcp__b`, `Read`, `read`,
/// `_x`, `a1`, `a_b`, `aB`, `ab`, `Ab`, `9z`, `-x`, `mcp__A__x`, `Bash`, `bash2`, `glob`,
/// `a-b`, `a.b`, `a`, `A`, `Glob`, `10`, `9`. Not pinned: white space, control characters and
/// non-ASCII text (no collation library is allowed), for which it is not a full ICU collation.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    let primary = a
        .chars()
        .map(primary_weight)
        .cmp(b.chars().map(primary_weight));
    if primary != Ordering::Equal {
        return primary;
    }
    // Tertiary: lowercase before uppercase at the first difference of case.
    for (x, y) in a.chars().zip(b.chars()) {
        if x != y {
            return match (x.is_lowercase(), y.is_lowercase()) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => x.cmp(&y),
            };
        }
    }
    a.len().cmp(&b.len())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::tool::handlers::glob::glob_tool_entry;
    use crate::tool::registry::{ToolRegistryRegisterOptions, create_tool_registry};

    fn facts(capability: Option<(bool, bool)>, supports_tool_call: bool) -> ToolSearchModelFacts {
        ToolSearchModelFacts {
            capability: capability.map(|(protocol_supported, default_enabled)| {
                ToolSearchCapability {
                    protocol_supported,
                    default_enabled,
                }
            }),
            supports_tool_call,
        }
    }

    fn mode_text(facts: ToolSearchModelFacts, mode: Option<ToolSearchMode>) -> String {
        match resolve_tool_search_mode_for(facts, mode) {
            Ok(mode) => mode.as_str().to_string(),
            Err(error) => format!("ERR:{error}"),
        }
    }

    // Pinned by `lanes/t8/step8_probe.ts` (the 25 lines `mode_*`).
    #[test]
    fn resolves_the_mode_like_the_original() {
        let native = "ERR:--toolsearch-mode native requires an Anthropic Messages provider.";
        let local = "ERR:--toolsearch-mode local requires a provider that supports tool calls.";
        let modes = [
            None,
            Some(ToolSearchMode::Off),
            Some(ToolSearchMode::Native),
            Some(ToolSearchMode::Auto),
            Some(ToolSearchMode::Local),
        ];
        let cases: [(ToolSearchModelFacts, [&str; 5]); 5] = [
            (facts(None, false), ["off", "off", native, "off", local]),
            (facts(None, true), ["off", "off", native, "local", "local"]),
            (
                facts(Some((true, true)), true),
                ["off", "off", "native", "native", "local"],
            ),
            (
                facts(Some((true, false)), true),
                ["off", "off", "native", "local", "local"],
            ),
            (
                facts(Some((true, false)), false),
                ["off", "off", "native", "off", local],
            ),
        ];
        for (facts, expected) in cases {
            for (mode, expected) in modes.iter().zip(expected) {
                assert_eq!(mode_text(facts, *mode), expected, "{facts:?} {mode:?}");
            }
        }
    }

    fn contract(name: &str, description: &str) -> ModelToolContract {
        serde_json::from_value(json!({
            "name": name,
            "description": description,
            "inputSchema": {"type": "object"},
        }))
        .expect("contract")
    }

    fn tools() -> Vec<ModelToolContract> {
        let mut mcp = contract("mcp__s__t", "mcp tool");
        mcp.defer_loading = Some(false);
        vec![
            contract("Read", "read"),
            contract("ToolSearch", "search"),
            contract("DeferredToolCall", "call"),
            mcp,
            contract("Todo", "todo"),
            contract("Always", "always"),
        ]
    }

    fn registry() -> Arc<dyn ToolRegistry> {
        let registry = create_tool_registry();
        let entry = |name: &str, metadata: Value, aliases: &[&str]| {
            let mut entry = glob_tool_entry();
            entry.metadata.name = name.to_string();
            let mut base = serde_json::to_value(&entry.metadata).expect("metadata");
            if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), metadata) {
                base.extend(extra);
            }
            entry.metadata = serde_json::from_value(base).expect("metadata");
            entry.aliases = aliases.iter().map(|alias| alias.to_string()).collect();
            entry
        };
        registry.register(
            entry(
                "mcp__s__t",
                json!({"mcpPresentation": {"serverName": "s", "toolName": "t"}}),
                &[],
            ),
            ToolRegistryRegisterOptions::default(),
        );
        registry.register(
            entry(
                "Todo",
                json!({"shouldDefer": true, "searchHint": "tasks"}),
                &["T"],
            ),
            ToolRegistryRegisterOptions::default(),
        );
        registry.register(
            entry(
                "Always",
                json!({"shouldDefer": true, "alwaysLoad": true}),
                &[],
            ),
            ToolRegistryRegisterOptions::default(),
        );
        registry
    }

    fn entries() -> Vec<RuntimeMessageEntry> {
        serde_json::from_value(json!([
            {"kind": "message", "message": {"role": "assistant", "content": "x"}},
            {"kind": "message", "message": {
                "role": "tool", "toolCallId": "c1", "toolName": "ToolSearch",
                "content": [{"type": "tool_reference", "toolName": "Todo"}],
            }},
        ]))
        .expect("entries")
    }

    struct Shown {
        tools: Value,
        loaded: Vec<String>,
        entries: Value,
        enabled: bool,
        mode: &'static str,
        discovered: Vec<String>,
        catalog: Value,
        reason: &'static str,
    }

    fn show(
        mode: ToolSearchMode,
        tools: &[ModelToolContract],
        registry: Option<&dyn ToolRegistry>,
        entries: &[RuntimeMessageEntry],
    ) -> Shown {
        let exposure =
            build_tool_exposure_parts(input(mode, tools, registry), entries).expect("exposure");
        let mut loaded: Vec<String> = exposure.loaded_tool_call_ids.into_iter().collect();
        loaded.sort();
        let mut discovered: Vec<String> = exposure.context.discovered.into_iter().collect();
        discovered.sort();
        Shown {
            tools: Value::Array(
                exposure
                    .tools
                    .iter()
                    .map(|tool| json!([tool.name, tool.defer_loading, tool.description]))
                    .collect(),
            ),
            loaded,
            entries: serde_json::to_value(&exposure.entries).expect("entries"),
            enabled: exposure.enabled,
            mode: exposure.context.mode.as_str(),
            discovered,
            catalog: serde_json::to_value(&exposure.context.catalog).expect("catalog"),
            reason: exposure.reason.as_str(),
        }
    }

    /// The probe's model: `toolSearch {protocolSupported: true, defaultEnabled: true}`, tool
    /// calls supported. The tests give the model's facts directly instead of a `Model`.
    fn input<'a>(
        mode: ToolSearchMode,
        tools: &'a [ModelToolContract],
        registry: Option<&'a dyn ToolRegistry>,
    ) -> CatalogInput<'a> {
        CatalogInput {
            facts: facts(Some((true, true)), true),
            mode: Some(mode),
            tools,
            registry,
        }
    }

    fn expected_catalog(mcp_deferred: bool, with_call: bool) -> Value {
        let mut catalog = vec![
            json!({"name": "Read", "description": "read", "deferred": false}),
            json!({"name": "ToolSearch", "description": "search", "deferred": false}),
        ];
        if with_call {
            catalog.push(
                json!({"name": "DeferredToolCall", "description": "call", "deferred": false}),
            );
        }
        if mcp_deferred {
            catalog.push(json!({"name": "mcp__s__t", "mcp": {"serverName": "s", "toolName": "t"}, "description": "mcp tool", "deferred": true}));
            catalog.push(json!({"name": "Todo", "aliases": ["T"], "description": "todo", "searchHint": "tasks", "deferred": true}));
            catalog.push(json!({"name": "Always", "description": "always", "deferred": false}));
        }
        Value::Array(catalog)
    }

    fn removed_entries() -> Value {
        json!([
            {"kind": "message", "message": {"role": "assistant", "content": "x"}},
            {"kind": "message", "message": {
                "role": "tool", "toolCallId": "c1", "toolName": "ToolSearch",
                "content": [{"type": "text", "text": "[Tool references removed - tool search not enabled]"}],
            }},
        ])
    }

    // Pinned by `lanes/t8/step8_probe.ts` (lines `exp_*`).
    #[test]
    fn builds_the_exposure_like_the_original() {
        let tools = tools();
        let registry = registry();
        let entries = entries();
        let off = show(
            ToolSearchMode::Off,
            &tools,
            Some(registry.as_ref()),
            &entries,
        );
        assert_eq!(
            off.tools,
            json!([
                ["Read", null, "read"],
                ["mcp__s__t", null, "mcp tool"],
                ["Todo", null, "todo"],
                ["Always", null, "always"]
            ])
        );
        assert!(off.loaded.is_empty());
        assert_eq!(off.entries, removed_entries());
        assert!(!off.enabled);
        assert_eq!(off.mode, "off");
        assert_eq!(off.discovered, vec!["Todo".to_string()]);
        assert_eq!(off.reason, "provider_disabled");

        for mode in [ToolSearchMode::Native, ToolSearchMode::Auto] {
            let native = show(mode, &tools, Some(registry.as_ref()), &entries);
            assert_eq!(
                native.tools,
                json!([
                    ["Read", null, "read"],
                    ["ToolSearch", null, "search"],
                    ["Todo", true, "todo"],
                    ["Always", null, "always"]
                ])
            );
            assert_eq!(native.loaded, vec!["c1".to_string()]);
            assert_eq!(
                native.entries,
                serde_json::to_value(&entries).expect("entries")
            );
            assert!(native.enabled);
            assert_eq!(native.mode, "native");
            assert_eq!(native.reason, "native");
        }

        let local = show(
            ToolSearchMode::Local,
            &tools,
            Some(registry.as_ref()),
            &entries,
        );
        assert_eq!(
            local.tools,
            json!([
                ["Read", null, "read"],
                ["ToolSearch", null, LOCAL_TOOL_SEARCH_DESCRIPTION],
                ["DeferredToolCall", null, "call"],
                ["Always", null, "always"]
            ])
        );
        assert!(local.loaded.is_empty());
        assert_eq!(
            local.entries,
            json!([
                {"kind": "message", "message": {"role": "assistant", "content": "x"}},
                {"kind": "message", "message": {
                    "role": "tool", "toolCallId": "c1", "toolName": "ToolSearch",
                    "content": [
                        {"type": "text", "text": "<functions>\n<function>{\"description\":\"todo\",\"name\":\"Todo\",\"parameters\":{\"type\":\"object\"}}</function>\n</functions>"},
                        {"type": "text", "text": "<system-reminder>\nLoaded: Todo. Call it now with DeferredToolCall {\"name\":\"<tool name>\",\"input\":{...}}, using the exact tool name and filling input according to its schema above. No additional ToolSearch is needed before calling these tools.\n</system-reminder>"},
                    ],
                }},
            ])
        );
        assert!(local.enabled);
        assert_eq!(local.mode, "local");
        assert_eq!(local.reason, "local");
        assert_eq!(local.catalog, expected_catalog_local());

        let no_deferred = show(
            ToolSearchMode::Native,
            &tools[..3],
            Some(registry.as_ref()),
            &entries,
        );
        assert_eq!(no_deferred.tools, json!([["Read", null, "read"]]));
        assert_eq!(no_deferred.entries, removed_entries());
        assert_eq!(no_deferred.catalog, expected_catalog(false, false));
        assert_eq!(no_deferred.reason, "no_deferred_tools");

        let without_call: Vec<ModelToolContract> = tools
            .iter()
            .filter(|tool| tool.name != "DeferredToolCall")
            .cloned()
            .collect();
        let no_control = show(
            ToolSearchMode::Local,
            &without_call,
            Some(registry.as_ref()),
            &entries,
        );
        assert_eq!(no_control.mode, "off");
        assert_eq!(no_control.reason, "tool_unavailable");
        assert_eq!(no_control.entries, removed_entries());

        let no_registry = show(ToolSearchMode::Native, &tools, None, &entries);
        assert_eq!(no_registry.reason, "no_deferred_tools");
        assert_eq!(
            no_registry.catalog,
            json!([
                {"name": "Read", "description": "read", "deferred": false},
                {"name": "ToolSearch", "description": "search", "deferred": false},
                {"name": "mcp__s__t", "description": "mcp tool", "deferred": false},
                {"name": "Todo", "description": "todo", "deferred": false},
                {"name": "Always", "description": "always", "deferred": false},
            ])
        );
    }

    fn expected_catalog_local() -> Value {
        expected_catalog(true, true)
    }

    fn announcement(added: &[&str], removed: &[&str], readded: &[&str]) -> RuntimeMessageEntry {
        serde_json::from_value(json!({
            "kind": "attachment",
            "content": "a",
            "metadata": {
                "source": "tool_search_announcement",
                "toolSearchAnnouncement": {"addedNames": added, "removedNames": removed, "readdedNames": readded},
            },
        }))
        .expect("announcement")
    }

    fn announced(
        mode: ToolSearchMode,
        entries: &[RuntimeMessageEntry],
        compact: Option<&HashSet<String>>,
    ) -> Option<Value> {
        let tools = tools();
        let registry = registry();
        build_tool_search_announcement_parts(
            input(mode, &tools, Some(registry.as_ref())),
            entries,
            compact,
        )
        .expect("announcement")
        .map(|entry| serde_json::to_value(entry).expect("entry"))
    }

    fn expected_announcement(
        content: &str,
        added: &[&str],
        removed: &[&str],
        readded: &[&str],
    ) -> Value {
        json!({
            "kind": "attachment",
            "content": content,
            "metadata": {
                "toolSearchAnnouncement": {"addedNames": added, "removedNames": removed, "readdedNames": readded},
                "source": "tool_search_announcement",
            },
        })
    }

    // Pinned by `lanes/t8/step18_probe.ts` (lines `sorted` and `punct`).
    #[test]
    fn locale_compare_matches_the_original() {
        let mut names = [
            "mcp__b",
            "Read",
            "read",
            "_x",
            "a1",
            "a_b",
            "aB",
            "ab",
            "Ab",
            "9z",
            "-x",
            "mcp__A__x",
            "Bash",
            "bash2",
            "glob",
            "a-b",
            "a.b",
            "a",
            "A",
            "Glob",
            "10",
            "9",
        ];
        names.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(
            names,
            [
                "_x",
                "-x",
                "10",
                "9",
                "9z",
                "a",
                "A",
                "a_b",
                "a-b",
                "a.b",
                "a1",
                "ab",
                "aB",
                "Ab",
                "Bash",
                "bash2",
                "glob",
                "Glob",
                "mcp__A__x",
                "mcp__b",
                "read",
                "Read",
            ]
        );
        let mut punctuation: Vec<String> = (0x21u8..0x7f)
            .filter(|byte| !byte.is_ascii_alphanumeric())
            .map(|byte| char::from(byte).to_string())
            .collect();
        punctuation.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(punctuation.concat(), "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$");
    }

    // Pinned by `lanes/t8/step8_probe.ts` (lines `ann_*`).
    #[test]
    fn builds_announcements_like_the_original() {
        let native_notice = "The following deferred tools are now available via ToolSearch. Their schemas are NOT loaded \u{2014} calling them directly will fail with InputValidationError. Use ToolSearch with query \"select:<name>[,<name>...]\" to load tool schemas before calling them:";
        let local_notice = "The following deferred tools are available via ToolSearch. Use query \"select:<name>[,<name>...]\" to load their complete schemas, then call them through DeferredToolCall with {name, input}. Call resident tools directly:";
        let ambient = "This is ambient context \u{2014} do not narrate it to the user unless they ask or it is directly relevant to their request.";
        assert_eq!(announced(ToolSearchMode::Off, &[], None), None);
        assert_eq!(
            announced(ToolSearchMode::Native, &[], None),
            Some(expected_announcement(
                &format!("{native_notice}\nTodo\nmcp__s__t"),
                &["Todo", "mcp__s__t"],
                &[],
                &[]
            ))
        );
        assert_eq!(
            announced(ToolSearchMode::Local, &[], None),
            Some(expected_announcement(
                &format!("{local_notice}\nTodo\nmcp__s__t"),
                &["Todo", "mcp__s__t"],
                &[],
                &[]
            ))
        );
        assert_eq!(
            announced(
                ToolSearchMode::Native,
                &[announcement(&["Todo", "mcp__s__t"], &[], &[])],
                None
            ),
            None
        );
        assert_eq!(
            announced(
                ToolSearchMode::Native,
                &[announcement(
                    &["Todo", "mcp__s__t", "Gone", "mcp__z__q"],
                    &[],
                    &[]
                )],
                None
            ),
            Some(expected_announcement(
                &format!(
                    "The following deferred tools are no longer available. Do not search for them \u{2014} ToolSearch will return no match:\nGone\nmcp__z__q\n\n{ambient}"
                ),
                &[],
                &["Gone", "mcp__z__q"],
                &[]
            ))
        );
        assert_eq!(
            announced(
                ToolSearchMode::Native,
                &[
                    announcement(&["Todo", "mcp__s__t"], &[], &[]),
                    announcement(&[], &["Todo"], &[])
                ],
                None
            ),
            Some(expected_announcement(
                "1 deferred tool is available again (names announced earlier in this conversation): Todo. Load via ToolSearch as before.",
                &["Todo"],
                &[],
                &["Todo"]
            ))
        );
        assert_eq!(
            announced(
                ToolSearchMode::Native,
                &[
                    announcement(&["Todo", "mcp__s__t"], &[], &["Todo"]),
                    announcement(&[], &["Todo"], &[])
                ],
                None
            ),
            Some(expected_announcement(
                &format!("{native_notice}\nTodo"),
                &["Todo"],
                &[],
                &[]
            ))
        );
        let mut many: Vec<String> = (0..31)
            .map(|i| format!("mcp__srv{}__tool{i}", i % 3))
            .collect();
        many.extend(
            ["Zeta", "alpha", "Alpha", "_x", "beta2", "beta10", "mcp__a"].map(String::from),
        );
        let mut all: Vec<&str> = vec!["Todo", "mcp__s__t"];
        all.extend(many.iter().map(String::as_str));
        let mut removed = many.clone();
        removed.sort();
        let removed: Vec<&str> = removed.iter().map(String::as_str).collect();
        assert_eq!(
            removed[..7],
            ["Alpha", "Zeta", "_x", "alpha", "beta10", "beta2", "mcp__a"]
        );
        assert_eq!(
            announced(
                ToolSearchMode::Native,
                &[announcement(&all, &[], &[])],
                None
            ),
            Some(expected_announcement(
                &format!(
                    "38 deferred tools are no longer available: _x, alpha, Alpha, beta10, beta2, mcp__a__*, mcp__srv0__* (11), mcp__srv1__* (10), mcp__srv2__* (10), Zeta. Do not search for them \u{2014} ToolSearch will return no match.\n\n{ambient}"
                ),
                &[],
                &removed,
                &[]
            ))
        );
        let boundary: RuntimeMessageEntry = serde_json::from_value(json!({
            "kind": "attachment", "content": "b",
            "metadata": {"source": "real_user", "compactBoundary": {"boundaryId": "b", "preCompactDiscoveredTools": ["Todo"]}},
        }))
        .expect("boundary");
        assert_eq!(
            announced(ToolSearchMode::Local, &[boundary], None),
            Some(expected_announcement(
                &format!("{local_notice}\nmcp__s__t"),
                &["mcp__s__t"],
                &[],
                &[]
            ))
        );
        let compact: HashSet<String> = ["mcp__s__t".to_string()].into_iter().collect();
        assert_eq!(
            announced(ToolSearchMode::Local, &[], Some(&compact)),
            Some(expected_announcement(
                &format!("{local_notice}\nTodo"),
                &["Todo"],
                &[],
                &[]
            ))
        );
    }
}
