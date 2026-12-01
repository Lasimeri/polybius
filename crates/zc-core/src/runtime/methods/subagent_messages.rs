//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/subagent-messages.ts` (part): how a
//! child's response to its coordinator (RespondToCoordinator) is worded for the parent's model.
//!
//! Ported: `formatSubagentMessage`. Not ported here: `enqueueSubagentMessage` (the runtime
//! command `subagent-message` with its branch generation and priority `next`) and
//! `persistSubagentMessageCommand` (the synthetic user notice of source `subagent_message`). The
//! chat screen has no runtime command queue: its parent session keeps a queue of formatted texts
//! (`polybius::chat_subagent::SubagentMessages`), which the parent's running turn takes before
//! its next request (presentation `subagent_reply_steer`) and which starts a turn by itself while
//! no turn runs (presentation `subagent_reply`); saving that notice is lane t2's store.
//!
//! Every expected value in the tests is pinned by lanes/t3/respond_probe.ts.

use crate::runtime_task::notification::escape_xml;

/// What `formatSubagentMessage` reads of a response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentMessageText<'a> {
    /// The child's agent id.
    pub agent_id: &'a str,
    /// The child's agent type (`general-purpose`, `Explore`, ...).
    pub agent_type: &'a str,
    /// The response's summary.
    pub summary: &'a str,
    /// The response.
    pub message: &'a str,
}

/// `formatSubagentMessage`: the `<subagent-message>` block, every value escaped as XML.
pub fn format_subagent_message(input: &SubagentMessageText<'_>) -> String {
    [
        "<subagent-message>".to_string(),
        format!("<agent-id>{}</agent-id>", escape_xml(input.agent_id)),
        format!("<agent-type>{}</agent-type>", escape_xml(input.agent_type)),
        format!("<summary>{}</summary>", escape_xml(input.summary)),
        format!("<message>{}</message>", escape_xml(input.message)),
        "</subagent-message>".to_string(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_is_a_subagent_message_block_with_escaped_values() {
        // respond_probe.ts `F.parent.2.tail` (the agent id stands for the probe's `<ID>`).
        assert_eq!(
            format_subagent_message(&SubagentMessageText {
                agent_id: "agent_1",
                agent_type: "general-purpose",
                summary: "Halfway",
                message: "Found <two> files & more.",
            }),
            "<subagent-message>\n<agent-id>agent_1</agent-id>\n<agent-type>general-purpose</agent-type>\n<summary>Halfway</summary>\n<message>Found &lt;two&gt; files &amp; more.</message>\n</subagent-message>"
        );
    }
}
