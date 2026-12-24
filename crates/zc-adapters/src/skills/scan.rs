//! Port of `apps/zcode-cli/packages/adapters/src/skills/scan.ts`: the `SKILL.md` files of a skill
//! root: the root's own, then one level of sub-directories (dot directories other than `.system`
//! and content directories such as `node_modules` are not entered).
//!
//! Error contract: a missing root (or one that is not a directory) is no skill; any other error
//! (permissions, too many open files) is returned to the caller. Trust boundary: plugin roots do
//! not follow symbolic links at any level (root, sub-directory, `SKILL.md`); user roots do (an
//! imported skill may be a link).
//!
//! The TypeScript has an async and a sync variant of the same rule; here both are blocking, and
//! [`scan_skill_files_under_root_sync`] is the same function. The entries come sorted by
//! the bytes of their names, as node's `readdir` gives them under every locale
//! (lanes/t23/readdir_order_probe.out).

use std::fs;
use std::io;

use zc_shared::skill_scan_policy::{SKILL_FILE_NAME, should_walk_skill_directory_entry};

use crate::skills::roots::join;

/// How a root is scanned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanSkillFilesOptions {
    /// Follow symbolic links (default true; plugin roots pass false).
    pub follow_symbolic_links: bool,
}

impl Default for ScanSkillFilesOptions {
    fn default() -> Self {
        ScanSkillFilesOptions {
            follow_symbolic_links: true,
        }
    }
}

/// The absolute paths of every real `SKILL.md` under `root_path` (the root's own included).
pub fn scan_skill_files_under_root(
    root_path: &str,
    options: ScanSkillFilesOptions,
) -> io::Result<Vec<String>> {
    let follow = options.follow_symbolic_links;
    if !follow && is_symbolic_link(root_path) {
        return Ok(Vec::new());
    }
    let Some(root_info) = stat_or_none(root_path)? else {
        return Ok(Vec::new());
    };
    if !root_info.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    let own = join(root_path, SKILL_FILE_NAME);
    if is_loadable_skill_file(&own, follow)? {
        files.push(own);
    }
    let mut entries = fs::read_dir(root_path)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let file_type = entry.file_type()?;
        let walkable = file_type.is_dir() || (follow && file_type.is_symlink());
        if !walkable {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !should_walk_skill_directory_entry(&name) {
            continue;
        }
        let candidate = join(&join(root_path, &name), SKILL_FILE_NAME);
        if is_loadable_skill_file(&candidate, follow)? {
            files.push(candidate);
        }
    }
    Ok(files)
}

/// `scanSkillFilesUnderRootSync`: the same rule and error contract.
pub fn scan_skill_files_under_root_sync(
    root_path: &str,
    options: ScanSkillFilesOptions,
) -> io::Result<Vec<String>> {
    scan_skill_files_under_root(root_path, options)
}

/// A candidate counts when it is a real file; without following links a linked file is refused
/// (the file-level escape).
fn is_loadable_skill_file(path: &str, follow: bool) -> io::Result<bool> {
    if !follow && is_symbolic_link(path) {
        return Ok(false);
    }
    Ok(stat_or_none(path)?.is_some_and(|info| info.is_file()))
}

fn is_symbolic_link(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| info.file_type().is_symlink())
}

/// `stat`, `None` for a missing path (the normal case); other errors are returned.
fn stat_or_none(path: &str) -> io::Result<Option<fs::Metadata>> {
    match fs::metadata(path) {
        Ok(info) => Ok(Some(info)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
