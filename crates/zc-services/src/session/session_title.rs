//! Port of `packages/services/src/session/sessionTitle.ts` (18 lines).
//!
//! The title of a session that has none: the beginning of the first prompt, or the name of the
//! first attachment when the prompt has no text.
//!
//! Difference: a cut through a surrogate pair leaves half a character at the end of the original's
//! title. A Rust string cannot hold that half; U+FFFD stands in its place, which is also what the
//! original's title becomes when it is written as UTF-8.
//!
//! Proven by the 32 `title` rows of lanes/t26/session_files_probe.out, written by the original.

use zc_json::utf16;
use zc_shared::zcode_task_types_core::ZCodePromptAttachment;

/// The most UTF-16 units of the prompt that a title keeps.
const MAX_UNITS: usize = 50;

fn filename(attachment: &ZCodePromptAttachment) -> &str {
    match attachment {
        ZCodePromptAttachment::Image(image) => &image.filename,
        ZCodePromptAttachment::Audio(audio) => &audio.filename,
        ZCodePromptAttachment::Video(video) => &video.filename,
        ZCodePromptAttachment::Pdf(pdf) => &pdf.filename,
        ZCodePromptAttachment::File(file) => &file.filename,
    }
}

/// The title drawn from the first prompt of a session: its first 50 UTF-16 units, with three dots
/// when there are more; without text the name of the first attachment, with the number of the
/// others behind it.
pub fn derive_session_title(content: &str, attachments: &[ZCodePromptAttachment]) -> String {
    if !content.is_empty() {
        return if utf16::len(content) > MAX_UNITS {
            format!("{}...", utf16::slice(content, 0, MAX_UNITS as i64))
        } else {
            content.to_string()
        };
    }
    match attachments {
        [] => String::new(),
        [only] => filename(only).to_string(),
        [first, others @ ..] => format!("{} +{}", filename(first), others.len()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/session_files_probe.out");

    #[test]
    fn a_title_is_that_of_the_original_for_every_row() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "title" {
                continue;
            }
            count += 1;
            // The rows give no size, which one kind demands and no title reads.
            let mut attachments = row["attachments"].clone();
            for attachment in attachments.as_array_mut().expect("a list") {
                attachment["sizeBytes"] = 0.into();
            }
            let attachments: Vec<ZCodePromptAttachment> =
                serde_json::from_value(attachments).expect("attachments");
            let content = row["content"].as_str().expect("content");
            let title = row["title"].as_str().expect("title");
            // The text of a prompt is compared and not printed.
            assert!(
                derive_session_title(content, &attachments) == title,
                "title row {count}"
            );
        }
        assert_eq!(count, 32);
    }
}
