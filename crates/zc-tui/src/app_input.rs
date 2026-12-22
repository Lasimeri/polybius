//! Port of `apps/zcode-cli/packages/tui/src/app-input.ts` (327 lines): the input box's command
//! pickers (slash commands, `/model`, `/effort` and `/variant`: filter, reconcile, the selected
//! row, the visible window), the clipboard image check and the conversion between a draft's
//! attachments and a prompt's ([`to_prompt_input`], [`to_draft_attachments`]). Whole file.
//!
//! The three `visible*Window` functions return a [`VisibleWindow`] whose `items` is the
//! original's `commands` / `models` / `efforts`. JavaScript's `\s` is `char::is_whitespace`.

use zc_shared::model_selection::ModelSelection;

use crate::app_model::{
    DraftAttachment, DraftFileAttachment, DraftImageAttachment, EffortCommandSelectionState,
    ModelCommandSelectionState, SlashCommand, SlashSelectionState,
};
use crate::app_model_ref::model_option_value;
use crate::state::matches_text;
use crate::types::{
    TuiClipboardImage, TuiEffortOption, TuiImageMediaType, TuiModelOption, TuiPrompt,
    TuiPromptAttachment, TuiPromptAttachmentType, TuiPromptInput,
};

pub use crate::app_selection_keyboard::{
    clamp_index, filter_selection_items, handle_selection_key, printable_key,
};

const MODEL_COMMAND_NAME: &str = "/model";
const MODEL_COMMAND_WITH_SPACE: &str = "/model ";
const EFFORT_COMMAND_NAMES: [&str; 2] = ["/effort", "/variant"];

fn has_whitespace(text: &str) -> bool {
    text.chars().any(char::is_whitespace)
}

/// `filterSlashCommands`: the commands whose name or alias contains the draft after its slash;
/// none when the draft is not a single slash word.
pub fn filter_slash_commands(draft: &str, commands: &[SlashCommand]) -> Vec<SlashCommand> {
    if !draft.starts_with('/') || has_whitespace(draft) {
        return Vec::new();
    }
    let query = draft[1..].to_lowercase();
    commands
        .iter()
        .filter(|command| {
            command.name.to_lowercase().contains(&query)
                || command.aliases.as_ref().is_some_and(|aliases| {
                    aliases
                        .iter()
                        .any(|alias| alias.to_lowercase().contains(&query))
                })
        })
        .cloned()
        .collect()
}

/// `reconcileSlashSelection`.
pub fn reconcile_slash_selection(
    draft: &str,
    commands: &[SlashCommand],
) -> Option<SlashSelectionState> {
    (!filter_slash_commands(draft, commands).is_empty())
        .then_some(SlashSelectionState { selected_index: 0 })
}

/// `selectedSlashCommand`.
pub fn selected_slash_command(
    submitted_value: &str,
    slash_selection: Option<SlashSelectionState>,
    commands: &[SlashCommand],
) -> Option<SlashCommand> {
    let selection = slash_selection?;
    if !submitted_value.starts_with('/') || commands.is_empty() {
        return None;
    }
    Some(commands[clamp_index(selection.selected_index, commands.len())].clone())
}

/// The rows of a picker that fit, the selected row inside them and where they start.
#[derive(Debug, Clone, PartialEq)]
pub struct VisibleWindow<T> {
    /// The visible rows.
    pub items: Vec<T>,
    /// The selected row, counted from the first visible one.
    pub selected_index: usize,
    /// The first visible row.
    pub start_index: usize,
}

fn visible_window<T: Clone>(
    items: &[T],
    selected_index: i64,
    max_visible: i64,
) -> VisibleWindow<T> {
    if items.is_empty() || max_visible <= 0 {
        return VisibleWindow {
            items: Vec::new(),
            selected_index: 0,
            start_index: 0,
        };
    }
    let clamped = clamp_index(selected_index, items.len());
    let visible_count = (max_visible as usize).min(items.len());
    let max_start_index = items.len() - visible_count;
    let start_index = (clamped + 1)
        .saturating_sub(visible_count)
        .min(max_start_index);
    VisibleWindow {
        items: items[start_index..start_index + visible_count].to_vec(),
        selected_index: clamped - start_index,
        start_index,
    }
}

/// `visibleSlashCommandWindow`.
pub fn visible_slash_command_window(
    commands: &[SlashCommand],
    selected_index: i64,
    max_visible: i64,
) -> VisibleWindow<SlashCommand> {
    visible_window(commands, selected_index, max_visible)
}

