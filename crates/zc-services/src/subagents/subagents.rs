//! Port of `packages/services/src/subagents/subagents.ts` (45 lines): the contract of the service
//! that lists, switches, creates, changes and deletes the subagents of a user and of a workspace.
//!
//! The file has no type of its own. `list` takes the four members of its input one by one,
//! `set_enabled` its two, `get_primary_user_agents_directory` its one.
//!
//! ANSWERS WITH ONE MEMBER become that member: `get_primary_user_agents_directory` answers the text
//! of `{ path }`, `create_agent` and `update_agent` the [`AgentSummary`] of `{ agent }`.
//!
//! CANCEL TOKENS. The original has no signal here and no method takes a token: they read and write
//! local files (judged, the service is not read).
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_six_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The trait is a type only, proven by the files that
//! use it.

use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::subagents_types::{
    AgentCreateParams, AgentDeleteParams, AgentSummary, AgentUpdateParams, AgentsListResult,
    BuiltInSubagentModelOverrideParams, PluginSubagentModelOverrideParams, SubagentsListMode,
};
use zc_shared::zcode_task_types_core::ZCodeProvider;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait ISubagentsService: Send + Sync {
    fn list(
        &self,
        workspace_path: &str,
        workspace_identity: Option<&str>,
        provider: Option<ZCodeProvider>,
        mode: Option<SubagentsListMode>,
    ) -> Result<AgentsListResult, SharedError>;

    fn set_enabled(&self, agent_id: &str, enabled: bool) -> Result<(), SharedError>;

    fn set_built_in_model_override(
        &self,
        params: &BuiltInSubagentModelOverrideParams,
    ) -> Result<(), SharedError>;

    /// Writes only the whole override into the user's state; the Markdown of the plugin is not
    /// changed.
    fn set_plugin_agent_model_override(
        &self,
        params: &PluginSubagentModelOverrideParams,
    ) -> Result<(), SharedError>;

    /// The user's root directory of agents for the source that is filtered by. It follows the order
    /// of the built-in scan: the first of the user's roots.
    fn get_primary_user_agents_directory(
        &self,
        provider: ZCodeProvider,
    ) -> Result<String, SharedError>;

    /// Creates the file of a new agent.
    fn create_agent(&self, params: &AgentCreateParams) -> Result<AgentSummary, SharedError>;

    /// Changes the file of an agent.
    fn update_agent(&self, params: &AgentUpdateParams) -> Result<AgentSummary, SharedError>;

    /// Deletes the file of an agent.
    fn delete_agent(&self, params: &AgentDeleteParams) -> Result<(), SharedError>;
}

pub const I_SUBAGENTS_SERVICE: ServiceDescriptor<dyn ISubagentsService> =
    create_service_descriptor(ServiceChannels::Subagents.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_SUBAGENTS_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_six_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "subagents/subagents.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_SUBAGENTS_SERVICE.channel_name
        );
    }
}
