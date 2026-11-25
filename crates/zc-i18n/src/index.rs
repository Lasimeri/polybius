//! Port of `apps/zcode-cli/packages/i18n/src/index.ts`: the entry point of the i18n package,
//! the locale helpers and `get_zcode_copy`.
//!
//! Differences from the TypeScript:
//! - The catalogs are the statics `EN_US`, `ZH_CN` and `FA_IR` (Rust requires upper case
//!   names for statics); `getZCodeCopy` returns a reference to one of them.
//! - `locale` is a string (`UiLocale | string | undefined`), exactly as in the TypeScript;
//!   `locale::ui_locale_tag` turns a `UiLocale` into one.

pub use super::locale::{
    DEFAULT_LOCALE, LocaleDetectionInput, SUPPORTED_LOCALES, detect_locale, is_supported_locale,
    is_ui_locale, locale_tag, parse_supported_locale, parse_ui_locale, resolve_locale,
    ui_locale_tag,
};
pub use super::types::{CliCopy, SupportedLocale, TuiCopy, UiLocale, ZCodeCopy};

use super::locales::en_us::EN_US;
use super::locales::fa::FA_IR;
use super::locales::zh_cn::ZH_CN;

/// The catalog of a supported locale.
fn catalog(locale: SupportedLocale) -> &'static ZCodeCopy {
    match locale {
        SupportedLocale::EnUs => &EN_US,
        SupportedLocale::ZhCn => &ZH_CN,
        SupportedLocale::FaIr => &FA_IR,
    }
}

