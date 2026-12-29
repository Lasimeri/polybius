//! Port of `packages/services/src/git/repo/gitCheckpointHelpers.ts` (207 lines): what a checkpoint
//! of a repository is read from and named by, and the removal of one file of a workspace.
//!
//! NOTHING CALLS IT YET. Its one caller by search is the original's gitCheckpointRepo.ts, which
//! removes with [`remove_file_if_exists`] IN THE USER'S WORKSPACE (its line 455): every file that the
//! target checkpoint does not hold, and the old path of every rename.
//!
//! RECORDED DEVIATIONS, each on the side that removes less:
//! - THE REMOVAL (lines 194 to 199) is node's `rm` with `force` and `recursive` in the original. Here
//!   it removes ONE file or ONE link, never follows that link and never recurses: a directory is
//!   refused. It takes the repository's root, and the path's parent, with its links followed, must
//!   lie inside the root, with its links followed; else nothing is removed. That check and the
//!   removal are two steps: a parent that is changed between them is not noticed. A path below a
//!   file is absent. What the original does is READ, NOT PROBED: no probe runs a recursive removal.
//! - A BACKSLASH STAYS. On Linux it is a letter of a name, and the tool prints it as it is under
//!   `-z`. The original turns `a\b` into `a/b`, which names another file. Only
//!   `workspace_relative_path` still turns it, in git/config.rs; its one reader touches no file.
//! - A PATH THAT IS NOT PLAIN (an empty segment, `.` or `..`) has no absolute path, nor has any path
//!   under a root that is not absolute, and [`merge_checkpoint_diff`] refuses the whole diff then: a
//!   restore that left one file out in silence would report success. The original resolves `..` out
//!   of the repository.
//! - A COPY (`C`) is the addition of its new path. The original calls it renamed, and its caller then
//!   removes the old path, which a copy still needs.
//! - [`normalize_affected_repo_path`] cuts a LEADING root alone, where it ends at a separator or at
//!   the end; the original cuts its first occurrence anywhere (`/x/repo/y` becomes `/xy`). The root
//!   itself becomes the empty text, which is no pathspec.
//! - THE NAMES WRITTEN INTO A USER'S REPOSITORY are this program's own: the ref and the author. The
//!   checkpoints of the two programs share no ref.
//! - A negative count of lines is 0.
//!
//! The error of a removal shows the step and the kind; the path is its field alone, for the caller.
//! The environment is a plain map and is never formatted here.
//!
//! Proven by the 550 rows of lanes/t26/checkpoint_helpers_probe.out, written by the original under
//! bun; the removal by its own tests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::{fmt, fs, io};

use zc_json::Maybe;
use zc_json::number::parse_int;
use zc_libs::posix_path;
use zc_shared::git::{GitChangeKind, GitCheckpointDiff, GitCheckpointFileDiff};

use crate::git::config::to_workspace_relative_git_path;
use crate::paths::get_workspace_hash;

/// One changed file of a checkpoint, as the list of names and statuses gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCheckpointNameStatusEntry {
    /// What happened to it.
    pub kind: GitChangeKind,
    /// Its path in the repository.
    pub path: String,
    /// Its path before a rename.
    pub original_path: Option<String>,
}

/// The changed lines of one file; none for a binary one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GitCheckpointLineStat {
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
}

/// One entry of a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitTreeEntry {
    /// The file mode, in octal digits.
    pub mode: String,
    /// `blob`, `commit` or `tree`.
    pub type_: String,
    /// The object's id.
    pub object_id: String,
    /// The path in the repository.
    pub path: String,
}

/// What [`merge_checkpoint_diff`] joins.
#[derive(Debug, Clone, Copy)]
pub struct MergeCheckpointDiffParams<'a> {
    /// The absolute root of the repository.
    pub repo_root: &'a str,
    /// The place of the workspace in it, `.` for the root.
    pub workspace_in_repo_path: &'a str,
    /// The checkpoint the diff starts from.
    pub from_checkpoint_id: &'a str,
    /// The checkpoint it leads to.
    pub to_checkpoint_id: &'a str,
    /// The changed files.
    pub name_status_entries: &'a [GitCheckpointNameStatusEntry],
    /// Their changed lines.
    pub numstat: &'a HashMap<String, GitCheckpointLineStat>,
}

