//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/plan-file-continuity.ts`: the file an
//! approved plan is kept in (`<workspace>/.zcode/plans/plan-<session>.md`), so that a later
//! session can pick the plan up.
//!
//! Ported: [`resolve_approved_plan_file_path`], [`write_approved_plan_file`],
//! [`format_plan_file_reference`], and (lane t5, thirteenth run)
//! [`read_approved_plan_file_reference_entry`], which turns the file into a
//! `plan_file_reference` system reminder entry (the caller is the runtime's compaction).

use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemOperationOptions, FileSystemPort, FileSystemTextEncoding,
    FileSystemWriteTextRequest,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

/// How a plan file write can fail.
#[derive(Debug)]
pub enum PlanFileError {
    /// The plan or the session id cannot make a file (`InvalidInput`).
    Invalid(Box<CoreError>),
    /// The write was cancelled.
    Cancelled,
    /// The file system refused (its message).
    FileSystem(String),
}

/// The directory of plans inside a project directory.
const PLANS_DIR: &str = "plans";

/// The path the approved plan of `session_id` is WRITTEN to under `workspace_root`:
/// `<workspace>/.polybius/plans/plan-<session>.md` (ruling R-ROOT-1; the original writes
/// `.zcode/plans/`).
pub fn resolve_approved_plan_file_path(
    session_id: &str,
    workspace_root: &str,
) -> Result<String, Box<CoreError>> {
    let name = sanitize_plan_file_session_id(session_id)?;
    Ok(join_path(&[
        workspace_root,
        zc_shared::project_names::PROJECT_DIR_NAME,
        PLANS_DIR,
        &format!("plan-{name}.md"),
    ]))
}

/// The path the approved plan of `session_id` is READ from: the plan under
/// `.polybius/plans/` if it exists, else the original's under `.zcode/plans/` if that exists
/// (not when the workspace is the home directory, ruling R-ROOT-2), else the write path.
pub fn resolve_approved_plan_file_read_path(
    session_id: &str,
    workspace_root: &str,
) -> Result<String, Box<CoreError>> {
    use std::path::Path;
    use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, read_dir_names};
    let written = resolve_approved_plan_file_path(session_id, workspace_root)?;
    if Path::new(&written).exists() {
        return Ok(written);
    }
    let original = join_path(&[
        workspace_root,
        ORIGINAL_PROJECT_DIR_NAME,
        PLANS_DIR,
        Path::new(&written)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default(),
    ]);
    let fallback = read_dir_names(Path::new(workspace_root)).len() > 1;
    Ok(if fallback && Path::new(&original).exists() {
        original
    } else {
        written
    })
}

