//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/agent-listing.ts`: the runtime's
//! agent listing before a request.
//!
//! `collectRuntimeAgentListing` is ported over the runtime's pieces it reads (the agent
//! definitions and the embedded search switch), because `AgentRuntimeInternal` is not ported.
//! NOT PORTED: `appendRuntimeAgentListing` (persist the listing as a synthetic user notice in the
//! runtime's session store, then commit it to the turn's request entries): neither the runtime
//! nor its session store exists in the port. The chat screen does the same in its own turn loop
//! (`polybius::chat_agent`): the listing becomes a reminder of source
//! `agent_listing_delta` in front of the first request and its delta is kept by the session.

use crate::agent::agent_listing_metadata::AgentListingDelta;
use crate::subagent::definitions::AgentDefinitionsSnapshot;
use crate::subagent::listing::{
    AgentListingAttachment, AgentListingInput, collect_agent_listing_attachment,
};

/// `collectRuntimeAgentListing`: the listing when the request offers the Agent tool and the
/// active types differ from what `announced` already told the model.
pub fn collect_runtime_agent_listing(
    definitions: &AgentDefinitionsSnapshot,
    announced: &[AgentListingDelta],
    tools: &[String],
    embedded_search_enabled: bool,
) -> Option<AgentListingAttachment> {
    if !tools.iter().any(|tool| tool == "Agent") {
        return None;
    }
    collect_agent_listing_attachment(&AgentListingInput {
        definitions,
        announced,
        tools,
        embedded_search_enabled: Some(embedded_search_enabled),
    })
}