/// A diff that is refused for its paths; it says how many and names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitCheckpointPathsError {
    /// The paths that have no absolute path.
    pub count: usize,
}

impl fmt::Display for GitCheckpointPathsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "The checkpoint's diff is refused: {} of its paths not plain or without an absolute root",
            self.count
        )
    }
}

impl std::error::Error for GitCheckpointPathsError {}

/// Where a removal ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitCheckpointRemovalStep {
    /// The root or the path is not absolute, or the path is not plain.
    Arguments,
    /// The root with its links followed.
    Root,
    /// The parent with its links followed.
    Parent,
    /// The parent lies outside the root.
    Outside,
    /// The look at what stands at the path.
    Look,
    /// A directory stands there.
    Directory,
    /// The removal itself.
    Remove,
}

/// A file that was not removed. Neither of its texts holds the path.
#[derive(Clone, PartialEq, Eq)]
pub struct GitCheckpointRemovalError {
    /// The step that failed or refused.
    pub step: GitCheckpointRemovalStep,
    /// The kind of the failure.
    pub kind: io::ErrorKind,
    /// The path that was to be removed, for the caller to show.
    pub path: String,
}

impl fmt::Debug for GitCheckpointRemovalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            step,
            kind,
            path: _,
        } = self;
        f.debug_struct("GitCheckpointRemovalError")
            .field("step", step)
            .field("kind", kind)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for GitCheckpointRemovalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let step = match self.step {
            GitCheckpointRemovalStep::Arguments => "its path or the root cannot be used",
            GitCheckpointRemovalStep::Root => "reading the repository's root",
            GitCheckpointRemovalStep::Parent => "reading its directory",
            GitCheckpointRemovalStep::Outside => "it lies outside the repository",
            GitCheckpointRemovalStep::Look => "reading what stands there",
            GitCheckpointRemovalStep::Directory => "a directory stands there",
            GitCheckpointRemovalStep::Remove => "removing it",
        };
        write!(
            f,
            "A file of the checkpoint was not removed: {step} ({})",
            self.kind
        )
    }
}

impl std::error::Error for GitCheckpointRemovalError {}

/// Whether every segment of a path is a name: none empty, none `.` or `..`.
fn is_plain(path: &str) -> bool {
    path.split('/')
        .all(|segment| !matches!(segment, "" | "." | ".."))
}

/// The absolute path of a path of the repository; `None` where the path is not plain or the root is
/// not absolute.
pub fn to_absolute_path(repo_root: &str, repo_relative_path: &str) -> Option<String> {
    (posix_path::is_absolute(repo_root) && is_plain(repo_relative_path))
        .then(|| posix_path::resolve(repo_root, &[repo_relative_path]))
}

/// The pathspec of a workspace: its place in the repository.
pub fn get_workspace_pathspec(workspace_in_repo_path: &str) -> String {
    workspace_in_repo_path.to_string()
}

/// The ref that keeps a checkpoint of a workspace.
pub fn get_checkpoint_ref_name(workspace_path: &str, checkpoint_id: &str) -> String {
    let workspace_hash = get_workspace_hash(workspace_path, None);
    format!("refs/polybius/checkpoints/{workspace_hash}/{checkpoint_id}")
}

/// The records of an output under `-z`; empty ones are skipped.
fn records(stdout: &str) -> impl Iterator<Item = &str> {
    stdout.split('\0').filter(|record| !record.is_empty())
}

/// The output of `diff --name-status -z`. An entry that is cut short is left out.
pub fn parse_name_status(stdout: &str) -> Vec<GitCheckpointNameStatusEntry> {
    let mut records = records(stdout);
    let mut entries = Vec::new();
    while let Some(status) = records.next() {
        let (kind, has_original) = match status.as_bytes().first() {
            Some(b'A') => (GitChangeKind::Added, false),
            Some(b'D') => (GitChangeKind::Deleted, false),
            Some(b'R') => (GitChangeKind::Renamed, true),
            Some(b'C') => (GitChangeKind::Added, true),
            _ => (GitChangeKind::Modified, false),
        };
        let original_path = if has_original { records.next() } else { None };
        let Some(path) = records.next() else {
            break;
        };
        entries.push(GitCheckpointNameStatusEntry {
            kind,
            path: path.to_string(),
            original_path: original_path
                .filter(|_| kind == GitChangeKind::Renamed)
                .map(str::to_string),
        });
    }
    entries
}

