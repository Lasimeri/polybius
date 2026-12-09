//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-path-source.ts` (113 lines):
//! reading a workflow script file named by `path` (CreateWorkflow, AmendWorkflow, SaveWorkflow,
//! EvalWorkflowSnippet): resolve against the session working directory, read it, and split off
//! a saved definition's metadata block.
//!
//! Differences: the read is synchronous (`std::fs::read`, then a UTF-8 decode that replaces
//! invalid sequences as Node's `"utf8"` decoder does). `describeError` of a Node `readFile`
//! error is [`describe_read_error`], which writes Node's `CODE: text, open 'path'` message for the
//! errors a read meets (`ENOENT`, `EACCES`, `EISDIR`) and the system's text otherwise.
//! `readWorkflowScriptFile` and `startsWithSentinel` call `parseSavedWorkflow` /
//! `SAVED_WORKFLOW_SENTINEL` of `saved-workflows/index.ts`, which is not ported yet: both are
//! gated (lanes/t14/REQUESTS.md R2).

use std::io::ErrorKind;

use zc_contracts::tools::saved_workflow::SavedWorkflowMeta;

use crate::tool::path_normalization::{posix_is_absolute, posix_normalize, posix_resolve};

/// `WorkflowScriptFile`: a script file that was read.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowScriptFile {
    /// The absolute path.
    pub path: String,
    /// The model-facing form: workspace-relative under the workspace, absolute otherwise.
    pub described: String,
    /// The file text, verbatim.
    pub source: String,
    /// The part to run / save: the body when a metadata block exists, else the whole file.
    pub script: String,
    /// The declarations of the metadata block; absent without a block.
    pub meta: Option<SavedWorkflowMeta>,
    /// The lines before the body (0 without a block).
    pub body_line_offset: i64,
}

/// `WorkflowScriptFileResult`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkflowScriptFileResult {
    Ok { file: Box<WorkflowScriptFile> },
    Failed { message: String },
}

/// `resolveWorkflowScriptFilePath(cwd, inputPath)`: relative paths resolve against the working
/// directory, absolute paths are normalised.
pub fn resolve_workflow_script_file_path(cwd: &str, input_path: &str) -> String {
    if posix_is_absolute(input_path) {
        posix_normalize(input_path)
    } else {
        posix_resolve(cwd, input_path)
    }
}

/// `describeError(error)` of a failed `readFile(absolute, "utf8")`.
pub fn describe_read_error(error: &std::io::Error, absolute: &str) -> String {
    match error.kind() {
        ErrorKind::NotFound => format!("ENOENT: no such file or directory, open '{absolute}'"),
        ErrorKind::PermissionDenied => format!("EACCES: permission denied, open '{absolute}'"),
        ErrorKind::IsADirectory => "EISDIR: illegal operation on a directory, read".to_string(),
        _ => error.to_string(),
    }
}

/// The read of `readWorkflowScriptFile`: the text, or the structured failure naming the file.
pub fn read_workflow_script_source(absolute: &str, described: &str) -> Result<String, String> {
    match std::fs::read(absolute) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(error) => Err(format!(
            "The workflow script file {described} could not be read: {}. Pass `path` for a file that exists, or submit the script inline.",
            describe_read_error(&error, absolute)
        )),
    }
}

// WAITS ON: crates/zc-core/src/tool/handlers/saved_workflows/index.rs (`parse_saved_workflow`,
// `SAVED_WORKFLOW_SENTINEL`, `SavedWorkflowParseResult`; skeleton today).
#[cfg(any())]
mod unverified {
    use super::*;
    use crate::tool::handlers::saved_workflows::index::{
        SAVED_WORKFLOW_SENTINEL, SavedWorkflowParseResult, parse_saved_workflow,
    };
    use crate::tool::handlers::workflow_script_path::describe_workflow_script_path;

    /// The options of `readWorkflowScriptFile`.
    pub struct ReadWorkflowScriptFileOptions<'a> {
        pub cwd: &'a str,
        pub input_path: &'a str,
        /// `false` for EvalWorkflowSnippet: the whole file is code.
        pub parse_frontmatter: Option<bool>,
    }

    /// `readWorkflowScriptFile(options)`.
    pub fn read_workflow_script_file(
        options: &ReadWorkflowScriptFileOptions<'_>,
    ) -> WorkflowScriptFileResult {
        let absolute = resolve_workflow_script_file_path(options.cwd, options.input_path);
        let described = describe_workflow_script_path(&absolute, Some(options.cwd));

        let source = match read_workflow_script_source(&absolute, &described) {
            Ok(source) => source,
            Err(message) => return WorkflowScriptFileResult::Failed { message },
        };

        if options.parse_frontmatter == Some(false) || !starts_with_sentinel(&source) {
            return WorkflowScriptFileResult::Ok {
                file: Box::new(WorkflowScriptFile {
                    path: absolute,
                    described,
                    script: source.clone(),
                    source,
                    meta: None,
                    body_line_offset: 0,
                }),
            };
        }

        match parse_saved_workflow(&source) {
            SavedWorkflowParseResult::Failed { reason, detail } => {
                WorkflowScriptFileResult::Failed {
                    message: format!(
                        "The workflow script file {described} starts with a `{SAVED_WORKFLOW_SENTINEL}` metadata block that could not be read ({}): {detail}. Fix the block in that file, or remove it and pass the script alone.",
                        reason.as_str()
                    ),
                }
            }
            SavedWorkflowParseResult::Ok {
                script,
                meta,
                body_line_offset,
            } => WorkflowScriptFileResult::Ok {
                file: Box::new(WorkflowScriptFile {
                    path: absolute,
                    described,
                    source,
                    script,
                    meta: Some(meta),
                    body_line_offset,
                }),
            },
        }
    }

    /// `startsWithSentinel(source)`: is the first non-blank line the opening marker.
    fn starts_with_sentinel(source: &str) -> bool {
        for line in source.split('\n') {
            let trimmed = line.trim_matches(zc_json::number::is_js_whitespace);
            if trimmed.is_empty() {
                continue;
            }
            return trimmed == SAVED_WORKFLOW_SENTINEL;
        }
        false
    }
}
#[cfg(any())]
pub use unverified::*;

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t14/shared_probe.ts (path source block).
    #[test]
    fn resolves_and_fails_as_the_original() {
        assert_eq!(
            resolve_workflow_script_file_path("/w", "a/../b.ts"),
            "/w/b.ts"
        );
        assert_eq!(
            resolve_workflow_script_file_path("/w", "/x//y/./z.ts"),
            "/x/y/z.ts"
        );
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe.parent().expect("the test executable has a directory");
        let missing = dir.join("t14-no-such-workflow.dwf.ts");
        let missing = missing.to_string_lossy();
        assert_eq!(
            read_workflow_script_source(&missing, "m.dwf.ts"),
            Err(format!(
                "The workflow script file m.dwf.ts could not be read: ENOENT: no such file or directory, open '{missing}'. Pass `path` for a file that exists, or submit the script inline."
            ))
        );
    }
}
