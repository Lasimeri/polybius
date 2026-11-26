//! Port of `packages/shared/src/feedback.ts`: the feedback ticket shapes and option lists.
//!
//! The string unions are `wire_string_enum!` enums (their `VALUES` are the literal tuples);
//! `string | null` optional fields are `zc_json::Maybe<String>`; `Record<string, unknown>` is a
//! JSON object map.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;

use crate::protocol::Locale;

crate::wire_string_enum! {
    /// The type of a ticket.
    pub enum FeedbackTicketType {
        /// A bug.
        Bug = "bug",
        /// A usage question.
        Usage = "usage",
        /// A feature request.
        Feature = "feature",
        /// A performance problem.
        Performance = "performance",
    }
}

crate::wire_string_enum! {
    /// The status of a ticket (the backend's Chinese literals).
    pub enum FeedbackTicketStatus {
        /// Submitted.
        Submitted = "已提交",
        /// Not enough information.
        InsufficientInfo = "信息不足",
        /// Accepted.
        Accepted = "已采纳",
        /// Closed with a reply.
        RepliedClosed = "答复关闭",
        /// Archived.
        Archived = "已归档",
        /// Rejected.
        Rejected = "已拒绝",
        /// In development.
        InDevelopment = "开发中",
        /// Resolved.
        Resolved = "已解决",
        /// Released.
        Released = "已上线",
    }
}

crate::wire_string_enum! {
    /// The kind of an attachment.
    pub enum FeedbackAttachmentKind {
        /// A log.
        Log = "log",
        /// An image.
        Image = "image",
        /// Anything else.
        Other = "other",
    }
}

crate::wire_string_enum! {
    /// The module a ticket concerns.
    pub enum FeedbackTicketModule {
        /// Plugin / MCP.
        PluginMcp = "Plugin / MCP",
        /// Agent task execution failed.
        AgentTaskFailed = "Agent任务执行失败",
        /// Model configuration / API key.
        ModelConfig = "模型配置 / API Key",
        /// Model call errors.
        ModelCallError = "模型调用报错",
        /// Permissions / saving configuration.
        PermissionConfig = "权限 / 配置保存",
        /// SSH connection failed.
        SshFailed = "SSH连接失败",
        /// WSL connection failed.
        WslFailed = "WSL连接失败",
        /// UI layout / interaction.
        UiLayout = "UI布局 / 交互",
        /// Slow model responses / quota.
        ModelSlowQuota = "模型响应慢 / 额度",
        /// Crash / internal error.
        CrashInternalError = "崩溃 / Internal Error",
        /// Documentation / usage questions.
        DocsUsage = "文档 / 使用咨询",
        /// Other.
        Other = "其它",
    }
}

crate::wire_string_enum! {
    /// The framework of a ticket.
    pub enum FeedbackTicketFramework {
        /// The ZCode agent.
        ZcodeAgent = "zcode-agent",
    }
}

/// A UI select does not allow the empty string as an option value (Radix throws), so
/// "unspecified" gets this sentinel; it becomes `undefined` before the ticket is submitted.
pub const FEEDBACK_FRAMEWORK_NONE: &str = "none";

crate::wire_string_enum! {
    /// A framework select value: a framework or [`FEEDBACK_FRAMEWORK_NONE`].
    pub enum FeedbackTicketFrameworkSelectValue {
        /// The ZCode agent.
        ZcodeAgent = "zcode-agent",
        /// Unspecified.
        None = "none",
    }
}

crate::wire_string_enum! {
    /// The severity of a ticket.
    pub enum FeedbackTicketSeverity {
        /// High.
        P1 = "P1-高",
        /// Medium.
        P2 = "P2-中",
        /// Low.
        P3 = "P3-低",
    }
}

/// The reporter of a ticket.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackReporter {
    /// The user id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    /// The user name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

/// The device facts sent with a ticket.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackDeviceInfo {
    /// The app version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    /// The build commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_commit_id: Option<String>,
    /// The build time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_time: Option<String>,
    /// The Electron version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub electron_version: Option<String>,
    /// The Node version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_version: Option<String>,
    /// The OS type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_type: Option<String>,
    /// The OS platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_platform: Option<String>,
    /// The OS release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_release: Option<String>,
    /// The OS version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    /// The OS architecture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_arch: Option<String>,
    /// The current agent when the feedback was submitted; fixed to ZCode Agent in single
    /// ZCode Agent mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_provider: Option<String>,
    /// The framework id normalized for the feedback platform; currently fixed to zcode-agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_framework: Option<FeedbackTicketFramework>,
    /// The raw selected value of the current model configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_model: Option<String>,
    /// The display name matched from the model list; falls back to agentModel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_model_display: Option<String>,
    /// The number of options in the current model list.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::zcode_task_types_core::js_number_opt"
    )]
    pub agent_model_option_count: Option<f64>,
    /// A preview of the display names of the current model list, for diagnosing the
    /// configuration context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_model_options_preview: Option<Vec<String>>,
    /// The host name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    /// The device machine id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_mid: Option<String>,
}