/// A count of lines: the digits in front, 0 for `-`, for no number and for a negative one.
fn line_count(field: &str) -> u64 {
    parse_int(field, 10) as u64
}

/// The output of `diff --numstat -z`: the changed lines by path, for a rename by both of its paths.
pub fn parse_numstat(stdout: &str) -> HashMap<String, GitCheckpointLineStat> {
    let mut records = records(stdout);
    let mut stats = HashMap::new();
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let stat = GitCheckpointLineStat {
            added: line_count(added),
            removed: line_count(removed),
        };
        if !path.is_empty() {
            stats.insert(path.to_string(), stat);
            continue;
        }
        let (Some(original_path), Some(path)) = (records.next(), records.next()) else {
            break;
        };
        stats.insert(path.to_string(), stat);
        stats.insert(original_path.to_string(), stat);
    }
    stats
}

/// The output of `ls-tree -z`: the entries by path.
pub fn parse_ls_tree(stdout: &str) -> HashMap<String, GitTreeEntry> {
    records(stdout)
        .filter_map(|record| {
            let (header, path) = record.split_once('\t')?;
            let mut fields = header.split(' ').map(str::to_string);
            let entry = GitTreeEntry {
                mode: fields.next()?,
                type_: fields.next()?,
                object_id: fields.next()?,
                path: path.to_string(),
            };
            Some((path.to_string(), entry))
        })
        .collect()
}

/// The diff of two checkpoints: each file with its paths and its changed lines. Refused whole where
/// one path has no absolute path.
pub fn merge_checkpoint_diff(
    params: MergeCheckpointDiffParams<'_>,
) -> Result<GitCheckpointDiff, GitCheckpointPathsError> {
    let mut refused = 0;
    let mut absolute = |path: &str| {
        to_absolute_path(params.repo_root, path).unwrap_or_else(|| {
            refused += 1;
            String::new()
        })
    };
    let files = params
        .name_status_entries
        .iter()
        .map(|entry| {
            let original = entry.original_path.as_deref();
            let stat = params
                .numstat
                .get(&entry.path)
                .or_else(|| params.numstat.get(original?))
                .copied()
                .unwrap_or_default();
            GitCheckpointFileDiff {
                path: absolute(&entry.path),
                repo_relative_path: entry.path.clone(),
                workspace_relative_path: to_workspace_relative_git_path(
                    &entry.path,
                    params.workspace_in_repo_path,
                ),
                original_path: original.map_or(Maybe::Null, |path| Maybe::Value(absolute(path))),
                kind: entry.kind,
                added: stat.added,
                removed: stat.removed,
            }
        })
        .collect();
    if refused > 0 {
        return Err(GitCheckpointPathsError { count: refused });
    }
    Ok(GitCheckpointDiff {
        from_checkpoint_id: params.from_checkpoint_id.to_string(),
        to_checkpoint_id: params.to_checkpoint_id.to_string(),
        files,
    })
}

/// Every path that a diff touches, once, in the order of its files: the path in the repository, and
/// for a rename its ABSOLUTE old path, which [`normalize_affected_repo_path`] makes relative.
pub fn build_affected_repo_paths(files: &[GitCheckpointFileDiff]) -> Vec<String> {
    let mut seen = HashSet::new();
    files
        .iter()
        .flat_map(|file| {
            let original = file.original_path.value_ref();
            [
                Some(&file.repo_relative_path),
                original.filter(|path| !path.is_empty()),
            ]
        })
        .flatten()
        .filter(|path| seen.insert(path.as_str()))
        .cloned()
        .collect()
}

