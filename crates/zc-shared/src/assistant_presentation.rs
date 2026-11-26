//! Port of `packages/shared/src/assistant-presentation.ts`: the blocks an assistant message is
//! presented as (history blocks and the latest content part).
//!
//! `Extract<ZCodeAssistantPresentationBlock, { type: "content" }>` is
//! [`ZCodeAssistantPresentationContentBlock`]; `unknown` tool fields are JSON values.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;

use crate::assistant_message_parts::{
    ZCodeAssistantMessagePart, get_latest_assistant_content_part,
};

/// A tool call shown in the presentation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAssistantPresentationToolCall {
    /// The tool call id.
    pub tool_id: String,
    /// The parent tool call (`null` or absent for a root call).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub parent_tool_use_id: Maybe<String>,
    /// The tool kind.
    pub kind: String,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The input.
    pub input: Value,
    /// The status.
    pub status: String,
    /// The output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The raw event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
}

impl ZCodeAssistantPresentationToolCall {
    fn parent(&self) -> Option<&str> {
        self.parent_tool_use_id
            .value_ref()
            .map(String::as_str)
            .filter(|parent| !parent.is_empty())
    }
}

/// A content block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeAssistantPresentationContentBlock {
    /// The text.
    pub content: String,
}

/// One presented block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ZCodeAssistantPresentationBlock {
    /// `type: "content"`
    #[serde(rename = "content")]
    Content {
        /// The text.
        content: String,
    },
    /// `type: "thought"`
    #[serde(rename = "thought")]
    Thought {
        /// The text.
        content: String,
    },
    /// `type: "tool-call"`
    #[serde(rename = "tool-call")]
    ToolCall {
        /// The tool call.
        #[serde(rename = "toolCall")]
        tool_call: Box<ZCodeAssistantPresentationToolCall>,
    },
}

/// The presentation of an assistant message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAssistantPresentation {
    /// The message parts the blocks came from.
    pub message_parts: Vec<ZCodeAssistantMessagePart>,
    /// Every block.
    pub blocks: Vec<ZCodeAssistantPresentationBlock>,
    /// The latest content block, `null` while streaming, interrupted or settling.
    pub latest_part: Option<ZCodeAssistantPresentationContentBlock>,
    /// The blocks without the latest part.
    pub history_blocks: Vec<ZCodeAssistantPresentationBlock>,
}

/// The input of [`build_zcode_assistant_presentation`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuildZCodeAssistantPresentationOptions {
    /// The content text.
    pub content: String,
    /// The reasoning text.
    pub thought: Option<String>,
    /// The tool calls.
    pub tool_calls: Vec<ZCodeAssistantPresentationToolCall>,
    /// The message parts.
    pub parts: Option<Vec<ZCodeAssistantMessagePart>>,
    /// Whether the message is streaming.
    pub streaming: bool,
    /// Whether the message was interrupted.
    pub interrupted: bool,
    /// Whether the message is settling.
    pub settling: bool,
}

fn build_fallback_assistant_parts(
    content: &str,
    thought: Option<&str>,
    tool_calls: &[ZCodeAssistantPresentationToolCall],
) -> Vec<ZCodeAssistantMessagePart> {
    let mut parts = Vec::new();
    if let Some(thought) = thought.filter(|thought| !thought.is_empty()) {
        parts.push(ZCodeAssistantMessagePart::Thought {
            content: thought.to_owned(),
        });
    }
    for tool_call in tool_calls {
        let root = match tool_call.parent() {
            None => true,
            Some(parent) => {
                parent == tool_call.tool_id
                    || !tool_calls
                        .iter()
                        .any(|candidate| candidate.tool_id == parent)
            }
        };
        if root {
            parts.push(ZCodeAssistantMessagePart::ToolCall {
                tool_id: tool_call.tool_id.clone(),
            });
        }
    }
    if !content.is_empty() {
        parts.push(ZCodeAssistantMessagePart::Content {
            content: content.to_owned(),
        });
    }
    parts
}

