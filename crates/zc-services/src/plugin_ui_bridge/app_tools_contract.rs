//! Port of `packages/services/src/plugin-ui-bridge/appToolsContract.ts` (47 lines): how a page of a
//! plugin's own interface offers tools to the model, and how it answers their calls.
//!
//! An instance of a page is its session, the scope of its sandbox and its generation, the three
//! that a subscription to resources goes by too. The tools of an instance are registered as a whole
//! and replace what stood before. A call of the model reaches the page through the mailbox of its
//! instance; it is claimed and answered by its call id, once or more often alike. The agent alone
//! holds the registrations, what the model is shown and the calls that wait: the service keeps no
//! state.
//!
//! WHOEVER IMPLEMENTS [`IPluginUiAppToolsService`] BOUNDS THE TIME OF `unregister_app_tools`,
//! `claim_app_tool_call` AND `resolve_app_tool_call`: THEY TAKE NO CANCEL TOKEN, SO THEIR CALLER
//! CANNOT LEAVE. They take none because an unregister is a cleanup, because a claim that is cut
//! behind its success leaves a call that nobody can claim again, and because a resolve that is cut
//! loses the page's answer.
//!
//! RECORDED DEVIATION: [`IPluginUiAppToolsService::register_app_tools`] takes a cancel token, which
//! the original has not.
//!
//! What the original writes as `extends` is a member: `scope`, `instance` and `call`. The port's
//! own names, for types that the original writes in place: [`PluginUiRegisteredAppTool`],
//! [`PluginUiUnregisterAppToolsResult`] and [`PluginUiAppToolCallError`].
//!
//! No Debug: [`PluginUiAppToolInstanceParams`], [`PluginUiRegisterAppToolsParams`],
//! [`PluginUiAppToolCallParams`], [`PluginUiResolveAppToolCallParams`] and
//! [`PluginUiAppToolCallError`]. The scope holds the secret of an app's instance; a result and an
//! error's message are a page's text.
//!
//! Types only, proven by the files that use them, but for the descriptor, which has a test. That
//! the original's channel has the text of [`ServiceChannels::PluginUiAppTools`] is read, not
//! probed.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::mcp_apps::app_tools::{McpAppsAppToolCallResult, McpAppsAppToolDescriptor};

use super::contract::PluginUiPluginScope;
use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// One instance of a page.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiAppToolInstanceParams {
    pub scope: PluginUiPluginScope,
    /// The scope of the page's sandbox.
    pub scope_id: String,
    pub generation: u64,
}

/// What [`IPluginUiAppToolsService::register_app_tools`] is given.
#[derive(Clone, PartialEq)]
pub struct PluginUiRegisterAppToolsParams {
    pub instance: PluginUiAppToolInstanceParams,
    pub tools: Vec<McpAppsAppToolDescriptor>,
}

/// A registered tool: its own name and the name that the model is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginUiRegisteredAppTool {
    pub name: String,
    pub model_name: String,
}

/// The tools that the model is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginUiRegisterAppToolsResult {
    pub tools: Vec<PluginUiRegisteredAppTool>,
}

/// How many tools were taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginUiUnregisterAppToolsResult {
    pub removed: u64,
}

/// One call of the model for a tool of an instance.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiAppToolCallParams {
    pub instance: PluginUiAppToolInstanceParams,
    pub call_id: String,
}

/// Why a page could not answer a call.
#[derive(Clone, PartialEq, Eq)]
pub struct PluginUiAppToolCallError {
    pub message: String,
}

/// What [`IPluginUiAppToolsService::resolve_app_tool_call`] is given. The original's type allows a
/// result and an error together, and neither.
#[derive(Clone, PartialEq)]
pub struct PluginUiResolveAppToolCallParams {
    pub call: PluginUiAppToolCallParams,
    pub result: Option<McpAppsAppToolCallResult>,
    pub error: Option<PluginUiAppToolCallError>,
}

/// Whether a claim or an answer was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginUiAppToolAcceptedResult {
    pub accepted: bool,
}

/// The way of a page's tools to the agent. The service keeps no state.
pub trait IPluginUiAppToolsService: Send + Sync {
    /// Replaces the registration of this instance by the page's whole list of tools and answers the
    /// names that the model is really shown. Fails as unavailable where the service lacks what it
    /// needs (the web, a remote host).
    ///
    /// A token that fires ends the wait alone: the registration can stand all the same, so the
    /// caller unregisters.
    fn register_app_tools(
        &self,
        params: &PluginUiRegisterAppToolsParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiRegisterAppToolsResult, SharedError>;

    /// Takes the registration back when the instance is destroyed. Without an agent, or for a
    /// session that is closed, 0 were removed. The implementation bounds its time.
    fn unregister_app_tools(
        &self,
        params: &PluginUiAppToolInstanceParams,
    ) -> Result<PluginUiUnregisterAppToolsResult, SharedError>;

    /// Claims a call that waits in the mailbox. Only the first claim is accepted, and only behind
    /// it is the call handed to the page. The implementation bounds its time.
    fn claim_app_tool_call(
        &self,
        params: &PluginUiAppToolCallParams,
    ) -> Result<PluginUiAppToolAcceptedResult, SharedError>;

    /// Hands back the page's result or its error. A call that is not claimed, or has ended, is not
    /// accepted. The implementation bounds its time.
    fn resolve_app_tool_call(
        &self,
        params: &PluginUiResolveAppToolCallParams,
    ) -> Result<PluginUiAppToolAcceptedResult, SharedError>;
}

/// The descriptor of [`IPluginUiAppToolsService`].
pub const I_PLUGIN_UI_APP_TOOLS_SERVICE: ServiceDescriptor<dyn IPluginUiAppToolsService> =
    create_service_descriptor(ServiceChannels::PluginUiAppTools.as_str());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_descriptor_names_the_channel_of_the_app_tools() {
        assert_eq!(
            I_PLUGIN_UI_APP_TOOLS_SERVICE.channel_name,
            ServiceChannels::PluginUiAppTools.as_str()
        );
    }
}
