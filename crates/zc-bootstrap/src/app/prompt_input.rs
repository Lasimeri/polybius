//! Port of `apps/zcode-cli/packages/bootstrap/src/app/prompt-input.ts` (126 lines): prompt
//! input normalization, input history projection and attachment externalization.
//!
//! Differences from the TypeScript:
//! - `Promise.all` over the attachments runs them one after the other (the order of the
//!   results is the same); the artifact store calls take a never-cancelled token, as the
//!   original passes no signal.
//! - `createHash("sha256")` is [`sha256_hex`], a FIPS 180-4 SHA-256 copied from
//!   `zc_core::memory::project_root` (private there; no crate of the workspace that zc-bootstrap
//!   depends on exports one; see lanes/t17/REQUESTS.md).

use std::sync::Arc;

use zc_contracts::interfaces::input_history_port::{
    InputHistoryAttachment, InputHistoryAttachmentType, InputHistoryEntry,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactReadRequest, ToolArtifactRetention, ToolArtifactStorePort, ToolArtifactWriteRequest,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::agent::turn_state::{TurnAttachment, TurnAttachmentType};
use zc_rt::CancelToken;

use super::types::PromptInput;

/// The result of [`normalize_prompt_input`].
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedPromptInput {
    /// `text`.
    pub text: String,
    /// `attachments`.
    pub attachments: Option<Vec<TurnAttachment>>,
}

/// `normalizePromptInput(input)`.
pub fn normalize_prompt_input(input: &PromptInput) -> NormalizedPromptInput {
    match input {
        PromptInput::Text(text) => NormalizedPromptInput {
            text: text.clone(),
            attachments: None,
        },
        PromptInput::User(input) => NormalizedPromptInput {
            text: input.text.clone(),
            attachments: input.attachments.clone(),
        },
    }
}

/// `projectInputHistoryAttachments(attachments)`.
pub fn project_input_history_attachments(
    attachments: Option<&[TurnAttachment]>,
) -> Option<Vec<InputHistoryAttachment>> {
    let mut projected = Vec::new();
    for attachment in attachments.unwrap_or_default() {
        // Adding video to TurnAttachment once widened the legacy InputHistory contract; the
        // types this port really supports are projected explicitly so that the contract and
        // the storage behaviour do not split. PDF belongs to the port so that input history
        // keeps the durable artifact ref.
        let type_ = match attachment.type_ {
            TurnAttachmentType::Video => continue,
            TurnAttachmentType::File => InputHistoryAttachmentType::File,
            TurnAttachmentType::Image => InputHistoryAttachmentType::Image,
            TurnAttachmentType::Pdf => InputHistoryAttachmentType::Pdf,
            TurnAttachmentType::Url => InputHistoryAttachmentType::Url,
        };
        projected.push(InputHistoryAttachment {
            type_,
            path: attachment.path.clone(),
            content: attachment.content.clone(),
        });
    }
    (!projected.is_empty()).then_some(projected)
}

/// The options of [`externalize_prompt_attachments`].
#[derive(Clone)]
pub struct ExternalizePromptAttachmentsOptions {
    /// `artifactStore`.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `externalizePromptAttachments(attachments, options)`: inline images and PDFs move into the
/// artifact store and keep only its URI.
pub fn externalize_prompt_attachments(
    attachments: Option<&[TurnAttachment]>,
    options: &ExternalizePromptAttachmentsOptions,
) -> Option<Vec<TurnAttachment>> {
    let externalized: Vec<TurnAttachment> = attachments
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, attachment)| {
            let Some(content) = inline_image_content(attachment) else {
                return attachment.clone();
            };
            let Some(artifact_store) = &options.artifact_store else {
                return attachment_without_inline_content(attachment);
            };
            let request = ToolArtifactWriteRequest {
                session_id: options.session_id.clone(),
                turn_id: None,
                tool_call_id: attachment_artifact_call_id(content, index),
                tool_name: format!("prompt-attachment:{}", attachment_type_name(attachment)),
                content: content.to_string(),
                content_type: Some("text/plain".to_string()),
                retention: Some(ToolArtifactRetention::Session),
                trace: Some(options.trace_context.clone()),
            };
            match artifact_store.write_tool_result_artifact(&request, &CancelToken::new()) {
                Ok(artifact) => TurnAttachment {
                    content: Some(artifact.uri),
                    ..attachment.clone()
                },
                Err(_) => attachment_without_inline_content(attachment),
            }
        })
        .collect();
    (!externalized.is_empty()).then_some(externalized)
}

