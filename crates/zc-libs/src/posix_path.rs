//! The functions of node's `path` module for POSIX paths, one writing for the whole port:
//! `normalize`, `join`, `resolve`, `dirname`, `basename`, `extname`, `isAbsolute`, `relative`.
//!
//! Proven against node itself: the test plays every row of lanes/t26/posix_path_probe.out
//! (node 26.15.0; 24.14.0, which the original pins, is not measured).
//!
//! The working directory, which node asks the process for, is the first parameter of [`resolve`]
//! and [`relative`]; it must be absolute. A path is text, as in node: a path that is not UTF-8 is
//! the caller's matter. The `win32` half of the module is not written: the port runs on POSIX
//! systems only.

/// Node's `normalizeString`: the segments of `path` with empty ones and `.` dropped and `..`
/// applied. A `..` above the start is kept only where `allow_above_root` says so.
fn normalize_segments(path: &str, allow_above_root: bool) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.last().is_some_and(|last| *last != "..") {
                    segments.pop();
                } else if allow_above_root {
                    segments.push("..");
                }
            }
            other => segments.push(other),
        }
    }
    segments.join("/")
}

/// `path.isAbsolute(path)`.
pub fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

/// `path.normalize(path)`: `.` and `..` resolved, repeated separators collapsed, a trailing
/// separator kept; the empty path is `.`.
pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let absolute = is_absolute(path);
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
        normalized.insert(0, '/');
    }
    normalized
}

/// `path.join(...parts)`: the parts that are not empty joined with `/`, then normalized; `.` when
/// nothing is left.
pub fn join(parts: &[&str]) -> String {
    let filled: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    normalize(&filled.join("/"))
}

/// `path.resolve(...parts)` with `cwd` as the working directory: from the right until a part is
/// absolute, `cwd` in front when none is; normalized, without a trailing separator except for the
/// root.
pub fn resolve(cwd: &str, parts: &[&str]) -> String {
    let start = parts.iter().rposition(|part| is_absolute(part));
    let mut joined = if start.is_some() { "" } else { cwd }.to_string();
    for part in &parts[start.unwrap_or(0)..] {
        joined.push('/');
        joined.push_str(part);
    }
    format!("/{}", normalize_segments(&joined, false))
}

/// `path.dirname(path)`. Doubled separators stay as node leaves them: `//a` answers `//`, `a//b`
/// answers `a/`.
pub fn dirname(path: &str) -> String {
    let root = if is_absolute(path) { "/" } else { "." };
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        None | Some(0) => root.to_string(),
        Some(1) if is_absolute(path) => "//".to_string(),
        Some(index) => trimmed[..index].to_string(),
    }
}

/// `path.basename(path, ext)`: the last segment, without `ext` where it ends with it and is more
/// than it.
///
/// Three answers of node that one would not guess: an `ext` equal to the whole path gives the
/// empty text; an `ext` longer than the path (in UTF-16 units) counts as none; and where the
/// whole last segment is a tail of a longer `ext`, the trailing separators stay
/// (`basename("d/s/", ".js")` is `s/`, `basename("///", ".js")` is `///`).
pub fn basename(path: &str, ext: Option<&str>) -> String {
    let trimmed = path.trim_end_matches('/');
    let start = trimmed.rfind('/').map_or(0, |index| index + 1);
    let base = &trimmed[start..];
    let units = |text: &str| text.encode_utf16().count();
    let ext = ext.filter(|ext| !ext.is_empty() && units(ext) <= units(path));
    let Some(ext) = ext else {
        return base.to_string();
    };
    if ext == path {
        return String::new();
    }
    if base == ext {
        return base.to_string();
    }
    if ext.ends_with(base) {
        return path[start..].to_string();
    }
    base.strip_suffix(ext).unwrap_or(base).to_string()
}

/// `path.extname(path)`: from the last `.` of the base name, except a leading dot; none for `..`.
pub fn extname(path: &str) -> String {
    let base = basename(path, None);
    match base.rfind('.') {
        Some(index) if index > 0 && base != ".." => base[index..].to_string(),
        _ => String::new(),
    }
}

/// `path.relative(from, to)` with `cwd` as the working directory, against which both ends are
/// resolved; the empty text when they are the same place.
pub fn relative(cwd: &str, from: &str, to: &str) -> String {
    let from = resolve(cwd, &[from]);
    let to = resolve(cwd, &[to]);
    let from_parts: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').filter(|part| !part.is_empty()).collect();
    let common = from_parts
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts = vec![".."; from_parts.len() - common];
    parts.extend(&to_parts[common..]);
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Node 26.15.0; 24.14.0, which the original pins, is not measured.
    const RECORD: &str = include_str!("../../../lanes/t26/posix_path_probe.out");

    fn text<'a>(row: &'a Value, field: &str) -> &'a str {
        row[field].as_str().expect("the field is a text")
    }

    fn parts(row: &Value) -> Vec<&str> {
        let parts = row["parts"].as_array().expect("the parts are a list");
        parts
            .iter()
            .map(|part| part.as_str().expect("a part is a text"))
            .collect()
    }

    #[test]
    fn every_row_of_node_is_answered() {
        let mut played = 0;
        let mut wrong = Vec::new();
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            let ours = match text(&row, "kind") {
                "meta" => continue,
                "path" => {
                    let path = text(&row, "path");
                    json!({
                        "kind": "path",
                        "path": path,
                        "normalize": normalize(path),
                        "dirname": dirname(path),
                        "basename": basename(path, None),
                        "extname": extname(path),
                        "is_absolute": is_absolute(path),
                    })
                }
                kind => {
                    let answer = match kind {
                        "basename" => basename(text(&row, "path"), Some(text(&row, "ext"))),
                        "join" => join(&parts(&row)),
                        "resolve" => resolve(text(&row, "cwd"), &parts(&row)),
                        "relative" => {
                            relative(text(&row, "cwd"), text(&row, "from"), text(&row, "to"))
                        }
                        other => panic!("a row of an unknown kind: {other}"),
                    };
                    let mut ours = row.clone();
                    ours["answer"] = json!(answer);
                    ours
                }
            };
            played += 1;
            if ours != row {
                wrong.push(format!("node {row}\nours {ours}"));
            }
        }
        assert_eq!(played, 1227);
        let shown = &wrong[..wrong.len().min(30)];
        assert!(
            wrong.is_empty(),
            "{} wrong\n{}",
            wrong.len(),
            shown.join("\n")
        );
    }
}