/// The locales the feedback service accepts as a header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FeedbackLocale {
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
}

/// The input of creating a ticket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFeedbackTicketInput {
    /// The title.
    pub title: String,
    /// The description.
    pub description: String,
    /// The type.
    #[serde(rename = "type")]
    pub ticket_type: FeedbackTicketType,
    /// The severity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<FeedbackTicketSeverity>,
    /// The module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<FeedbackTicketModule>,
    /// The framework.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<FeedbackTicketFramework>,
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The reporter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reporter: Option<FeedbackReporter>,
    /// The device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<FeedbackDeviceInfo>,
    /// Optional contact details (an email or another social account); the backend does not
    /// require them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    /// The current interface language, only passed through as a request header, never written
    /// into the ticket body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<FeedbackLocale>,
}

/// The feedback service only accepts zh-CN / en-US language headers; fa-IR and other interface
/// languages pass through as en-US.
pub fn to_feedback_locale(locale: Locale) -> FeedbackLocale {
    match locale {
        Locale::ZhCn => FeedbackLocale::ZhCn,
        Locale::EnUs | Locale::FaIr => FeedbackLocale::EnUs,
    }
}

/// A ticket in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackTicketSummary {
    /// The id.
    pub id: String,
    /// The title.
    pub title: String,
    /// The type.
    #[serde(rename = "type")]
    pub ticket_type: FeedbackTicketType,
    /// The severity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<FeedbackTicketSeverity>,
    /// The module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<FeedbackTicketModule>,
    /// The status.
    pub status: FeedbackTicketStatus,
    /// The assignee.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub assignee_id: Maybe<String>,
    /// The display name of the current assignee (filled by the backend); `null` when unassigned.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub assignee_display: Maybe<String>,
    /// The reporter display name the backend returned.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub reporter_display: Maybe<String>,
    /// Whether there was new activity since the last view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<bool>,
    /// The time of the latest user action.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub last_user_activity_at: Maybe<String>,
    /// When it was created.
    pub created_at: String,
    /// When it was updated.
    pub updated_at: String,
}

crate::wire_string_enum! {
    /// The type of a ticket event.
    pub enum FeedbackTicketEventType {
        /// Created.
        Created = "created",
        /// The status changed.
        StatusChanged = "status_changed",
        /// The assignee changed.
        AssigneeChanged = "assignee_changed",
        /// Staff replied.
        StaffReplied = "staff_replied",
        /// The user replied.
        UserReplied = "user_replied",
    }
}

/// An event of a ticket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackTicketEvent {
    /// The id.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub id: f64,
    /// The type.
    #[serde(rename = "type")]
    pub event_type: FeedbackTicketEventType,
    /// The summary.
    pub summary: String,
    /// The actor's display name.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub actor_display_name: Maybe<String>,
    /// The payload.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub payload: Maybe<Map<String, Value>>,
    /// When it happened.
    pub created_at: String,
}

/// An attachment of a ticket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackAttachment {
    /// The id.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub id: f64,
    /// The kind.
    pub kind: FeedbackAttachmentKind,
    /// The file name.
    pub filename: String,
    /// The size in bytes.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub size: f64,
    /// The SHA-256.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub sha256: Maybe<String>,
    /// Whether it was redacted.
    pub redacted: bool,
    /// The content type.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub content_type: Maybe<String>,
    /// The download URL.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub download_url: Maybe<String>,
    /// The preview URL.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub preview_url: Maybe<String>,
    /// When it was created.
    pub created_at: String,
}

/// An attachment of a comment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackCommentAttachment {
    /// The id.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub id: f64,
    /// The file name.
    pub filename: String,
    /// The size in bytes.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub size: f64,
    /// The content type.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub content_type: Maybe<String>,
    /// The download URL.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub download_url: Maybe<String>,
    /// The preview URL.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub preview_url: Maybe<String>,
}

/// A comment of a ticket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackComment {
    /// The id.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub id: f64,
    /// The backend message_id, used to keep binding attachments to the message after an added
    /// message was created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// The author's user id.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub author_user_id: Maybe<String>,
    /// The author's display name.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub author_display_name: Maybe<String>,
    /// The body.
    pub body: String,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<FeedbackCommentAttachment>>,
    /// Whether staff wrote it.
    pub is_staff: bool,
    /// When it was created.
    pub created_at: String,
}

