//! The names of a PROJECT's own data (ruling R-ROOT-1, project level), written once.
//!
//! The original keeps a project's data in the project's `.zcode/` directory (configuration,
//! skills, commands, agents, saved workflows, workflow drafts, plans, memory, agent memory) and
//! in its `zcode.json`. This program's names are `.polybius/` and `polybius.json`. The rules:
//!
//! - **Reads take both names, this program's first.** A single file (a configuration file, one
//!   plan, one memory file) is the first that exists of the polybius name and the original's
//!   name ([`first_existing`]). A directory whose entries are listed (skills, commands, agent
//!   profiles, saved workflows) is the union of both directories, and an entry under the
//!   polybius name replaces one of the same name under the original's
//!   ([`listed_directories`]).
//! - **Writes go only to the polybius names** ([`write_path`]). Nothing is created or changed
//!   under `.zcode/` or in `zcode.json`.
//! - **Ruling R-ROOT-3.** A write that changes a file that exists only under the original's name
//!   creates the polybius-named file from that file's content plus the change
//!   ([`seed_from_original`]); the original's file stays as it is.
//! - **Ruling R-ROOT-2.** When the project directory is the user's home directory the fallback
//!   to the original's names is not applied: there `.zcode` is another program's data root.
//!
//! Every name is spelled in one macro below; a constant string that contains a name is built
//! with `concat!` from the macro. The rule test `crates/zc-shared/tests/data_root_names.rs`
//! holds that no other production line spells one of these names.

use std::io;
use std::path::{Component, Path, PathBuf};

/// This program's project directory name as a string literal, for `concat!`.
#[macro_export]
macro_rules! project_dir_name {
    () => {
        ".polybius"
    };
}

/// The original's project directory name as a string literal, for `concat!`.
#[macro_export]
macro_rules! original_project_dir_name {
    () => {
        ".zcode"
    };
}

/// This program's project configuration file name as a string literal, for `concat!`.
#[macro_export]
macro_rules! project_config_file_name {
    () => {
        "polybius.json"
    };
}

/// The original's project configuration file name as a string literal, for `concat!`.
#[macro_export]
macro_rules! original_project_config_file_name {
    () => {
        "zcode.json"
    };
}

/// This program's project directory name (`.polybius`).
pub const PROJECT_DIR_NAME: &str = project_dir_name!();
/// The original's project directory name (`.zcode`), read as a fallback only.
pub const ORIGINAL_PROJECT_DIR_NAME: &str = original_project_dir_name!();
/// This program's project configuration file name (`polybius.json`).
pub const PROJECT_CONFIG_FILE_NAME: &str = project_config_file_name!();
/// The original's project configuration file name (`zcode.json`), read as a fallback only.
pub const ORIGINAL_PROJECT_CONFIG_FILE_NAME: &str = original_project_config_file_name!();

/// The configuration file inside the project directory (`config.json`).
pub const PROJECT_DIR_CONFIG_FILE: &str = "config.json";

/// Whether `name` is one of the two project directory names.
pub fn is_project_dir_name(name: &str) -> bool {
    name == PROJECT_DIR_NAME || name == ORIGINAL_PROJECT_DIR_NAME
}

/// Whether `name` is one of the two project configuration file names.
pub fn is_project_config_file_name(name: &str) -> bool {
    name == PROJECT_CONFIG_FILE_NAME || name == ORIGINAL_PROJECT_CONFIG_FILE_NAME
}

fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether `directory` is the user's home directory (`HOME`), compared lexically and, when both
/// exist, by their canonical paths.
pub fn is_home_directory(directory: &Path) -> bool {
    let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) else {
        return false;
    };
    let home = PathBuf::from(home);
    if lexical(&home) == lexical(directory) {
        return true;
    }
    match (home.canonicalize(), directory.canonicalize()) {
        (Ok(home), Ok(directory)) => home == directory,
        _ => false,
    }
}

/// The project directory names that are read in `project`, in precedence order: this
/// program's, then the original's (not in the home directory, ruling R-ROOT-2).
pub fn read_dir_names(project: &Path) -> &'static [&'static str] {
    if is_home_directory(project) {
        &[PROJECT_DIR_NAME]
    } else {
        &[PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME]
    }
}

