//! Port of `packages/shared/src/skill-scan-policy.ts`: the skill scan policy (pure, no I/O).
//!
//! The shared policy of scanning skill directories, consumed by `@zcode/services` (the
//! desktop's recursive scan) and the `@zcode/adapters` of apps/zcode-cli (the agent's one-level
//! scan), so the two ends never disagree about which directories to enter.

/// The skill definition file name.
pub const SKILL_FILE_NAME: &str = "SKILL.md";

/// Sub-directory names a recursive skill scan skips.
///
/// Skipping directories that start with `.` is not enough: content directories such as
/// `node_modules` would be walked whole, which on Windows stretched one `skills.list` to
/// 69 to 256 s. They never hold user skills, so they are all excluded.
pub const SKILL_SCAN_EXCLUDED_DIRECTORY_NAMES: [&str; 12] = [
    "node_modules",
    "dist",
    "build",
    "out",
    "target",
    "vendor",
    "coverage",
    ".cache",
    ".next",
    ".turbo",
    ".venv",
    "__pycache__",
];

/// The deepest level of a recursive scan (relative to the scan root, the root itself is 0).
///
/// Real skill layouts are shallow: `root/<name>/SKILL.md`, grouped at most
/// `root/<group>/<name>/SKILL.md`. Eight levels leave ample room and also brake on very deep
/// directory chains formed by symlinks / junctions.
pub const MAX_SKILL_SCAN_DEPTH: usize = 8;

/// Under skill directories (including `~/.polybius/skills`), sub-directories starting with `.`
/// are not entered by default, so vendored copies and symlink mirrors such as `.agents` /
/// `.cursor` are not listed twice; content directories such as `node_modules` are skipped too.
const SKILL_DISCOVERY_DOT_DIR_ALLOWLIST: [&str; 1] = [".system"];

/// Whether a recursive scan should enter a sub-directory entry.
pub fn should_walk_skill_directory_entry(entry_name: &str) -> bool {
    if SKILL_SCAN_EXCLUDED_DIRECTORY_NAMES.contains(&entry_name) {
        return false;
    }
    if !entry_name.starts_with('.') {
        return true;
    }
    SKILL_DISCOVERY_DOT_DIR_ALLOWLIST.contains(&entry_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_content_and_dot_directories_except_system() {
        let cases = [
            ("my-skill", true),
            ("node_modules", false),
            ("__pycache__", false),
            (".cursor", false),
            (".system", true),
            (".cache", false),
        ];
        for (name, expected) in cases {
            assert_eq!(should_walk_skill_directory_entry(name), expected, "{name}");
        }
    }
}
