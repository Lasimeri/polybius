//! Port of `apps/zcode-cli/packages/core/src/subagent/listing.ts`: the agent listing as a delta.
//! The first request that offers the Agent tool carries every active agent type; later requests
//! carry a listing only when the active types changed since what the history announced (added
//! types, removed types).
//!
//! Difference: the history is the runtime's message entries in the original
//! (`RuntimeMessageEntry`, agent/message-history.ts, not ported); here the caller hands the deltas
//! of the history's `agent_listing_delta` attachments in their order, which is all the original
//! reads of the entries. The result is the attachment's body and its delta (the original's
//! `RuntimeAttachmentEntry` with `metadata.source` [`AGENT_LISTING_DELTA_SOURCE`]).

use std::collections::HashSet;

use crate::agent::agent_listing_metadata::AgentListingDelta;
use crate::context::sections::skills::locale_compare;
use crate::subagent::definitions::AgentDefinitionsSnapshot;
use crate::subagent::profile::{AgentProfile, format_agent_profile_for_prompt};

/// The metadata source of the listing's attachment.
pub const AGENT_LISTING_DELTA_SOURCE: &str = "agent_listing_delta";

const INITIAL_HEADING: &str = "Available agent types for the Agent tool:";
const ADDED_HEADING: &str = "New agent types are now available for the Agent tool:";
const REMOVED_HEADING: &str = "The following agent types are no longer available:";
const AMBIENT_CONTEXT_NOTE: &str = "This is ambient context \u{2014} do not narrate it to the user unless they ask or it is directly relevant to their request.";
const CONCURRENCY_NOTE: &str = "When you launch multiple agents for independent work, send them in a single message with multiple tool uses so they run concurrently.";

/// The input of [`collect_agent_listing_attachment`].
pub struct AgentListingInput<'a> {
    /// The active agent types.
    pub definitions: &'a AgentDefinitionsSnapshot,
    /// The deltas the history announced, oldest first.
    pub announced: &'a [AgentListingDelta],
    /// The names of the tools of the request.
    pub tools: &'a [String],
    /// Explore's tools as the embedded search branch has them.
    pub embedded_search_enabled: Option<bool>,
}

/// The listing's attachment: the body (not yet wrapped in `<system-reminder>`) and the delta to
/// persist with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentListingAttachment {
    /// The body.
    pub content: String,
    /// The structured delta.
    pub delta: AgentListingDelta,
}

/// `collectAgentListingAttachment`: nothing when the Agent tool is not offered or nothing changed
/// since the announced deltas.
pub fn collect_agent_listing_attachment(
    input: &AgentListingInput<'_>,
) -> Option<AgentListingAttachment> {
    if !input.tools.iter().any(|tool| tool == "Agent") {
        return None;
    }
    // A `Set` in insertion order: added names join it, removed names leave it.
    let mut announced: Vec<String> = Vec::new();
    for delta in input.announced {
        for name in &delta.added_types {
            if !announced.contains(name) {
                announced.push(name.clone());
            }
        }
        for name in &delta.removed_types {
            announced.retain(|known| known != name);
        }
    }
    let active = &input.definitions.active_agents;
    let current: HashSet<&str> = active.iter().map(|profile| profile.name.as_str()).collect();
    let mut added: Vec<&AgentProfile> = active
        .iter()
        .filter(|profile| !announced.contains(&profile.name))
        .collect();
    let mut removed_types: Vec<String> = announced
        .iter()
        .filter(|name| !current.contains(name.as_str()))
        .cloned()
        .collect();
    if added.is_empty() && removed_types.is_empty() {
        return None;
    }
    added.sort_by(|left, right| locale_compare(&left.name, &right.name));
    // `Array.prototype.sort()` without a comparator: UTF-16 code unit order.
    removed_types.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
    let delta = AgentListingDelta {
        added_types: added.iter().map(|profile| profile.name.clone()).collect(),
        added_lines: added
            .iter()
            .map(|profile| format_agent_profile_for_prompt(profile, input.embedded_search_enabled))
            .collect(),
        removed_types,
        is_initial: announced.is_empty(),
        show_concurrency_note: true,
    };
    Some(AgentListingAttachment {
        content: format_agent_listing_delta(&delta),
        delta,
    })
}

