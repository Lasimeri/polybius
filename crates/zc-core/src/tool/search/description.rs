//! Port of `apps/zcode-cli/packages/core/src/tool/search/description.ts` (30 lines): the
//! ToolSearch tool's descriptions for Native and Local mode.
//!
//! Differences from the original: the private template function `description` is a macro that
//! expands to `concat!`, so both texts stay compile-time `&str` constants. The em-dash of the
//! original is written as the escape `\u{2014}`.

/// `description(opening, callingConvention, resultNote)`.
macro_rules! description {
    ($opening:literal, $calling_convention:literal, $result_note:literal) => {
        concat!(
            $opening,
            "\n\nDeferred tools appear by name in <system-reminder> messages. Until fetched, only \
             the name is known \u{2014} there is no parameter schema, so the tool cannot be \
             invoked. This tool takes a query, matches it against the deferred tool list, and \
             returns the matched tools' complete JSONSchema definitions inside a <functions> \
             block. ",
            $calling_convention,
            "\n\nResult format: each matched tool appears as one <function>{\"description\": \
             \"...\", \"name\": \"...\", \"parameters\": {...}}</function> line inside the \
             <functions> block",
            $result_note,
            "\n\nQuery forms:\n- \"select:Read,Edit,Grep\" \u{2014} fetch these exact tools by \
             name\n- \"notebook jupyter\" \u{2014} keyword search, up to max_results best \
             matches\n- \"+slack send\" \u{2014} require \"slack\" in the name, rank by remaining \
             terms"
        )
    };
}

/// `NATIVE_TOOL_SEARCH_DESCRIPTION`
pub const NATIVE_TOOL_SEARCH_DESCRIPTION: &str = description!(
    "Fetches full schema definitions for deferred tools so they can be called.",
    "Once a tool's schema appears in that result, it is callable exactly like any tool defined at \
     the top of the prompt.",
    " \u{2014} the same encoding as the tool list at the top of this prompt."
);

/// `LOCAL_TOOL_SEARCH_DESCRIPTION`: the definitions Local returns describe the input of
/// DeferredToolCall, not a registered direct call.
pub const LOCAL_TOOL_SEARCH_DESCRIPTION: &str = concat!(
    description!(
        "Fetches full schema definitions for deferred tools so they can be called using \
         DeferredToolCall.",
        "Call deferred tools through DeferredToolCall with {name, input}. Call resident tools \
         directly using their normal tool calls, even if their definitions were returned by \
         direct selection.",
        ". For deferred tools, parameters describes the input object passed to DeferredToolCall."
    ),
    "\n\nExample (TodoWrite is deferred and already loaded):\n<example>\n\
     DeferredToolCall({\"name\":\"TodoWrite\",\"input\":{\"todos\":[{\"content\":\"Inspect the \
     implementation\",\"status\":\"in_progress\",\"priority\":\"high\"}]}})\n</example>"
);

#[cfg(test)]
mod tests {
    use super::*;

    // Pinned by `lanes/t8/step8_probe.ts` (lines `native`, `local`, `lengths`).
    #[test]
    fn descriptions_match_the_original() {
        assert_eq!(NATIVE_TOOL_SEARCH_DESCRIPTION.chars().count(), 953);
        assert_eq!(LOCAL_TOOL_SEARCH_DESCRIPTION.chars().count(), 1284);
        assert!(NATIVE_TOOL_SEARCH_DESCRIPTION.starts_with(
            "Fetches full schema definitions for deferred tools so they can be called.\n\n\
             Deferred tools appear by name in <system-reminder> messages. Until fetched, only the \
             name is known \u{2014} there is no parameter schema,"
        ));
        assert!(NATIVE_TOOL_SEARCH_DESCRIPTION.contains(
            "inside a <functions> block. Once a tool's schema appears in that result, it is \
             callable exactly like any tool defined at the top of the prompt.\n\nResult format:"
        ));
        assert!(NATIVE_TOOL_SEARCH_DESCRIPTION.contains(
            "</function> line inside the <functions> block \u{2014} the same encoding as the tool \
             list at the top of this prompt.\n\nQuery forms:\n- \"select:Read,Edit,Grep\" \
             \u{2014} fetch these exact tools by name\n"
        ));
        assert!(NATIVE_TOOL_SEARCH_DESCRIPTION.ends_with(
            "- \"+slack send\" \u{2014} require \"slack\" in the name, rank by remaining terms"
        ));
        assert!(LOCAL_TOOL_SEARCH_DESCRIPTION.contains(
            "<functions> block. For deferred tools, parameters describes the input object passed \
             to DeferredToolCall.\n\nQuery forms:"
        ));
        assert!(LOCAL_TOOL_SEARCH_DESCRIPTION.ends_with(
            "rank by remaining terms\n\nExample (TodoWrite is deferred and already loaded):\n\
             <example>\nDeferredToolCall({\"name\":\"TodoWrite\",\"input\":{\"todos\":[{\"content\
             \":\"Inspect the implementation\",\"status\":\"in_progress\",\"priority\":\"high\"}]}})\
             \n</example>"
        ));
    }
}