/// `modelCommandQuery`: the text after `/model` while the draft is that command; `None` for
/// `/model list` and any other draft.
pub fn model_command_query(draft: &str) -> Option<String> {
    if draft.trim() == "/model list" {
        return None;
    }
    if draft == MODEL_COMMAND_NAME {
        return Some(String::new());
    }
    if let Some(rest) = draft.strip_prefix(MODEL_COMMAND_WITH_SPACE) {
        return Some(rest.to_string());
    }
    if let Some(rest) = draft.strip_prefix(MODEL_COMMAND_NAME)
        && !has_whitespace(draft)
    {
        return Some(rest.to_string());
    }
    None
}

/// `filterModelOptions`.
pub fn filter_model_options(draft: &str, models: &[TuiModelOption]) -> Vec<TuiModelOption> {
    let Some(query) = model_command_query(draft) else {
        return Vec::new();
    };
    models
        .iter()
        .filter(|model| {
            let value = model_option_value(model);
            let command = format!("{MODEL_COMMAND_WITH_SPACE}{value}");
            matches_text(
                &query,
                &[
                    Some(value.as_str()),
                    Some(model.label.as_str()),
                    model.provider_label.as_deref(),
                    Some(command.as_str()),
                ],
            )
        })
        .cloned()
        .collect()
}

/// `reconcileModelCommandSelection`.
pub fn reconcile_model_command_selection(
    draft: &str,
    models: &[TuiModelOption],
) -> Option<ModelCommandSelectionState> {
    (model_command_query(draft).is_some() && !models.is_empty())
        .then_some(ModelCommandSelectionState { selected_index: 0 })
}

/// `selectedModelOption`.
pub fn selected_model_option(
    submitted_value: &str,
    model_selection: Option<ModelCommandSelectionState>,
    models: &[TuiModelOption],
) -> Option<TuiModelOption> {
    let selection = model_selection?;
    if model_command_query(submitted_value).is_none() || models.is_empty() {
        return None;
    }
    Some(models[clamp_index(selection.selected_index, models.len())].clone())
}

/// `visibleModelOptionWindow`.
pub fn visible_model_option_window(
    models: &[TuiModelOption],
    selected_index: i64,
    max_visible: i64,
) -> VisibleWindow<TuiModelOption> {
    visible_window(models, selected_index, max_visible)
}

/// `effortCommandQuery`: the text after `/effort` or `/variant` while the draft is one of them.
pub fn effort_command_query(draft: &str) -> Option<String> {
    for command_name in EFFORT_COMMAND_NAMES {
        if draft == command_name {
            return Some(String::new());
        }
        if let Some(rest) = draft
            .strip_prefix(command_name)
            .and_then(|rest| rest.strip_prefix(' '))
        {
            return Some(rest.to_string());
        }
        if let Some(rest) = draft.strip_prefix(command_name)
            && !has_whitespace(draft)
        {
            return Some(rest.to_string());
        }
    }
    None
}

/// `filterEffortOptions`.
pub fn filter_effort_options(draft: &str, efforts: &[TuiEffortOption]) -> Vec<TuiEffortOption> {
    let Some(query) = effort_command_query(draft) else {
        return Vec::new();
    };
    efforts
        .iter()
        .filter(|effort| {
            let effort_command = format!("/effort {}", effort.id);
            let variant_command = format!("/variant {}", effort.id);
            matches_text(
                &query,
                &[
                    Some(effort.id.as_str()),
                    Some(effort.label.as_str()),
                    effort.description.as_deref(),
                    Some(effort_command.as_str()),
                    Some(variant_command.as_str()),
                ],
            )
        })
        .cloned()
        .collect()
}

/// `reconcileEffortCommandSelection`.
pub fn reconcile_effort_command_selection(
    draft: &str,
    efforts: &[TuiEffortOption],
) -> Option<EffortCommandSelectionState> {
    (effort_command_query(draft).is_some() && !efforts.is_empty())
        .then_some(EffortCommandSelectionState { selected_index: 0 })
}

/// `selectedEffortOption`.
pub fn selected_effort_option(
    submitted_value: &str,
    effort_selection: Option<EffortCommandSelectionState>,
    efforts: &[TuiEffortOption],
) -> Option<TuiEffortOption> {
    let selection = effort_selection?;
    if effort_command_query(submitted_value).is_none() || efforts.is_empty() {
        return None;
    }
    Some(efforts[clamp_index(selection.selected_index, efforts.len())].clone())
}

/// `visibleEffortOptionWindow`.
pub fn visible_effort_option_window(
    efforts: &[TuiEffortOption],
    selected_index: i64,
    max_visible: i64,
) -> VisibleWindow<TuiEffortOption> {
    visible_window(efforts, selected_index, max_visible)
}

/// `isValidClipboardImage`: a `data:<type>;base64,` URL with data after the prefix.
pub fn is_valid_clipboard_image(image: &TuiClipboardImage) -> bool {
    let prefix = format!("data:{};base64,", image.media_type.as_str());
    image.data_url.starts_with(&prefix) && image.data_url.len() > prefix.len()
}