/// Writes `plan` to the approved plan file of the session (atomic, parents created). Returns
/// the path.
pub fn write_approved_plan_file(
    file_system_port: &dyn FileSystemPort,
    plan: &str,
    session_id: &str,
    trace_context: Option<TraceContext>,
    workspace_root: &str,
    cancel: &CancelToken,
) -> Result<String, PlanFileError> {
    if plan
        .trim_matches(zc_json::number::is_js_whitespace)
        .is_empty()
    {
        return Err(PlanFileError::Invalid(Box::new(create_core_error(
            CoreErrorType::InvalidInput,
            "ExitPlanMode plan cannot be empty",
            Some(CreateCoreErrorOptions {
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        ))));
    }
    let path = resolve_approved_plan_file_path(session_id, workspace_root)
        .map_err(PlanFileError::Invalid)?;
    file_system_port
        .write_text_file(
            &FileSystemWriteTextRequest {
                path: path.clone(),
                content: plan.to_string(),
                encoding: Some(FileSystemTextEncoding::Utf8),
                line_endings: None,
                create_parents: Some(true),
                atomic: Some(true),
                expected_revision: None,
                trace: trace_context,
            },
            &FileSystemOperationOptions::default(),
            cancel,
        )
        .map_err(|error| {
            if error.code == FileSystemErrorCode::Cancelled {
                PlanFileError::Cancelled
            } else {
                PlanFileError::FileSystem(error.message)
            }
        })?;
    Ok(path)
}

/// `PLAN_FILE_REFERENCE_MAX_BYTES`.
const PLAN_FILE_REFERENCE_MAX_BYTES: i64 =
    zc_contracts::tools::plan_mode::PLAN_MODE_MAX_PLAN_CHARS as i64 * 4 + 1024;

/// `readApprovedPlanFileReferenceEntry(input)`: the approved plan file of the session as a
/// `plan_file_reference` system reminder entry; `None` when the file does not exist or holds only
/// whitespace. Any other failure is the error (the original throws it).
pub fn read_approved_plan_file_reference_entry(
    file_system_port: &dyn FileSystemPort,
    session_id: &str,
    trace_context: Option<TraceContext>,
    workspace_root: &str,
    cancel: &CancelToken,
) -> Result<Option<crate::agent::message_history::RuntimeMessageEntry>, PlanFileError> {
    let path = resolve_approved_plan_file_read_path(session_id, workspace_root)
        .map_err(PlanFileError::Invalid)?;
    let content = match file_system_port.read_text_file(
        &zc_contracts::interfaces::file_system_port::FileSystemReadTextRequest {
            path: path.clone(),
            encoding: None,
            max_bytes: Some(PLAN_FILE_REFERENCE_MAX_BYTES),
            trace: trace_context,
        },
        &FileSystemOperationOptions::default(),
        cancel,
    ) {
        Ok(read) => read.content,
        Err(error) if error.code == FileSystemErrorCode::NotFound => return Ok(None),
        Err(error) if error.code == FileSystemErrorCode::Cancelled => {
            return Err(PlanFileError::Cancelled);
        }
        Err(error) => return Err(PlanFileError::FileSystem(error.message)),
    };

    if content
        .trim_matches(zc_json::number::is_js_whitespace)
        .is_empty()
    {
        return Ok(None);
    }
    Ok(Some(
        crate::agent::message_history::RuntimeMessageEntry::Attachment(
            crate::agent::message_history::system_reminder_attachment_entry(
                crate::system_reminder::source::SystemReminderSource::PlanFileReference,
                format_plan_file_reference(&content, &path),
            ),
        ),
    ))
}

/// The reminder text that names the plan file and repeats the plan.
pub fn format_plan_file_reference(plan_content: &str, plan_file_path: &str) -> String {
    [
        format!("A plan file exists from plan mode at: {plan_file_path}"),
        String::new(),
        "Plan contents:".to_string(),
        String::new(),
        plan_content.to_string(),
        String::new(),
        "If this plan is relevant to the current work and not already complete, continue working on it."
            .to_string(),
    ]
    .join("\n")
}

/// The session id as a file name part: runs of characters outside `A-Za-z0-9._-` become one
/// `-`, leading and trailing `-` go.
fn sanitize_plan_file_session_id(session_id: &str) -> Result<String, Box<CoreError>> {
    let trimmed = session_id.trim_matches(zc_json::number::is_js_whitespace);
    let mut sanitized = String::new();
    let mut in_run = false;
    for character in trimmed.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
            sanitized.push(character);
            in_run = false;
        } else if !in_run {
            sanitized.push('-');
            in_run = true;
        }
    }
    let sanitized = sanitized.trim_matches('-').to_string();
    if sanitized.is_empty() {
        return Err(Box::new(create_core_error(
            CoreErrorType::InvalidInput,
            "Session id cannot produce a plan file name",
            Some(CreateCoreErrorOptions {
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    Ok(sanitized)
}

/// `path.join(...parts)` for POSIX paths: empty parts are skipped, `.` and `..` are folded, a
/// trailing separator stays, `.` when nothing is left.
fn join_path(parts: &[&str]) -> String {
    let filled: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    let joined = filled.join("/");
    let absolute = joined.starts_with('/');
    let mut kept: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => {
                kept.pop();
            }
            ".." if absolute => {}
            other => kept.push(other),
        }
    }
    let folded = kept.join("/");
    let trailing = if joined.ends_with('/') { "/" } else { "" };
    match (absolute, folded.is_empty()) {
        (true, true) => "/".to_string(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Node's answers for `join` of one to three parts (lanes/t23/path_join_probe.out).
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut wrong) = (0, Vec::new());
        for line in include_str!("../../../../../lanes/t23/path_join_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row");
            let args = row["args"].as_array().expect("args");
            if row["fn"] != "join" || args.is_empty() {
                continue;
            }
            rows += 1;
            let parts: Vec<&str> = args
                .iter()
                .map(|arg| arg.as_str().expect("a text"))
                .collect();
            let answer = join_path(&parts);
            if row["out"] != answer.as_str() {
                wrong.push(format!("{line} port {answer}"));
            }
        }
        assert_eq!(rows, 1772);
        assert!(wrong.is_empty(), "{} wrong: {}", wrong.len(), wrong[0]);
    }

    /// Paths and the reference text the original printed (lanes/t3/block_a_probe.ts,
    /// `plan file` lines).
    /// A row of the original with its project directory name mapped to this program's (ruling
    /// R-ROOT-1: the plan is written under `.polybius/plans/`).
    fn ported(row: &str) -> String {
        zc_shared::project_names::port_path(std::path::Path::new(row))
            .display()
            .to_string()
    }

    #[test]
    fn plan_file_paths_and_reference_are_the_originals() {
        assert_eq!(
            resolve_approved_plan_file_path("sess_ab-1", "/w").unwrap(),
            ported("/w/.zcode/plans/plan-sess_ab-1.md")
        );
        assert_eq!(
            resolve_approved_plan_file_path(" a/b c!! ", "/w/").unwrap(),
            ported("/w/.zcode/plans/plan-a-b-c.md")
        );
        assert_eq!(
            resolve_approved_plan_file_path(" !! ", "/w")
                .unwrap_err()
                .message,
            "Session id cannot produce a plan file name"
        );
        assert_eq!(
            format_plan_file_reference("P", "/w/.zcode/plans/plan-s.md"),
            "A plan file exists from plan mode at: /w/.zcode/plans/plan-s.md\n\nPlan contents:\n\nP\n\nIf this plan is relevant to the current work and not already complete, continue working on it."
        );
    }
}
