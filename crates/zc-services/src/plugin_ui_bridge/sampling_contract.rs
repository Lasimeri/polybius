//! Port of `packages/services/src/plugin-ui-bridge/samplingContract.ts` (21 lines): how a plugin's
//! own interface asks for an answer of the model.
//!
//! The service only passes the request on and keeps no state. What stands behind it is a request to
//! the user's model, which the agent makes: the agent holds the credential of the app's instance,
//! the limit of calls at once and the one end of each call.
//!
//! What the original writes as `extends PluginUiPluginScope` is a member `scope`, as in
//! [`super::contract`]. Name added for a type the original writes in place:
//! [`PluginUiCancelSamplingResult`].
//!
//! RECORDED DEVIATION: [`IPluginUiSamplingService::sample`] takes a cancel token, which the original
//! has not. A token that fires ends the wait, AND THE IMPLEMENTATION HAS THAT OPERATION CANCELLED,
//! as `cancel_sampling` does: else the model goes on answering for nobody, at the user's cost.
//! `cancel_sampling` takes none.
//!
//! No Debug: [`PluginUiSamplingParams`] and [`PluginUiCancelSamplingParams`]. The scope holds the
//! secret of an app's instance, the request a conversation.
//!
//! Types only, proven by the files that use them, but for the descriptor, which has a test. That
//! the original's channel has the text of [`ServiceChannels::PluginUiSampling`] is read, not probed.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::mcp_apps::sampling::{McpAppsSamplingParams, McpAppsSamplingResult};

use super::contract::PluginUiPluginScope;
use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What [`IPluginUiSamplingService::sample`] is given.
#[derive(Clone, PartialEq)]
pub struct PluginUiSamplingParams {
    pub scope: PluginUiPluginScope,
    /// Names the operation; `cancel_sampling` finds it by this.
    pub operation_id: String,
    pub request: McpAppsSamplingParams,
}

/// What [`IPluginUiSamplingService::cancel_sampling`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiCancelSamplingParams {
    pub scope: PluginUiPluginScope,
    pub operation_id: String,
}

/// Whether an operation was cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginUiCancelSamplingResult {
    pub cancelled: bool,
}

/// Passes requests on without a state of its own. The agent holds the credential of the instance,
/// the limit of calls at once and the one end of each call.
pub trait IPluginUiSamplingService: Send + Sync {
    /// Asks the model. A token that fires ends the wait, and the implementation has the operation
    /// cancelled as [`Self::cancel_sampling`] does.
    fn sample(
        &self,
        params: &PluginUiSamplingParams,
        cancel: &CancelToken,
    ) -> Result<McpAppsSamplingResult, SharedError>;

    /// Cancels an operation.
    fn cancel_sampling(
        &self,
        params: &PluginUiCancelSamplingParams,
    ) -> Result<PluginUiCancelSamplingResult, SharedError>;
}

/// The descriptor of [`IPluginUiSamplingService`].
pub const I_PLUGIN_UI_SAMPLING_SERVICE: ServiceDescriptor<dyn IPluginUiSamplingService> =
    create_service_descriptor(ServiceChannels::PluginUiSampling.as_str());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_descriptor_names_the_channel_of_sampling() {
        assert_eq!(
            I_PLUGIN_UI_SAMPLING_SERVICE.channel_name,
            ServiceChannels::PluginUiSampling.as_str()
        );
    }
}