/// `toPromptInput`: the draft text, with the attachments whose placeholder it still contains
/// (and the model reference of a picker command); plain text when it has neither.
pub fn to_prompt_input(
    text: &str,
    attachments: &[DraftAttachment],
    model_selection: Option<ModelSelection>,
) -> TuiPromptInput {
    let active: Vec<TuiPromptAttachment> = attachments
        .iter()
        .filter(|attachment| text.contains(attachment.placeholder()))
        .map(|attachment| match attachment {
            DraftAttachment::Image(image) => TuiPromptAttachment {
                type_: TuiPromptAttachmentType::Image,
                path: Some(image.placeholder.clone()),
                content: Some(image.data_url.clone()),
            },
            DraftAttachment::File(file) => TuiPromptAttachment {
                type_: TuiPromptAttachmentType::File,
                path: Some(file.path.clone()),
                content: None,
            },
        })
        .collect();
    if active.is_empty() && model_selection.is_none() {
        return TuiPromptInput::Text(text.to_string());
    }
    TuiPromptInput::Prompt(TuiPrompt {
        text: text.to_string(),
        attachments: Some(active),
        model_selection,
    })
}

/// `toDraftAttachments`: a recalled prompt's file and image attachments as draft attachments;
/// an image without a known `data:` media type is dropped.
pub fn to_draft_attachments(
    attachments: Option<&[TuiPromptAttachment]>,
    allocate_id: &mut dyn FnMut() -> u64,
) -> Vec<DraftAttachment> {
    let mut drafts = Vec::new();
    for attachment in attachments.unwrap_or_default() {
        if attachment.type_ == TuiPromptAttachmentType::File
            && let Some(path) = attachment.path.as_deref().filter(|path| !path.is_empty())
        {
            drafts.push(DraftAttachment::File(DraftFileAttachment {
                id: allocate_id(),
                path: path.to_string(),
                placeholder: format!("@{path}"),
            }));
            continue;
        }
        if attachment.type_ != TuiPromptAttachmentType::Image {
            continue;
        }
        let Some(content) = attachment.content.as_deref().filter(|c| !c.is_empty()) else {
            continue;
        };
        let Some(media_type) = image_media_type_from_data_url(content) else {
            continue;
        };
        let placeholder = match &attachment.path {
            Some(path) => path.clone(),
            None => format!("[image #{}]", allocate_id()),
        };
        let id = match image_placeholder_id(&placeholder) {
            Some(id) => id,
            None => allocate_id(),
        };
        drafts.push(DraftAttachment::Image(DraftImageAttachment {
            data_url: content.to_string(),
            id,
            media_type,
            placeholder,
            size_bytes: None,
        }));
    }
    drafts
}

/// `imageMediaTypeFromDataUrl`: `/^data:(image\/(?:png|jpeg|gif|webp));base64,/i`.
fn image_media_type_from_data_url(data_url: &str) -> Option<TuiImageMediaType> {
    let head = data_url.get(..5)?;
    if !head.eq_ignore_ascii_case("data:") {
        return None;
    }
    let rest = &data_url[5..];
    for media_type in [
        TuiImageMediaType::Png,
        TuiImageMediaType::Jpeg,
        TuiImageMediaType::Gif,
        TuiImageMediaType::Webp,
    ] {
        let wanted = format!("{};base64,", media_type.as_str());
        if rest
            .get(..wanted.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(&wanted))
        {
            return Some(media_type);
        }
    }
    None
}