/// `materializeInputHistoryEntry(entry, artifactStore)`: artifact URIs of a recalled entry
/// become their content again.
pub fn materialize_input_history_entry(
    entry: Option<InputHistoryEntry>,
    artifact_store: Option<&Arc<dyn ToolArtifactStorePort>>,
) -> Option<InputHistoryEntry> {
    let entry = entry?;
    let (Some(attachments), Some(artifact_store)) = (&entry.attachments, artifact_store) else {
        return Some(entry);
    };
    let attachments = attachments
        .iter()
        .map(|attachment| {
            let Some(uri) = attachment
                .content
                .as_deref()
                .filter(|content| content.starts_with("zcode-artifact://"))
            else {
                return attachment.clone();
            };
            let request = ToolArtifactReadRequest {
                uri: uri.to_string(),
                trace: None,
            };
            match artifact_store.read_tool_result_artifact(&request, &CancelToken::new()) {
                Ok(artifact) => InputHistoryAttachment {
                    content: Some(artifact.content),
                    ..attachment.clone()
                },
                Err(_) => InputHistoryAttachment {
                    content: None,
                    ..attachment.clone()
                },
            }
        })
        .collect();
    Some(InputHistoryEntry {
        attachments: Some(attachments),
        ..entry
    })
}

fn inline_image_content(attachment: &TurnAttachment) -> Option<&str> {
    if !matches!(
        attachment.type_,
        TurnAttachmentType::Image | TurnAttachmentType::Pdf
    ) {
        return None;
    }
    attachment
        .content
        .as_deref()
        .filter(|content| content.starts_with("data:"))
}

fn attachment_type_name(attachment: &TurnAttachment) -> &'static str {
    match attachment.type_ {
        TurnAttachmentType::File => "file",
        TurnAttachmentType::Image => "image",
        TurnAttachmentType::Video => "video",
        TurnAttachmentType::Pdf => "pdf",
        TurnAttachmentType::Url => "url",
    }
}

fn attachment_without_inline_content(attachment: &TurnAttachment) -> TurnAttachment {
    TurnAttachment {
        content: None,
        ..attachment.clone()
    }
}

fn attachment_artifact_call_id(content: &str, index: usize) -> String {
    let digest = sha256_hex(content.as_bytes());
    format!("prompt-attachment-{}-{}", index + 1, &digest[..16])
}

/// The SHA-256 round constants (FIPS 180-4, 4.2.2).
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// `createHash("sha256").update(bytes).digest("hex")`.
fn sha256_hex(bytes: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    let mut message = bytes.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());
    // The padding makes the length a multiple of 64, so no remainder is left.
    for block in message.as_chunks::<64>().0 {
        let mut schedule = [0u32; 64];
        for (word, chunk) in schedule.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*chunk);
        }
        for index in 16..64 {
            let w15 = schedule[index - 15];
            let w2 = schedule[index - 2];
            let s0 = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
            let s1 = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (k, w) in SHA256_K.iter().zip(schedule.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(*k)
                .wrapping_add(*w);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_call_id_uses_the_first_16_hex_digits_of_sha256() {
        // sha256("abc") = ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
        assert_eq!(
            attachment_artifact_call_id("abc", 0),
            "prompt-attachment-1-ba7816bf8f01cfea"
        );
    }

    #[test]
    fn video_attachments_leave_input_history() {
        let video = TurnAttachment {
            type_: TurnAttachmentType::Video,
            path: Some("v.mp4".into()),
            ..attachment()
        };
        assert_eq!(project_input_history_attachments(Some(&[video])), None);
        let projected = project_input_history_attachments(Some(&[attachment()]));
        assert_eq!(projected.map(|list| list.len()), Some(1));
    }

    fn attachment() -> TurnAttachment {
        TurnAttachment {
            type_: TurnAttachmentType::File,
            path: Some("a.txt".into()),
            content: None,
            source_kind: None,
            message_count: None,
            filename: None,
            mime_type: None,
            size_bytes: None,
        }
    }
}