/// Builds the blocks of an assistant message: parts in order, each tool call once and only at
/// the root of its tree, plus the latest content part when the message is final.
pub fn build_zcode_assistant_presentation(
    options: &BuildZCodeAssistantPresentationOptions,
) -> ZCodeAssistantPresentation {
    let message_parts = match &options.parts {
        Some(parts) if !parts.is_empty() => parts.clone(),
        _ => build_fallback_assistant_parts(
            &options.content,
            options.thought.as_deref(),
            &options.tool_calls,
        ),
    };
    let mut tool_call_by_id: HashMap<&str, &ZCodeAssistantPresentationToolCall> = HashMap::new();
    for tool_call in &options.tool_calls {
        tool_call_by_id.insert(&tool_call.tool_id, tool_call);
    }
    let mut rendered_tool_call_ids: HashSet<&str> = HashSet::new();
    let mut blocks: Vec<ZCodeAssistantPresentationBlock> = Vec::new();
    for part in &message_parts {
        match part {
            ZCodeAssistantMessagePart::Content { content } => {
                blocks.push(ZCodeAssistantPresentationBlock::Content {
                    content: content.clone(),
                });
            }
            ZCodeAssistantMessagePart::Thought { content } => {
                blocks.push(ZCodeAssistantPresentationBlock::Thought {
                    content: content.clone(),
                });
            }
            ZCodeAssistantMessagePart::ToolCall { tool_id } => {
                let Some(tool_call) = tool_call_by_id.get(tool_id.as_str()) else {
                    continue;
                };
                if rendered_tool_call_ids.contains(tool_id.as_str()) {
                    continue;
                }
                if let Some(parent) = tool_call.parent()
                    && parent != tool_call.tool_id
                    && tool_call_by_id.contains_key(parent)
                {
                    continue;
                }
                rendered_tool_call_ids.insert(&tool_call.tool_id);
                blocks.push(ZCodeAssistantPresentationBlock::ToolCall {
                    tool_call: Box::new((*tool_call).clone()),
                });
            }
        }
    }

    let latest_content = if options.streaming || options.interrupted || options.settling {
        None
    } else {
        let content_parts: Vec<ZCodeAssistantMessagePart> = blocks
            .iter()
            .filter_map(|block| match block {
                ZCodeAssistantPresentationBlock::Content { content } => {
                    Some(ZCodeAssistantMessagePart::Content {
                        content: content.clone(),
                    })
                }
                _ => None,
            })
            .collect();
        match get_latest_assistant_content_part(&content_parts) {
            Some(ZCodeAssistantMessagePart::Content { content }) => Some(content.clone()),
            _ => None,
        }
    };
    let mut latest_part = None;
    let mut latest_block_index: Option<usize> = None;
    if let Some(latest_content) = latest_content {
        latest_block_index = blocks.iter().rposition(|block| {
            matches!(block, ZCodeAssistantPresentationBlock::Content { content } if *content == latest_content)
        });
        latest_part = latest_block_index.map(|_| ZCodeAssistantPresentationContentBlock {
            content: latest_content,
        });
    }
    let history_blocks = blocks
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != latest_block_index)
        .map(|(_, block)| block.clone())
        .collect();
    ZCodeAssistantPresentation {
        message_parts,
        blocks,
        latest_part,
        history_blocks,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::assistant_message_parts::append_assistant_message_part;

    fn tool(id: &str, parent: Option<&str>) -> ZCodeAssistantPresentationToolCall {
        ZCodeAssistantPresentationToolCall {
            tool_id: id.to_owned(),
            parent_tool_use_id: Maybe::from_nullable(parent.map(str::to_owned)),
            kind: "edit".to_owned(),
            title: Some("Edit file".to_owned()),
            input: json!({}),
            status: "completed".to_owned(),
            output: None,
            error: None,
            raw: None,
        }
    }

    fn content(text: &str) -> ZCodeAssistantMessagePart {
        ZCodeAssistantMessagePart::Content {
            content: text.to_owned(),
        }
    }

    fn tool_part(id: &str) -> ZCodeAssistantMessagePart {
        ZCodeAssistantMessagePart::ToolCall {
            tool_id: id.to_owned(),
        }
    }

    // From test/assistantPresentation.test.ts.
    #[test]
    fn the_final_content_block_is_the_latest_part() {
        let presentation =
            build_zcode_assistant_presentation(&BuildZCodeAssistantPresentationOptions {
                parts: Some(vec![
                    content("历史正文"),
                    tool_part("tool-1"),
                    content("最终正文"),
                ]),
                tool_calls: vec![tool("tool-1", None)],
                ..BuildZCodeAssistantPresentationOptions::default()
            });
        assert_eq!(
            presentation.latest_part.map(|part| part.content).as_deref(),
            Some("最终正文")
        );
        assert_eq!(presentation.history_blocks.len(), 2);
        assert!(matches!(
            &presentation.history_blocks[0],
            ZCodeAssistantPresentationBlock::Content { content } if content == "历史正文"
        ));
        assert!(matches!(
            &presentation.history_blocks[1],
            ZCodeAssistantPresentationBlock::ToolCall { tool_call } if tool_call.tool_id == "tool-1"
        ));
    }

    #[test]
    fn no_latest_part_while_streaming_interrupted_or_settling() {
        let states = [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ];
        for (streaming, interrupted, settling) in states {
            let presentation =
                build_zcode_assistant_presentation(&BuildZCodeAssistantPresentationOptions {
                    content: "正文".to_owned(),
                    streaming,
                    interrupted,
                    settling,
                    ..BuildZCodeAssistantPresentationOptions::default()
                });
            assert_eq!(presentation.latest_part, None);
        }
    }

    #[test]
    fn continuous_text_chunks_merge_first() {
        let parts = append_assistant_message_part(
            Some(&append_assistant_message_part(None, content("A"))),
            content("B"),
        );
        let presentation =
            build_zcode_assistant_presentation(&BuildZCodeAssistantPresentationOptions {
                parts: Some(parts),
                ..BuildZCodeAssistantPresentationOptions::default()
            });
        assert_eq!(
            presentation.blocks,
            vec![ZCodeAssistantPresentationBlock::Content {
                content: "AB".to_owned()
            }]
        );
    }

    #[test]
    fn child_tool_calls_stay_inside_the_parent_tree() {
        let presentation =
            build_zcode_assistant_presentation(&BuildZCodeAssistantPresentationOptions {
                parts: Some(vec![tool_part("parent"), tool_part("child")]),
                tool_calls: vec![tool("parent", None), tool("child", Some("parent"))],
                ..BuildZCodeAssistantPresentationOptions::default()
            });
        assert_eq!(presentation.blocks.len(), 1);
        let fallback =
            build_zcode_assistant_presentation(&BuildZCodeAssistantPresentationOptions {
                content: "done".to_owned(),
                thought: Some("hmm".to_owned()),
                tool_calls: vec![
                    tool("parent", None),
                    tool("child", Some("parent")),
                    tool("orphan", Some("gone")),
                ],
                ..BuildZCodeAssistantPresentationOptions::default()
            });
        assert_eq!(
            fallback.message_parts,
            vec![
                ZCodeAssistantMessagePart::Thought {
                    content: "hmm".to_owned()
                },
                tool_part("parent"),
                tool_part("orphan"),
                content("done"),
            ]
        );
    }
}
