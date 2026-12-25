//! Port of `packages/services/src/gen-ui/contract.ts` (27 lines): the contract of the service
//! behind generated interfaces.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.
//!
//! Difference: `GenUiPrepareParams` extends the state target in the original; here it holds the
//! target as its field `target`. The one parameter of `setState`, an object of two fields, is two
//! parameters.

use zc_rpc::foundation::Event;
use zc_shared::errors::SharedError;
use zc_shared::gen_ui::{
    GenUiDocument, GenUiScope, GenUiStateChange, GenUiStateEntry, GenUiStateTarget,
    GenUiWidgetState,
};
use zc_shared::mcp_apps::PluginSandboxHandle;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// Asks for a sandbox in which a document can run.
#[derive(Debug, Clone, PartialEq)]
pub struct GenUiPrepareParams {
    /// The widget.
    pub target: GenUiStateTarget,
    /// The document.
    pub html: String,
    /// The window contents that own the sandbox. The implementation refuses a number below 1.
    pub owner_web_contents_id: i64,
    /// Tells the instances of one widget apart.
    pub instance_key: String,
}

/// Reads documents and keeps the state of widgets. `read_document` runs on the host that executes;
/// the methods for state and sandbox run on the base services of the desktop.
pub trait IGenUiService: Send + Sync {
    fn read_document(&self, target: &GenUiStateTarget) -> Result<GenUiDocument, SharedError>;

    fn prepare_sandbox(
        &self,
        input: &GenUiPrepareParams,
    ) -> Result<PluginSandboxHandle, SharedError>;

    /// `None` when nothing is stored for the target.
    fn get_state(&self, target: &GenUiStateTarget)
    -> Result<Option<GenUiWidgetState>, SharedError>;

    fn set_state(
        &self,
        target: &GenUiStateTarget,
        state: &GenUiWidgetState,
    ) -> Result<(), SharedError>;

    fn list_state(&self, scope: &GenUiScope) -> Result<Vec<GenUiStateEntry>, SharedError>;

    fn on_state_changed(&self) -> Event<GenUiStateChange>;
}

pub const I_GEN_UI_SERVICE: ServiceDescriptor<dyn IGenUiService> =
    create_service_descriptor("gen-ui");
