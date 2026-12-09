//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-drafts.ts` (147 lines): the
//! workflow drafts under `<cwd>/.zcode/workflow-drafts/`: every inline submission mints a new
//! draft file (never overwritten behind the model's back), named after the run.
//!
//! Differences: `writeWorkflowDraft` is synchronous (`std::fs`); `flag: "wx"` is
//! `OpenOptions::create_new`, and the `EEXIST` probe is `ErrorKind::AlreadyExists`. The graph
//! parameter (`Pick<CreateWorkflowCausalityGraph, "phases">`) is the graph's `phases`.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::OnceLock;

use zc_contracts::tools::create_workflow::{CreateWorkflowPhase, create_workflow_phase_names};
use zc_contracts::tools::saved_workflow::{SAVED_WORKFLOW_FILE_EXTENSION, WORKFLOW_DRAFTS_DIR};
use zc_regex::JsRegex;

/// `WORKFLOW_DRAFT_SLUG_DROP_PATTERN`: everything but Unicode letters, digits and `_ . -`.
const WORKFLOW_DRAFT_SLUG_DROP_PATTERN: &str = r"[^\p{L}\p{N}_.-]";

/// `WORKFLOW_DRAFT_WHITESPACE_PATTERN`.
const WORKFLOW_DRAFT_WHITESPACE_PATTERN: &str = r"\s+";

/// `WORKFLOW_DRAFT_MAX_SLUG_CHARS`.
const WORKFLOW_DRAFT_MAX_SLUG_CHARS: usize = 64;

/// `WORKFLOW_DRAFT_FALLBACK_SLUG`.
pub const WORKFLOW_DRAFT_FALLBACK_SLUG: &str = "workflow";

/// `WORKFLOW_DRAFT_MAX_ATTEMPTS`.
const WORKFLOW_DRAFT_MAX_ATTEMPTS: u32 = 1_000;

/// `WriteWorkflowDraftInput`.
pub struct WriteWorkflowDraftInput<'a> {
    /// The session working directory; absent means nowhere to write.
    pub cwd: Option<&'a str>,
    /// The run's display name, which mints the file name.
    pub name: &'a str,
    /// The bytes to write, verbatim.
    pub source: &'a str,
}

/// The result of a written draft (`{ path }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenWorkflowDraft {
    pub path: String,
}

fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str, flags: &str) -> &'static JsRegex {
    slot.get_or_init(|| JsRegex::new(pattern, flags).expect("the pattern is a valid expression"))
}

