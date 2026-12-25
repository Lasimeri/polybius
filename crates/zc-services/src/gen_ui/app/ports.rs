//! Port of `packages/services/src/gen-ui/app/ports.ts` (15 lines): where the state of generated
//! interfaces is kept.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.

use zc_rpc::foundation::Event;
use zc_shared::errors::SharedError;
use zc_shared::gen_ui::{
    GenUiScope, GenUiStateChange, GenUiStateEntry, GenUiStateTarget, GenUiWidgetState,
};

/// Keeps the state of each widget.
pub trait GenUiStateStorage: Send + Sync {
    /// `None` when nothing is stored for the target.
    fn get(&self, target: &GenUiStateTarget) -> Result<Option<GenUiWidgetState>, SharedError>;

    fn set(&self, target: &GenUiStateTarget, state: &GenUiWidgetState) -> Result<(), SharedError>;

    fn list(&self, scope: &GenUiScope) -> Result<Vec<GenUiStateEntry>, SharedError>;

    fn on_changed(&self) -> Event<GenUiStateChange>;

    fn dispose(&self);
}
