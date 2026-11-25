//! Golden files: compare a test's output with a checked-in text file and print a readable diff.
//!
//! `assert_golden("name", actual)` compares `actual` with `tests/golden/name.txt` of the crate
//! whose tests are running (the directory is `$CARGO_MANIFEST_DIR/tests/golden`, which cargo sets
//! for test processes; without it, `tests/golden` under the working directory). A name may have
//! subdirectories (`screens/startup`); each component is letters, digits, `_`, `-` or `.` (not
//! `.` or `..` alone).
//!
//! Comparison ignores the line ending style (CRLF equals LF) and trailing newlines at the end of
//! the text; everything else, trailing spaces on a line included, counts. A mismatch panics with a
//! line diff in which every line is shown between `|` marks so that trailing spaces are visible.
//!
//! To create or refresh golden files, run the tests with `ZC_UPDATE_GOLDEN=1`: a missing or
//! different file is then written (and reported on stderr) instead of failing. Review the result
//! with `git diff` before committing it.
//!
//! The functions underneath (`check_golden`, `diff_lines`, `render_diff`) take everything as
//! parameters and return values, so they are testable without touching the environment.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The environment variable that switches `assert_golden` from comparing to writing.
pub const UPDATE_ENV: &str = "ZC_UPDATE_GOLDEN";

/// The number of unchanged lines shown around each change in a failure message.
const DIFF_CONTEXT: usize = 2;

/// The largest `expected * actual` line count for which the exact (longest common subsequence)
/// diff is computed; beyond it the differing middle is reported as a block of removed lines and a
/// block of added lines.
const MAX_DIFF_CELLS: usize = 1_000_000;

/// One line of a line diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffOp {
    /// A line present on both sides.
    Same(String),
    /// A line only in the golden file.
    Removed(String),
    /// A line only in the actual output.
    Added(String),
}

/// What `check_golden` did when the file and the output agreed or were brought into agreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoldenStatus {
    /// The file already held exactly this text.
    Matched,
    /// The file did not exist and was written (update mode).
    Created,
    /// The file differed and was overwritten (update mode).
    Updated,
}

/// Why a golden check failed.
#[derive(Debug)]
pub enum GoldenError {
    /// The name is not a valid golden file name.
    BadName(String),
    /// The golden file does not exist (and update mode is off).
    Missing {
        /// Where the file should be.
        path: PathBuf,
        /// The output that was to be compared, so that it can be inspected or saved.
        actual: String,
    },
    /// The golden file differs from the output.
    Mismatch {
        /// The golden file.
        path: PathBuf,
        /// The rendered line diff.
        diff: String,
    },
    /// Reading or writing the golden file failed.
    Io {
        /// The golden file.
        path: PathBuf,
        /// The operating-system error.
        error: io::Error,
    },
}

impl fmt::Display for GoldenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GoldenError::BadName(name) => write!(
                f,
                "bad golden file name {name:?}: use letters, digits, `_`, `-` and `.` in \
                 components separated by `/`"
            ),
            GoldenError::Missing { path, actual } => write!(
                f,
                "golden file {} does not exist; run the tests with {UPDATE_ENV}=1 to create it \
                 from this output:\n{actual}",
                path.display()
            ),
            GoldenError::Mismatch { path, diff } => write!(
                f,
                "golden mismatch for {}\n{diff}\nrun the tests with {UPDATE_ENV}=1 to accept the \
                 actual output",
                path.display()
            ),
            GoldenError::Io { path, error } => {
                write!(f, "golden file {}: {error}", path.display())
            }
        }
    }
}

