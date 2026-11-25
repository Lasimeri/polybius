//! Harness stand-ins (lane s08) for items of files that other lanes own and that are still one
//! line stubs (an unresolved import stops the whole zc-shared build before type checking).
//! Names and paths are the ones docs/PORTING.md section 3 predicts; shapes are reduced to what
//! the s08 files and the real foreign files mounted by the harness need. Not part of the crate.

macro_rules! value_types {
    ($($name:ident),* $(,)?) => { $( pub type $name = serde_json::Value; )* };
}

macro_rules! unit_enum {
    ($name:ident { $($variant:ident = $value:literal),* $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $name { $( #[serde(rename = $value)] $variant, )* }
    };
}

pub mod app_runtime_preferences {
    unit_enum!(AppToolSearchMode { Auto = "auto" });
}

pub mod browser_use {
    pub mod command_metadata {
        value_types!(EmbeddedBrowserViewportPreference);
    }
}

pub mod dynamic_workflow_feature {
    unit_enum!(DynamicWorkflowMode { Disabled = "disabled" });
}

pub mod model_provider_family {
    value_types!(ProviderFamilyDomain);
}

pub mod provider_family_connection_selection {
    value_types!(ProviderFamilyConnectionSelectionSettings);
}

pub mod remote_asset_install_mode {
    value_types!(RemoteAssetInstallMode);
}

pub mod remote_resource_packages {
    value_types!(RemoteResourcePackageSelection);
}

pub mod source_server {
    pub mod contracts {
        value_types!(ConnectionProfile, SourceServerRecord, SourceServerWorkspaceHistoryEntry);
    }
    pub mod release {
        value_types!(RemoteRuntimeAssetSettings);
    }
}

/// `mcp_apps/schemas.rs` (another lane).
pub mod mcp_apps {
    pub mod schemas {
        value_types!(McpToolDisplayUi);
        pub fn mcp_tool_display_ui_schema() -> zc_schema::schema::Schema {
            zc_schema::schema::unknown()
        }
    }
}

/// `bots/bots.rs` is real in the crate but imports files of other lanes.
pub mod bots {
    value_types!(ZCodeAutomationBotDeliveryTarget);
}

pub mod v4 {
    /// `zcode_protocol_v4/cua_permission.rs` (another lane).
    pub mod cua_permission {
        value_types!(CuaRequestAccessStatus);
        pub fn cua_request_access_status_schema() -> zc_schema::schema::Schema {
            zc_schema::schema::unknown()
        }
    }

    /// `zcode_protocol_v4/snapshot.rs` is real in the crate but imports files of other lanes.
    pub mod snapshot {
        value_types!(ErrorAttribution);
    }
}

/// `zcode_protocol/index.rs` is real in the crate (12k lines, many foreign imports): only the
/// two literal booleans the s08 files use, copied from it.
pub mod zcode_protocol {
    pub mod index {
        use serde::{Deserialize, Deserializer, Serialize, Serializer};

        /// A `true` that is only ever present as `true` (`z.literal(true)`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub struct True;

        impl Serialize for True {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_bool(true)
            }
        }

        impl<'de> Deserialize<'de> for True {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                if bool::deserialize(deserializer)? {
                    Ok(True)
                } else {
                    Err(serde::de::Error::custom("expected the literal true"))
                }
            }
        }

        /// A `false` that is only ever present as `false` (`z.literal(false)`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub struct False;

        impl Serialize for False {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_bool(false)
            }
        }

        impl<'de> Deserialize<'de> for False {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                if bool::deserialize(deserializer)? {
                    Err(serde::de::Error::custom("expected the literal false"))
                } else {
                    Ok(False)
                }
            }
        }
    }
}