/// The environment of a command that writes a checkpoint: an index of its own and this program as
/// the author.
pub fn build_checkpoint_env(temp_index_path: &str) -> BTreeMap<String, String> {
    const NAME: &str = "Polybius Checkpoint";
    const EMAIL: &str = "checkpoint@polybius.local";
    [
        ("GIT_INDEX_FILE", temp_index_path),
        ("GIT_AUTHOR_NAME", NAME),
        ("GIT_AUTHOR_EMAIL", EMAIL),
        ("GIT_COMMITTER_NAME", NAME),
        ("GIT_COMMITTER_EMAIL", EMAIL),
    ]
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .into()
}

/// Whether a look at a path says that nothing stands there.
fn is_absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Removes ONE file or ONE link of the repository at `repo_root`; an absent one is no failure. A
/// link is not followed, a directory is refused, and so is a path whose parent leads out of the
/// repository.
pub fn remove_file_if_exists(repo_root: &str, path: &str) -> Result<(), GitCheckpointRemovalError> {
    let failed = |step, kind| GitCheckpointRemovalError {
        step,
        kind,
        path: path.to_string(),
    };
    let segments = path.strip_prefix('/').filter(|path| is_plain(path));
    let (true, Some((parent, name))) = (
        posix_path::is_absolute(repo_root),
        segments.and(path.rsplit_once('/')),
    ) else {
        return Err(failed(
            GitCheckpointRemovalStep::Arguments,
            io::ErrorKind::InvalidInput,
        ));
    };

    let root = fs::canonicalize(repo_root)
        .map_err(|error| failed(GitCheckpointRemovalStep::Root, error.kind()))?;
    let parent = match fs::canonicalize(Path::new("/").join(parent)) {
        Ok(parent) => parent,
        Err(error) if is_absent(&error) => return Ok(()),
        Err(error) => return Err(failed(GitCheckpointRemovalStep::Parent, error.kind())),
    };
    if !parent.starts_with(&root) {
        return Err(failed(
            GitCheckpointRemovalStep::Outside,
            io::ErrorKind::InvalidInput,
        ));
    }

    let target = parent.join(name);
    match fs::symlink_metadata(&target) {
        Ok(found) if found.is_dir() => {
            return Err(failed(
                GitCheckpointRemovalStep::Directory,
                io::ErrorKind::IsADirectory,
            ));
        }
        Ok(_) => {}
        Err(error) if is_absent(&error) => return Ok(()),
        Err(error) => return Err(failed(GitCheckpointRemovalStep::Look, error.kind())),
    }
    match fs::remove_file(&target) {
        Err(error) if !is_absent(&error) => {
            Err(failed(GitCheckpointRemovalStep::Remove, error.kind()))
        }
        _ => Ok(()),
    }
}

