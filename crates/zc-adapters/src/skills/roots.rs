//! Port of `apps/zcode-cli/packages/adapters/src/skills/roots.ts`: where skills are looked for, in
//! priority order: configured extra roots, the user's `~/.polybius/skills` and `~/.agents/skills`,
//! then for the working directory and every directory up to its git worktree root (the working
//! directory alone outside a worktree) `.zcode/skills` and `.agents/skills`, then additional
//! directories (namespaced by their name), then roots resolved elsewhere.
//!
//! Paths are resolved as node's `path.resolve` does (absolute, `.` and `..` folded, no trailing
//! slash); the home directory is the option's or `HOME`.

use std::path::Path;

use zc_contracts::skills::index::{SkillRoot, SkillScope, SkillSource};

const GIT_MARKER: &str = ".git";
const HOME_PREFIX: &str = "~/";
const PRIORITY_STEP: i64 = 10;
const SKILLS_DIR: &str = "skills";
const USER_ZCODE_DIR: &str = zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
const AGENTS_DIR: &str = ".agents";

/// Where the roots come from besides the defaults.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillRootResolutionOptions {
    /// The home directory (default: `HOME`).
    pub home_directory: Option<String>,
    /// Further project directories (their skills get the directory's name as namespace).
    pub additional_directories: Option<Vec<String>>,
    /// Configured roots (first, as project roots of source `zcode`).
    pub extra_roots: Option<Vec<String>>,
    /// Roots resolved elsewhere (last).
    pub extra_resolved_roots: Option<Vec<SkillRoot>>,
    /// The `.polybius`, `.zcode` and `.agents` roots (default on).
    pub include_zcode_skills: Option<bool>,
}

/// The skill roots of `working_directory`.
pub fn resolve_default_skill_roots(
    working_directory: &str,
    options: &SkillRootResolutionOptions,
) -> Vec<SkillRoot> {
    let cwd = process_cwd();
    let resolved_working_directory = resolve_path(&cwd, working_directory);
    let mut roots = Vec::new();
    let include_zcode = options.include_zcode_skills.unwrap_or(true);
    let home = options.home_directory.clone().unwrap_or_else(home_dir);
    let mut priority = 0;
    let mut next_priority = || {
        priority += PRIORITY_STEP;
        priority
    };
    for extra_root in options.extra_roots.iter().flatten() {
        roots.push(root(
            &resolve_configured_root(extra_root, &resolved_working_directory),
            SkillScope::Project,
            SkillSource::Zcode,
            next_priority(),
        ));
    }
    if include_zcode {
        roots.extend(skill_roots_for_base(
            &home,
            SkillScope::User,
            &mut next_priority,
        ));
    }
    for directory in resolve_project_skill_directories(&resolved_working_directory) {
        if include_zcode {
            roots.extend(skill_roots_for_base(
                &directory,
                SkillScope::Project,
                &mut next_priority,
            ));
        }
    }
    let mut seen: Vec<String> = Vec::new();
    for directory in options.additional_directories.iter().flatten() {
        let directory = resolve_path(&cwd, directory);
        if seen.contains(&directory) {
            continue;
        }
        seen.push(directory.clone());
        if directory == resolved_working_directory {
            continue;
        }
        let namespace = basename(&directory);
        roots.extend(
            skill_roots_for_base(&directory, SkillScope::Project, &mut next_priority)
                .into_iter()
                .map(|item| SkillRoot {
                    namespace: Some(namespace.clone()),
                    ..item
                }),
        );
    }
    roots.extend(options.extra_resolved_roots.iter().flatten().cloned());
    roots
}