/// [`read_dir_names`] for a caller that knows the home directory (a resolved `home` option):
/// `project == home` (lexically or canonically) drops the original's name, and so does the
/// process home directory.
pub fn read_dir_names_with_home(project: &Path, home: &Path) -> &'static [&'static str] {
    let same = lexical(project) == lexical(home)
        || matches!(
            (project.canonicalize(), home.canonicalize()),
            (Ok(a), Ok(b)) if a == b
        );
    if same {
        &[PROJECT_DIR_NAME]
    } else {
        read_dir_names(project)
    }
}

/// The project configuration file names that are read in `project`, in precedence order.
pub fn read_config_file_names(project: &Path) -> &'static [&'static str] {
    if is_home_directory(project) {
        &[PROJECT_CONFIG_FILE_NAME]
    } else {
        &[PROJECT_CONFIG_FILE_NAME, ORIGINAL_PROJECT_CONFIG_FILE_NAME]
    }
}

fn under(project: &Path, dir_name: &str, relative: &[&str]) -> PathBuf {
    let mut path = project.join(dir_name);
    for part in relative {
        path.push(part);
    }
    path
}

/// The candidates of one file or directory under the project directory, in precedence order:
/// `project/.polybius/<relative>`, then `project/.zcode/<relative>` (not in the home directory).
pub fn candidates(project: &Path, relative: &[&str]) -> Vec<PathBuf> {
    read_dir_names(project)
        .iter()
        .map(|name| under(project, name, relative))
        .collect()
}

/// The first existing of [`candidates`].
pub fn first_existing(project: &Path, relative: &[&str]) -> Option<PathBuf> {
    candidates(project, relative)
        .into_iter()
        .find(|path| path.exists())
}

/// The file to read of `relative`: the first existing candidate, else this program's path (so
/// a caller that reads it sees "not found" for the name it would write).
pub fn read_path(project: &Path, relative: &[&str]) -> PathBuf {
    first_existing(project, relative).unwrap_or_else(|| write_path(project, relative))
}

/// The project configuration file at the top of `project`: `polybius.json` if it exists, else
/// `zcode.json` if it exists (not in the home directory).
pub fn first_existing_config_file(project: &Path) -> Option<PathBuf> {
    read_config_file_names(project)
        .iter()
        .map(|name| project.join(name))
        .find(|path| path.exists())
}

/// The directories of a listed kind (skills, commands, agents, workflows) in precedence order:
/// this program's first. An entry found in an earlier directory replaces an entry of the same
/// name in a later one. Directories that do not exist are included; callers skip them as
/// before.
pub fn listed_directories(project: &Path, relative: &[&str]) -> Vec<PathBuf> {
    candidates(project, relative)
}

/// Where a write of `relative` goes: always under this program's name.
pub fn write_path(project: &Path, relative: &[&str]) -> PathBuf {
    under(project, PROJECT_DIR_NAME, relative)
}

/// Where a write of the top-level configuration file goes: `project/polybius.json`.
pub fn write_config_file(project: &Path) -> PathBuf {
    project.join(PROJECT_CONFIG_FILE_NAME)
}

/// This program's path for a path under one of the original's names: `.../.zcode/x` gives
/// `.../.polybius/x` and `.../zcode.json` gives `.../polybius.json`; any other path is returned
/// as it is.
pub fn port_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    let mut replaced = false;
    let count = path.components().count();
    for (index, component) in path.components().enumerate() {
        let part = component.as_os_str();
        if !replaced && part == ORIGINAL_PROJECT_DIR_NAME && index + 1 < count {
            out.push(PROJECT_DIR_NAME);
            replaced = true;
        } else if !replaced && index + 1 == count && part == ORIGINAL_PROJECT_CONFIG_FILE_NAME {
            out.push(PROJECT_CONFIG_FILE_NAME);
            replaced = true;
        } else {
            out.push(part);
        }
    }
    out
}

/// Ruling R-ROOT-3: before `target` (a polybius-named file) is changed, when it does not exist
/// and `original` does, `target` is created with the content of `original`, so nothing the user
/// configured disappears. The original's file is only read. Returns whether a copy was made.
pub fn seed_from_original(target: &Path, original: &Path) -> io::Result<bool> {
    if target.exists() || !original.is_file() {
        return Ok(false);
    }
    let bytes = std::fs::read(original)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(target, bytes)?;
    Ok(true)
}

