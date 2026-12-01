//! Port of `apps/zcode-cli/packages/core/src/compact/prompt.ts`: the summary request's prompt,
//! the cleanup of the summary answer, and the user message that carries the summary into the
//! compacted conversation.
//!
//! The three prompt constants are generated from the original's source by
//! `lanes/t2/gen_compact_prompt.ts`, which checks that they join to the original's
//! `buildCompactPrompt(undefined)` (5,977 UTF-16 units); the original's two U+2014 are written as
//! escapes. The expressions run through `zc_regex::JsRegex`, so the replacement keeps
//! JavaScript's `$` patterns.

use std::sync::OnceLock;

use zc_regex::JsRegex;

const NO_TOOLS_PREAMBLE: &str = concat!(
    "CRITICAL: Respond with TEXT ONLY. Do NOT call any tools.\n",
    "\n",
    "- Do NOT use Read, Bash, Grep, Glob, Edit, Write, or ANY other tool.\n",
    "- You already have all the context you need in the conversation above.\n",
    "- Tool calls will be REJECTED and will waste your only turn \u{2014} you will ",
    "fail the task.\n",
    "- Your entire response must be plain text: an <analysis> block followed ",
    "by a <summary> block.\n",
    "\n",
);

const NO_TOOLS_TRAILER: &str = concat!(
    "\n",
    "\n",
    "REMINDER: Do NOT call any tools. Respond with plain text only \u{2014} an ",
    "<analysis> block followed by a <summary> block. Tool calls will be ",
    "rejected and you will fail the task.",
);

