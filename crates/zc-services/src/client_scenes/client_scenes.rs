//! Port of `packages/services/src/client-scenes/clientScenes.ts` (65 lines): the catalogue of
//! scenes, the prompts and choices that a client offers for a new task.
//!
//! BEHIND THE CONTRACT stands clientScenesService.ts (read), which answers an empty list and asks
//! nobody: it is not ported yet and comes at its own position of the queue.
//!
//! A record of the original is a list of pairs in the original's order. `on_finish` and `img` keep
//! absent, null and a text apart. [`ClientSceneItemImages`] is a name of the port for a type that
//! the original writes in place.
//!
//! CANCEL TOKENS. The original has no signal here. `list` takes a token, for the contract is that
//! of a catalogue on another machine.
//!
//! Every type has a Debug: they hold the public texts of a catalogue. None has a serde form,
//! because none crosses a wire in one process.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_two_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The types and the trait are types only, proven by
//! the files that use them.

use zc_json::Maybe;
use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// The envelope of an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSceneResponseBody<T> {
    pub code: i64,
    pub msg: String,
    pub data: T,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSceneConfig {
    pub namespace: String,
    pub scene: String,
    pub options: Vec<(String, ClientSceneOption)>,
    pub created_at: Option<i64>,
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSceneOption {
    pub id: String,
    pub type_: String,
    /// The option's title by language.
    pub contents: Vec<(String, String)>,
    /// The prompt by language.
    pub prompts: Option<Vec<(String, String)>>,
    /// The choices that are shown while nothing filters them.
    pub items: Option<Vec<ClientSceneItem>>,
    /// The `type` of the option that filters this one.
    pub refer: Option<String>,
    /// The choices that are left, by the id of the item chosen in the other option.
    pub cascades: Option<Vec<(String, Vec<ClientSceneItem>)>>,
    /// The template of the prompt by language.
    pub templates: Option<Vec<(String, String)>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSceneItem {
    pub id: String,
    pub type_: String,
    /// The choice's title by language.
    pub contents: Vec<(String, String)>,
    /// The choice's description by language.
    pub descs: Option<Vec<(String, String)>>,
    /// The choice's label by language.
    pub labels: Vec<(String, String)>,
    /// The event that follows when the conversation is done.
    pub on_finish: Maybe<String>,
    /// The canonical name of a Lucide icon, in kebab case.
    pub img: Maybe<String>,
    /// Kept for compatibility: neither the start page nor the icons of the automations read it.
    pub imgs: Option<ClientSceneItemImages>,
    pub share_urls: Option<Vec<(String, String)>>,
    pub defaults: Option<Vec<(String, Vec<String>)>>,
}

/// The images of a [`ClientSceneItem`] by language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSceneItemImages {
    pub cn: Option<String>,
    pub en: Option<String>,
}

pub type ClientScenesResponse = ClientSceneResponseBody<Vec<ClientSceneConfig>>;

pub trait IClientScenesService: Send + Sync {
    fn list(&self, cancel: &CancelToken) -> Result<ClientScenesResponse, SharedError>;
}

pub const I_CLIENT_SCENES_SERVICE: ServiceDescriptor<dyn IClientScenesService> =
    create_service_descriptor(ServiceChannels::ClientScenes.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_CLIENT_SCENES_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_two_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "client-scenes/clientScenes.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_CLIENT_SCENES_SERVICE.channel_name
        );
    }
}
