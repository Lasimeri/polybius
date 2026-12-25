//! Port of `apps/zcode-cli/packages/core/src/tool/path-normalization.ts`: tool paths in the form
//! used for comparison, plus the functions of Node's POSIX `path` module under the names that the
//! path helpers of the core call. Those are calls into `zc_libs::posix_path`, the one writing of
//! Node's path functions in the port.
//!
//! Differences: the port runs on POSIX systems, so the Windows branch of the TypeScript (drive
//! aliases, extended prefixes, `path.win32`) is not carried; `ToolPathPlatform` keeps only the
//! POSIX case. The final `normalize("NFC")` of the TypeScript is not applied (no Unicode
//! normalization crate is in the dependency set; paths are compared as the file system spells
//! them).
//!
//! THE WORKING DIRECTORY, which Node asks the process for, comes from the caller:
//! - [`posix_resolve`]: `base` is the working directory the caller gives, and it is absolute. A
//!   relative one is taken from the root: Node answers `/w/d/a/a` for (`a`, `a`) in `/w/d`, this
//!   file `/a/a`.
//! - [`posix_relative`]: both ends are absolute at every call of the port (lanes/t23/STATUS.md,
//!   run 38, lists the calls), and then the directory has no effect. For a relative `to` the answer
//!   is Node's with its working directory equal to `from`: from `/w` to `x` is `x`, where Node in
//!   `/w/d` answers `d/x`.

use zc_libs::posix_path;

/// The platform whose path rules apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ToolPathPlatform {
    /// POSIX paths.
    #[default]
    Posix,
}

/// A path normalized for comparison.
pub fn normalize_tool_path_for_comparison(file_path: &str, platform: ToolPathPlatform) -> String {
    match platform {
        ToolPathPlatform::Posix => posix_normalize(file_path),
    }
}

/// `path.posix.isAbsolute`.
pub fn posix_is_absolute(path: &str) -> bool {
    posix_path::is_absolute(path)
}

/// `path.posix.normalize`: `.` and `..` segments resolved, repeated separators collapsed, a
/// trailing separator kept, the empty path is `.`.
pub fn posix_normalize(path: &str) -> String {
    posix_path::normalize(path)
}

/// `path.posix.resolve(base, path)`: `path` itself when absolute, else joined onto `base`;
/// normalized, without a trailing separator (the root stays `/`). `base` must be absolute.
pub fn posix_resolve(base: &str, path: &str) -> String {
    posix_path::resolve(base, &[path])
}

/// `path.posix.dirname`.
pub fn posix_dirname(path: &str) -> String {
    posix_path::dirname(path)
}

/// `path.posix.basename(path, ext)`.
pub fn posix_basename(path: &str, ext: Option<&str>) -> String {
    posix_path::basename(path, ext)
}

/// `path.posix.extname`: from the last `.` of the base name, except a leading dot; none for `..`.
pub fn posix_extname(path: &str) -> String {
    posix_path::extname(path)
}

/// `path.posix.relative(from, to)` for absolute paths.
pub fn posix_relative(from: &str, to: &str) -> String {
    posix_path::relative(from, from, to)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::Value;

    use super::*;

    /// Node 26.15.0; 24.14.0, which the original pins, is not measured.
    const RECORD: &str = include_str!("../../../../lanes/t26/posix_path_probe.out");

    /// Every row that a function of this file can be asked. Left out are the rows of `join`, of
    /// `resolve` without a base the caller gives, and of `relative` with an end that is not
    /// absolute, except where the working directory is `from`.
    #[test]
    fn every_row_of_node_is_answered() {
        let mut played = 0;
        let mut left_out = 0;
        let mut wrong: BTreeMap<&str, usize> = BTreeMap::new();
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            let text = |field: &str| row[field].as_str().expect("the field is a text");
            let answers = match text("kind") {
                "meta" => continue,
                "path" => {
                    let path = text("path");
                    let absolute = row["is_absolute"].as_bool().expect("a truth value");
                    if posix_is_absolute(path) != absolute {
                        *wrong.entry("is_absolute").or_default() += 1;
                    }
                    vec![
                        ("normalize", posix_normalize(path), text("normalize")),
                        ("dirname", posix_dirname(path), text("dirname")),
                        ("basename", posix_basename(path, None), text("basename")),
                        ("extname", posix_extname(path), text("extname")),
                    ]
                }
                "basename" => vec![(
                    "basename with an extension",
                    posix_basename(text("path"), Some(text("ext"))),
                    text("answer"),
                )],
                "resolve" => {
                    let parts = row["parts"].as_array().expect("the parts are a list");
                    let parts: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
                    let answer = match parts[..] {
                        [path] => posix_resolve(text("cwd"), path),
                        [base, path] if posix_is_absolute(base) => posix_resolve(base, path),
                        _ => {
                            left_out += 1;
                            continue;
                        }
                    };
                    vec![("resolve", answer, text("answer"))]
                }
                "relative" => {
                    let (from, to) = (text("from"), text("to"));
                    if !posix_is_absolute(from) || !(posix_is_absolute(to) || text("cwd") == from) {
                        left_out += 1;
                        continue;
                    }
                    vec![("relative", posix_relative(from, to), text("answer"))]
                }
                _ => {
                    left_out += 1;
                    continue;
                }
            };
            played += 1;
            for (function, ours, node) in answers {
                if ours != node {
                    *wrong.entry(function).or_default() += 1;
                }
            }
        }
        assert_eq!((played, left_out), (719, 508));
        assert!(wrong.is_empty(), "wrong answers: {wrong:?}");
    }

    /// The rows (cwd `/w/d`, from `/w`, to `x`), node `d/x`, and (cwd `/w/d`, `a`, `a`), node
    /// `/w/d/a/a`: node asks the process for its directory, this file never does.
    #[test]
    fn a_relative_end_or_base_pins_a_difference_from_node() {
        assert_eq!(posix_relative("/w", "x"), "x");
        assert_eq!(posix_resolve("a", "a"), "/a/a");
    }

    #[test]
    fn normalize_follows_node_posix() {
        let cases = [
            ("", "."),
            ("/", "/"),
            ("//a//b/", "/a/b/"),
            ("/a/./b/../c", "/a/c"),
            ("/../a", "/a"),
            ("a/../../b", "../b"),
            ("./", "./"),
            ("a/..", "."),
        ];
        for (input, expected) in cases {
            assert_eq!(posix_normalize(input), expected, "{input:?}");
        }
    }

    #[test]
    fn resolve_dirname_basename_extname_relative() {
        assert_eq!(posix_resolve("/w", "src/a.rs"), "/w/src/a.rs");
        assert_eq!(posix_resolve("/w", "/etc/x/"), "/etc/x");
        assert_eq!(posix_resolve("/w", "../.."), "/");
        assert_eq!(posix_dirname("/a/b/c.txt"), "/a/b");
        assert_eq!(posix_dirname("/a"), "/");
        assert_eq!(posix_dirname("a"), ".");
        assert_eq!(posix_basename("/a/b.tar.gz", None), "b.tar.gz");
        assert_eq!(posix_basename("/a/b.txt", Some(".txt")), "b");
        assert_eq!(posix_extname("/a/b.tar.gz"), ".gz");
        assert_eq!(posix_extname("/a/.bashrc"), "");
        assert_eq!(posix_relative("/w", "/w/src/a.rs"), "src/a.rs");
        assert_eq!(posix_relative("/w/x", "/w/y"), "../y");
        assert_eq!(posix_relative("/w", "/w"), "");
    }
}
