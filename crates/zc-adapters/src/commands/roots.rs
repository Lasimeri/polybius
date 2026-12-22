//! Port of `apps/zcode-cli/packages/adapters/src/commands/roots.ts` (138 lines): the default
//! directories custom commands are discovered in, in priority order.
//!
//! Order: the configured extra roots; `<home>/.polybius/commands` and `<home>/.agents/commands`
//! (scope user); for each directory from the working directory up to the git worktree root
//! (only the working directory outside a worktree), `.zcode/commands` and `.agents/commands`
//! (scope project); each additional directory with its base name as the namespace; then the
//! already resolved extra roots. Priorities count up in steps of 10.
//!
//! Differences: blocking (`std::fs`); `resolve` is the lexical one of `context::index` (node's
//! `path.resolve`); `homedir()` is `zc_libs::fsx::home_dir` (`HOME`, else the account's).

use std::path::{Path, PathBuf};

use zc_contracts::commands::index::{CustomCommandRoot, CustomCommandScope, CustomCommandSource};

use crate::context::index::resolve;

const COMMANDS_DIR: &str = "commands";
const GIT_MARKER: &str = ".git";
const HOME_PREFIX: &str = "~/";
const PRIORITY_STEP: i64 = 10;
/// The original's `".zcodium"`: the port's home data root name (ruling R-ROOT-1).
const USER_ZCODE_DIR: &str = zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
const AGENTS_DIR: &str = ".agents";

/// `CustomCommandRootResolutionOptions`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomCommandRootResolutionOptions {
    pub additional_directories: Option<Vec<String>>,
    pub extra_roots: Option<Vec<String>>,
    pub extra_resolved_roots: Option<Vec<CustomCommandRoot>>,
    pub home_directory: Option<String>,
    pub include_zcode_commands: Option<bool>,
}

/// `resolveDefaultCustomCommandRoots`.
pub fn resolve_default_custom_command_roots(
    working_directory: &str,
    options: &CustomCommandRootResolutionOptions,
) -> Vec<CustomCommandRoot> {
    let resolved_working_directory = resolve(working_directory);
    let mut roots = Vec::new();
    let include_zcode = options.include_zcode_commands.unwrap_or(true);
    let home = options.home_directory.clone().unwrap_or_else(|| {
        zc_libs::fsx::home_dir()
            .unwrap_or_default()
            .display()
            .to_string()
    });
    let mut priority = 0;
    let mut next_priority = || {
        priority += PRIORITY_STEP;
        priority
    };

    for extra_root in options.extra_roots.iter().flatten() {
        roots.push(root(
            &resolve_configured_root(extra_root, &resolved_working_directory, &home),
            CustomCommandScope::Project,
            CustomCommandSource::Zcode,
            next_priority(),
        ));
    }

    if include_zcode {
        roots.extend(command_roots_for_base(
            Path::new(&home),
            CustomCommandScope::User,
            &mut next_priority,
        ));
    }

    for directory in resolve_project_directories(&resolved_working_directory) {
        if include_zcode {
            roots.extend(command_roots_for_base(
                &directory,
                CustomCommandScope::Project,
                &mut next_priority,
            ));
        }
    }

    let mut seen: Vec<PathBuf> = Vec::new();
    for directory in options.additional_directories.iter().flatten() {
        let directory = resolve(directory);
        if seen.contains(&directory) {
            continue;
        }
        seen.push(directory.clone());
        if directory == resolved_working_directory {
            continue;
        }
        let namespace = directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        roots.extend(
            command_roots_for_base(&directory, CustomCommandScope::Project, &mut next_priority)
                .into_iter()
                .map(|item| CustomCommandRoot {
                    namespace: Some(namespace.clone()),
                    ..item
                }),
        );
    }

    roots.extend(options.extra_resolved_roots.iter().flatten().cloned());
    roots
}

/// `resolveProjectDirectories`: the working directory and its parents up to the worktree root.
fn resolve_project_directories(working_directory: &Path) -> Vec<PathBuf> {
    let Some(worktree_root) = find_worktree_root(working_directory) else {
        return vec![working_directory.to_path_buf()];
    };
    let mut directories = Vec::new();
    let mut current = working_directory.to_path_buf();
    loop {
        directories.push(current.clone());
        let parent = dirname(&current);
        if current == worktree_root || current == parent {
            break;
        }
        current = parent;
    }
    directories
}

/// `findWorktreeRoot`: the nearest directory with a `.git` entry.
fn find_worktree_root(working_directory: &Path) -> Option<PathBuf> {
    let mut current = working_directory.to_path_buf();
    loop {
        if std::fs::metadata(current.join(GIT_MARKER)).is_ok() {
            return Some(current);
        }
        let parent = dirname(&current);
        if parent == current {
            return None;
        }
        current = parent;
    }
}

/// `commandRootsForBase`: the `.zcode` (`.polybius` for the user) root first, then `.agents`;
/// both are kept (merged, not a fallback), and a duplicate name keeps the first one found.
fn command_roots_for_base(
    base_directory: &Path,
    scope: CustomCommandScope,
    next_priority: &mut dyn FnMut() -> i64,
) -> Vec<CustomCommandRoot> {
    // Ruling R-ROOT-1 (project level): a project's `.polybius/commands` comes before its
    // `.zcode/commands`, so a command of the same name under the polybius name is the one kept;
    // not the original's name in the home directory (ruling R-ROOT-2).
    // The polybius root shares the priority of the original's root and stands before it (the
    // sort is stable), and is listed only when it exists: a project with only the original's
    // names gets the original's roots and priorities.
    let priority = next_priority();
    let directories: Vec<PathBuf> = if scope == CustomCommandScope::User {
        vec![base_directory.join(USER_ZCODE_DIR).join(COMMANDS_DIR)]
    } else {
        zc_shared::project_names::listed_directories(base_directory, &[COMMANDS_DIR])
    };
    let last = directories.len().saturating_sub(1);
    let mut roots: Vec<CustomCommandRoot> = directories
        .iter()
        .enumerate()
        .filter(|(index, directory)| *index == last || directory.is_dir())
        .map(|(_, directory)| root(directory, scope, CustomCommandSource::Zcode, priority))
        .collect();
    roots.push(root(
        &base_directory.join(AGENTS_DIR).join(COMMANDS_DIR),
        scope,
        CustomCommandSource::Agents,
        next_priority(),
    ));
    roots
}

/// `root`.
fn root(
    path: &Path,
    scope: CustomCommandScope,
    source: CustomCommandSource,
    priority: i64,
) -> CustomCommandRoot {
    CustomCommandRoot {
        namespace: None,
        path: resolve(path).display().to_string(),
        plugin: None,
        scope,
        source,
        priority,
    }
}

/// `resolveConfiguredRoot`: `~/` is the home directory; a relative path is against the working
/// directory.
fn resolve_configured_root(path: &str, working_directory: &Path, home: &str) -> PathBuf {
    let expanded = match path.strip_prefix(HOME_PREFIX) {
        Some(rest) => resolve(Path::new(home).join(rest)),
        None => PathBuf::from(path),
    };
    if expanded.is_absolute() {
        expanded
    } else {
        resolve(working_directory.join(expanded))
    }
}

/// node's `path.dirname` of a resolved path.
fn dirname(path: &Path) -> PathBuf {
    path.parent()
        .map_or_else(|| path.to_path_buf(), Path::to_path_buf)
}
