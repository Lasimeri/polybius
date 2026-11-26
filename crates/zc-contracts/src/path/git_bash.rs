//! Port of `apps/zcode-cli/packages/contracts/src/path/git-bash.ts`: path conversion between
//! Windows and Git Bash notation.
//!
//! Differences from the TypeScript: the drive patterns (`/^([A-Za-z]):(?:[/\\]|$)/u`,
//! `/^\/cygdrive\/([A-Za-z])(\/|$)/u`, `/^\/([A-Za-z])(\/|$)/u`) are matched by hand; the
//! letters are ASCII only, so byte offsets equal the UTF-16 offsets the original slices at.

/// `C:\repo\sub` to `/c/repo/sub`; a UNC path `\\server\share` to `//server/share`.
pub fn windows_path_to_git_bash_path(value: &str) -> String {
    if value.starts_with("\\\\") {
        return value.replace('\\', "/");
    }
    let bytes = value.as_bytes();
    // `^([A-Za-z]):(?:[/\\]|$)`
    if bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes.len() == 2 || bytes[2] == b'/' || bytes[2] == b'\\')
    {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = value[2..].replace('\\', "/");
        return if rest.starts_with('/') {
            format!("/{drive}{rest}")
        } else {
            format!("/{drive}/{rest}")
        };
    }
    value.replace('\\', "/")
}

/// `/c/repo/sub` or `/cygdrive/c/repo/sub` to `C:\repo\sub`; `//server/share` to
/// `\\server\share`.
pub fn git_bash_path_to_windows_path(value: &str) -> String {
    if value.starts_with("//") {
        return value.replace('/', "\\");
    }
    // `^\/cygdrive\/([A-Za-z])(\/|$)`
    if let Some(after) = value.strip_prefix("/cygdrive/")
        && let Some((drive, rest)) = split_drive(after)
    {
        return format!(
            "{}:{}",
            drive.to_ascii_uppercase(),
            git_bash_rest_to_windows_path_rest(rest)
        );
    }
    // `^\/([A-Za-z])(\/|$)`
    if let Some(after) = value.strip_prefix('/')
        && let Some((drive, rest)) = split_drive(after)
    {
        return format!(
            "{}:{}",
            drive.to_ascii_uppercase(),
            git_bash_rest_to_windows_path_rest(rest)
        );
    }
    value.replace('/', "\\")
}

/// Splits `X` or `X/...` into the drive letter and what follows it (`(\/|$)` after one ASCII
/// letter).
fn split_drive(text: &str) -> Option<(char, &str)> {
    let bytes = text.as_bytes();
    let letter = *bytes.first()?;
    if !letter.is_ascii_alphabetic() || (bytes.len() > 1 && bytes[1] != b'/') {
        return None;
    }
    Some((letter as char, &text[1..]))
}

fn git_bash_rest_to_windows_path_rest(rest: &str) -> String {
    let converted = rest.replace('/', "\\");
    let converted = converted.trim_start_matches('\\');
    if converted.is_empty() {
        "\\".to_string()
    } else {
        format!("\\{converted}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_windows_and_git_bash_paths_in_both_directions() {
        assert_eq!(
            windows_path_to_git_bash_path("C:\\repo\\sub"),
            "/c/repo/sub"
        );
        assert_eq!(windows_path_to_git_bash_path("C:/repo/sub"), "/c/repo/sub");
        assert_eq!(windows_path_to_git_bash_path("C:repo\\sub"), "C:repo/sub");
        assert_eq!(
            windows_path_to_git_bash_path("\\\\server\\share\\repo"),
            "//server/share/repo"
        );
        assert_eq!(
            git_bash_path_to_windows_path("/c/repo/sub"),
            "C:\\repo\\sub"
        );
        assert_eq!(
            git_bash_path_to_windows_path("/cygdrive/d/repo"),
            "D:\\repo"
        );
        assert_eq!(
            git_bash_path_to_windows_path("//server/share/repo"),
            "\\\\server\\share\\repo"
        );
    }

    #[test]
    fn a_bare_drive_and_the_edges_of_the_patterns() {
        let cases = [
            ("C:", "/c/"),
            ("c:\\", "/c/"),
            ("Z:\\a b\\c", "/z/a b/c"),
            ("1:\\a", "1:/a"),
            ("", ""),
            ("plain\\path", "plain/path"),
        ];
        for (input, expected) in cases {
            assert_eq!(windows_path_to_git_bash_path(input), expected, "{input}");
        }
        let cases = [
            ("/c", "C:\\"),
            ("/c/", "C:\\"),
            ("/cygdrive/e", "E:\\"),
            ("/cygdrive/e/", "E:\\"),
            ("/cygdrive/e//x", "E:\\x"),
            ("/cd/x", "\\cd\\x"),
            ("/cygdrive/ee/x", "\\cygdrive\\ee\\x"),
            ("/", "\\"),
            ("", ""),
            ("rel/dir", "rel\\dir"),
            ("/c\n", "\\c\n"),
            ("/x//y", "X:\\y"),
        ];
        for (input, expected) in cases {
            assert_eq!(git_bash_path_to_windows_path(input), expected, "{input}");
        }
    }
}