/// `writeWorkflowDraft(input)`: the absolute path of the draft, or `None` (never an error).
pub fn write_workflow_draft(input: &WriteWorkflowDraftInput<'_>) -> Option<WrittenWorkflowDraft> {
    let cwd = match input.cwd {
        None | Some("") => return None,
        Some(cwd) => cwd,
    };
    let attempt_all = || -> std::io::Result<Option<WrittenWorkflowDraft>> {
        let dir = Path::new(cwd).join(WORKFLOW_DRAFTS_DIR);
        fs::create_dir_all(&dir)?;
        write_draft_gitignore(&dir)?;
        let slug = workflow_draft_slug(input.name);
        for attempt in 1..=WORKFLOW_DRAFT_MAX_ATTEMPTS {
            let stem = if attempt == 1 {
                slug.clone()
            } else {
                format!("{slug}-{attempt}")
            };
            let file_name = format!("{stem}{SAVED_WORKFLOW_FILE_EXTENSION}");
            let file_path = dir.join(file_name);
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file_path)
            {
                Ok(mut file) => {
                    file.write_all(input.source.as_bytes())?;
                    return Ok(Some(WrittenWorkflowDraft {
                        path: file_path.to_string_lossy().into_owned(),
                    }));
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    };
    attempt_all().unwrap_or_default()
}

/// `resolveWorkflowDraftName(name, graph)`: the model's name, else the first phase, else the
/// fallback word.
pub fn resolve_workflow_draft_name(
    name: Option<&str>,
    phases: Option<&[CreateWorkflowPhase]>,
) -> String {
    if let Some(name) = name
        && !name
            .trim_matches(zc_json::number::is_js_whitespace)
            .is_empty()
    {
        return name.to_string();
    }
    create_workflow_phase_names(phases)
        .and_then(|names| names.into_iter().next())
        .unwrap_or_else(|| WORKFLOW_DRAFT_FALLBACK_SLUG.to_string())
}

/// `workflowDraftSlug(name)`.
pub fn workflow_draft_slug(name: &str) -> String {
    static WHITESPACE: OnceLock<JsRegex> = OnceLock::new();
    static DROP: OnceLock<JsRegex> = OnceLock::new();
    static EDGES: OnceLock<JsRegex> = OnceLock::new();
    static DOTS: OnceLock<JsRegex> = OnceLock::new();
    let replaced = regex(&WHITESPACE, WORKFLOW_DRAFT_WHITESPACE_PATTERN, "gu")
        .replace_all(name.trim_matches(zc_json::number::is_js_whitespace), "-");
    let dropped = regex(&DROP, WORKFLOW_DRAFT_SLUG_DROP_PATTERN, "gu").replace_all(&replaced, "");
    let sliced: String = dropped
        .chars()
        .take(WORKFLOW_DRAFT_MAX_SLUG_CHARS)
        .collect();
    let reduced = regex(&EDGES, r"^[.-]+|[.-]+$", "gu").replace_all(&sliced, "");
    if reduced.is_empty() || regex(&DOTS, r"^\.+$", "u").is_match(&reduced) {
        return WORKFLOW_DRAFT_FALLBACK_SLUG.to_string();
    }
    reduced
}

/// `writeDraftGitignore(dir)`: written once, only when absent.
fn write_draft_gitignore(dir: &Path) -> std::io::Result<()> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(".gitignore"))
    {
        Ok(mut file) => file.write_all(b"*\n"),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t14/shared_probe.ts (drafts block).
    #[test]
    fn slugs_names_and_drafts_as_the_original() {
        assert_eq!(workflow_draft_slug("PR review #12"), "PR-review-12");
        assert_eq!(
            workflow_draft_slug("\u{4ee3}\u{7801} \u{5ba1}\u{67e5}"),
            "\u{4ee3}\u{7801}-\u{5ba1}\u{67e5}"
        );
        assert_eq!(workflow_draft_slug(" ../.. "), "workflow");
        assert_eq!(workflow_draft_slug("a/b:c*d"), "abcd");
        assert_eq!(workflow_draft_slug(&"x".repeat(70)), "x".repeat(64));
        assert_eq!(resolve_workflow_draft_name(Some("  "), None), "workflow");
        assert_eq!(resolve_workflow_draft_name(Some("n"), None), "n");
        assert_eq!(
            write_workflow_draft(&WriteWorkflowDraftInput {
                cwd: None,
                name: "n",
                source: "s"
            }),
            None
        );

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default();
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the test executable has a directory")
            .join(format!(
                "t14-workflow-drafts-{}-{stamp}",
                std::process::id()
            ));
        let cwd = dir.to_string_lossy().into_owned();
        let draft = |source: &str| {
            write_workflow_draft(&WriteWorkflowDraftInput {
                cwd: Some(&cwd),
                name: "my run",
                source,
            })
            .unwrap()
            .path
        };
        let first = draft("one");
        let second = draft("two");
        let drafts = dir.join(WORKFLOW_DRAFTS_DIR);
        assert_eq!(first, drafts.join("my-run.dwf.ts").to_string_lossy());
        assert_eq!(second, drafts.join("my-run-2.dwf.ts").to_string_lossy());
        assert_eq!(fs::read_to_string(&second).unwrap(), "two");
        assert_eq!(
            fs::read_to_string(drafts.join(".gitignore")).unwrap(),
            "*\n"
        );
    }
}
