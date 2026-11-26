//! Port of `apps/zcode-cli/packages/core/src/tool/result-persistence-format.ts`: the envelope
//! the model reads in place of an output that was too large and went to a file.

const PERSISTED_OUTPUT_OPEN_TAG: &str = "<persisted-output>";
const PERSISTED_OUTPUT_CLOSE_TAG: &str = "</persisted-output>";
/// The artifact strategy uses the result budget as its trigger; once an output is persisted,
/// this separate budget bounds the snippet the model sees.
const PERSISTED_OUTPUT_PREVIEW_CHARS: usize = 2_000;

/// What an envelope is made of.
pub struct PersistedOutputEnvelopeInput<'a> {
    /// The output.
    pub content: &'a str,
    /// How a byte count is written.
    pub format_bytes: &'a dyn Fn(f64) -> String,
    /// The size of the whole output.
    pub original_bytes: f64,
    /// Where the whole output is.
    pub persisted_path: &'a str,
    /// How much of it is shown, in UTF-16 code units.
    pub preview_chars: usize,
}

/// The envelope with decimal byte units and the default preview.
pub fn format_generic_persisted_output_content(
    content: &str,
    original_bytes: f64,
    persisted_path: &str,
) -> String {
    format_persisted_output_envelope(PersistedOutputEnvelopeInput {
        content,
        format_bytes: &format_decimal_bytes,
        original_bytes,
        persisted_path,
        preview_chars: PERSISTED_OUTPUT_PREVIEW_CHARS,
    })
}

/// The envelope.
pub fn format_persisted_output_envelope(input: PersistedOutputEnvelopeInput<'_>) -> String {
    let (preview, has_more) = preview_first_chars(input.content, input.preview_chars);
    let mut lines = vec![
        PERSISTED_OUTPUT_OPEN_TAG.to_string(),
        format!(
            "Output too large ({}). Full output saved to: {}",
            (input.format_bytes)(input.original_bytes),
            input.persisted_path
        ),
        String::new(),
        format!(
            "Preview (first {}):",
            (input.format_bytes)(input.preview_chars as f64)
        ),
        preview,
    ];
    if has_more {
        lines.push("...".to_string());
    }
    lines.push(PERSISTED_OUTPUT_CLOSE_TAG.to_string());
    lines.join("\n")
}

/// The text is such an envelope.
pub fn is_persisted_output_content(content: &str) -> bool {
    content.starts_with(PERSISTED_OUTPUT_OPEN_TAG) && content.contains(PERSISTED_OUTPUT_CLOSE_TAG)
}

/// The first `max_chars` UTF-16 code units, cut back to the last line break when one lies in
/// the second half.
fn preview_first_chars(content: &str, max_chars: usize) -> (String, bool) {
    let units: Vec<u16> = content.encode_utf16().collect();
    if units.len() <= max_chars {
        return (content.to_string(), false);
    }
    let newline_index = units[..max_chars].iter().rposition(|unit| *unit == 0x0a);
    let end_index = match newline_index {
        Some(index) if (index as f64) > max_chars as f64 * 0.5 => index,
        _ => max_chars,
    };
    (String::from_utf16_lossy(&units[..end_index]), true)
}

fn format_decimal_bytes(bytes: f64) -> String {
    if bytes < 1_000.0 {
        return format!("{} B", zc_json::number::to_js_string(bytes));
    }
    let (divisor, unit) = if bytes < 1_000_000.0 {
        (1_000.0, "KB")
    } else if bytes < 1_000_000_000.0 {
        (1_000_000.0, "MB")
    } else {
        (1_000_000_000.0, "GB")
    };
    // Math.round: half goes up.
    format!(
        "{} {unit}",
        zc_json::number::to_js_string((bytes / divisor + 0.5).floor())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original's answers (lanes/coord/bash_core_probe.ts).
    #[test]
    fn the_envelope_names_size_place_and_preview() {
        assert_eq!(
            format_generic_persisted_output_content("abc", 999.0, "/p/o.txt"),
            "<persisted-output>\nOutput too large (999 B). Full output saved to: /p/o.txt\n\nPreview (first 2 KB):\nabc\n</persisted-output>"
        );
        for (bytes, size) in [
            (1500.0, "2 KB"),
            (2_500_000.0, "3 MB"),
            (3_000_000_000.0, "3 GB"),
        ] {
            assert_eq!(
                format_generic_persisted_output_content("abc", bytes, "/p/o.txt"),
                format!(
                    "<persisted-output>\nOutput too large ({size}). Full output saved to: /p/o.txt\n\nPreview (first 2 KB):\nabc\n</persisted-output>"
                )
            );
        }
    }

    #[test]
    fn a_long_output_is_cut_at_a_line_break_in_the_second_half() {
        let long = (0..400)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let envelope = format_generic_persisted_output_content(&long, 40_000.0, "/p/o.txt");
        assert_eq!(envelope.encode_utf16().count(), 2118);
        assert!(
            envelope
                .ends_with("\nline 230\nline 231\nline 232\nline 233\n...\n</persisted-output>")
        );
        let no_newline = format_generic_persisted_output_content(&"x".repeat(3000), 3000.0, "/p");
        assert_eq!(no_newline.len(), 2116);
        assert!(no_newline.ends_with("xxxxxxxxxxxxxxxx\n...\n</persisted-output>"));
        let early = format!("ab\n{}", "y".repeat(3000));
        assert_eq!(
            format_generic_persisted_output_content(&early, 3003.0, "/p").len(),
            2116
        );
        assert!(is_persisted_output_content(&envelope));
        assert!(!is_persisted_output_content(&format!("x{envelope}")));
        assert!(!is_persisted_output_content("<persisted-output>"));
    }
}
