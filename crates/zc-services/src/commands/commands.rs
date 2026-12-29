//! Port of `packages/services/src/commands/commands.ts` (28 lines): the service of the user's
//! command files.
//!
//! AN ANSWER WITH ONE MEMBER is that member here: `write_command_file` and `update_command_file`
//! answer the original's `command`, `get_primary_user_commands_directory` its `path`. The
//! parameters of `list` and of `get_primary_user_commands_directory` are taken one by one.
//!
//! CANCEL TOKENS. The original has no signal here, and no method takes a token: the commands are
//! local files (judged).
//!
//! The file has no type of its own.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_three_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The trait is a type only, proven by the
//! files that use it.

use zc_shared::channels::ServiceChannels;
use zc_shared::command_types::{
    CommandAgentSource, CommandCreateParams, CommandDeleteParams, CommandSetEnabledParams,
    CommandUpdateParams, CommandsListResult, UserCommand,
};
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait ICommandsService: Send + Sync {
    fn list(
        &self,
        agent_source: Option<CommandAgentSource>,
        workspace_path: Option<&str>,
        workspace_identity: Option<&str>,
    ) -> Result<CommandsListResult, SharedError>;

    fn write_command_file(&self, params: &CommandCreateParams) -> Result<UserCommand, SharedError>;

    fn update_command_file(&self, params: &CommandUpdateParams)
    -> Result<UserCommand, SharedError>;

    fn delete_command_file(&self, params: &CommandDeleteParams) -> Result<(), SharedError>;

    fn set_command_enabled(&self, params: &CommandSetEnabledParams) -> Result<(), SharedError>;

    fn get_primary_user_commands_directory(
        &self,
        agent_source: Option<CommandAgentSource>,
    ) -> Result<String, SharedError>;
}

pub const I_COMMANDS_SERVICE: ServiceDescriptor<dyn ICommandsService> =
    create_service_descriptor(ServiceChannels::Commands.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_COMMANDS_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_three_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "commands/commands.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_COMMANDS_SERVICE.channel_name
        );
    }
}