/// A path as the repository names it: an absolute one without a leading root, any other as it is.
/// The root itself becomes the empty text.
pub fn normalize_affected_repo_path(repo_root: &str, path: &str) -> String {
    let below = path
        .strip_prefix(repo_root.trim_end_matches('/'))
        .filter(|_| posix_path::is_absolute(path));
    match below {
        Some("") => String::new(),
        Some(rest) => rest.strip_prefix('/').unwrap_or(path).to_string(),
        None => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/checkpoint_helpers_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of kind {kind}");
        rows
    }

    fn text<'a>(row: &'a Value, field: &str) -> &'a str {
        row[field].as_str().expect("a text")
    }

    /// Every backslash turned, as the original does it: in the keys and in the texts.
    fn turned(value: &Value) -> Value {
        match value {
            Value::String(text) => json!(text.replace('\\', "/")),
            Value::Array(list) => list.iter().map(turned).collect(),
            Value::Object(members) => members
                .iter()
                .map(|(key, value)| (key.replace('\\', "/"), turned(value)))
                .collect::<serde_json::Map<_, _>>()
                .into(),
            other => other.clone(),
        }
    }

    /// The first five of what differs, and how many.
    fn assert_none(wrong: &[String]) {
        assert!(
            wrong.is_empty(),
            "{} wrong, the first: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }

    fn entries_json(entries: &[GitCheckpointNameStatusEntry]) -> Value {
        entries
            .iter()
            .map(|entry| {
                json!({
                    "kind": entry.kind, "originalPath": entry.original_path, "path": entry.path,
                })
            })
            .collect()
    }

    fn stats_json(stats: &HashMap<String, GitCheckpointLineStat>) -> Value {
        let members: serde_json::Map<_, _> = stats
            .iter()
            .map(|(path, stat)| {
                let stat = json!({ "added": stat.added, "removed": stat.removed });
                (path.clone(), stat)
            })
            .collect();
        members.into()
    }

    /// A map of the original, which its record holds as a list of pairs.
    fn pairs(value: &Value) -> Value {
        let members: serde_json::Map<_, _> = value
            .as_array()
            .expect("a list")
            .iter()
            .map(|pair| (pair[0].as_str().expect("a path").into(), pair[1].clone()))
            .collect();
        members.into()
    }

    #[test]
    fn changed_lines_are_read_as_the_original_reads_them() {
        let (mut wrong, mut negative, mut backslashes) = (Vec::new(), 0, 0);
        for row in rows("numstat", 92) {
            let stdout = text(&row, "stdout");
            let got = stats_json(&parse_numstat(stdout));
            let mut expected = pairs(&row["value"]);
            for stat in expected.as_object_mut().expect("a map").values_mut() {
                for side in ["added", "removed"] {
                    if stat[side] == -5 {
                        stat[side] = json!(0);
                        negative += 1;
                    }
                }
            }
            backslashes += usize::from(got != turned(&got));
            if turned(&got) != expected {
                wrong.push(format!("{stdout:?}: {got}"));
            }
        }
        assert_none(&wrong);
        assert_eq!((negative, backslashes), (2, 8));
    }

    #[test]
    fn a_tree_is_read_as_the_original_reads_it() {
        let (mut wrong, mut backslashes) = (Vec::new(), 0);
        for row in rows("ls-tree", 37) {
            let stdout = text(&row, "stdout");
            let members: serde_json::Map<_, _> = parse_ls_tree(stdout)
                .into_iter()
                .map(|(path, entry)| {
                    let entry = json!({
                        "mode": entry.mode, "type": entry.type_,
                        "objectId": entry.object_id, "path": entry.path,
                    });
                    (path, entry)
                })
                .collect();
            let got = Value::Object(members);
            backslashes += usize::from(got != turned(&got));
            if turned(&got) != pairs(&row["value"]) {
                wrong.push(format!("{stdout:?}: {got}"));
            }
        }
        assert_none(&wrong);
        assert_eq!(backslashes, 4);
    }

    #[test]
    fn an_absolute_path_never_leaves_the_repository() {
        let not_plain = [
            "", ".", "..", "./a", "/a", "a//b", "a/", "../up", "a/../b", "a/./b", "a/..",
        ];
        let (mut wrong, mut refused) = (Vec::new(), 0);
        for row in rows("absolute", 146) {
            let (root, path) = (text(&row, "root"), text(&row, "path"));
            let got = to_absolute_path(root, path);
            let expected = if not_plain.contains(&path) {
                refused += 1;
                None
            } else if path.contains('\\') {
                let root = if root == "/a/../repo" { "/repo" } else { root };
                Some(format!("{}/{path}", root.trim_end_matches('/')))
            } else {
                Some(text(&row, "value").to_string())
            };
            if got != expected {
                wrong.push(format!("{root:?} {path:?}: {got:?}"));
            }
        }
        if to_absolute_path("repo", "a").is_some() {
            wrong.push("a root that is not absolute".to_string());
        }
        assert_none(&wrong);
        assert_eq!(refused, 60);
    }

    #[test]
    fn only_a_leading_root_is_cut() {
        let mut wrong = Vec::new();
        for row in rows("affected", 109) {
            let (root, path) = (text(&row, "root"), text(&row, "path"));
            let got = normalize_affected_repo_path(root, path);
            let right = match (root, path) {
                ("/repo", "/repo") => got.is_empty(),
                ("/repo", "/x/repo/y") => got == path && row["value"] == "/xy",
                ("/repo", _) => got.replace('\\', "/") == row["value"],
                ("/repo/", _) => got == normalize_affected_repo_path("/repo", path),
                _ => got == path.strip_prefix('/').unwrap_or(path),
            };
            if !right {
                wrong.push(format!("{root:?} {path:?}: {got:?}"));
            }
        }
        if normalize_affected_repo_path("/repo", "/repo/a\\b") != "a\\b" {
            wrong.push("a backslash".to_string());
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_diff_is_joined_as_the_original_joins_it_or_refused_whole() {
        let mut wrong = Vec::new();
        for row in rows("merge", 26) {
            let status = text(&row, "status");
            let got = merge_checkpoint_diff(MergeCheckpointDiffParams {
                repo_root: text(&row, "root"),
                workspace_in_repo_path: text(&row, "workspace"),
                from_checkpoint_id: "from-1",
                to_checkpoint_id: "to-2",
                name_status_entries: &parse_name_status(status),
                numstat: &parse_numstat(text(&row, "stats")),
            });
            if status.contains("../up") {
                if got != Err(GitCheckpointPathsError { count: 1 }) {
                    wrong.push(format!("{status:?} is not refused"));
                }
                continue;
            }
            let Ok(got) = got else {
                wrong.push(format!("{status:?} is refused"));
                continue;
            };
            let affected = turned(&json!(build_affected_repo_paths(&got.files)));
            let got = turned(&serde_json::to_value(&got).expect("a diff is JSON"));
            let (mut diff, mut paths) = (row["value"].clone(), row["affected"].clone());
            if status.starts_with('C') {
                diff["files"][0]["kind"] = json!("added");
                diff["files"][0]["originalPath"] = Value::Null;
                assert_eq!(paths, json!(["copy", "/repo/kept"]), "the original's side");
                paths = json!(["copy"]);
            }
            if got != diff || affected != paths {
                wrong.push(format!("{status:?}: {got} {affected}"));
            }
        }
        assert_none(&wrong);
        let refusal = GitCheckpointPathsError { count: 3 }.to_string();
        assert!(refusal.contains(" 3 of its paths"), "the count");
    }

    #[test]
    fn what_goes_into_a_repository_carries_the_name_of_this_program() {
        let mut wrong = Vec::new();
        for row in rows("ref", 5) {
            let got = get_checkpoint_ref_name(text(&row, "workspace"), text(&row, "id"));
            let original = text(&row, "value");
            if original.replacen("refs/zcode/", "refs/polybius/", 1) != got || original == got {
                wrong.push(format!("{original}: {got}"));
            }
        }
        for row in rows("env", 2) {
            let mut expected = row["value"].clone();
            for role in ["AUTHOR", "COMMITTER"] {
                let (name, email) = (format!("GIT_{role}_NAME"), format!("GIT_{role}_EMAIL"));
                assert_eq!(expected[&name], "ZCode Checkpoint");
                assert_eq!(expected[&email], "checkpoint@zcode.local");
                expected[&name] = json!("Polybius Checkpoint");
                expected[&email] = json!("checkpoint@polybius.local");
            }
            if json!(build_checkpoint_env(text(&row, "index"))) != expected {
                wrong.push("an environment".to_string());
            }
        }
        for row in rows("pathspec", 6) {
            let path = text(&row, "path");
            if get_workspace_pathspec(path) != row["value"] {
                wrong.push(format!("the pathspec of {path:?}"));
            }
        }
        assert_none(&wrong);
    }

    /// A directory beside the test executable, gone with the test: `repo` with `dir/kept`, and
    /// `repo-2` beside it with `kept`, which no removal may reach.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable")
                .with_file_name(format!("checkpoint-removal-{name}-{}", std::process::id()));
            fs::create_dir_all(path.join("repo/dir")).expect("made");
            fs::create_dir(path.join("repo-2")).expect("made");
            fs::write(path.join("repo/dir/kept"), "kept").expect("written");
            fs::write(path.join("repo-2/kept"), "kept").expect("written");
            Scratch(path)
        }

        fn at(&self, path: &str) -> String {
            let path = self.0.join(path);
            path.to_str().expect("a text").to_string()
        }

        fn stands(&self, path: &str) -> bool {
            fs::symlink_metadata(self.0.join(path)).is_ok()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn one_file_or_one_link_is_removed_and_nothing_behind_it() {
        let scratch = Scratch::new("removes");
        let root = scratch.at("repo");
        fs::write(scratch.0.join("repo/file"), "x").expect("written");
        fs::write(scratch.0.join("repo/dir/inner"), "x").expect("written");
        fs::write(scratch.0.join("repo/dir/other"), "x").expect("written");
        symlink("dir/kept", scratch.0.join("repo/to-file")).expect("linked");
        symlink("../repo-2", scratch.0.join("repo/to-directory")).expect("linked");
        symlink("nowhere", scratch.0.join("repo/dangling")).expect("linked");
        symlink("dir", scratch.0.join("repo/inside")).expect("linked");
        symlink("repo", scratch.0.join("root-link")).expect("linked");

        let mut wrong = Vec::new();
        for (root, path, gone) in [
            (&root, "repo/file", "repo/file"),
            (&root, "repo/to-file", "repo/to-file"),
            (&root, "repo/to-directory", "repo/to-directory"),
            (&root, "repo/dangling", "repo/dangling"),
            (&root, "repo/inside/inner", "repo/dir/inner"),
            (
                &scratch.at("root-link"),
                "root-link/dir/other",
                "repo/dir/other",
            ),
            (&root, "repo/absent", "repo/absent"),
            (&root, "repo/absent/x", "repo/absent"),
            (&root, "repo/dir/kept/x", "repo/dir/kept/x"),
        ] {
            let answer = remove_file_if_exists(root, &scratch.at(path));
            if let Err(error) = answer {
                wrong.push(format!("{path}: {:?} {:?}", error.step, error.kind));
            }
            if scratch.stands(gone) {
                wrong.push(format!("{path}: {gone} still stands"));
            }
        }
        for kept in ["repo/dir/kept", "repo-2/kept"] {
            if !scratch.stands(kept) {
                wrong.push(format!("{kept} is gone"));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_directory_and_a_path_outside_are_refused_and_stay() {
        use GitCheckpointRemovalStep::{Arguments, Directory, Outside, Root};

        let scratch = Scratch::new("refuses");
        let root = scratch.at("repo");
        symlink("../repo-2", scratch.0.join("repo/out")).expect("linked");
        let mut wrong = Vec::new();
        for (root, path, step) in [
            (root.clone(), scratch.at("repo/dir"), Directory),
            (root.clone(), scratch.at("repo/out/kept"), Outside),
            (root.clone(), scratch.at("repo-2/kept"), Outside),
            (root.clone(), root.clone(), Outside),
            (root.clone(), scratch.at("repo/../repo-2/kept"), Arguments),
            (root.clone(), scratch.at("repo/dir/kept/"), Arguments),
            (root.clone(), "dir/kept".to_string(), Arguments),
            ("repo".to_string(), scratch.at("repo/dir/kept"), Arguments),
            (scratch.at("absent"), scratch.at("absent/x"), Root),
        ] {
            let name = path.strip_prefix(&scratch.at("")).unwrap_or(&path);
            match remove_file_if_exists(&root, &path) {
                Ok(()) => wrong.push(format!("{name}: not refused")),
                Err(error) => {
                    if error.step != step || error.path != path {
                        wrong.push(format!("{name}: refused at {:?}", error.step));
                    }
                    if format!("{error} {error:?}").contains(&path) {
                        wrong.push(format!("{name}: the error's text holds the path"));
                    }
                }
            }
        }
        for kept in ["repo/dir/kept", "repo-2/kept", "repo/out"] {
            if !scratch.stands(kept) {
                wrong.push(format!("{kept} is gone"));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn names_and_statuses_are_read_as_the_original_reads_them() {
        let (mut wrong, mut copies, mut backslashes) = (Vec::new(), 0, 0);
        for row in rows("name-status", 127) {
            let stdout = text(&row, "stdout");
            let got = entries_json(&parse_name_status(stdout));
            let mut expected = row["value"].clone();
            if stdout.starts_with('C') && expected[0]["kind"] == "renamed" {
                expected[0]["kind"] = json!("added");
                expected[0]["originalPath"] = Value::Null;
                copies += 1;
            }
            backslashes += usize::from(got != turned(&got));
            if turned(&got) != expected {
                wrong.push(format!("{stdout:?}: {got}"));
            }
        }
        assert_none(&wrong);
        assert_eq!((copies, backslashes), (25, 12));
        let kept = parse_name_status("D\0a\\b\0");
        assert_eq!(kept[0].path, "a\\b");
    }
}
