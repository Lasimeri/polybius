//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-script-notes.ts`
//! (86 lines): the model-facing identity of a workflow script file: diagnostic lines in file
//! coordinates and the NOTE / sentences that point the model at the file to edit.

use zc_contracts::tools::create_workflow::CreateWorkflowDiagnostic;

/// `WorkflowScriptLocation["kind"]`: `draft` is a copy the tool just wrote, `path` the model's
/// own file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowScriptLocationKind {
    Draft,
    Path,
}

/// `WorkflowScriptLocation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowScriptLocation {
    pub kind: WorkflowScriptLocationKind,
    /// The model-facing form (from `describe_workflow_script_path`).
    pub described: String,
    /// Body line to file line offset; 0 without a metadata block.
    pub line_offset: i64,
}

/// `formatWorkflowDiagnosticLines(diagnostics, location)`.
pub fn format_workflow_diagnostic_lines(
    diagnostics: &[CreateWorkflowDiagnostic],
    location: Option<&WorkflowScriptLocation>,
) -> Vec<String> {
    match location {
        None => diagnostics
            .iter()
            .map(|diagnostic| {
                format!(
                    "L{}:C{} {}",
                    diagnostic.line, diagnostic.column, diagnostic.message
                )
            })
            .collect(),
        Some(location) => diagnostics
            .iter()
            .map(|diagnostic| {
                format!(
                    "{}:L{}:C{} {}",
                    location.described,
                    diagnostic.line + location.line_offset,
                    diagnostic.column,
                    diagnostic.message
                )
            })
            .collect(),
    }
}

/// `workflowScriptFileNote(location)`.
pub fn workflow_script_file_note(location: &WorkflowScriptLocation) -> String {
    let where_ = match location.kind {
        WorkflowScriptLocationKind::Draft => {
            format!("The script is saved at {}.", location.described)
        }
        WorkflowScriptLocationKind::Path => format!("The script file is {}.", location.described),
    };
    format!(
        "NOTE: The workflow was NOT executed. {where_} Edit that file in place and resubmit with `path: \"{}\"` \u{2014} do not paste the script inline again.",
        location.described
    )
}

/// The options of `workflowSavedDraftNote`.
pub struct WorkflowSavedDraftNoteOptions<'a> {
    pub saved_name: &'a str,
    pub saved_path: &'a str,
    pub draft: &'a str,
}

/// `workflowSavedDraftNote(options)`.
pub fn workflow_saved_draft_note(options: &WorkflowSavedDraftNoteOptions<'_>) -> String {
    format!(
        "NOTE: The workflow was NOT executed. A working copy of the saved workflow '{}' ({}) was written to {}. Edit that copy in place and resubmit with `path: \"{}\"` (pass its `args` again); to change the saved definition itself, use SaveWorkflow.",
        options.saved_name, options.saved_path, options.draft, options.draft
    )
}

/// `workflowLaunchedScriptSentence(location)`.
pub fn workflow_launched_script_sentence(location: &WorkflowScriptLocation) -> String {
    let where_ = match location.kind {
        WorkflowScriptLocationKind::Draft => {
            format!("The script is saved at {}", location.described)
        }
        WorkflowScriptLocationKind::Path => format!("The script file is {}", location.described),
    };
    format!(" {where_}; to revise it later, edit that file and pass `path` to AmendWorkflow.")
}

/// `workflowAmendedScriptSentence(location)`.
pub fn workflow_amended_script_sentence(location: &WorkflowScriptLocation) -> String {
    format!(
        " The revision's script is at {}; edit it there for a further revision.",
        location.described
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t14/shared_probe.ts (notes block).
    #[test]
    fn the_notes_read_as_the_original() {
        let draft = WorkflowScriptLocation {
            kind: WorkflowScriptLocationKind::Draft,
            described: "d.dwf.ts".to_string(),
            line_offset: 3,
        };
        let path = WorkflowScriptLocation {
            kind: WorkflowScriptLocationKind::Path,
            described: "p.dwf.ts".to_string(),
            line_offset: 0,
        };
        let diagnostics = vec![CreateWorkflowDiagnostic {
            code: 1,
            line: 2,
            column: 5,
            message: "m".to_string(),
        }];
        assert_eq!(
            format_workflow_diagnostic_lines(&diagnostics, None),
            vec!["L2:C5 m"]
        );
        assert_eq!(
            format_workflow_diagnostic_lines(&diagnostics, Some(&draft)),
            vec!["d.dwf.ts:L5:C5 m"]
        );
        assert_eq!(
            workflow_script_file_note(&draft),
            "NOTE: The workflow was NOT executed. The script is saved at d.dwf.ts. Edit that file in place and resubmit with `path: \"d.dwf.ts\"` \u{2014} do not paste the script inline again."
        );
        assert_eq!(
            workflow_script_file_note(&path),
            "NOTE: The workflow was NOT executed. The script file is p.dwf.ts. Edit that file in place and resubmit with `path: \"p.dwf.ts\"` \u{2014} do not paste the script inline again."
        );
        assert_eq!(
            workflow_saved_draft_note(&WorkflowSavedDraftNoteOptions {
                saved_name: "s",
                saved_path: "/s.dwf.ts",
                draft: "d.dwf.ts"
            }),
            "NOTE: The workflow was NOT executed. A working copy of the saved workflow 's' (/s.dwf.ts) was written to d.dwf.ts. Edit that copy in place and resubmit with `path: \"d.dwf.ts\"` (pass its `args` again); to change the saved definition itself, use SaveWorkflow."
        );
        assert_eq!(
            workflow_launched_script_sentence(&path),
            " The script file is p.dwf.ts; to revise it later, edit that file and pass `path` to AmendWorkflow."
        );
        assert_eq!(
            workflow_amended_script_sentence(&draft),
            " The revision's script is at d.dwf.ts; edit it there for a further revision."
        );
    }
}
