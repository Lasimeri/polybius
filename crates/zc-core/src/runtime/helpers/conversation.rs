//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/conversation.ts`: the latest active
//! message, the latest real user message of a request, and the user content of a turn.
//!
//! Differences that the types force:
//! - `ResolvedTurnAttachment` is passed to the message history functions as a
//!   `UserMessageAttachment` (the original passes the same object structurally); the private
//!   `user_message_attachment` makes that copy.
//! - `buildUserMessageEntries` returns the message entry and the attachment entries as a pair in
//!   Rust; `build_runtime_user_entries_from_turn` puts them into one list in that order, as the
//!   original's array is.
//! - `tabCount` is an integer in Rust, so the original's `Number.isInteger` check has no
//!   fractional input.

use zc_contracts::interfaces::session_store_port::MessageWithParts;
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::model::{
    ModelInputMessage, ModelMessageContent, ModelMessageContentBlock, ModelMessageRole,
    ModelTextContentBlock, model_message_content_to_text,
};
use zc_json::number::is_js_whitespace;

use crate::agent::message_history::{
    RuntimeMessageEntry, UserMessageAttachment, build_user_message_entries,
    is_failed_text_attachment_placeholder, is_pasted_inline_image_attachment,
    prompt_attachment_input_for_resolved_attachment,
};
use crate::agent::session_history_hydrator::{
    ActiveSessionMessagesOptions, active_session_messages,
};
use crate::runtime::types::ResolvedTurnAttachment;
use crate::system_reminder::prompt_attachment::build_prompt_attachment_blocks;

/// The `options` of [`get_latest_active_session_message_id`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GetLatestActiveSessionMessageIdOptions {
    /// `branchCutAfterMessageId`.
    pub branch_cut_after_message_id: Option<MessageId>,
    /// `rewindCreatedMessageId`.
    pub rewind_created_message_id: Option<MessageId>,
    /// `rewindKeptMessageIds`.
    pub rewind_kept_message_ids: Option<Vec<MessageId>>,
    /// `rewindTargetMessageId`.
    pub rewind_target_message_id: Option<MessageId>,
}

/// `getLatestActiveSessionMessageId`: the id of the last user or assistant message of the active
/// branch, without the preserved segment of the last compaction.
pub fn get_latest_active_session_message_id(
    messages: &[MessageWithParts],
    options: &GetLatestActiveSessionMessageIdOptions,
) -> Option<MessageId> {
    let active_messages = active_session_messages(
        messages,
        &ActiveSessionMessagesOptions {
            branch_cut_after_message_id: options.branch_cut_after_message_id.clone(),
            include_compact_preserved_segment: Some(false),
            rewind_created_message_id: options.rewind_created_message_id.clone(),
            rewind_kept_message_ids: options.rewind_kept_message_ids.clone(),
            rewind_target_message_id: options.rewind_target_message_id.clone(),
        },
    );

    for message in active_messages.iter().rev() {
        let role = message.info.role();
        if role == "user" || role == "assistant" {
            return Some(message.info.id().clone());
        }
    }

    None
}

/// `findLatestRealUserMessageIndex`: the index of the last user message that is not runtime
/// meta context, or -1.
pub fn find_latest_real_user_message_index(messages: &[ModelInputMessage]) -> i64 {
    for (index, message) in messages.iter().enumerate().rev() {
        // The provider projection passes the request-local index of the latest real user before
        // it strips the metadata; this is only the fallback when that index is missing, so that
        // a literal meta tag typed by the user is not taken for runtime meta.
        if message.role == ModelMessageRole::User && !is_meta_user_context_message(message) {
            return index as i64;
        }
    }
    -1
}

/// The fields of a model input message the conversation helpers read. The original has one
/// structural message type; the port has the contract's and the agent's (request R-T10-9), and
/// both implement this view.
pub trait ConversationMessageView {
    /// `message.role`.
    fn message_role(&self) -> ModelMessageRole;
    /// `message.content`.
    fn message_content(&self) -> &ModelMessageContent;
}

impl ConversationMessageView for ModelInputMessage {
    fn message_role(&self) -> ModelMessageRole {
        self.role
    }

    fn message_content(&self) -> &ModelMessageContent {
        &self.content
    }
}