/// `imagePlaceholderId`: `n` of `[image #n]` (case-insensitive), a safe positive integer.
fn image_placeholder_id(placeholder: &str) -> Option<u64> {
    let head = placeholder.get(..8)?;
    if !head.eq_ignore_ascii_case("[image #") {
        return None;
    }
    let digits = placeholder[8..].strip_suffix(']')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Number.parseInt then Number.isSafeInteger: 2^53 - 1 at most.
    let id: u64 = digits.parse().ok()?;
    (id > 0 && id <= 9_007_199_254_740_991).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slash(name: &str, aliases: &[&str]) -> SlashCommand {
        SlashCommand {
            aliases: (!aliases.is_empty()).then(|| aliases.iter().map(|a| a.to_string()).collect()),
            name: name.to_string(),
            summary: String::new(),
            usage: String::new(),
        }
    }

    fn names(commands: &[SlashCommand]) -> Vec<&str> {
        commands.iter().map(|c| c.name.as_str()).collect()
    }

    /// Expected values from lanes/t16/input_probe.ts.
    #[test]
    fn slash_commands_filter_and_window_as_the_original() {
        let commands = vec![
            slash("model", &[]),
            slash("compact", &["summarize"]),
            slash("clear", &[]),
            slash("effort", &["variant"]),
        ];
        assert_eq!(
            names(&filter_slash_commands("/c", &commands)),
            ["compact", "clear"]
        );
        assert_eq!(
            names(&filter_slash_commands("/SUM", &commands)),
            ["compact"]
        );
        assert!(filter_slash_commands("/c x", &commands).is_empty());
        assert!(filter_slash_commands("c", &commands).is_empty());
        assert_eq!(names(&filter_slash_commands("/", &commands)).len(), 4);
        let window = visible_slash_command_window(&commands, 3, 2);
        assert_eq!(names(&window.items), ["clear", "effort"]);
        assert_eq!((window.selected_index, window.start_index), (1, 2));
        let window = visible_slash_command_window(&commands, -5, 3);
        assert_eq!((window.selected_index, window.start_index), (0, 0));
        assert!(
            visible_slash_command_window(&commands, 1, 0)
                .items
                .is_empty()
        );
    }

    #[test]
    fn command_queries_as_the_original() {
        assert_eq!(model_command_query("/model"), Some(String::new()));
        assert_eq!(model_command_query("/model gl"), Some("gl".to_string()));
        assert_eq!(model_command_query("/modelx"), Some("x".to_string()));
        assert_eq!(model_command_query(" /model list "), None);
        assert_eq!(model_command_query("/models x"), None);
        assert_eq!(effort_command_query("/variant hi"), Some("hi".to_string()));
        assert_eq!(effort_command_query("/effort"), Some(String::new()));
        assert_eq!(effort_command_query("/efforth"), Some("h".to_string()));
        assert_eq!(effort_command_query("/effort\th"), None);
    }

    #[test]
    fn attachments_round_trip_as_the_original() {
        let drafts = vec![
            DraftAttachment::File(DraftFileAttachment {
                id: 1,
                path: "src/a.rs".to_string(),
                placeholder: "@src/a.rs".to_string(),
            }),
            DraftAttachment::Image(DraftImageAttachment {
                data_url: "data:image/png;base64,AAAA".to_string(),
                id: 2,
                media_type: TuiImageMediaType::Png,
                placeholder: "[image #2]".to_string(),
                size_bytes: None,
            }),
        ];
        let input = to_prompt_input("see @src/a.rs and [image #2]", &drafts, None);
        assert_eq!(
            serde_json::to_value(&input).expect("serializes"),
            serde_json::json!({"text":"see @src/a.rs and [image #2]","attachments":[
                {"type":"file","path":"src/a.rs"},
                {"type":"image","path":"[image #2]","content":"data:image/png;base64,AAAA"}]})
        );
        assert_eq!(
            to_prompt_input("plain", &drafts, None),
            TuiPromptInput::Text("plain".to_string())
        );
        let mut next = 10;
        let mut allocate = || {
            next += 1;
            next
        };
        let recalled = [
            TuiPromptAttachment {
                type_: TuiPromptAttachmentType::File,
                path: Some("b.rs".to_string()),
                content: None,
            },
            TuiPromptAttachment {
                type_: TuiPromptAttachmentType::Image,
                path: Some("[IMAGE #7]".to_string()),
                content: Some("DATA:image/JPEG;base64,xx".to_string()),
            },
            TuiPromptAttachment {
                type_: TuiPromptAttachmentType::Image,
                path: None,
                content: Some("data:image/bmp;base64,xx".to_string()),
            },
            TuiPromptAttachment {
                type_: TuiPromptAttachmentType::Image,
                path: None,
                content: Some("data:image/gif;base64,xx".to_string()),
            },
        ];
        let drafts = to_draft_attachments(Some(&recalled[..]), &mut allocate);
        assert_eq!(
            serde_json::to_value(&drafts).expect("serializes"),
            serde_json::json!([
                {"type":"file","id":11,"path":"b.rs","placeholder":"@b.rs"},
                {"type":"image","dataUrl":"DATA:image/JPEG;base64,xx","id":7,"mediaType":"image/jpeg","placeholder":"[IMAGE #7]"},
                {"type":"image","dataUrl":"data:image/gif;base64,xx","id":12,"mediaType":"image/gif","placeholder":"[image #12]"}
            ])
        );
        assert!(is_valid_clipboard_image(&TuiClipboardImage {
            data_url: "data:image/png;base64,A".to_string(),
            media_type: TuiImageMediaType::Png,
            size_bytes: None,
        }));
        assert!(!is_valid_clipboard_image(&TuiClipboardImage {
            data_url: "data:image/png;base64,".to_string(),
            media_type: TuiImageMediaType::Png,
            size_bytes: None,
        }));
    }
}