/// The catalog for `locale` (a UI locale setting or any string; `"auto"` uses `detected`).
pub fn get_zcode_copy(locale: Option<&str>, detected: Option<&str>) -> &'static ZCodeCopy {
    catalog(resolve_locale(locale, detected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        TuiFileMentionRowInput, TuiModelRetryScheduledInput, TuiSelectionFilterLineInput,
        TuiSidebarCacheReadWriteInput, TuiSidebarMcpSummaryInput, TuiSlashRowInput,
        TuiTranscriptCompactRetryingInput, TuiTranscriptWorkflowActorRowInput,
        TuiTranscriptWorkflowCollapsedInput, TuiTranscriptWorkflowInterruptedNoticeInput,
        TuiTranscriptWorkflowNodesInput, TuiTranscriptWorkflowUsageInput,
    };
    use zc_json::stringify::quote;

    /// Every catalog function called with the fixed samples of `lanes/s03/check_i18n.ts`, as
    /// `label=JSON` lines (the same dump the script builds from the TypeScript catalog).
    fn dump(copy: &ZCodeCopy) -> String {
        let mut lines: Vec<String> = Vec::new();
        let mut add = |label: &str, value: String| lines.push(format!("{label}={}", quote(&value)));
        let (cli, tui) = (&copy.cli, &copy.tui);
        add(
            "cli.errors.localeUnsupported",
            (cli.errors.locale_unsupported)("fr-FR"),
        );
        add("cli.help", (cli.help)("1.2.3"));
        for n in [0, 1, 7] {
            add(
                &format!("input.queuedMore({n})"),
                (tui.input.queued_more)(n),
            );
        }
        add("input.queuedTitle(3)", (tui.input.queued_title)(3));
        add(
            "input.restoredWithAttachments(2)",
            (tui.input.restored_previous_input_with_attachments)(2),
        );
        add("model.requestFailed", (tui.model.request_failed)("boom"));
        add(
            "model.responseReceivedWithTokens",
            (tui.model.response_received_with_tokens)("1,234"),
        );
        for (attempt, max_attempts) in [(2, 5), (1, 1), (3, 0), (1, 2)] {
            add(
                &format!("model.retryScheduled({attempt},{max_attempts})"),
                (tui.model.retry_scheduled)(&TuiModelRetryScheduledInput {
                    attempt,
                    delay: "1.5s",
                    max_attempts,
                    reason: "rate limit",
                }),
            );
        }
        let sb = &tui.sidebar;
        add("subagents.ended(4)", (sb.subagents.ended)(4));
        add("api.more(5)", (sb.api.more)(5));
        add(
            "cache.readWrite",
            (sb.cache.read_write)(&TuiSidebarCacheReadWriteInput {
                read: "10",
                write: "20",
            }),
        );
        add("modifiedFiles.more(6)", (sb.modified_files.more)(6));
        add("mcp.more(7)", (sb.mcp.more)(7));
        add(
            "mcp.summary",
            (sb.mcp.summary)(&TuiSidebarMcpSummaryInput {
                connected: 2,
                total: 3,
            }),
        );
        add("mcp.tools(1)", (sb.mcp.tools)(1));
        add("mcp.tools(2)", (sb.mcp.tools)(2));
        add("mcp.tools(0)", (sb.mcp.tools)(0));
        add(
            "request.errorWithStatus(503)",
            (sb.request.error_with_status)(503),
        );
        add("run.draftChars(9)", (sb.run.draft_chars)(9));
        add("todos.more(8)", (sb.todos.more)(8));
        let st = &tui.status;
        add(
            "status.permissionRequested",
            (st.permission_requested)("Bash"),
        );
        add(
            "status.permissionResolved",
            (st.permission_resolved)("Bash"),
        );
        add("status.targetChanged", (st.target_changed)("set"));
        add("status.toolCompleted", (st.tool_completed)("Read"));
        add("status.toolFailed", (st.tool_failed)("Read"));
        add("status.toolPending", (st.tool_pending)("Read"));
        add("status.toolRunning", (st.tool_running)("Read"));
        let tr = &tui.transcript;
        add("compact.retry", (tr.compact.retry)("/compact"));
        for (label, attempt, max_attempts) in [("1,3", 1, 3), ("1,0", 1, 0), ("2,-4", 2, -4)] {
            add(
                &format!("compact.retrying({label})"),
                (tr.compact.retrying)(&TuiTranscriptCompactRetryingInput {
                    attempt,
                    max_attempts,
                }),
            );
        }
        let wf = &tr.workflow;
        add(
            "workflow.actorRow",
            (wf.actor_row)(&TuiTranscriptWorkflowActorRowInput {
                name: "a",
                status: "running",
            }),
        );
        add(
            "workflow.usage",
            (wf.usage)(&TuiTranscriptWorkflowUsageInput { spent_tokens: 1234 }),
        );
        add(
            "workflow.collapsed",
            (wf.collapsed)(&TuiTranscriptWorkflowCollapsedInput {
                label: "wf",
                status: "running",
                nodes_settled: 1,
                nodes_total: 4,
            }),
        );
        add("workflow.error", (wf.error)("bad"));
        add(
            "workflow.nodes",
            (wf.nodes)(&TuiTranscriptWorkflowNodesInput {
                nodes_settled: 2,
                nodes_total: 5,
            }),
        );
        add("workflow.result", (wf.result)("ok"));
        add(
            "workflow.interruptedNotice",
            (wf.interrupted_notice)(&TuiTranscriptWorkflowInterruptedNoticeInput {
                label: "wf",
                run_id: "run_1",
            }),
        );
        let sel = &tui.selection;
        add("selection.disabled", (sel.disabled)("why"));
        let filter_cases = [
            ("selection.filterLine(empty)", "", None),
            ("selection.filterLine(ab)", "ab", None),
            ("selection.filterLine(ab,h)", "ab", Some("h")),
            ("selection.filterLine(empty,empty)", "", Some("")),
        ];
        for (label, filter, help) in filter_cases {
            add(
                label,
                (sel.filter_line)(&TuiSelectionFilterLineInput { filter, help }),
            );
        }
        for selected in [true, false] {
            add(
                &format!("fileMention.row({selected})"),
                (tui.file_mention.row)(&TuiFileMentionRowInput {
                    path: "src/a.rs",
                    selected,
                }),
            );
        }
        for selected in [true, false] {
            add(
                &format!("slash.row({selected})"),
                (tui.slash.row)(&TuiSlashRowInput {
                    name: "help",
                    selected,
                    summary: "s",
                }),
            );
        }
        lines.join("\n")
    }

    fn fnv1a64(text: &str) -> u64 {
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    // Pinned by `./x js lanes/s03/check_i18n.ts`, which builds the same dump from the original
    // catalogs: the length in bytes and the FNV-1a 64 hash of the dump.
    #[test]
    fn catalog_functions_match_the_original() {
        let pinned: [(SupportedLocale, usize, u64); 3] = [
            (SupportedLocale::EnUs, 5983, 0xc8c3_4b1c_ce3d_f5f2),
            (SupportedLocale::ZhCn, 5959, 0x9076_7031_46b5_1de7),
            (SupportedLocale::FaIr, 7981, 0x7394_7068_d61c_eff8),
        ];
        for (locale, bytes, hash) in pinned {
            let text = dump(catalog(locale));
            assert_eq!((text.len(), fnv1a64(&text)), (bytes, hash), "{locale:?}");
        }
    }

    #[test]
    fn catalog_functions_read_their_arguments() {
        let en = catalog(SupportedLocale::EnUs);
        assert_eq!((en.tui.input.queued_more)(2), "+ 2 more queued");
        assert_eq!(
            (en.tui.model.retry_scheduled)(&TuiModelRetryScheduledInput {
                attempt: 1,
                delay: "2s",
                max_attempts: 0,
                reason: "x",
            }),
            "Retrying model request 1/1 in 2s: x"
        );
        assert_eq!((en.tui.sidebar.mcp.tools)(1), "1 tool");
        assert_eq!((en.tui.sidebar.mcp.tools)(2), "2 tools");
    }

    // From tests/i18n.test.ts: the last assertion of "resolves supported, auto, and unknown
    // locale values deterministically".
    #[test]
    fn auto_locale_picks_the_detected_catalog() {
        assert_eq!(
            get_zcode_copy(Some("auto"), Some("zh_CN.UTF-8")).locale,
            SupportedLocale::ZhCn
        );
        assert_eq!(get_zcode_copy(None, None).locale, SupportedLocale::EnUs);
        assert_eq!(
            get_zcode_copy(Some("fa"), None).locale,
            SupportedLocale::FaIr
        );
    }

    // From tests/i18n.test.ts: "keeps all locale catalogs shape-compatible". The type system
    // checks the shape; what remains to check is that every supported locale has its own
    // catalog and that the function fields answer in that locale.
    #[test]
    fn every_supported_locale_has_a_catalog_of_its_own() {
        for locale in SUPPORTED_LOCALES {
            let copy = get_zcode_copy(Some(locale_tag(locale)), None);
            assert_eq!(copy.locale, locale);
            assert!((copy.cli.errors.locale_unsupported)("xx").contains("xx"));
            assert!((copy.cli.help)("9.9.9").starts_with("zcode 9.9.9\n"));
            assert!(!copy.tui.input.placeholder.is_empty());
        }
    }
}