impl std::error::Error for GoldenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GoldenError::Io { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// The directory of the running crate's golden files: `$CARGO_MANIFEST_DIR/tests/golden`, or
/// `tests/golden` under the working directory when cargo did not set the variable.
pub fn golden_dir() -> PathBuf {
    let base = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    base.join("tests").join("golden")
}

/// True when `value` (the content of `ZC_UPDATE_GOLDEN`) asks for update mode: anything but
/// absent, empty, `0` and `false`.
pub fn parse_update_flag(value: Option<&str>) -> bool {
    match value.map(str::trim) {
        None | Some("" | "0") => false,
        Some(text) => !text.eq_ignore_ascii_case("false"),
    }
}

/// True when `ZC_UPDATE_GOLDEN` asks for update mode.
pub fn update_requested() -> bool {
    parse_update_flag(std::env::var(UPDATE_ENV).ok().as_deref())
}

/// Compares `actual` with the golden file `name` of the running crate; panics with a diff when
/// they differ, or writes the file when `ZC_UPDATE_GOLDEN` is set.
pub fn assert_golden(name: &str, actual: &str) {
    assert_golden_in(&golden_dir(), name, actual);
}

/// [`assert_golden`] for the golden directory `dir`.
pub fn assert_golden_in(dir: &Path, name: &str, actual: &str) {
    match check_golden(dir, name, actual, update_requested()) {
        Ok(GoldenStatus::Matched) => {}
        Ok(status) => {
            let verb = if status == GoldenStatus::Created {
                "created"
            } else {
                "updated"
            };
            let shown = golden_path(dir, name)
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            eprintln!("golden file {verb}: {shown}");
        }
        Err(error) => panic!("{error}"),
    }
}

/// The path of golden file `name` in `dir` (`dir/name.txt`), after checking the name.
pub fn golden_path(dir: &Path, name: &str) -> Result<PathBuf, GoldenError> {
    let valid_component = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    };
    if name.is_empty() || !name.split('/').all(valid_component) {
        return Err(GoldenError::BadName(name.to_owned()));
    }
    let mut path = dir.to_path_buf();
    for part in name.split('/') {
        path.push(part);
    }
    let mut file = path.into_os_string();
    file.push(".txt");
    Ok(PathBuf::from(file))
}

/// The comparison form of a text: CRLF as LF, and no newlines at the end.
pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end_matches('\n').to_owned()
}

/// Checks `actual` against the golden file `name` in `dir`. With `update`, a missing or different
/// file is written instead of being an error.
pub fn check_golden(
    dir: &Path,
    name: &str,
    actual: &str,
    update: bool,
) -> Result<GoldenStatus, GoldenError> {
    let path = golden_path(dir, name)?;
    let actual = normalize(actual);
    let io_error = |error: io::Error| GoldenError::Io {
        path: path.clone(),
        error,
    };
    let expected = match fs::read_to_string(&path) {
        Ok(text) => normalize(&text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if !update {
                return Err(GoldenError::Missing { path, actual });
            }
            write_golden(&path, &actual).map_err(io_error)?;
            return Ok(GoldenStatus::Created);
        }
        Err(error) => return Err(io_error(error)),
    };
    if expected == actual {
        return Ok(GoldenStatus::Matched);
    }
    if update {
        write_golden(&path, &actual).map_err(io_error)?;
        return Ok(GoldenStatus::Updated);
    }
    let expected_lines: Vec<&str> = expected.split('\n').collect();
    let actual_lines: Vec<&str> = actual.split('\n').collect();
    let diff = render_diff(&diff_lines(&expected_lines, &actual_lines), DIFF_CONTEXT);
    Err(GoldenError::Mismatch { path, diff })
}

fn write_golden(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, format!("{text}\n"))
}

/// The line diff that turns `expected` into `actual`: a longest common subsequence of the lines,
/// found after the common head and tail are set aside.
pub fn diff_lines(expected: &[&str], actual: &[&str]) -> Vec<DiffOp> {
    diff_lines_limited(expected, actual, MAX_DIFF_CELLS)
}