/// The working directory and every directory up to its worktree root.
fn resolve_project_skill_directories(working_directory: &str) -> Vec<String> {
    let Some(worktree_root) = find_worktree_root(working_directory) else {
        return vec![working_directory.to_string()];
    };
    let mut directories = Vec::new();
    let mut current = working_directory.to_string();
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

fn find_worktree_root(working_directory: &str) -> Option<String> {
    let mut current = working_directory.to_string();
    loop {
        if Path::new(&join(&current, GIT_MARKER)).exists() {
            return Some(current);
        }
        let parent = dirname(&current);
        if parent == current {
            return None;
        }
        current = parent;
    }
}

/// `.polybius/skills` (user) or `.zcode/skills` (project), then `.agents/skills`, merged.
fn skill_roots_for_base(
    base_directory: &str,
    scope: SkillScope,
    next_priority: &mut impl FnMut() -> i64,
) -> Vec<SkillRoot> {
    // Ruling R-ROOT-1 (project level): a project's `.polybius/skills` comes before its
    // `.zcode/skills`; a skill of the same name under the polybius name replaces the other (see
    // `discover_skills`). Not the original's name in the home directory (ruling R-ROOT-2).
    // The polybius root shares the priority of the original's root and stands before it (the
    // sort is stable), and is listed only when it exists: a project with only the original's
    // names gets the original's roots and priorities.
    let priority = next_priority();
    let dir_names: &[&str] = if scope == SkillScope::User {
        &[USER_ZCODE_DIR]
    } else {
        zc_shared::project_names::read_dir_names(Path::new(base_directory))
    };
    let last = dir_names.len().saturating_sub(1);
    let mut roots: Vec<SkillRoot> = dir_names
        .iter()
        .map(|dir_name| join(&join(base_directory, dir_name), SKILLS_DIR))
        .enumerate()
        .filter(|(index, directory)| *index == last || Path::new(directory).is_dir())
        .map(|(_, directory)| root(&directory, scope, SkillSource::Zcode, priority))
        .collect();
    roots.push(root(
        &join(&join(base_directory, AGENTS_DIR), SKILLS_DIR),
        scope,
        SkillSource::Agents,
        next_priority(),
    ));
    roots
}

fn root(path: &str, scope: SkillScope, source: SkillSource, priority: i64) -> SkillRoot {
    SkillRoot {
        namespace: None,
        path: resolve_path(&process_cwd(), path),
        scope,
        source,
        priority,
        plugin_id: None,
    }
}

fn resolve_configured_root(path: &str, working_directory: &str) -> String {
    let expanded = match path.strip_prefix(HOME_PREFIX) {
        Some(rest) => join(&home_dir(), rest),
        None => path.to_string(),
    };
    if expanded.starts_with('/') {
        expanded
    } else {
        resolve_path(working_directory, &expanded)
    }
}

/// `os.homedir()`: `HOME`, else `/`.
pub fn home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|home| !home.is_empty())
        .unwrap_or_else(|| "/".to_string())
}

fn process_cwd() -> String {
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|_| "/".to_string())
}

/// `path.resolve(base, path)` for POSIX paths.
pub fn resolve_path(base: &str, path: &str) -> String {
    let joined = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{base}/{path}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

/// `path.join(base, name)` for POSIX paths.
pub fn join(base: &str, name: &str) -> String {
    let joined = format!("{}/{name}", base.trim_end_matches('/'));
    let absolute = joined.starts_with('/');
    let normalized = resolve_path("/", &joined);
    if absolute {
        normalized
    } else {
        normalized.trim_start_matches('/').to_string()
    }
}

/// `path.dirname(path)` for absolute POSIX paths.
pub fn dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(index) => trimmed[..index].to_string(),
    }
}

/// `path.basename(path)`.
pub fn basename(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_resolve_as_node_resolves_them() {
        assert_eq!(resolve_path("/a/b", "../c/./d"), "/a/c/d");
        assert_eq!(resolve_path("/a", "/x/y/"), "/x/y");
        assert_eq!(join("/a/", "b"), "/a/b");
        assert_eq!(dirname("/a/b/c"), "/a/b");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(basename("/a/b/"), "b");
    }
}