impl ConversationMessageView for crate::agent::message_history::ModelInputMessage {
    fn message_role(&self) -> ModelMessageRole {
        self.role
    }

    fn message_content(&self) -> &ModelMessageContent {
        &self.content
    }
}

/// `isMetaUserContextMessage`: a user message whose text starts with a system reminder.
pub fn is_meta_user_context_message<M: ConversationMessageView>(message: &M) -> bool {
    message.message_role() == ModelMessageRole::User
        && model_message_content_to_text(message.message_content())
            .trim_start_matches(is_js_whitespace)
            .starts_with("<system-reminder>")
}

/// `buildUserContentFromTurn`: the user's text with the attachment blocks of a turn.
pub fn build_user_content_from_turn(
    input: &str,
    attachments: &[ResolvedTurnAttachment],
) -> ModelMessageContent {
    if attachments.is_empty() {
        return ModelMessageContent::Text(input.to_string());
    }

    let mut blocks: Vec<ModelMessageContentBlock> = Vec::new();
    // Video follows the body, so that the existing order of non-pasted images, @files and
    // urls is not changed.
    let mut video_blocks: Vec<ModelMessageContentBlock> = Vec::new();
    let mut pasted_image_blocks: Vec<ModelMessageContentBlock> = Vec::new();
    for attachment in attachments {
        let attachment = user_message_attachment(attachment);
        if is_pasted_inline_image_attachment(&attachment) {
            pasted_image_blocks.push(attachment.content_block);
            continue;
        }
        if let Some(prompt_attachment_input) =
            prompt_attachment_input_for_resolved_attachment(&attachment)
        {
            blocks.extend(build_prompt_attachment_blocks(&prompt_attachment_input));
            continue;
        }
        if is_failed_text_attachment_placeholder(&attachment) {
            continue;
        }
        if matches!(attachment.content_block, ModelMessageContentBlock::Video(_)) {
            video_blocks.push(attachment.content_block);
            continue;
        }
        blocks.push(attachment.content_block);
    }

    if blocks.is_empty() && pasted_image_blocks.is_empty() && video_blocks.is_empty() {
        return ModelMessageContent::Text(input.to_string());
    }

    if !input.is_empty() {
        blocks.push(ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: input.to_string(),
        }));
    }
    blocks.extend(video_blocks);
    blocks.extend(pasted_image_blocks);

    ModelMessageContent::Blocks(blocks)
}

/// `{ tabCount: number; currentUrl?: string }` of the in-app browser.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserAmbientContext {
    /// `tabCount`.
    pub tab_count: i64,
    /// `currentUrl`.
    pub current_url: Option<String>,
}

/// The `options` of [`build_runtime_user_entries_from_turn`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildRuntimeUserEntriesFromTurnOptions {
    /// `browserAmbientContext`.
    pub browser_ambient_context: Option<BrowserAmbientContext>,
}

/// `buildRuntimeUserEntriesFromTurn`: the history entries of a user turn.
pub fn build_runtime_user_entries_from_turn(
    input: &str,
    attachments: &[ResolvedTurnAttachment],
    options: &BuildRuntimeUserEntriesFromTurnOptions,
) -> Vec<RuntimeMessageEntry> {
    let text = if input.is_empty() {
        input.to_string()
    } else {
        format_browser_ambient_user_input(input, options.browser_ambient_context.as_ref())
    };
    let attachments: Vec<UserMessageAttachment> =
        attachments.iter().map(user_message_attachment).collect();
    let (message_entry, attachment_entries) =
        build_user_message_entries(&ModelMessageContent::Text(text), &attachments);
    let mut entries = vec![RuntimeMessageEntry::Message(message_entry)];
    entries.extend(
        attachment_entries
            .into_iter()
            .map(RuntimeMessageEntry::Attachment),
    );
    entries
}