/// Ruling R-ROOT-3 for a directory: when `target` (a polybius-named directory) does not exist
/// and `original` is a directory, `target` is created with a copy of `original`'s files and
/// subdirectories (symbolic links are not followed and not copied). The original is only read.
/// Returns whether a copy was made.
pub fn seed_dir_from_original(target: &Path, original: &Path) -> io::Result<bool> {
    if target.exists() || !original.is_dir() {
        return Ok(false);
    }
    copy_tree(original, target)?;
    Ok(true)
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    let mut entries: Vec<_> = std::fs::read_dir(from)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let kind = entry.file_type()?;
        let destination = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else if kind.is_file() {
            std::fs::write(&destination, std::fs::read(entry.path())?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("the test executable has a directory")
            .join(format!("project-names-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("the old scratch directory is removable");
        }
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    #[test]
    fn the_polybius_name_comes_first_and_the_original_is_a_fallback() {
        let project = scratch("first");
        assert_eq!(first_existing(&project, &["plans", "a.md"]), None);
        std::fs::create_dir_all(project.join(".zcode/plans")).expect("dir");
        std::fs::write(project.join(".zcode/plans/a.md"), "z").expect("write");
        assert_eq!(
            first_existing(&project, &["plans", "a.md"]),
            Some(project.join(".zcode/plans/a.md"))
        );
        std::fs::create_dir_all(project.join(".polybius/plans")).expect("dir");
        std::fs::write(project.join(".polybius/plans/a.md"), "p").expect("write");
        assert_eq!(
            first_existing(&project, &["plans", "a.md"]),
            Some(project.join(".polybius/plans/a.md"))
        );
        assert_eq!(
            write_path(&project, &["plans", "b.md"]),
            project.join(".polybius/plans/b.md")
        );
        assert_eq!(first_existing_config_file(&project), None);
        std::fs::write(project.join("zcode.json"), "{}").expect("write");
        assert_eq!(
            first_existing_config_file(&project),
            Some(project.join("zcode.json"))
        );
        std::fs::write(project.join("polybius.json"), "{}").expect("write");
        assert_eq!(
            first_existing_config_file(&project),
            Some(project.join("polybius.json"))
        );
        assert_eq!(
            listed_directories(&project, &["skills"]),
            [
                project.join(".polybius/skills"),
                project.join(".zcode/skills")
            ]
        );
    }

    /// Ruling R-ROOT-2: in the home directory only this program's names are read (the test
    /// wrapper gives every test run an empty scratch `HOME`).
    #[test]
    fn the_home_directory_has_no_fallback() {
        let home = PathBuf::from(std::env::var_os("HOME").expect("the wrapper sets HOME"));
        assert_eq!(read_dir_names(&home), [PROJECT_DIR_NAME]);
        assert_eq!(read_config_file_names(&home), [PROJECT_CONFIG_FILE_NAME]);
        assert_eq!(
            read_dir_names_with_home(Path::new("/w"), Path::new("/w/")),
            [PROJECT_DIR_NAME]
        );
        assert_eq!(
            read_dir_names_with_home(Path::new("/w"), Path::new("/h")),
            [PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME]
        );
        assert_eq!(
            candidates(&home, &["skills"]),
            [home.join(PROJECT_DIR_NAME).join("skills")]
        );
    }

    #[test]
    fn port_path_maps_only_the_project_names() {
        assert_eq!(
            port_path(Path::new("/w/.zcode/config.json")),
            Path::new("/w/.polybius/config.json")
        );
        assert_eq!(
            port_path(Path::new("/w/zcode.json")),
            Path::new("/w/polybius.json")
        );
        assert_eq!(
            port_path(Path::new("/w/other.json")),
            Path::new("/w/other.json")
        );
    }

    #[test]
    fn seeding_copies_the_original_once_and_leaves_it() {
        let project = scratch("seed");
        let original = project.join("zcode.json");
        let target = project.join("polybius.json");
        std::fs::write(&original, "{\"ui\":{}}").expect("write");
        assert!(seed_from_original(&target, &original).expect("seed"));
        assert_eq!(std::fs::read(&target).expect("read"), b"{\"ui\":{}}");
        std::fs::write(&target, "{}").expect("write");
        assert!(!seed_from_original(&target, &original).expect("seed"));
        assert_eq!(std::fs::read(&original).expect("read"), b"{\"ui\":{}}");
    }
}
