//! Port of `apps/zcode-cli/packages/core/src/permission/workflow-draft-path.ts`: a Write or Edit
//! of a file under the workspace's workflow drafts directory (`.zcode/workflow-drafts/`) needs
//! no approval (drafts are the model's scratch space for workflow scripts; running a script still
//! asks).
//!
//! Difference: the TypeScript takes an optional `path` module (tests pass a Windows one); the
//! port resolves with POSIX paths only, as the rest of its path handling does.

use serde_json::Value;
use zc_contracts::tools::saved_workflow::{ORIGINAL_WORKFLOW_DRAFTS_DIR, WORKFLOW_DRAFTS_DIR};

use crate::tool::path_normalization::{posix_is_absolute, posix_relative, posix_resolve};

const WORKFLOW_DRAFT_PREAPPROVED_TOOL_NAMES: [&str; 2] = ["Edit", "Write"];

/// True for a Write or Edit whose `file_path` is inside the drafts directory of
/// `working_directory`.
pub fn is_preapproved_workflow_draft_write(
    tool_name: &str,
    input: &Value,
    working_directory: Option<&str>,
) -> bool {
    if !WORKFLOW_DRAFT_PREAPPROVED_TOOL_NAMES.contains(&tool_name) {
        return false;
    }
    let Some(working_directory) = working_directory else {
        return false;
    };
    let Some(file_path) = input
        .as_object()
        .and_then(|record| record.get("file_path"))
        .and_then(Value::as_str)
    else {
        return false;
    };
    is_workflow_draft_path(file_path, working_directory)
}

/// True when `file_path`, resolved against `working_directory`, lies strictly inside its drafts
/// directory.
pub fn is_workflow_draft_path(file_path: &str, working_directory: &str) -> bool {
    if working_directory.is_empty() || file_path.is_empty() {
        return false;
    }
    let resolved = posix_resolve(working_directory, file_path);
    // Ruling R-ROOT-1: drafts are written under `.polybius/workflow-drafts`; a draft under the
    // original's `.zcode/workflow-drafts` is still a draft.
    [WORKFLOW_DRAFTS_DIR, ORIGINAL_WORKFLOW_DRAFTS_DIR]
        .iter()
        .any(|drafts| {
            let drafts_dir = posix_resolve(working_directory, drafts);
            let relative_path = posix_relative(&drafts_dir, &resolved);
            !relative_path.is_empty()
                && !posix_is_absolute(&relative_path)
                && !relative_path.starts_with("..")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// lanes/t3/permission_probe.ts, `draft-path` and `draft-write` lines.
    #[test]
    fn drafts_are_recognised_as_the_original_does() {
        let cases = [
            (".zcode/workflow-drafts/a.js", "/w", true),
            ("/w/.zcode/workflow-drafts/sub/b.js", "/w", true),
            ("/w/.zcode/workflow-drafts", "/w", false),
            ("/w/.zcode/workflow-drafts/../x.js", "/w", false),
            ("/other/.zcode/workflow-drafts/a.js", "/w", false),
            ("", "/w", false),
            ("a.js", "", false),
        ];
        for (file_path, working_directory, expected) in cases {
            assert_eq!(
                is_workflow_draft_path(file_path, working_directory),
                expected,
                "{file_path} in {working_directory}"
            );
        }
        let writes = [
            (
                "Write",
                json!({"file_path": ".zcode/workflow-drafts/a.js"}),
                true,
            ),
            (
                "Edit",
                json!({"file_path": "/w/.zcode/workflow-drafts/a.js"}),
                true,
            ),
            (
                "Bash",
                json!({"file_path": ".zcode/workflow-drafts/a.js"}),
                false,
            ),
            ("Write", json!({"file_path": 5}), false),
            ("Write", json!("x"), false),
        ];
        for (tool, input, expected) in writes {
            assert_eq!(
                is_preapproved_workflow_draft_write(tool, &input, Some("/w")),
                expected,
                "{tool} {input}"
            );
        }
        assert!(!is_preapproved_workflow_draft_write(
            "Write",
            &json!({"file_path": ".zcode/workflow-drafts/a.js"}),
            None
        ));
    }
}
