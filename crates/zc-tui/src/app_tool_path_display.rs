//! Port of `apps/zcode-cli/packages/tui/src/app-tool-path-display.ts`: a tool's file path as the
//! transcript shows it (relative to the workspace when inside it).
//!
//! Difference: only POSIX paths; the port runs on POSIX systems, so the `path.win32` branch of the
//! TypeScript (drive letters and UNC paths) is not carried.

/// The display path of `file_path`: `.` for the workspace itself, a relative path inside it, the
/// absolute path outside it; `None` for an empty path.
pub fn format_tool_file_path(
    file_path: Option<&str>,
    workspace_directory: Option<&str>,
) -> Option<String> {
    let raw_path = file_path.map(str::trim).filter(|path| !path.is_empty())?;
    let Some(workspace_directory) = workspace_directory.filter(|dir| !dir.is_empty()) else {
        return Some(normalize(raw_path));
    };
    let workspace_root = resolve("/", workspace_directory);
    let target_path = if raw_path.starts_with('/') {
        normalize(raw_path)
    } else {
        resolve(&workspace_root, raw_path)
    };
    let relative_path = relative(&workspace_root, &target_path);
    if is_workspace_relative_path(&relative_path) {
        return Some(if relative_path.is_empty() {
            ".".to_string()
        } else {
            relative_path
        });
    }
    Some(target_path)
}

fn is_workspace_relative_path(relative_path: &str) -> bool {
    if relative_path.is_empty() {
        return true;
    }
    if relative_path.starts_with('/') {
        return false;
    }
    relative_path != ".." && !relative_path.starts_with("../")
}

fn segments(path: &str, allow_above_root: bool) -> Vec<&str> {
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
    out
}

/// `path.posix.normalize`.
fn normalize(path: &str) -> String {
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut joined = segments(path, !absolute).join("/");
    if joined.is_empty() && !absolute {
        joined = ".".to_string();
    }
    if trailing && !joined.is_empty() {
        joined.push('/');
    }
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

/// `path.posix.resolve(base, path)` with an absolute `base`.
fn resolve(base: &str, path: &str) -> String {
    let joined = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{base}/{path}")
    };
    format!("/{}", segments(&joined, false).join("/"))
}

/// `path.posix.relative` for two resolved absolute paths.
fn relative(from: &str, to: &str) -> String {
    let from_parts = segments(from, false);
    let to_parts = segments(to, false);
    let common = from_parts
        .iter()
        .zip(&to_parts)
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
    fn paths_inside_the_workspace_become_relative() {
        let cases = [
            (Some("/w/src/a.rs"), Some("/w"), Some("src/a.rs")),
            (Some("/w"), Some("/w/"), Some(".")),
            (Some("src//b.rs"), Some("/w"), Some("src/b.rs")),
            (Some("/elsewhere/x"), Some("/w"), Some("/elsewhere/x")),
            (Some("/w2/x"), Some("/w"), Some("/w2/x")),
            (Some(" /a/./b "), None, Some("/a/b")),
            (Some("  "), Some("/w"), None),
            (None, Some("/w"), None),
        ];
        for (path, workspace, expected) in cases {
            assert_eq!(
                format_tool_file_path(path, workspace).as_deref(),
                expected,
                "{path:?} in {workspace:?}"
            );
        }
    }
}
