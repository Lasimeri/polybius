//! Port of `apps/zcode-cli/packages/core/src/tool/path-normalization.ts`: tool paths in the form
//! used for comparison, plus Node's POSIX `path.normalize` and `path.resolve`, which the path
//! helpers of the tools rely on.
//!
//! Differences: the port runs on POSIX systems, so the Windows branch of the TypeScript (drive
//! aliases, extended prefixes, `path.win32`) is not carried; `ToolPathPlatform` keeps only the
//! POSIX case. The final `normalize("NFC")` of the TypeScript is not applied (no Unicode
//! normalization crate is in the dependency set; paths are compared as the file system spells
//! them).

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

/// True for a POSIX absolute path (`path.posix.isAbsolute`).
pub fn posix_is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

/// `path.posix.normalize`: `.` and `..` segments resolved, repeated separators collapsed, a
/// trailing separator kept, the empty path is `.`.
pub fn posix_normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut normalized = normalize_segments(path, !absolute);
    if normalized.is_empty() {
        if absolute {
            return "/".to_string();
        }
        return if trailing { "./" } else { "." }.to_string();
    }
    if trailing {
        normalized.push('/');
    }
    if absolute {
        format!("/{normalized}")
    } else {
        normalized
    }
}

/// `path.posix.resolve(base, path)`: `path` itself when absolute, else joined onto `base`;
/// normalized, without a trailing separator (the root stays `/`). `base` must be absolute.
pub fn posix_resolve(base: &str, path: &str) -> String {
    let joined = if posix_is_absolute(path) {
        path.to_string()
    } else {
        format!("{base}/{path}")
    };
    let normalized = normalize_segments(&joined, false);
    format!("/{normalized}")
}

/// Node's `normalizeString`: the segments of `path` with `.` dropped and `..` applied.
fn normalize_segments(path: &str, allow_above_root: bool) -> String {
    let mut out: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if out.last().is_some_and(|last| *last != "..") {
                    out.pop();
                } else if allow_above_root {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    out.join("/")
}

/// `path.posix.dirname`.
pub fn posix_dirname(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_string();
    }
    match trimmed.rfind('/') {
        None => ".".to_string(),
        Some(0) => "/".to_string(),
        Some(index) => {
            let parent = trimmed[..index].trim_end_matches('/');
            if parent.is_empty() {
                "/".to_string()
            } else {
                parent.to_string()
            }
        }
    }
}

/// `path.posix.basename(path, ext)`.
pub fn posix_basename(path: &str, ext: Option<&str>) -> String {
    let trimmed = path.trim_end_matches('/');
    let base = match trimmed.rfind('/') {
        Some(index) => &trimmed[index + 1..],
        None => trimmed,
    };
    match ext {
        Some(ext) if !ext.is_empty() && base != ext && base.ends_with(ext) => {
            base[..base.len() - ext.len()].to_string()
        }
        _ => base.to_string(),
    }
}

/// `path.posix.extname`: from the last `.` of the base name, except a leading dot.
pub fn posix_extname(path: &str) -> String {
    let base = posix_basename(path, None);
    match base.rfind('.') {
        Some(index) if index > 0 => base[index..].to_string(),
        _ => String::new(),
    }
}

/// `path.posix.relative(from, to)` for absolute paths.
pub fn posix_relative(from: &str, to: &str) -> String {
    let from = posix_resolve("/", from);
    let to = posix_resolve("/", to);
    if from == to {
        return String::new();
    }
    let from_parts: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').filter(|part| !part.is_empty()).collect();
    let common = from_parts
        .iter()
        .zip(to_parts.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<&str> = vec![".."; from_parts.len() - common];
    parts.extend(&to_parts[common..]);
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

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