const BASE_COMPACT_PROMPT: &str = concat!(
    "Your task is to create a detailed summary of the conversation so far, ",
    "paying close attention to the user's explicit requests and your previous ",
    "actions.\n",
    "This summary should be thorough in capturing technical details, code ",
    "patterns, and architectural decisions that would be essential for ",
    "continuing development work without losing context.\n",
    "\n",
    "Before providing your final summary, wrap your analysis in <analysis> ",
    "tags to organize your thoughts and ensure you've covered all necessary ",
    "points. In your analysis process:\n",
    "\n",
    "1. Chronologically analyze each message and section of the conversation. ",
    "For each section thoroughly identify:\n",
    "   - The user's explicit requests and intents\n",
    "   - Your approach to addressing the user's requests\n",
    "   - Key decisions, technical concepts and code patterns\n",
    "   - Specific details like:\n",
    "     - file names\n",
    "     - full code snippets\n",
    "     - function signatures\n",
    "     - file edits\n",
    "   - Errors that you ran into and how you fixed them\n",
    "   - Pay special attention to specific user feedback that you received, ",
    "especially if the user told you to do something differently.\n",
    "   - Note any security-relevant instructions or constraints the user ",
    "stated (e.g., sensitive files or data to avoid, operations that must not ",
    "be performed, credential or secret handling rules). These MUST be ",
    "preserved verbatim in the summary so they continue to apply after compaction.\n",
    "2. Double-check for technical accuracy and completeness, addressing each ",
    "required element thoroughly.\n",
    "\n",
    "Your summary should include the following sections:\n",
    "\n",
    "1. Primary Request and Intent: Capture all of the user's explicit ",
    "requests and intents in detail\n",
    "2. Key Technical Concepts: List all important technical concepts, ",
    "technologies, and frameworks discussed.\n",
    "3. Files and Code Sections: Enumerate specific files and code sections ",
    "examined, modified, or created. Pay special attention to the most recent ",
    "messages and include full code snippets where applicable and include a ",
    "summary of why this file read or edit is important.\n",
    "4. Errors and fixes: List all errors that you ran into, and how you ",
    "fixed them. Pay special attention to specific user feedback that you ",
    "received, especially if the user told you to do something differently.\n",
    "5. Problem Solving: Document problems solved and any ongoing ",
    "troubleshooting efforts.\n",
    "6. All user messages: List ALL user messages that are not tool results. ",
    "These are critical for understanding the users' feedback and changing ",
    "intent. Preserve any security-relevant instructions or constraints ",
    "verbatim so they remain in effect after compaction.\n",
    "7. Pending Tasks: Outline any pending tasks that you have explicitly ",
    "been asked to work on.\n",
    "8. Current Work: Describe in detail precisely what was being worked on ",
    "immediately before this summary request, paying special attention to the ",
    "most recent messages from both user and assistant. Include file names ",
    "and code snippets where applicable.\n",
    "9. Optional Next Step: List the next step that you will take that is ",
    "related to the most recent work you were doing. IMPORTANT: ensure that ",
    "this step is DIRECTLY in line with the user's most recent explicit ",
    "requests, and the task you were working on immediately before this ",
    "summary request. If your last task was concluded, then only list next ",
    "steps if they are explicitly in line with the users request. Do not ",
    "start on tangential requests or really old requests that were already ",
    "completed without confirming with the user first.\n",
    "                       If there is a next step, include direct quotes ",
    "from the most recent conversation showing exactly what task you were ",
    "working on and where you left off. This should be verbatim to ensure ",
    "there's no drift in task interpretation.\n",
    "\n",
    "Here's an example of how your output should be structured:\n",
    "\n",
    "<example>\n",
    "<analysis>\n",
    "[Your thought process, ensuring all points are covered thoroughly and ",
    "accurately]\n",
    "</analysis>\n",
    "\n",
    "<summary>\n",
    "1. Primary Request and Intent:\n",
    "   [Detailed description]\n",
    "\n",
    "2. Key Technical Concepts:\n",
    "   - [Concept 1]\n",
    "   - [Concept 2]\n",
    "   - [...]\n",
    "\n",
    "3. Files and Code Sections:\n",
    "   - [File Name 1]\n",
    "      - [Summary of why this file is important]\n",
    "      - [Summary of the changes made to this file, if any]\n",
    "      - [Important Code Snippet]\n",
    "   - [File Name 2]\n",
    "      - [Important Code Snippet]\n",
    "   - [...]\n",
    "\n",
    "4. Errors and fixes:\n",
    "    - [Detailed description of error 1]:\n",
    "      - [How you fixed the error]\n",
    "      - [User feedback on the error if any]\n",
    "    - [...]\n",
    "\n",
    "5. Problem Solving:\n",
    "   [Description of solved problems and ongoing troubleshooting]\n",
    "\n",
    "6. All user messages: \n",
    "    - [Detailed non tool use user message]\n",
    "    - [...]\n",
    "\n",
    "7. Pending Tasks:\n",
    "   - [Task 1]\n",
    "   - [Task 2]\n",
    "   - [...]\n",
    "\n",
    "8. Current Work:\n",
    "   [Precise description of current work]\n",
    "\n",
    "9. Optional Next Step:\n",
    "   [Optional Next step to take]\n",
    "\n",
    "</summary>\n",
    "</example>\n",
    "\n",
    "Please provide your summary based on the conversation so far, following ",
    "this structure and ensuring precision and thoroughness in your response. \n",
    "\n",
    "There may be additional summarization instructions provided in the ",
    "included context. If so, remember to follow these instructions when ",
    "creating the above summary. Examples of instructions include:\n",
    "<example>\n",
    "## Compact Instructions\n",
    "When summarizing the conversation focus on typescript code changes and ",
    "also remember the mistakes you made and how you fixed them.\n",
    "</example>\n",
    "\n",
    "<example>\n",
    "# Summary instructions\n",
    "When you are using compact - please focus on test output and code ",
    "changes. Include file reads verbatim.\n",
    "</example>",
);

