//! Port of `packages/shared/src/zcode-session-content-profile.ts`: the `contentProfile="index"`
//! trimming of session/read.
//!
//! Background: the task index reads the session existing-only on every finished turn / title
//! change / visibility change, and the old implementation got the whole history (one row of a
//! long session can reach about 15 MB), saturating host stdio and JSON parsing, while the index
//! only needs title / searchableText / hasUserVisibleContent / status / model. Only the large
//! payload fields none of those derivations read are stripped here; the number, order, ids, types
//! and metadata of messages and parts stay unchanged, so visibility and projection policy
//! decisions agree exactly with the full snapshot (spec: docs/task/task-sqlite-index.md "Index
//! read profile"). messageLimit cannot be used instead: searchableText takes the first 200K
//! characters and the title falls back to the first real user input, both depend on the start of
//! the history.
//!
//! Difference from the TypeScript: the generic `T extends ZCodeSessionStateSnapshot` is the
//! snapshot itself; the input is borrowed and a new snapshot is returned.

use serde_json::Map;

use crate::zcode_protocol::index::ZCodeSessionStateSnapshot;
use crate::zcode_protocol_legacy_types::{ZCodeMessagePart, ZCodeMessageWithParts, ZCodeToolState};

crate::wire_string_enum! {
    /// Which content session/read returns.
    pub enum ZCodeSessionContentProfile {
        /// `"full"`
        Full = "full",
        /// `"index"`
        Index = "index",
    }
}

const ELIDED_DATA_URL: &str = "data:,";

fn elide_tool_state(state: &mut ZCodeToolState) {
    match state {
        ZCodeToolState::Pending { input, raw } => {
            *input = Map::new();
            *raw = String::new();
        }
        ZCodeToolState::Running {
            input, metadata, ..
        } => {
            *input = Map::new();
            if metadata.is_some() {
                *metadata = Some(Map::new());
            }
        }
        ZCodeToolState::Completed {
            input,
            output,
            metadata,
            ..
        } => {
            *input = Map::new();
            *output = String::new();
            *metadata = Map::new();
        }
        ZCodeToolState::Error {
            input,
            error,
            metadata,
            ..
        } => {
            *input = Map::new();
            *error = String::new();
            if metadata.is_some() {
                *metadata = Some(Map::new());
            }
        }
    }
}

fn elide_part_for_index(part: &ZCodeMessagePart) -> ZCodeMessagePart {
    let mut next = part.clone();
    match &mut next {
        ZCodeMessagePart::Reasoning { text, .. } => text.clear(),
        ZCodeMessagePart::File { url, .. } => {
            if url.starts_with("data:") && url != ELIDED_DATA_URL {
                *url = ELIDED_DATA_URL.to_string();
            }
        }
        ZCodeMessagePart::Tool { state, .. } => elide_tool_state(state),
        _ => {}
    }
    next
}

fn elide_message_for_index(message: &ZCodeMessageWithParts) -> ZCodeMessageWithParts {
    ZCodeMessageWithParts {
        info: message.info.clone(),
        parts: message.parts.iter().map(elide_part_for_index).collect(),
    }
}

/// Builds the light snapshot of the task index; the input is not modified (on the CLI side the
/// messages may come from a shared cache).
pub fn elide_session_snapshot_for_index(
    snapshot: &ZCodeSessionStateSnapshot,
) -> ZCodeSessionStateSnapshot {
    let mut next = snapshot.clone();
    next.messages = snapshot
        .messages
        .iter()
        .map(elide_message_for_index)
        .collect();
    next
}
