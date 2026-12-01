//! Port of `apps/zcode-cli/packages/core/src/system-reminder/source.ts`, in part: the wrapper of
//! a system reminder (`wrapSystemReminder`) and the sanitizer of its body
//! (`sanitizeSystemReminderBody`), which neutralizes a nested `<system-reminder` or
//! `</system-reminder` tag (any case, followed by a word boundary) by writing its `<` as `&lt;`.
//!
//! Not ported (no caller in the port yet): the table of reminder sources with their delivery
//! channel, lifecycle, meta flag and evidence label (`getSystemReminderDescriptor`,
//! `isSystemReminderMetaSource`, `isMidConversationSystemSource`) and
//! `wrapSystemReminderForSource` (which needs that table; the chat screen wraps its reminders in
//! `chat_parts::ReminderPart::message`).
//!
//! Every expected value in the tests is pinned by lanes/t3/message_texts_probe.ts.

/// `wrapSystemReminder`'s refusal of an empty body.
pub const EMPTY_SYSTEM_REMINDER_BODY: &str = "System reminder body cannot be empty";

/// `wrapSystemReminder`'s refusal of a body with a nested tag.
pub const NESTED_SYSTEM_REMINDER_TAG: &str =
    "System reminder body must not include nested system-reminder tags";

const TAG: &[u8] = b"system-reminder";

/// Where the nested tags of `content` start (`/<\/?system-reminder\b/gi`: the `<`, an optional
/// `/`, the tag name in any ASCII case, then no word character).
fn nested_tag_starts(content: &str) -> Vec<usize> {
    let bytes = content.as_bytes();
    let mut starts = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'<' {
            let name = at + 1 + usize::from(bytes.get(at + 1) == Some(&b'/'));
            let end = name + TAG.len();
            let matches_name = bytes
                .get(name..end)
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(TAG));
            // `\b` after the name's last character (a word character): the next one must not be
            // `[A-Za-z0-9_]` (JavaScript's ASCII word set without the `u` flag).
            let boundary = bytes
                .get(end)
                .is_none_or(|next| !(next.is_ascii_alphanumeric() || *next == b'_'));
            if matches_name && boundary {
                starts.push(at);
                at = end;
                continue;
            }
        }
        at += 1;
    }
    starts
}

/// `sanitizeSystemReminderBody`: every nested reminder tag's `<` written as `&lt;`.
pub fn sanitize_system_reminder_body(body: &str) -> String {
    let starts = nested_tag_starts(body);
    let mut out = String::with_capacity(body.len() + starts.len() * 3);
    let mut from = 0;
    for start in starts {
        out.push_str(&body[from..start]);
        out.push_str("&lt;");
        from = start + 1;
    }
    out.push_str(&body[from..]);
    out
}

/// `wrapSystemReminder`: `body` between the reminder tags, each on its own line. Refuses an empty
/// body and one with a nested tag (the original throws these texts).
pub fn wrap_system_reminder(body: &str) -> Result<String, &'static str> {
    if body.is_empty() {
        return Err(EMPTY_SYSTEM_REMINDER_BODY);
    }
    if !nested_tag_starts(body).is_empty() {
        return Err(NESTED_SYSTEM_REMINDER_TAG);
    }
    Ok(format!("<system-reminder>\n{body}\n</system-reminder>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t3/message_texts_probe.ts `sanitize.*` and `wrap`.
    #[test]
    fn nested_tags_are_neutralized_as_the_original_does_it() {
        let cases = [
            ("a </system-reminder> b", "a &lt;/system-reminder> b"),
            ("<system-reminder>", "&lt;system-reminder>"),
            ("<System-Reminder x>", "&lt;System-Reminder x>"),
            ("<system-reminders>", "<system-reminders>"),
            ("<system-reminder_x>", "<system-reminder_x>"),
            ("<system-reminder-x>", "&lt;system-reminder-x>"),
            ("</ system-reminder>", "</ system-reminder>"),
            ("<<system-reminder>>", "<&lt;system-reminder>>"),
            ("plain & <b>", "plain & <b>"),
        ];
        for (body, sanitized) in cases {
            assert_eq!(sanitize_system_reminder_body(body), sanitized, "{body}");
        }
        assert_eq!(
            wrap_system_reminder("x").as_deref(),
            Ok("<system-reminder>\nx\n</system-reminder>")
        );
        assert_eq!(wrap_system_reminder(""), Err(EMPTY_SYSTEM_REMINDER_BODY));
        assert_eq!(
            wrap_system_reminder("a <SYSTEM-reminder"),
            Err(NESTED_SYSTEM_REMINDER_TAG)
        );
    }
}
