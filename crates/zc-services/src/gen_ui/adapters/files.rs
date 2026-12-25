//! Port of `packages/services/src/gen-ui/adapters/files.ts` (70 lines): reads a generated page for
//! the host that runs the session.
//!
//! What may be read is decided by the host's fixed output directory alone. A forked session keeps
//! the page paths of its parent, so the directory of a session is no limit for a read; the state
//! of a page still belongs to the session at hand (line 27). Below that directory no symbolic link
//! is followed: every step of the path is looked at, and the file that was opened must be the one
//! that was looked at (line 31).
//!
//! Differences: the target is typed, so the original's refusal of an unknown member is the refusal
//! of [`GenUiStateTarget`] to be read from such a value.
//!
//! Read, not probed: a file that is replaced between the look and the opening (lines 54 and 55), a
//! file that grows while it is read (line 63), a path that is a pipe or a device.
//!
//! No type of its own, and no error text holds anything of a page.
//!
//! Proven by the 28 `fragment` and 37 `document` rows of lanes/t26/group_i_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::LazyLock;

use zc_libs::fsx::FsxError;
use zc_libs::posix_path::{is_absolute, join, normalize, relative, resolve};
use zc_regex::JsRegex;
use zc_shared::errors::SharedError;
use zc_shared::gen_ui::contract::{
    GEN_UI_HTML_MAX_BYTES, GenUiDocument, GenUiStateTarget, gen_ui_state_target_schema,
};

/// The original's pattern with its `\b` written out: under the flags `iu` JavaScript counts U+017F
/// and U+212A as word characters (row `fragment`, unit 21), which `\b` of zc-regex does not.
static DOCUMENT_TAG: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(
        r"<(?:!doctype(?![a-z0-9_\u017f\u212a])|\/?(?:html|head|body)(?:\s|>))",
        "iu",
    )
    .expect("the document tag pattern is valid")
});

/// Every path here is absolute, so no working directory enters an answer.
const NO_CWD: &str = "/";

/// Refuses a page that is larger than 5 MB or a whole HTML document instead of a fragment.
pub fn assert_gen_ui_fragment(html: &str) -> Result<(), SharedError> {
    if html.len() > GEN_UI_HTML_MAX_BYTES {
        return Err(SharedError::message("Gen UI file exceeds 5 MB"));
    }
    if DOCUMENT_TAG.is_match(html) {
        return Err(SharedError::message("Gen UI requires an HTML fragment"));
    }
    Ok(())
}

/// The error of a system call, worded as node words it.
fn system_error(error: io::Error, syscall: &'static str, path: &str) -> SharedError {
    let error = FsxError::System {
        error,
        syscall,
        path: PathBuf::from(path),
    };
    SharedError::message(error.to_string())
}

fn lstat(path: &str) -> Result<Metadata, SharedError> {
    fs::symlink_metadata(path).map_err(|error| system_error(error, "lstat", path))
}

fn realpath(path: &str) -> Result<String, SharedError> {
    fs::canonicalize(path)
        .map(|real| real.to_string_lossy().into_owned())
        .map_err(|error| system_error(error, "realpath", path))
}

/// Whether a relative path leaves the directory it starts from, or is that directory itself.
fn is_outside(child: &str) -> bool {
    child.is_empty() || child == ".." || child.starts_with("../") || is_absolute(child)
}