/// A ticket with its details (`FeedbackTicketSummary` plus the detail fields).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackTicketDetail {
    /// The summary fields.
    #[serde(flatten)]
    pub summary: FeedbackTicketSummary,
    /// The description.
    pub description: String,
    /// The framework.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<FeedbackTicketFramework>,
    /// The reporter.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub reporter: Maybe<FeedbackReporter>,
    /// The device.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub device: Maybe<FeedbackDeviceInfo>,
    /// The attachments.
    pub attachments: Vec<FeedbackAttachment>,
    /// The comments.
    pub comments: Vec<FeedbackComment>,
    /// The events.
    pub events: Vec<FeedbackTicketEvent>,
    /// The Lark record id.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub lark_record_id: Maybe<String>,
}

/// The query of a ticket list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackListQuery {
    /// Only the user's own tickets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mine: Option<bool>,
    /// The status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<FeedbackTicketStatus>,
    /// The type.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub ticket_type: Option<FeedbackTicketType>,
    /// The offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    /// The page size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// A ticket list page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackListResult {
    /// The tickets.
    pub items: Vec<FeedbackTicketSummary>,
    /// The total.
    pub total: u64,
}

/// Every ticket module, in display order.
pub const FEEDBACK_TICKET_MODULES: &[FeedbackTicketModule] = FeedbackTicketModule::ALL;

/// A labelled option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FeedbackOption<T: 'static> {
    /// The value.
    pub value: T,
    /// The label.
    pub label: &'static str,
}

/// The ticket types with their labels.
pub const FEEDBACK_TICKET_TYPES: [FeedbackOption<FeedbackTicketType>; 4] = [
    FeedbackOption {
        value: FeedbackTicketType::Bug,
        label: "Bug 反馈",
    },
    FeedbackOption {
        value: FeedbackTicketType::Usage,
        label: "使用问题",
    },
    FeedbackOption {
        value: FeedbackTicketType::Feature,
        label: "功能建议",
    },
    FeedbackOption {
        value: FeedbackTicketType::Performance,
        label: "性能问题",
    },
];

/// Every severity, high first.
pub const FEEDBACK_TICKET_SEVERITIES: &[FeedbackTicketSeverity] = FeedbackTicketSeverity::ALL;

/// The default framework.
pub const DEFAULT_FEEDBACK_TICKET_FRAMEWORK: FeedbackTicketFramework =
    FeedbackTicketFramework::ZcodeAgent;

/// The framework options without "unspecified".
pub const FEEDBACK_TICKET_FRAMEWORK_OPTIONS: [FeedbackOption<FeedbackTicketFramework>; 1] =
    [FeedbackOption {
        value: FeedbackTicketFramework::ZcodeAgent,
        label: "ZCode Agent",
    }];

/// The full list with "unspecified", for admin views and the like.
pub const FEEDBACK_TICKET_FRAMEWORKS: [FeedbackOption<FeedbackTicketFrameworkSelectValue>; 2] = [
    FeedbackOption {
        value: FeedbackTicketFrameworkSelectValue::None,
        label: "未指定",
    },
    FeedbackOption {
        value: FeedbackTicketFrameworkSelectValue::ZcodeAgent,
        label: "ZCode Agent",
    },
];

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn locales_and_lists() {
        assert_eq!(to_feedback_locale(Locale::FaIr), FeedbackLocale::EnUs);
        assert_eq!(to_feedback_locale(Locale::ZhCn), FeedbackLocale::ZhCn);
        assert_eq!(FEEDBACK_TICKET_MODULES.len(), 12);
        assert_eq!(FeedbackTicketModule::Other.as_str(), "其它");
        assert_eq!(FeedbackTicketSeverity::VALUES, &["P1-高", "P2-中", "P3-低"]);
        assert_eq!(
            serde_json::to_value(FEEDBACK_TICKET_FRAMEWORKS).expect("serializes"),
            json!([{"value": "none", "label": "未指定"},
                {"value": "zcode-agent", "label": "ZCode Agent"}])
        );
        assert_eq!(
            FEEDBACK_FRAMEWORK_NONE,
            FeedbackTicketFrameworkSelectValue::None.as_str()
        );
    }

    #[test]
    fn detail_round_trips() {
        let detail = json!({
            "id": "t1", "title": "T", "type": "bug", "status": "已提交", "assignee_id": null,
            "created_at": "2026-01-01", "updated_at": "2026-01-02", "description": "D",
            "reporter": null, "attachments": [{"id": 1, "kind": "log", "filename": "a.log",
            "size": 10, "redacted": true, "created_at": "2026-01-01"}],
            "comments": [], "events": [{"id": 2, "type": "created", "summary": "s",
            "payload": {"k": 1}, "created_at": "2026-01-01"}]
        });
        let typed: FeedbackTicketDetail = serde_json::from_value(detail.clone()).expect("typed");
        assert_eq!(typed.summary.assignee_id, Maybe::Null);
        let back = serde_json::to_value(&typed).expect("serializes");
        assert_eq!(back, detail);
    }
}