fn diff_lines_limited(expected: &[&str], actual: &[&str], max_cells: usize) -> Vec<DiffOp> {
    let head = expected
        .iter()
        .zip(actual)
        .take_while(|(a, b)| a == b)
        .count();
    let tail = expected[head..]
        .iter()
        .rev()
        .zip(actual[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old = &expected[head..expected.len() - tail];
    let new = &actual[head..actual.len() - tail];

    let mut ops: Vec<DiffOp> = expected[..head]
        .iter()
        .map(|l| DiffOp::Same((*l).to_owned()))
        .collect();
    if old.len().saturating_mul(new.len()) > max_cells {
        ops.extend(old.iter().map(|l| DiffOp::Removed((*l).to_owned())));
        ops.extend(new.iter().map(|l| DiffOp::Added((*l).to_owned())));
    } else {
        ops.extend(lcs_diff(old, new));
    }
    ops.extend(
        expected[expected.len() - tail..]
            .iter()
            .map(|l| DiffOp::Same((*l).to_owned())),
    );
    ops
}

fn lcs_diff(old: &[&str], new: &[&str]) -> Vec<DiffOp> {
    let (n, m) = (old.len(), new.len());
    let width = m + 1;
    // table[i * width + j] is the length of the longest common subsequence of old[i..], new[j..].
    let mut table = vec![0_u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i * width + j] = if old[i] == new[j] {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let mut ops = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == new[j] {
            ops.push(DiffOp::Same(old[i].to_owned()));
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            ops.push(DiffOp::Removed(old[i].to_owned()));
            i += 1;
        } else {
            ops.push(DiffOp::Added(new[j].to_owned()));
            j += 1;
        }
    }
    ops.extend(old[i..].iter().map(|l| DiffOp::Removed((*l).to_owned())));
    ops.extend(new[j..].iter().map(|l| DiffOp::Added((*l).to_owned())));
    ops
}

/// Makes a line printable: tabs, carriage returns and other control characters are escaped.
fn visible(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        match c {
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:04x}}}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

/// Renders a diff for people: a header, then every change with `context` unchanged lines on
/// each side, in groups introduced by `@@ expected line N, actual line M @@`. Lines read
/// `- 12 |text|` (only in the golden file, line 12 there), `+ 12 |text|` (only in the actual
/// output, line 12 there) and `  12 |text|` (in both, line 12 of the golden file).
pub fn render_diff(ops: &[DiffOp], context: usize) -> String {
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| !matches!(op, DiffOp::Same(_)))
        .map(|(index, _)| index)
        .collect();
    let mut shown = vec![false; ops.len()];
    for &index in &changed {
        let from = index.saturating_sub(context);
        let to = (index + context).min(ops.len() - 1);
        for flag in &mut shown[from..=to] {
            *flag = true;
        }
    }

    let mut out = String::from("--- expected (golden file)\n+++ actual\n");
    let (mut expected_line, mut actual_line) = (1_usize, 1_usize);
    let mut in_group = false;
    for (index, op) in ops.iter().enumerate() {
        if shown[index] {
            if !in_group {
                out.push_str(&format!(
                    "@@ expected line {expected_line}, actual line {actual_line} @@\n"
                ));
                in_group = true;
            }
            let (marker, number, text) = match op {
                DiffOp::Same(text) => (' ', expected_line, text),
                DiffOp::Removed(text) => ('-', expected_line, text),
                DiffOp::Added(text) => ('+', actual_line, text),
            };
            out.push_str(&format!("{marker} {number:>4} |{}|\n", visible(text)));
        } else {
            in_group = false;
        }
        match op {
            DiffOp::Same(_) => {
                expected_line += 1;
                actual_line += 1;
            }
            DiffOp::Removed(_) => expected_line += 1,
            DiffOp::Added(_) => actual_line += 1,
        }
    }
    out.truncate(out.trim_end_matches('\n').len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pty_driver::Screen;

    /// A new, empty scratch directory below the test binary's own directory (inside the build
    /// tree), unique to this call (process id and clock), so that no run sees files of another.
    fn fresh(name: &str) -> PathBuf {
        let exe = std::env::current_exe().unwrap_or_else(|e| panic!("current_exe: {e}"));
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let dir = exe
            .parent()
            .unwrap_or(Path::new("."))
            .join("zc-testkit-golden")
            .join(format!("{}-{nanos}", std::process::id()))
            .join(name);
        fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create {}: {e}", dir.display()));
        dir
    }

    fn ops(expected: &str, actual: &str) -> Vec<DiffOp> {
        let e: Vec<&str> = expected.split('\n').collect();
        let a: Vec<&str> = actual.split('\n').collect();
        diff_lines(&e, &a)
    }

    fn same(text: &str) -> DiffOp {
        DiffOp::Same(text.to_owned())
    }

    fn removed(text: &str) -> DiffOp {
        DiffOp::Removed(text.to_owned())
    }

    fn added(text: &str) -> DiffOp {
        DiffOp::Added(text.to_owned())
    }

    #[test]
    fn normalize_ignores_line_endings_and_trailing_newlines_only() {
        assert_eq!(normalize("a\r\nb\r\n\r\n"), "a\nb");
        assert_eq!(normalize("a\nb"), "a\nb");
        assert_eq!(normalize("a  \nb \n"), "a  \nb ");
        assert_eq!(normalize("\n\na"), "\n\na");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn update_flag_parsing() {
        for (value, want) in [
            (None, false),
            (Some(""), false),
            (Some("0"), false),
            (Some("false"), false),
            (Some("FALSE"), false),
            (Some(" 0 "), false),
            (Some("1"), true),
            (Some("true"), true),
            (Some("yes"), true),
        ] {
            assert_eq!(parse_update_flag(value), want, "{value:?}");
        }
    }

    #[test]
    fn names_are_checked_and_get_the_txt_extension() {
        let dir = Path::new("/base");
        assert_eq!(
            golden_path(dir, "startup").ok(),
            Some(PathBuf::from("/base/startup.txt"))
        );
        assert_eq!(
            golden_path(dir, "screens/a-b_c.1").ok(),
            Some(PathBuf::from("/base/screens/a-b_c.1.txt"))
        );
        for bad in [
            "",
            "/abs",
            "a//b",
            "../x",
            "a/../b",
            ".",
            "a b",
            "a\\b",
            "x/",
            "caf\u{e9}",
        ] {
            assert!(
                matches!(golden_path(dir, bad), Err(GoldenError::BadName(_))),
                "{bad:?}"
            );
        }
        assert!(golden_dir().ends_with("tests/golden"));
    }

    #[test]
    fn diff_of_equal_texts_has_no_changes() {
        assert_eq!(ops("a\nb", "a\nb"), [same("a"), same("b")]);
    }

    #[test]
    fn diff_finds_insertions_deletions_and_replacements() {
        assert_eq!(ops("a\nc", "a\nb\nc"), [same("a"), added("b"), same("c")]);
        assert_eq!(ops("a\nb\nc", "a\nc"), [same("a"), removed("b"), same("c")]);
        assert_eq!(
            ops("a\nb\nc", "a\nX\nc"),
            [same("a"), removed("b"), added("X"), same("c")]
        );
        assert_eq!(ops("a", "b"), [removed("a"), added("b")]);
        assert_eq!(ops("", "a"), [removed(""), added("a")]);
    }

    #[test]
    fn diff_uses_the_longest_common_subsequence() {
        let result = ops("a\nb\nc\nd\ne", "x\nb\ny\nd\nz");
        let kept: Vec<&str> = result
            .iter()
            .filter_map(|op| {
                if let DiffOp::Same(t) = op {
                    Some(t.as_str())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(kept, ["b", "d"]);
        assert_eq!(
            result
                .iter()
                .filter(|op| matches!(op, DiffOp::Removed(_)))
                .count(),
            3
        );
        assert_eq!(
            result
                .iter()
                .filter(|op| matches!(op, DiffOp::Added(_)))
                .count(),
            3
        );
    }

    #[test]
    fn a_diff_too_big_for_the_table_is_reported_as_two_blocks() {
        let expected = ["head", "a", "b", "c", "tail"];
        let actual = ["head", "x", "y", "tail"];
        let result = diff_lines_limited(&expected, &actual, 0);
        assert_eq!(
            result,
            [
                same("head"),
                removed("a"),
                removed("b"),
                removed("c"),
                added("x"),
                added("y"),
                same("tail")
            ]
        );
    }

    #[test]
    fn rendered_diff_shows_line_numbers_context_and_visible_whitespace() {
        let expected = "1\n2\n3\n4\n5\n6\n7\n8\n9\nten  ";
        let actual = "1\n2\n3\n4\nFIVE\n6\n7\n8\n9\nten\t";
        let diff = render_diff(&ops(expected, actual), 1);
        assert_eq!(
            diff,
            "--- expected (golden file)\n+++ actual\n\
@@ expected line 4, actual line 4 @@\n\
\x20    4 |4|\n\
-    5 |5|\n\
+    5 |FIVE|\n\
\x20    6 |6|\n\
@@ expected line 9, actual line 9 @@\n\
\x20    9 |9|\n\
-   10 |ten  |\n\
+   10 |ten\\t|"
        );
    }

    #[test]
    fn rendered_diff_of_equal_texts_is_only_the_header() {
        assert_eq!(
            render_diff(&ops("a", "a"), 2),
            "--- expected (golden file)\n+++ actual"
        );
        assert_eq!(
            render_diff(&[], 2),
            "--- expected (golden file)\n+++ actual"
        );
    }

    #[test]
    fn control_characters_are_escaped_in_the_diff() {
        let diff = render_diff(&ops("a", "a\u{1b}[0m\r"), 0);
        assert!(diff.contains("|a\\u{001b}[0m\\r|"), "{diff}");
    }

    #[test]
    fn a_missing_file_is_an_error_until_update_mode_creates_it() {
        let dir = fresh("missing");
        match check_golden(&dir, "a", "hello\n", false) {
            Err(GoldenError::Missing { path, actual }) => {
                assert!(path.ends_with("a.txt"));
                assert_eq!(actual, "hello");
            }
            other => panic!("expected Missing, got {other:?}"),
        }
        assert!(matches!(
            check_golden(&dir, "a", "hello", true),
            Ok(GoldenStatus::Created)
        ));
        assert_eq!(
            fs::read_to_string(dir.join("a.txt")).ok().as_deref(),
            Some("hello\n")
        );
        assert!(matches!(
            check_golden(&dir, "a", "hello\n\n", false),
            Ok(GoldenStatus::Matched)
        ));
    }

    #[test]
    fn a_different_file_fails_with_a_diff_and_update_mode_rewrites_it() {
        let dir = fresh("different");
        assert!(check_golden(&dir, "b", "one\ntwo\nthree", true).is_ok());
        match check_golden(&dir, "b", "one\n2\nthree", false) {
            Err(GoldenError::Mismatch { path, diff }) => {
                assert!(path.ends_with("b.txt"));
                assert!(diff.contains("-    2 |two|"), "{diff}");
                assert!(diff.contains("+    2 |2|"), "{diff}");
            }
            other => panic!("expected Mismatch, got {other:?}"),
        }
        assert!(matches!(
            check_golden(&dir, "b", "one\n2\nthree", true),
            Ok(GoldenStatus::Updated)
        ));
        assert!(matches!(
            check_golden(&dir, "b", "one\n2\nthree", false),
            Ok(GoldenStatus::Matched)
        ));
    }

    #[test]
    fn crlf_in_the_file_and_nested_names_are_handled() {
        let dir = fresh("nested");
        let path = dir.join("sub").join("c.txt");
        assert!(fs::create_dir_all(dir.join("sub")).is_ok());
        assert!(fs::write(&path, "x\r\ny\r\n").is_ok());
        assert!(matches!(
            check_golden(&dir, "sub/c", "x\ny", false),
            Ok(GoldenStatus::Matched)
        ));
        assert!(matches!(
            check_golden(&dir, "sub/deeper/d", "z", true),
            Ok(GoldenStatus::Created)
        ));
        assert!(dir.join("sub").join("deeper").join("d.txt").is_file());
    }

    #[test]
    fn bad_names_and_unreadable_files_are_errors_not_panics() {
        let dir = fresh("errors");
        assert!(matches!(
            check_golden(&dir, "../x", "t", true),
            Err(GoldenError::BadName(_))
        ));
        assert!(fs::create_dir_all(dir.join("a.txt")).is_ok());
        let error = check_golden(&dir, "a", "t", false);
        assert!(matches!(error, Err(GoldenError::Io { .. })));
        assert!(error.is_err_and(|e| std::error::Error::source(&e).is_some()));
    }

    #[test]
    fn error_messages_name_the_file_and_the_remedy() {
        let missing = GoldenError::Missing {
            path: PathBuf::from("/x/a.txt"),
            actual: "out".into(),
        }
        .to_string();
        assert!(
            missing.contains("/x/a.txt")
                && missing.contains(UPDATE_ENV)
                && missing.ends_with("out")
        );
        let mismatch = GoldenError::Mismatch {
            path: PathBuf::from("/x/a.txt"),
            diff: "DIFF".into(),
        }
        .to_string();
        assert!(
            mismatch.contains("golden mismatch for /x/a.txt\nDIFF")
                && mismatch.contains(UPDATE_ENV)
        );
        assert!(
            GoldenError::BadName("..".into())
                .to_string()
                .contains("bad golden file name")
        );
    }

    #[test]
    fn assert_golden_in_passes_on_a_match() {
        let dir = fresh("assert-pass");
        assert!(check_golden(&dir, "a", "same", true).is_ok());
        assert_golden_in(&dir, "a", "same\n");
    }

    #[test]
    #[should_panic(expected = "golden mismatch")]
    fn assert_golden_in_panics_with_the_diff_on_a_difference() {
        let dir = fresh("assert-fail");
        assert!(check_golden(&dir, "a", "expected", true).is_ok());
        assert_golden_in(&dir, "a", "actual");
    }

    #[test]
    fn a_screen_can_be_pinned_as_a_golden_file() {
        let dir = fresh("screen");
        let mut screen = Screen::new(4, 20);
        screen.feed(b"\x1b[?1049h\x1b[2J\x1b[H\x1b[1mTitle\x1b[0m\x1b[3;3Hbody\x1b[?25l");
        let rendered = screen.render_full();
        assert!(check_golden(&dir, "a", &rendered, true).is_ok());
        assert_golden_in(&dir, "a", &screen.render_full());
        assert_eq!(
            fs::read_to_string(dir.join("a.txt")).ok().as_deref(),
            Some("Title\n\n  body\n--- styles\n0:0-4 bold\n--- cursor 2,6 hidden alt\n")
        );
        screen.feed(b"\x1b[3;3Hxxxx");
        assert!(matches!(
            check_golden(&dir, "a", &screen.render_full(), false),
            Err(GoldenError::Mismatch { .. })
        ));
    }
}