/// `buildCompactPrompt`: the preamble, the base prompt, the user's instructions (when they are
/// not blank after trimming; the untrimmed text is inserted) and the trailer.
pub fn build_compact_prompt(custom_instructions: Option<&str>) -> String {
    let custom_instruction_block = match custom_instructions {
        Some(instructions) if !js_trim(instructions).is_empty() => {
            format!("\n\nAdditional Instructions:\n{instructions}")
        }
        _ => String::new(),
    };
    format!("{NO_TOOLS_PREAMBLE}{BASE_COMPACT_PROMPT}{custom_instruction_block}{NO_TOOLS_TRAILER}")
}

fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str, flags: &str) -> &'static JsRegex {
    slot.get_or_init(|| JsRegex::new(pattern, flags).expect("the pattern is a valid expression"))
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// `formatCompactSummary`: the answer trimmed, the first `<analysis>` block removed, the first
/// `<summary>` block replaced by `Summary:` and its trimmed text, runs of blank lines collapsed
/// to one, trimmed again. A blank or absent answer gives an empty text.
pub fn format_compact_summary(text: Option<&str>) -> String {
    static ANALYSIS: OnceLock<JsRegex> = OnceLock::new();
    static SUMMARY_MATCH: OnceLock<JsRegex> = OnceLock::new();
    static SUMMARY_BLOCK: OnceLock<JsRegex> = OnceLock::new();
    static BLANK_RUNS: OnceLock<JsRegex> = OnceLock::new();
    let mut formatted = js_trim(text.unwrap_or("")).to_string();
    if formatted.is_empty() {
        return String::new();
    }

    formatted = regex(&ANALYSIS, r"<analysis>[\s\S]*?<\/analysis>", "").replace(&formatted, "");
    let summary = regex(&SUMMARY_MATCH, r"<summary>([\s\S]*?)<\/summary>", "")
        .captures(&formatted)
        .map(|captures| {
            captures
                .get(1)
                .map(|summary| js_trim(summary.as_str()).to_string())
                .unwrap_or_default()
        });
    if let Some(summary) = summary {
        // The replacing expression has no group, so a `$1` in the summary stays as it is.
        formatted = regex(&SUMMARY_BLOCK, r"<summary>[\s\S]*?<\/summary>", "")
            .replace(&formatted, &format!("Summary:\n{summary}"));
    }

    js_trim(&regex(&BLANK_RUNS, r"\n\n+", "g").replace(&formatted, "\n\n")).to_string()
}

/// The options of [`build_compact_summary_message`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactSummaryMessageOptions {
    /// Adds "Recent messages are preserved verbatim."
    pub recent_messages_preserved: bool,
    /// Adds the REPL sentence.
    pub repl_state_cleared: bool,
    /// Adds the sentence that the model continues without asking.
    pub suppress_followup: bool,
    /// Adds where the full transcript can be read.
    pub transcript_path: Option<String>,
}

/// `buildCompactSummaryMessage`: the user message that replaces the summarized history.
pub fn build_compact_summary_message(
    summary: &str,
    options: &CompactSummaryMessageOptions,
) -> String {
    let mut message = format!(
        "This session is being continued from a previous conversation that ran out of context. \
         The summary below covers the earlier portion of the conversation.\n\n{}",
        format_compact_summary(Some(summary))
    );

    if let Some(path) = options
        .transcript_path
        .as_deref()
        .filter(|path| !path.is_empty())
    {
        message.push_str(&format!(
            "\n\nIf you need specific details from before compaction (like exact code snippets, \
             error messages, or content you generated), read the full transcript at: {path}"
        ));
    }

    if options.recent_messages_preserved {
        message.push_str("\n\nRecent messages are preserved verbatim.");
    }

    if options.repl_state_cleared {
        message.push_str(
            "\n\nYour REPL VM state has been cleared as part of this compaction. Variables \
             defined in REPL calls before this point are no longer accessible \u{2014} redefine \
             any you still need.",
        );
    }

    if options.suppress_followup {
        message.push_str(
            "\nContinue the conversation from where it left off without asking the user any \
             further questions. Resume directly \u{2014} do not acknowledge the summary, do not \
             recap what was happening, do not preface with \"I'll continue\" or similar. Pick \
             up the last task as if the break never happened.",
        );
    }

    message
}