/// Reads the page `raw` names, if it lies below `output_root`.
pub fn read_gen_ui_document(
    raw: &GenUiStateTarget,
    output_root: &str,
) -> Result<GenUiDocument, SharedError> {
    let target = serde_json::to_value(raw)
        .map_err(|error| SharedError::message(format!("a page target: {error}")))?;
    gen_ui_state_target_schema().parse(&target)?;
    if !is_absolute(output_root) || !is_absolute(&raw.path) || !is_absolute(&raw.workspace_path) {
        return Err(SharedError::message("Invalid executor path"));
    }
    let root = resolve(NO_CWD, &[output_root]);
    let file = normalize(&raw.path);
    let child = relative(NO_CWD, &root, &file);
    if is_outside(&child) {
        return Err(SharedError::message(
            "Gen UI file is outside the host output directory",
        ));
    }

    // A prefix check after realpath alone could let a link through that is being replaced: every
    // step is refused when it is a link, and the opened file is compared with the one looked at.
    let canonical_root = realpath(&root)?;
    let mut current = canonical_root.clone();
    for segment in child.split('/') {
        current = join(&[&current, segment]);
        if lstat(&current)?.is_symlink() {
            return Err(SharedError::message("Gen UI does not read symbolic links"));
        }
    }
    let before = lstat(&current)?;
    let canonical_file = realpath(&current)?;
    if is_outside(&relative(NO_CWD, &canonical_root, &canonical_file)) {
        return Err(SharedError::message(
            "Gen UI file escaped the output directory",
        ));
    }
    let limit = GEN_UI_HTML_MAX_BYTES as u64;
    if !before.is_file() || before.len() > limit {
        return Err(SharedError::message(
            "Gen UI requires a regular file under 5 MB",
        ));
    }

    let handle = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&current)
        .map_err(|error| system_error(error, "open", &current))?;
    let opened = handle
        .metadata()
        .map_err(|error| SharedError::message(FsxError::Io(error).to_string()))?;
    if !opened.is_file() || opened.dev() != before.dev() || opened.ino() != before.ino() {
        return Err(SharedError::message("Gen UI file changed while opening"));
    }
    let mut bytes = Vec::new();
    handle
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| SharedError::message(FsxError::Io(error).to_string()))?;
    if bytes.len() > GEN_UI_HTML_MAX_BYTES {
        return Err(SharedError::message("Gen UI file exceeds 5 MB"));
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Err(SharedError::Error {
            name: "TypeError".to_owned(),
            message: "The encoded data was not valid for encoding utf-8".to_owned(),
        });
    };
    // The original's decoder takes one byte order mark away.
    let html = match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    };
    assert_gen_ui_fragment(&html)?;
    Ok(GenUiDocument { path: file, html })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use serde_json::{Value, json};
    use zc_json::utf16;

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_i_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn failure(error: &SharedError) -> Value {
        let name = match error {
            SharedError::Error { name, .. } => name.as_str(),
            SharedError::Schema(_) => "ZodError",
            _ => "another",
        };
        json!({ "name": name, "message": error.to_string() })
    }

    #[test]
    fn a_fragment_is_told_from_a_document() {
        let rows = rows("fragment");
        assert_eq!(rows.len(), 28);
        for row in rows {
            let count = usize::try_from(row["count"].as_u64().expect("a count")).expect("small");
            let html = row["unit"].as_str().expect("a text").repeat(count);
            let error =
                assert_gen_ui_fragment(&html).map_or_else(|it| failure(&it), |()| Value::Null);
            assert_eq!(error, row["error"], "{} times {count}", row["unit"]);
        }
    }

    /// Builds the tree of a row below `root`.
    fn build(tree: &Value, root: &str) {
        fs::create_dir_all(root).expect("a root");
        for entry in tree.as_array().expect("a tree") {
            let path = format!("{root}/{}", entry[1].as_str().expect("a name"));
            let text = entry[2].as_str().unwrap_or_default();
            match entry[0].as_str().expect("a kind") {
                "dir" => fs::create_dir_all(&path).expect("a directory"),
                "file" => fs::write(&path, text).expect("a file"),
                "bytes" => {
                    let byte = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("hex");
                    let bytes: Vec<u8> = (0..text.len()).step_by(2).map(byte).collect();
                    fs::write(&path, bytes).expect("a file");
                }
                "big" => {
                    let size = usize::try_from(entry[2].as_u64().expect("a size")).expect("small");
                    fs::write(&path, "a".repeat(size)).expect("a file");
                }
                "link" => symlink(text.replace('@', root), &path).expect("a link"),
                _ => {
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("a mode");
                }
            }
        }
    }

    #[test]
    fn a_page_is_read_as_in_the_original() {
        let scratch = std::env::current_exe()
            .expect("the test executable")
            .parent()
            .expect("its directory")
            .join(format!("t26-gen-ui-files-{}", std::process::id()));
        let rows = rows("document");
        assert_eq!(rows.len(), 37);
        for (index, row) in rows.iter().enumerate() {
            let root = scratch.join(index.to_string());
            let root = root.to_str().expect("a path of text");
            build(&row["tree"], root);
            let mut target = row["target"].clone();
            for (_, value) in target.as_object_mut().expect("a target") {
                if let Some(text) = value.as_str() {
                    *value = json!(text.replace('@', root));
                }
            }
            let Ok(target) = serde_json::from_value::<GenUiStateTarget>(target) else {
                assert_eq!(row["target"]["other"], 1, "row {index} has no target");
                assert_eq!(row["error"]["name"], "ZodError", "row {index}");
                continue;
            };
            let output_root = row["outputRoot"]
                .as_str()
                .expect("a root")
                .replace('@', root);
            let (member, answer) = match read_gen_ui_document(&target, &output_root) {
                Ok(GenUiDocument { path, html }) => {
                    let start: String = html.chars().take(40).collect();
                    let length = utf16::len(&html);
                    (
                        "answer",
                        json!({ "path": path, "length": length, "start": start }),
                    )
                }
                Err(error) => ("error", failure(&error)),
            };
            let answer = answer.to_string().replace(root, "SCRATCH");
            assert_eq!(answer, row[member].to_string(), "row {index}, {member}");
        }
        fs::remove_dir_all(&scratch).expect("the scratch directory goes");
    }
}
