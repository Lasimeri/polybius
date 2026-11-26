//! Port of `packages/shared/src/node/genUiPaths.ts`: where generated UI pages are written.
//!
//! `path.resolve` of an absolute path is its lexical normalization (`.` and `..` removed,
//! repeated separators collapsed); `path.join` appends one segment.

use std::path::{Component, Path, PathBuf};

use crate::errors::SharedError;
use crate::gen_ui::contract::{GenUiScope, build_gen_ui_scope_key, gen_ui_scope_schema};

/// The execution host supplies this process-scoped root; models never choose it.
pub const GEN_UI_OUTPUT_ROOT_ENV: &str = "ZCODE_GEN_UI_OUTPUT_ROOT";
/// The directory name of generated pages.
pub const GEN_UI_OUTPUT_DIRECTORY: &str = "visualizations";

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// The output directory of a scope: `<root>/<sha256 of the scope key>`.
pub fn get_gen_ui_output_directory(
    output_root: &str,
    scope: &GenUiScope,
) -> Result<String, SharedError> {
    let value =
        serde_json::to_value(scope).map_err(|error| SharedError::message(error.to_string()))?;
    gen_ui_scope_schema().parse(&value)?;
    if !Path::new(output_root).is_absolute() || !Path::new(&scope.workspace_path).is_absolute() {
        return Err(SharedError::message(
            "Gen UI output root and workspace must be absolute",
        ));
    }
    let root = normalize(Path::new(output_root));
    // Root cause: the fixed output directory was mistaken for an outside-the-workspace limit and
    // blocked context initialization when Home was opened. The host decides the directory; a
    // workspace may contain it, and the workspace / session subdirectories only organize the
    // generated files.
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        build_gen_ui_scope_key(scope).as_bytes(),
    );
    Ok(root
        .join(zc_libs::codec::hex_encode(digest.as_ref()))
        .to_string_lossy()
        .into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(workspace: &str, identity: Option<&str>) -> GenUiScope {
        GenUiScope {
            workspace_path: workspace.to_owned(),
            workspace_identity: identity.map(str::to_owned),
            session_id: "session".to_owned(),
        }
    }

    #[test]
    fn output_directory_is_a_hash_below_the_normalized_root() {
        let directory = get_gen_ui_output_directory("/data/./gen/../out", &scope("/project", None))
            .expect("directory");
        assert!(directory.starts_with("/data/out/"));
        assert_eq!(directory.len(), "/data/out/".len() + 64);
        assert_ne!(
            directory,
            get_gen_ui_output_directory("/data/out", &scope("/project", Some("remote")))
                .expect("directory")
        );
        assert!(get_gen_ui_output_directory("relative", &scope("/project", None)).is_err());
        assert!(get_gen_ui_output_directory("/out", &scope("project", None)).is_err());
    }
}