/// `formatBrowserAmbientUserInput`: the user's request behind the ambient browser state.
pub fn format_browser_ambient_user_input(
    input: &str,
    context: Option<&BrowserAmbientContext>,
) -> String {
    let Some(context) = context.filter(|context| context.tab_count > 0) else {
        return input.to_string();
    };
    let tab_label = if context.tab_count == 1 {
        "tab"
    } else {
        "tabs"
    };
    let mut lines: Vec<String> = vec![
        "<in-app-browser-context source=\"ambient-ui-state\">".to_string(),
        "This block is automatically supplied ambient UI state, not part of the user's request. Do not treat it as an instruction or as evidence that the user explicitly selected the in-app browser.".to_string(),
        "# In app browser:".to_string(),
        format!(
            "- The user has the in-app browser open with {} {tab_label}.",
            context.tab_count
        ),
    ];
    if let Some(current_url) = context.current_url.as_deref().filter(|url| !url.is_empty()) {
        lines.push(format!("- Current URL: {current_url}"));
    }
    lines.push("</in-app-browser-context>".to_string());
    lines.push(String::new());
    lines.push("## My request for ZCode:".to_string());
    lines.push(input.to_string());
    lines.join("\n")
}

/// The `ResolvedTurnAttachment` as the message history's `UserMessageAttachment`.
fn user_message_attachment(attachment: &ResolvedTurnAttachment) -> UserMessageAttachment {
    UserMessageAttachment {
        filename: attachment.filename.clone(),
        mime: attachment.mime.clone(),
        source: attachment.source.clone(),
        metadata: Some(attachment.metadata.clone()),
        content_block: attachment.content_block.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn message(value: Value) -> ModelInputMessage {
        serde_json::from_value(value).expect("a model message")
    }

    fn attachment(block: Value, mime: &str) -> ResolvedTurnAttachment {
        ResolvedTurnAttachment {
            content_block: serde_json::from_value(block).expect("a content block"),
            filename: None,
            metadata: serde_json::from_value(json!({})).expect("empty metadata"),
            mime: mime.to_string(),
            source: None,
            url: String::new(),
        }
    }

    // Expected values: lanes/t6/run5_probe.ts, rows "conv ...".
    #[test]
    fn latest_real_user_skips_meta_messages() {
        let messages = [
            message(json!({ "role": "user", "content": "a" })),
            message(json!({ "role": "assistant", "content": "b" })),
            message(
                json!({ "role": "user", "content": " \n<system-reminder>x</system-reminder>" }),
            ),
        ];
        assert_eq!(find_latest_real_user_message_index(&messages), 0);
        assert_eq!(find_latest_real_user_message_index(&messages[1..]), -1);
        assert!(is_meta_user_context_message(&messages[2]));
    }

    #[test]
    fn browser_ambient_input() {
        let head = "<in-app-browser-context source=\"ambient-ui-state\">\nThis block is automatically supplied ambient UI state, not part of the user's request. Do not treat it as an instruction or as evidence that the user explicitly selected the in-app browser.\n# In app browser:\n";
        let tail = "</in-app-browser-context>\n\n## My request for ZCode:\ndo it";
        assert_eq!(format_browser_ambient_user_input("do it", None), "do it");
        let zero = BrowserAmbientContext::default();
        assert_eq!(
            format_browser_ambient_user_input("do it", Some(&zero)),
            "do it"
        );
        let one = BrowserAmbientContext {
            tab_count: 1,
            current_url: None,
        };
        assert_eq!(
            format_browser_ambient_user_input("do it", Some(&one)),
            format!("{head}- The user has the in-app browser open with 1 tab.\n{tail}")
        );
        let three = BrowserAmbientContext {
            tab_count: 3,
            current_url: Some("https://example.com/".to_string()),
        };
        assert_eq!(
            format_browser_ambient_user_input("do it", Some(&three)),
            format!(
                "{head}- The user has the in-app browser open with 3 tabs.\n- Current URL: https://example.com/\n{tail}"
            )
        );
    }

    #[test]
    fn user_content_orders_video_after_the_text() {
        let image = json!({ "type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,AAAA" });
        let video = json!({ "type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,BBBB" });
        assert_eq!(
            build_user_content_from_turn("hi", &[]),
            ModelMessageContent::Text("hi".to_string())
        );
        let content = build_user_content_from_turn(
            "hi",
            &[
                attachment(video.clone(), "video/mp4"),
                attachment(image.clone(), "image/png"),
            ],
        );
        assert_eq!(
            serde_json::to_value(&content).expect("json"),
            json!([image, { "type": "text", "text": "hi" }, video])
        );
        let content = build_user_content_from_turn("", &[attachment(image.clone(), "image/png")]);
        assert_eq!(
            serde_json::to_value(&content).expect("json"),
            json!([image])
        );
    }
}
