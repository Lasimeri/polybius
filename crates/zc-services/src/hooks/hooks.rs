//! Port of `packages/services/src/hooks/hooks.ts` (45 lines): the service of a workspace's hooks.
//!
//! The parameters of `load_hooks` are taken one by one. Names of the port for what the original
//! writes in place: [`HooksScope`], [`LoadHooksResult`], [`SaveHooksParams`],
//! [`GrantWorkspaceHookTrustParams`]. No answer of the original is an object with one member.
//!
//! OPTIONAL METHOD. The original marks `grant_workspace_hook_trust` with a question mark. Its
//! default body answers None, which says THIS SERVICE HAS NO SUCH METHOD and never that a call
//! failed.
//!
//! CANCEL TOKENS. The original has no signal here. `grant_workspace_hook_trust` takes a token, for
//! the original's comment sends it to the agent. `load_hooks` and `save_hooks` take none: they
//! read and write local files (judged).
//!
//! No Debug: every type but [`HooksScope`]. A hook is a command line.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The types and the trait are types only, proven by
//! the files that use them; no type has a serde form, because none crosses a wire in one process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::hooks::Hook;
use zc_shared::workspace_hook_digest::WorkspaceHookBundleSnapshotData;
use zc_shared::zcode_protocol::index::ZCodeWorkspaceHookTrustGrantResult;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// Whose hooks are meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HooksScope {
    All,
    /// The user's directory alone: the workspace's path is then only an anchor and must not be
    /// taken for a project.
    User,
}

/// What [`IHooksService::load_hooks`] answers.
#[derive(Clone, PartialEq)]
pub struct LoadHooksResult {
    pub hooks: Vec<Hook>,
    pub hooks_enabled: bool,
    pub workspace_hook_snapshot: Option<WorkspaceHookBundleSnapshotData>,
    /// True when the file of the trust store is damaged or cannot be read. Every hook is then
    /// treated as one without a stored trust.
    pub trust_store_corrupt: Option<bool>,
}

/// What [`IHooksService::save_hooks`] is given.
#[derive(Clone, PartialEq)]
pub struct SaveHooksParams {
    pub workspace_identity: Option<String>,
    pub workspace_path: String,
    pub scope: Option<HooksScope>,
    pub hooks: Vec<Hook>,
}

/// What [`IHooksService::grant_workspace_hook_trust`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct GrantWorkspaceHookTrustParams {
    pub workspace_identity: Option<String>,
    pub workspace_path: String,
    pub bundle_digest: String,
    pub hook_declaration_digest: String,
}

pub trait IHooksService: Send + Sync {
    /// Loads the hooks of a workspace.
    fn load_hooks(
        &self,
        workspace_path: &str,
        workspace_identity: Option<&str>,
        scope: Option<HooksScope>,
    ) -> Result<LoadHooksResult, SharedError>;

    /// Saves the hooks of a workspace.
    fn save_hooks(&self, params: &SaveHooksParams) -> Result<(), SharedError>;

    /// Trusts a workspace's hooks before there is a task or a session. An implementation must hand
    /// this on to the agent, which finds the snapshot anew; neither a service nor a screen writes
    /// the trust store itself.
    fn grant_workspace_hook_trust(
        &self,
        _params: &GrantWorkspaceHookTrustParams,
        _cancel: &CancelToken,
    ) -> Option<Result<ZCodeWorkspaceHookTrustGrantResult, SharedError>> {
        None
    }
}

pub const I_HOOKS_SERVICE: ServiceDescriptor<dyn IHooksService> =
    create_service_descriptor(ServiceChannels::Hooks.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_HOOKS_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "hooks/hooks.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_HOOKS_SERVICE.channel_name
        );
    }
}
