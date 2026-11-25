//! Harness stand-ins (lane o2) for items of other lanes' files that lane o2 files import, named
//! as PORTING.md section 3 predicts. Shapes are reduced to what the o2 tests need (most foreign
//! types are `serde_json::Value`, most foreign schemas `z.unknown()`). Not part of the crate.

macro_rules! value_types {
    ($($name:ident),* $(,)?) => { $( pub type $name = serde_json::Value; )* };
}

macro_rules! unknown_schemas {
    ($($name:ident),* $(,)?) => {
        $( pub fn $name() -> zc_schema::schema::Schema { zc_schema::schema::unknown() } )*
    };
}

macro_rules! unit_enum {
    ($name:ident { $($variant:ident = $value:literal),* $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $name { $( #[serde(rename = $value)] $variant, )* }
    };
}

pub mod command_types {
    unit_enum!(CommandAgentSource { ZcodeAgent = "zcodeAgent" });
}

pub mod workspace_purpose {
    unit_enum!(WorkspacePurpose { Project = "project", Conversation = "conversation" });
}

pub mod background_task_controls {
    value_types!(ZCodeBackgroundTaskControlItem);
}

pub mod zcode_protocol_legacy_types {
    value_types!(
        ZCodeContextUsageBreakdownItem,
        ZCodeInteractionRequestOrigin,
        ZCodePermissionResponse,
        ZCodeSessionActiveTurnKind,
        ZCodeSessionContextCacheUsage,
    );
    unknown_schemas!(
        zcode_interaction_request_origin_schema,
        zcode_permission_response_schema,
        zcode_session_context_cache_usage_schema,
    );
    pub fn zcode_context_usage_breakdown_schema() -> zc_schema::schema::Schema {
        zc_schema::schema::array(zc_schema::schema::unknown())
    }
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

pub mod channel_mention {
    value_types!(ChannelContentPart);
    pub fn channel_content_parts_schema() -> zc_schema::schema::Schema {
        zc_schema::schema::array(zc_schema::schema::unknown()).max(200)
    }
}

pub mod conversation_selection {
    pub type ConversationSelectionText = serde_json::Map<String, serde_json::Value>;
    pub fn conversation_quotes_schema() -> zc_schema::schema::Schema {
        zc_schema::schema::array(zc_schema::schema::unknown())
    }
}

pub mod model_selection {
    value_types!(ModelSelection);
    unknown_schemas!(model_selection_schema);
}

pub mod highspeed {
    value_types!(HighspeedMessageMeta);
    unknown_schemas!(highspeed_message_meta_schema);
}

pub mod execution_output_preview {
    value_types!(ExecutionOutputPreview);
    unknown_schemas!(execution_output_preview_schema);
}

pub mod mcp_apps {
    pub mod instance {
        value_types!(McpAppInstance);
        unknown_schemas!(mcp_app_instance_schema);
    }
}

pub mod zcode_protocol {
    pub mod trace {
        value_types!(ZCodeProtocolTrace);
        unknown_schemas!(zcode_protocol_trace_schema);
    }
}

/// `conversation_share_tool_presentation.rs` (no wave-1 owner).
pub mod conversation_share_tool_presentation {
    use serde::{Deserialize, Serialize};
    use serde_json::Value;
    use zc_regex::JsRegex;
    use zc_schema::schema::{Schema, array, object, string, unknown};

    pub fn share_tool_presentation_payload_schema() -> Schema {
        object([
            ("display", unknown().optional()),
            ("agent_type", string().trim().min(1).max(256).optional()),
            ("app_name", string().trim().min(1).max(512).optional()),
            (
                "images",
                array(
                    object([
                        (
                            "resource_id",
                            string().regex(
                                JsRegex::new("^share-artifact-[1-9]\\d*$", "u").expect("pattern"),
                            ),
                        ),
                        (
                            "mime_type",
                            string().regex(
                                JsRegex::new("^image\\/[a-z0-9.+-]+$", "iu").expect("pattern"),
                            ),
                        ),
                    ])
                    .strict(),
                )
                .max(32)
                .optional(),
            ),
        ])
        .strict()
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct ShareToolImage {
        pub resource_id: String,
        pub mime_type: String,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct ShareToolPresentationPayload {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub display: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub agent_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub app_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub images: Option<Vec<ShareToolImage>>,
    }
}

/// Modules of `zcode_protocol_v4` owned by other lanes.
pub mod v4 {
    pub mod create_workflow_display {
        use serde_json::Value;
        use zc_schema::schema::{Schema, object, string, unknown};

        pub type ToolCallCreateWorkflowCausalityGraph = Value;

        pub fn tool_call_create_workflow_display_schema() -> Schema {
            object([
                ("kind", string()),
                ("causalityGraph", unknown().optional()),
            ])
        }
    }

    pub mod core {
        value_types!(StreamablePath);
        pub fn timestamp_schema() -> zc_schema::schema::Schema {
            zc_schema::schema::number()
        }
        pub fn streamable_path_schema() -> zc_schema::schema::Schema {
            zc_schema::schema::enum_(&["text", "inputText", "output.text", "summaryText"])
        }
    }

    pub mod attachment_ref {
        value_types!(AttachmentRef);
        unknown_schemas!(attachment_ref_schema);
    }

    pub mod shared_context_ref {
        value_types!(SharedContextRef);
        unknown_schemas!(shared_context_ref_schema);
    }

    pub mod submission {
        value_types!(SubmissionMode);
        unknown_schemas!(submission_mode_schema);
    }

    pub mod tool_display {
        value_types!(ToolCallDisplay, ToolOutput, ToolProgress);
        unknown_schemas!(tool_output_schema, tool_progress_schema);
        pub fn tool_call_display_schema() -> zc_schema::schema::Schema {
            zc_schema::schema::object([("kind", zc_schema::schema::string())])
        }
    }

    pub mod workspace_hook_review {
        use zc_schema::schema::{Schema, literal, object, string};
        value_types!(WorkspaceHookReviewRequestPayload);
        pub fn workspace_hook_review_request_payload_schema() -> Schema {
            object([
                ("kind", literal("workspaceHookReview")),
                ("interactionId", string()),
            ])
            .passthrough()
        }
    }

    pub mod session_config {
        value_types!(SessionConfigState, SessionModelTransition);
        unknown_schemas!(session_config_state_schema, session_model_transition_schema);
    }

    pub mod shared_context_import {
        value_types!(SharedContextImportState);
        unknown_schemas!(shared_context_import_state_schema);
    }

    pub mod workflow_row_meta {
        value_types!(
            BackgroundResultOriginMeta,
            WorkflowBlockedMeta,
            WorkflowLaunchMeta,
            WorkflowNotificationMeta,
            WorkflowSettingsAmendMeta,
        );
        unknown_schemas!(
            background_result_origin_meta_schema,
            workflow_blocked_meta_schema,
            workflow_launch_meta_schema,
            workflow_notification_meta_schema,
            workflow_settings_amend_meta_schema,
        );
    }
}