#[cfg(test)]
mod tests {
    use super::*;

    fn non_ascii(text: &str) -> Vec<u32> {
        text.chars()
            .filter(|ch| !ch.is_ascii())
            .map(u32::from)
            .collect()
    }

    /// The probe's `P.prompt`: length 5,977, two U+2014, the head and tail, the 172-unit
    /// trailer, and the instruction block of "  focus on the files  " (49 units more).
    #[test]
    fn the_prompt_equals_the_probe() {
        let p0 = build_compact_prompt(None);
        assert_eq!(zc_json::utf16::len(&p0), 5_977);
        assert_eq!(non_ascii(&p0), [0x2014, 0x2014]);
        assert!(p0.starts_with("CRITICAL: Respond with TEXT ONLY. Do NOT call any tools.\n\n- "));
        assert!(p0.ends_with(
            "ock followed by a <summary> block. Tool calls will be rejected and you will fail the task."
        ));
        assert_eq!(zc_json::utf16::len(NO_TOOLS_TRAILER), 172);
        let p1 = build_compact_prompt(Some("  focus on the files  "));
        assert_eq!(zc_json::utf16::len(&p1) - zc_json::utf16::len(&p0), 49);
        let block_start = p0.len() - NO_TOOLS_TRAILER.len();
        assert_eq!(
            &p1[block_start..p1.len() - NO_TOOLS_TRAILER.len()],
            "\n\nAdditional Instructions:\n  focus on the files  "
        );
        assert_eq!(build_compact_prompt(Some(" \t\n")), p0);
    }

    const SAMPLE: &str = "<analysis>\nthinking\n</analysis>\n\n<summary>\n1. Primary Request \
                          and Intent:\n   Read a.txt.\n\n\n2. More\n</summary>\n";

    /// The probe's `P.summaryMessage` (497 units, one U+2014) and `P.format`.
    #[test]
    fn the_summary_message_equals_the_probe() {
        let formatted = "Summary:\n1. Primary Request and Intent:\n   Read a.txt.\n\n2. More";
        assert_eq!(format_compact_summary(Some(SAMPLE)), formatted);
        let options = CompactSummaryMessageOptions {
            suppress_followup: true,
            ..CompactSummaryMessageOptions::default()
        };
        let message = build_compact_summary_message(SAMPLE, &options);
        assert_eq!(zc_json::utf16::len(&message), 497);
        assert_eq!(non_ascii(&message), [0x2014]);
        assert_eq!(
            message,
            format!(
                "This session is being continued from a previous conversation that ran out of \
                 context. The summary below covers the earlier portion of the conversation.\n\n\
                 {formatted}\nContinue the conversation from where it left off without asking \
                 the user any further questions. Resume directly \u{2014} do not acknowledge the \
                 summary, do not recap what was happening, do not preface with \"I'll \
                 continue\" or similar. Pick up the last task as if the break never happened."
            )
        );
    }

    /// lanes/t2/compact_pure_probe.ts `format.*`.
    #[test]
    fn the_cleanup_equals_the_probe() {
        let cases = [
            (None, ""),
            (Some(" \n "), ""),
            (Some("<analysis>x</analysis>"), ""),
            (Some("plain\n\n\n\nanswer "), "plain\n\nanswer"),
            (
                Some("<summary> costs $1 and $& </summary>"),
                "Summary:\ncosts $1 and <summary> costs $1 and $& </summary>",
            ),
            (
                Some(concat!(
                    "a<analysis>1</analysis>b<analysis>2</analysis>c",
                    "<summary>s</summary><summary>t</summary>"
                )),
                "ab<analysis>2</analysis>cSummary:\ns<summary>t</summary>",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(format_compact_summary(text), expected, "{text:?}");
        }
    }
}
