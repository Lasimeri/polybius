//! Port of `packages/services/src/terminal/terminal.ts` (28 lines): the contract of the service of
//! the integrated terminal.
//!
//! `write`, `resize` and `dispose` take the members of their input one by one. Names of the port
//! for what the original writes in place: [`CreateTerminalParams`], [`CreatedTerminal`],
//! [`TerminalWindowsPtyBackend`].
//!
//! EVENTS. `on_dynamic_data` and `on_dynamic_exit` answer an [`Event`] of one terminal: its output,
//! and the code it ended with. This file subscribes to nothing and starts no program; an
//! implementation goes by the rule in the header of crates/zc-rpc/src/foundation.rs.
//!
//! CANCEL TOKENS. The original has no signal here. `create` takes a token, for it starts a shell,
//! and `write`, for a program that does not read holds it up (judged, the service is not read).
//! `resize` takes none, and neither does `dispose`, which is itself the way to stop a terminal.
//!
//! Every type has a debug text: what a user types and what a program prints stand in no type of
//! this file.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_six_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The types and the trait are types only, proven by
//! the files that use them; no type has a serde form, because none crosses a wire in one process.

use zc_rpc::foundation::Event;
use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;

use super::terminal_profile_types::{TerminalFontFamilySource, TerminalThemeProfile};
use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What a terminal on Windows runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalWindowsPtyBackend {
    Conpty,
    Winpty,
}

/// What a screen must know of a terminal on Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalWindowsPtyInfo {
    pub backend: TerminalWindowsPtyBackend,
    pub build_number: Option<u64>,
}

/// What [`ITerminalService::create`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTerminalParams {
    pub cols: u64,
    pub rows: u64,
    pub cwd: Option<String>,
}

/// What [`ITerminalService::create`] answers.
#[derive(Debug, Clone, PartialEq)]
pub struct CreatedTerminal {
    pub id: String,
    pub shell: String,
    pub font_family: String,
    pub font_size: Option<f64>,
    pub theme: Option<TerminalThemeProfile>,
    pub font_family_source: TerminalFontFamilySource,
    pub windows_pty: Option<TerminalWindowsPtyInfo>,
}

pub trait ITerminalService: Send + Sync {
    fn create(
        &self,
        params: &CreateTerminalParams,
        cancel: &CancelToken,
    ) -> Result<CreatedTerminal, SharedError>;

    fn write(&self, id: &str, data: &str, cancel: &CancelToken) -> Result<(), SharedError>;

    fn resize(&self, id: &str, cols: u64, rows: u64) -> Result<(), SharedError>;

    fn dispose(&self, id: &str) -> Result<(), SharedError>;

    /// The output of a terminal.
    fn on_dynamic_data(&self, id: &str) -> Event<String>;

    /// The code that a terminal ended with.
    fn on_dynamic_exit(&self, id: &str) -> Event<i64>;
}

pub const I_TERMINAL_SERVICE: ServiceDescriptor<dyn ITerminalService> =
    create_service_descriptor(ServiceChannels::Terminal.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_TERMINAL_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_six_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "terminal/terminal.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_TERMINAL_SERVICE.channel_name
        );
    }
}
