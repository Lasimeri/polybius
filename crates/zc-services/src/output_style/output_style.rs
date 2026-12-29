//! Port of `packages/services/src/output-style/outputStyle.ts` (44 lines): the service of the
//! output styles.
//!
//! AN ANSWER WITH ONE MEMBER is that member here: `list_styles` answers the original's `styles`,
//! `get_user_styles_directory` its `path`, `get_active_style` its `styleId`, whose null is None.
//! The parameters are taken one by one.
//!
//! CANCEL TOKENS. The original has no signal here, and no method takes a token: the styles are
//! local files (judged).
//!
//! The file has no type of its own.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_two_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The trait is a type only, proven by the files that
//! use it.

use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::output_style::{OutputStyle, OutputStyleConfig};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait IOutputStyleService: Send + Sync {
    /// Loads every output style there is.
    fn list_styles(&self) -> Result<Vec<OutputStyle>, SharedError>;

    /// Adds an output style.
    fn add_style(&self, config: &OutputStyleConfig) -> Result<(), SharedError>;

    /// Changes an output style.
    fn update_style(&self, id: &str, config: &OutputStyleConfig) -> Result<(), SharedError>;

    /// Deletes an output style.
    fn delete_style(&self, id: &str) -> Result<(), SharedError>;

    /// The path of the directory of the user's output styles.
    fn get_user_styles_directory(&self) -> Result<String, SharedError>;

    /// Makes an output style the active one.
    fn set_active_style(&self, style_id: &str) -> Result<(), SharedError>;

    /// The id of the active output style.
    fn get_active_style(&self) -> Result<Option<String>, SharedError>;
}

pub const I_OUTPUT_STYLE_SERVICE: ServiceDescriptor<dyn IOutputStyleService> =
    create_service_descriptor(ServiceChannels::OutputStyle.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_OUTPUT_STYLE_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_two_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "output-style/outputStyle.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_OUTPUT_STYLE_SERVICE.channel_name
        );
    }
}