/// `formatAgentListingDelta`.
fn format_agent_listing_delta(delta: &AgentListingDelta) -> String {
    let mut sections: Vec<String> = Vec::new();
    if !delta.added_lines.is_empty() {
        let heading = if delta.is_initial {
            INITIAL_HEADING
        } else {
            ADDED_HEADING
        };
        sections.push(format!("{heading}\n{}", delta.added_lines.join("\n")));
    }
    if !delta.removed_types.is_empty() {
        let removed: Vec<String> = delta
            .removed_types
            .iter()
            .map(|name| format!("- {name}"))
            .collect();
        sections.push(format!("{REMOVED_HEADING}\n{}", removed.join("\n")));
        sections.push(AMBIENT_CONTEXT_NOTE.to_string());
    }
    if delta.is_initial && delta.show_concurrency_note {
        sections.push(CONCURRENCY_NOTE.to_string());
    }
    sections.join("\n\n")
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::subagent::definitions::create_agent_definitions_reader;
    use crate::subagent::profile::AgentProfileSource;

    /// The listing of the golden first request (ref/golden/req-001.json, recorded on the
    /// embedded search branch): the fourth message, inside its `<system-reminder>`.
    fn golden_listing() -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../ref/golden/req-001.json");
        let text = std::fs::read_to_string(&path).expect("the golden request is in the tree");
        let request: Value = serde_json::from_str(&text).expect("the golden request is JSON");
        let messages = request["body"]["messages"].as_array().expect("messages");
        let listing = messages
            .iter()
            .filter_map(|message| message["content"].as_str())
            .find(|content| content.contains(INITIAL_HEADING))
            .expect("the golden request lists the agents");
        listing
            .strip_prefix("<system-reminder>\n")
            .and_then(|body| body.strip_suffix("\n</system-reminder>"))
            .expect("one system reminder")
            .to_string()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_first_listing_is_the_golden_one_and_is_sent_once() {
        let definitions = create_agent_definitions_reader(&[], None)();
        let tools = names(&["Agent", "Bash", "Read"]);
        let first = collect_agent_listing_attachment(&AgentListingInput {
            definitions: &definitions,
            announced: &[],
            tools: &tools,
            embedded_search_enabled: Some(true),
        })
        .expect("a first listing");
        assert_eq!(first.content, golden_listing());
        assert_eq!(
            first.delta.added_types,
            names(&["Explore", "general-purpose"])
        );
        assert!(first.delta.is_initial);
        let again = collect_agent_listing_attachment(&AgentListingInput {
            definitions: &definitions,
            announced: std::slice::from_ref(&first.delta),
            tools: &tools,
            embedded_search_enabled: Some(true),
        });
        assert_eq!(again, None);
        let without_agent = collect_agent_listing_attachment(&AgentListingInput {
            definitions: &definitions,
            announced: &[],
            tools: &names(&["Bash"]),
            embedded_search_enabled: Some(true),
        });
        assert_eq!(without_agent, None);
    }

    #[test]
    fn a_changed_set_is_announced_as_a_delta() {
        let mut reviewer = crate::subagent::profile::create_built_in_explore_agent_profile(None);
        reviewer.name = "reviewer".to_string();
        reviewer.source = AgentProfileSource::Project;
        reviewer.description = "Reviews.".to_string();
        reviewer.tools = None;
        let before = AgentListingDelta {
            added_types: names(&["Explore", "general-purpose", "gone"]),
            added_lines: names(&["a", "b", "c"]),
            removed_types: Vec::new(),
            is_initial: true,
            show_concurrency_note: true,
        };
        let definitions = create_agent_definitions_reader(&[reviewer], None)();
        let tools = names(&["Agent"]);
        let delta = collect_agent_listing_attachment(&AgentListingInput {
            definitions: &definitions,
            announced: &[before],
            tools: &tools,
            embedded_search_enabled: None,
        })
        .expect("a delta");
        assert_eq!(
            delta.content,
            [
                "New agent types are now available for the Agent tool:\n- reviewer: Reviews.",
                "The following agent types are no longer available:\n- gone",
                AMBIENT_CONTEXT_NOTE,
            ]
            .join("\n\n")
        );
        assert!(!delta.delta.is_initial);
    }
}
