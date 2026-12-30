//! IT READS THE SESSIONS OF ANOTHER PROGRAM AND WRITES A COPY OF ONE INTO THIS PROGRAM'S DATA ROOT;
//! A COPY THAT STANDS THERE IS OVERWRITTEN. It removes nothing of a user.
//!
//! Port of `packages/services/src/session/claude-native/claudeNativeSessionImportRepo.ts` (298
//! lines): the sessions of another command line that can be imported, one of them by its id, and the
//! copy of its file. Not ported: the lower case of win32 (line 18). The one instance of line 298 is
//! for whoever builds the services.
//!
//! NOTHING IN THIS FILE ASKS THE PROCESS. THE CALLER OWES the homes ([`native_session_homes`] makes
//! the list from the system's home, the variable HOME and the data base directory), the app config
//! directory, the working directory (a relative workspace path is resolved against it), the offset
//! of the zone (claude_native_session_head_parser.rs) and the logger. The original asks for them at
//! every call, the port once.
//!
//! WHERE A PATH IS JOINED: `<home>/.claude/projects` in `new`; a name that the system listed in
//! `walk`; the copy's place in `copy_session_file_to_workspace`, behind `relative_projects_path`.
//! WHERE A FILE IS OPENED: the head reader of session_history_jsonl.rs and `read_source`. WHERE A
//! BYTE IS WRITTEN: `zc_libs::fsx::atomic_write_text`, called once.
//!
//! THE WALK goes through every directory but subagents, worktree and worktrees, in any case, and
//! follows no link below the root. A directory that cannot be read counts as empty, in silence, as
//! in the original. NO BOUND, as in the original, on the number of files, on the depth or on a line:
//! 16 RECORDS OF A FILE ARE READ, AND ONE LINE CAN BE AS LONG AS ITS FILE. The token is asked before
//! each directory and each file, and by the reader at each block.
//!
//! WHILE A SESSION IS COPIED THE WHOLE OF IT LIES IN MEMORY; the original streams it.
//!
//! RECORDED DEVIATIONS, each beside the original's side in the rows:
//! - THE SOURCE OF A COPY IS JUDGED BEFORE ANYTHING IS OPENED: by its text it lies below
//!   `<home>/.claude/projects/` of a home that was handed in, and every part behind that is a plain
//!   name (not empty, not `.` or `..`, no NUL). The original copies any file whose path holds
//!   `/projects/`, and joins what follows it raw: with `..` its copy leaves the workspace's directory
//!   (rows `copy-refused`). A LINK IN A DIRECTORY ABOVE THE FILE IS NOT SEEN HERE: a debt of
//!   claudeNativeSessionImportService.ts, the caller.
//! - A HOME THAT IS NO ABSOLUTE PATH IS LEFT OUT, in `new`, for the walk and for the judging of a
//!   copy's source alike. The original would read it against the working directory of the process,
//!   where a workspace's own `.claude/projects` would pass for a user's sessions: read, no row.
//! - The source is opened without waiting and without following a link at its last name, and is a
//!   regular file by its handle.
//! - The copy is flushed, its temporary name has the port's form, and stale temporary files of the
//!   same target are swept (fsx.rs). A write that fails leaves no temporary file; the original's
//!   stays (row `the rename is refused`).
//! - THE COPY HAS THE LOWER NINE PERMISSION BITS OF THE SOURCE, less the umask. That the set-id and
//!   sticky bits are dropped is the port's own. The original's mode: read, not probed (copyFile sets
//!   the source's).
//! - NO LOG LINE AND NO ERROR HOLDS A PATH, AN ID, A TITLE OR ANOTHER ERROR'S TEXT. The original's
//!   warnings name the file or the session, its closing line the workspace, its error the source.
//! - A token that fires ends a scan or a find as a cancellation, without a warning. The copy asks it
//!   before the source is opened and before the write, never behind it. The original has none.
//! - A name that is not UTF-8 is passed over. The original's side is read, not probed: it takes the
//!   name with loss and finds no file.
//!
//! A head line that is JSON and no object counts as a record without members; null fails its file,
//! as a broken line does. A side chain in front of a null ends as a side chain, without a warning:
//! READ, NO ROW.
//!
//! NO DEBUG on the parameters, the options, the repo and [`CopiedSessionFile`]: they hold a user's
//! paths. NO CALLER PUTS A CANDIDATE INTO A LOG LINE: its title is what a user typed, and its type
//! in zc-shared derives a debug text.
//!
//! No lock and no thread.
//!
//! Proven by lanes/t26/session_import_repo_probe.out (84 cases) and session_import_repo_more_probe.out
//! (18 cases), node 26.15.0; 24.14.0, which the original pins, is not measured. NOT TESTED: a pipe in
//! the place of a source.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_libs::fsx::{AtomicWriteOptions, FsxError, atomic_write_text, io_error_code};
use zc_libs::posix_path;
use zc_rt::{CancelReason, CancelToken};
use zc_shared::errors::SharedError;
use zc_shared::zcode_task_types::{
    ZCodeImportSessionSourceProvider, ZCodeImportableSessionCandidate,
};

use crate::logger::service_logger::ServiceLogger;
use crate::paths::get_workspace_hash;
use crate::session::claude_native::claude_native_session_head_parser::{
    ClaudeNativeSessionHeadInfo, extract_claude_native_session_head_info,
    has_claude_native_sidechain_marker,
};
use crate::session::claude_native::json_line_record::JsonLineRecord;
use crate::session::claude_native::session_history_jsonl::read_json_lines_file_head;

/// The directories of a project that hold no session of the user's own.
const SKIPPED_DIRECTORIES: [&str; 3] = ["subagents", "worktree", "worktrees"];

/// How many records of a file are read.
const HEAD_RECORDS: usize = 16;

/// The ending of a session's file.
const SESSION_ENDING: &str = ".jsonl";

/// What the repo is built from. No `Debug`: a user's paths.
pub struct ClaudeNativeSessionImportRepoOptions {
    /// The homes whose `.claude/projects` is read.
    pub homes: Vec<String>,
    /// The app config directory of this program: the copies lie below it.
    pub app_config_dir: String,
    /// The working directory.
    pub cwd: String,
    /// The zone's offset east of UTC, for a wall-clock reading in milliseconds.
    pub local_offset_ms: Arc<dyn Fn(i64) -> i64 + Send + Sync>,
    /// The log.
    pub logger: ServiceLogger,
}

/// The parameters of a scan. No `Debug`: a user's path.
#[derive(Clone, Default)]
pub struct ScanImportableSessionsParams {
    /// Only sessions of this workspace; an empty text means all.
    pub workspace_path: Option<String>,
    /// Only files changed at this time or later, in milliseconds; 0 means all.
    pub modified_since: Option<i64>,
    /// At most so many; 0 and less mean all.
    pub limit: Option<i64>,
}

/// The parameters of a find. No `Debug`: a user's path.
#[derive(Clone, Default)]
pub struct FindImportableSessionParams {
    /// Only a session of this workspace; an empty text means any.
    pub workspace_path: Option<String>,
    /// The session: the name of its file without the ending.
    pub session_id: String,
}

/// The parameters of a copy. No `Debug`: a user's paths.
#[derive(Clone, Default)]
pub struct CopySessionFileParams {
    /// The workspace that the copy belongs to.
    pub workspace_path: String,
    /// The workspace's identity, where it has one.
    pub workspace_identity: Option<String>,
    /// The file, as a candidate names it.
    pub source_path: String,
}

/// Where a copy lies. No `Debug`: a path.
#[derive(Clone, PartialEq, Eq)]
pub struct CopiedSessionFile {
    /// The copy.
    pub output_path: String,
    /// The copy, when nothing stood in its place before.
    pub created_output_paths: Vec<String>,
}

/// Why a session was not copied. No text of it holds a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopySessionFileError {
    /// The source does not lie, by its text, where a session lies.
    InvalidSourcePath,
    /// The source cannot be opened or read.
    ReadSource {
        /// The system's code.
        code: Option<&'static str>,
    },
    /// The source is a directory, a pipe or a device.
    SourceNotRegular,
    /// The copy cannot be written.
    WriteCopy {
        /// The system's code.
        code: Option<&'static str>,
    },
    /// The token fired before the write.
    Cancelled(CancelReason),
}

impl fmt::Display for CopySessionFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            // The original's line 123 up to its colon: the path of a native session is not valid.
            Self::InvalidSourcePath => {
                "[claude-native] Claude \u{539f}\u{751f} session \u{8def}\u{5f84}\u{975e}\u{6cd5}:"
            }
            Self::ReadSource { .. } => "[claude-native] session copy failed: read source",
            Self::SourceNotRegular => {
                "[claude-native] session copy failed: source is not a regular file"
            }
            Self::WriteCopy { .. } => "[claude-native] session copy failed: write copy",
            Self::Cancelled(_) => "[claude-native] session copy cancelled",
        };
        f.write_str(what)
    }
}

impl std::error::Error for CopySessionFileError {}

/// The homes that can hold native sessions, each once: the system's, the trimmed variable HOME and
/// the data base directory.
pub fn native_session_homes(
    home_dir: &str,
    env_home: Option<&str>,
    data_base_dir: &str,
) -> Vec<String> {
    let mut homes = vec![home_dir];
    let env_home = env_home.map(|home| home.trim_matches(is_js_whitespace));
    for home in env_home.into_iter().chain([data_base_dir]) {
        if !home.is_empty() && !homes.contains(&home) {
            homes.push(home);
        }
    }
    homes.into_iter().map(str::to_owned).collect()
}

/// What stands below a directory: a name that is a text, and what it is itself, not its target.
struct Entry {
    path: String,
    name: String,
    is_directory: bool,
    is_file: bool,
}

/// The entries of a directory in the system's order; none when it cannot be read to its end.
fn list(directory: &str) -> Vec<Entry> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let listed: io::Result<Vec<Option<Entry>>> = entries
        .map(|entry| {
            let entry = entry?;
            let kind = entry.file_type().ok();
            Ok(entry.file_name().into_string().ok().map(|name| Entry {
                path: format!("{directory}/{name}"),
                name,
                is_directory: kind.is_some_and(|kind| kind.is_dir()),
                is_file: kind.is_some_and(|kind| kind.is_file()),
            }))
        })
        .collect();
    listed.unwrap_or_default().into_iter().flatten().collect()
}

/// Hands every plain file below `root` to `found`, each directory's entries in their order and what
/// lies below an entry before the next one, until `found` answers true.
fn walk(
    root: &str,
    cancel: &CancelToken,
    mut found: impl FnMut(Entry) -> bool,
) -> Result<(), SharedError> {
    cancel.check()?;
    let mut open = vec![list(root).into_iter()];
    while let Some(entries) = open.last_mut() {
        let Some(entry) = entries.next() else {
            open.pop();
            continue;
        };
        if entry.is_directory {
            if !SKIPPED_DIRECTORIES.contains(&entry.name.to_lowercase().as_str()) {
                cancel.check()?;
                open.push(list(&entry.path).into_iter());
            }
        } else if entry.is_file && found(entry) {
            return Ok(());
        }
    }
    Ok(())
}

/// When a file was changed, in milliseconds. Node adds the two parts as floats and the original cuts
/// the sum, so the last nanoseconds of a millisecond can count as the next one here too.
fn updated_at_ms(meta: &fs::Metadata) -> i64 {
    (meta.mtime() as f64 * 1000.0 + meta.mtime_nsec() as f64 / 1e6) as i64
}

/// Whether every part of a relative path is a plain name, so that a join stays below its directory.
fn is_plain(relative: &str) -> bool {
    !relative.contains('\0')
        && relative
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."))
}

/// The content of a session's file and its permission bits.
fn read_source(path: &str) -> Result<(Vec<u8>, u32), CopySessionFileError> {
    let read_error = |error: io::Error| CopySessionFileError::ReadSource {
        code: io_error_code(&error),
    };
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(read_error)?;
    let meta = file.metadata().map_err(read_error)?;
    if !meta.is_file() {
        return Err(CopySessionFileError::SourceNotRegular);
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(read_error)?;
    Ok((bytes, meta.mode() & 0o777))
}

/// What the head of a file says.
enum Head {
    /// A session, with the workspace it belongs to.
    Session(String, ClaudeNativeSessionHeadInfo),
    /// A part of another session.
    SideChain,
    /// No workspace is named.
    NoWorkspace,
}

/// `ClaudeNativeSessionImportRepo`. No `Debug`: a user's paths.
pub struct ClaudeNativeSessionImportRepo {
    /// `<home>/.claude/projects` of each home.
    roots: Vec<String>,
    options: ClaudeNativeSessionImportRepoOptions,
}

impl ClaudeNativeSessionImportRepo {
    /// The repo over the homes of `options` that are absolute paths.
    pub fn new(options: ClaudeNativeSessionImportRepoOptions) -> Self {
        let roots = options
            .homes
            .iter()
            .filter(|home| home.starts_with('/'))
            .map(|home| posix_path::join(&[home, ".claude", "projects"]))
            .collect();
        ClaudeNativeSessionImportRepo { roots, options }
    }

    fn comparable(&self, path: &str) -> String {
        posix_path::normalize(&posix_path::resolve(&self.options.cwd, &[path]))
    }

    /// The workspace that is asked for, as it is compared.
    fn workspace_key(&self, path: Option<&str>) -> Option<String> {
        path.filter(|path| !path.is_empty())
            .map(|path| self.comparable(path))
    }

    /// Whether the workspace is a short-lived worktree of the other program.
    fn is_worktree(&self, path: &str) -> bool {
        let path = self.comparable(path).replace('\\', "/").to_lowercase();
        let segments: Vec<&str> = path.split('/').collect();
        segments
            .windows(2)
            .any(|pair| pair[0] == ".claude" && matches!(pair[1], "worktree" | "worktrees"))
    }

    fn read_head(&self, path: &str, cancel: &CancelToken) -> Result<Head, SharedError> {
        let records = read_json_lines_file_head(path, HEAD_RECORDS, cancel)?;
        let null_at = records.iter().position(Value::is_null);
        let records: Vec<JsonLineRecord> = records
            .into_iter()
            .take(null_at.unwrap_or(HEAD_RECORDS))
            .map(|record| match record {
                Value::Object(record) => record,
                _ => JsonLineRecord::new(),
            })
            .collect();
        if has_claude_native_sidechain_marker(&records) {
            return Ok(Head::SideChain);
        }
        if null_at.is_some() {
            return Err(SharedError::message(
                "[claude-native] a line of the head is null",
            ));
        }
        let info =
            extract_claude_native_session_head_info(&records, &*self.options.local_offset_ms);
        Ok(match info.workspace_path.clone() {
            Some(workspace) if !workspace.is_empty() => Head::Session(workspace, info),
            _ => Head::NoWorkspace,
        })
    }

    /// The warning of a file that is passed over: the step alone, and a cancellation goes on.
    fn passed_over(&self, step: &str, error: SharedError) -> Result<(), SharedError> {
        if error.is_cancelled() {
            return Err(error);
        }
        self.options.logger.warn(None, &[step]);
        Ok(())
    }

    /// The sessions that can be imported, the one changed last first.
    pub fn scan_importable_sessions(
        &self,
        params: &ScanImportableSessionsParams,
        cancel: &CancelToken,
    ) -> Result<Vec<ZCodeImportableSessionCandidate>, SharedError> {
        let workspace_key = self.workspace_key(params.workspace_path.as_deref());
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for root in &self.roots {
            walk(root, cancel, |entry| {
                if entry.name.ends_with(SESSION_ENDING) && seen.insert(entry.path.clone()) {
                    files.push(entry.path);
                }
                false
            })?;
        }
        let file_count = files.len();
        let mut candidates = Vec::new();
        for path in files {
            cancel.check()?;
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let updated_at = updated_at_ms(&meta);
            let since = params.modified_since.filter(|since| *since != 0);
            if since.is_some_and(|since| updated_at < since) {
                continue;
            }
            let (workspace, info) = match self.read_head(&path, cancel) {
                Ok(Head::Session(workspace, info)) => (workspace, info),
                Ok(Head::SideChain | Head::NoWorkspace) => continue,
                Err(error) => {
                    // The original's line 191 in front of its path: a scan has failed.
                    let step = "\u{626b}\u{63cf} Claude \u{539f}\u{751f} session \u{5931}\u{8d25}";
                    self.passed_over(step, error)?;
                    continue;
                }
            };
            if self.is_worktree(&workspace)
                || workspace_key
                    .as_ref()
                    .is_some_and(|key| self.comparable(&workspace) != *key)
            {
                continue;
            }
            let session_id = posix_path::basename(&path, Some(SESSION_ENDING));
            candidates.push(candidate(session_id, workspace, path, updated_at, info));
        }
        candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.updated_at));
        if let Some(limit) = params.limit.filter(|limit| *limit > 0) {
            candidates.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        }
        let filter = if workspace_key.is_some() {
            "set"
        } else {
            "all"
        };
        // The original's line 203: the scan has ended.
        let line = format!(
            "Claude \u{539f}\u{751f} session \u{626b}\u{63cf}\u{5b8c}\u{6210} \
             workspaceFilter={filter} fileCount={file_count} candidateCount={}",
            candidates.len()
        );
        self.options.logger.info(None, &[&line]);
        Ok(candidates)
    }

    /// The session of that id: in each home the first file of its name decides. A side chain and a
    /// worktree end the search; a file without a workspace or of another one sends it on.
    pub fn find_importable_session(
        &self,
        params: &FindImportableSessionParams,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeImportableSessionCandidate>, SharedError> {
        let workspace_key = self.workspace_key(params.workspace_path.as_deref());
        let file_name = format!("{}{SESSION_ENDING}", params.session_id);
        for root in &self.roots {
            let mut found = None;
            walk(root, cancel, |entry| {
                let right = entry.name == file_name;
                if right {
                    found = Some(entry.path);
                }
                right
            })?;
            let Some(path) = found else {
                continue;
            };
            cancel.check()?;
            let read = fs::metadata(&path)
                .map_err(|_| SharedError::message("[claude-native] the file is gone"))
                .and_then(|meta| Ok((updated_at_ms(&meta), self.read_head(&path, cancel)?)));
            let (updated_at, workspace, info) = match read {
                Ok((updated_at, Head::Session(workspace, info))) => (updated_at, workspace, info),
                Ok((_, Head::SideChain)) => return Ok(None),
                Ok((_, Head::NoWorkspace)) => continue,
                Err(error) => {
                    // The original's line 256 in front of its id: a search has failed.
                    let step = "\u{67e5}\u{627e} Claude \u{539f}\u{751f} session \u{5931}\u{8d25}";
                    self.passed_over(step, error)?;
                    continue;
                }
            };
            if self.is_worktree(&workspace) {
                return Ok(None);
            }
            if workspace_key
                .as_ref()
                .is_some_and(|key| self.comparable(&workspace) != *key)
            {
                continue;
            }
            let session_id = params.session_id.clone();
            return Ok(Some(candidate(
                session_id, workspace, path, updated_at, info,
            )));
        }
        Ok(None)
    }

    /// What follows the last `/projects/` of a source that lies where a session lies.
    fn relative_projects_path<'a>(&self, source: &'a str) -> Option<&'a str> {
        let below_a_root = self.roots.iter().any(|root| {
            let below = source
                .strip_prefix(root.as_str())
                .and_then(|rest| rest.strip_prefix('/'));
            below.is_some_and(is_plain)
        });
        let (_, relative) = source.rsplit_once("/projects/")?;
        (below_a_root && is_plain(relative)).then_some(relative)
    }

    /// Copies a session's file to the place of its workspace. A COPY THAT STANDS IS OVERWRITTEN, and
    /// the whole session lies in memory meanwhile.
    pub fn copy_session_file_to_workspace(
        &self,
        params: &CopySessionFileParams,
        cancel: &CancelToken,
    ) -> Result<CopiedSessionFile, CopySessionFileError> {
        let stopped = || cancel.reason().map(CopySessionFileError::Cancelled);
        let relative = self
            .relative_projects_path(&params.source_path)
            .ok_or(CopySessionFileError::InvalidSourcePath)?;
        let hash = get_workspace_hash(&params.workspace_path, params.workspace_identity.as_deref());
        let output_path = posix_path::join(&[
            &self.options.app_config_dir,
            "agent-config",
            "claude",
            &hash,
            "projects",
            relative,
        ]);
        if let Some(stop) = stopped() {
            return Err(stop);
        }
        let (bytes, mode) = read_source(&params.source_path)?;
        let existed_before = fs::metadata(&output_path).is_ok();
        if let Some(stop) = stopped() {
            return Err(stop);
        }
        let options = AtomicWriteOptions {
            mode: Some(mode),
            use_file_lock: false,
            ..AtomicWriteOptions::default()
        };
        atomic_write_text(Path::new(&output_path), bytes, &options, cancel).map_err(|error| {
            match error {
                FsxError::Cancelled(reason) => CopySessionFileError::Cancelled(reason),
                other => CopySessionFileError::WriteCopy {
                    code: io_error_code(&io::Error::from(other)),
                },
            }
        })?;
        let created = (!existed_before).then(|| output_path.clone());
        Ok(CopiedSessionFile {
            output_path,
            created_output_paths: created.into_iter().collect(),
        })
    }
}

/// A candidate; a time of 0 and an empty title are left out, as in the original.
fn candidate(
    session_id: String,
    workspace_path: String,
    source_path: String,
    updated_at: i64,
    info: ClaudeNativeSessionHeadInfo,
) -> ZCodeImportableSessionCandidate {
    ZCodeImportableSessionCandidate {
        provider: ZCodeImportSessionSourceProvider::Claude,
        session_id,
        workspace_path,
        source_path,
        updated_at,
        created_at: info.created_at.filter(|created_at| *created_at != 0),
        preview_title: info.preview_title.filter(|title| !title.is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs::{self, File, Permissions};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, UNIX_EPOCH};

    use serde_json::Value;
    use zc_json::js_parse::js_json_parse;
    use zc_libs::posix_path;
    use zc_rt::{CancelReason, CancelToken};

    use super::{
        ClaudeNativeSessionImportRepo, ClaudeNativeSessionImportRepoOptions, CopySessionFileError,
        CopySessionFileParams, FindImportableSessionParams, ScanImportableSessionsParams,
        native_session_homes,
    };
    use crate::logger::service_logger::{
        ServiceLogSink, ServiceLoggerOptions, create_service_logger,
    };

    const RECORD: &str = include_str!("../../../../../lanes/t26/session_import_repo_probe.out");
    const MORE: &str = include_str!("../../../../../lanes/t26/session_import_repo_more_probe.out");
    const GOOD: &str = "{\"type\":\"user\",\"cwd\":\"/work/alpha\",\"message\":{\"role\":\"user\",\"content\":\"words\"}}\n";

    /// A directory beside the test executable, gone with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable")
                .with_file_name(format!("session-import-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).expect("made");
            Scratch(path)
        }

        fn root(&self) -> &str {
            self.0.to_str().expect("a path that is a text")
        }

        /// A session of the first home.
        fn session(&self, name: &str) -> String {
            format!("{}/a/.claude/projects/w/{name}", self.root())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Keeps the lines, and fires a token at the first warning where it holds one.
    #[derive(Default)]
    struct Sink {
        lines: Mutex<Vec<(&'static str, String)>>,
        fires: Option<CancelToken>,
    }

    impl Sink {
        fn keep(&self, level: &'static str, line: &str) {
            let mut lines = self.lines.lock().expect("no test panics here");
            lines.push((level, line.to_owned()));
        }

        fn taken(&self) -> Vec<(&'static str, String)> {
            std::mem::take(&mut *self.lines.lock().expect("no test panics here"))
        }
    }

    impl ServiceLogSink for Sink {
        fn log(&self, line: &str) {
            self.keep("log", line);
        }
        fn warn(&self, line: &str) {
            self.keep("warn", line);
            if let Some(token) = &self.fires {
                token.cancel(CancelReason::User);
            }
        }
        fn error(&self, line: &str) {
            self.keep("error", line);
        }
    }

    fn repo(root: &str, homes: Vec<String>, sink: &Arc<Sink>) -> ClaudeNativeSessionImportRepo {
        let sink: Arc<dyn ServiceLogSink> = Arc::<Sink>::clone(sink);
        ClaudeNativeSessionImportRepo::new(ClaudeNativeSessionImportRepoOptions {
            homes,
            app_config_dir: format!("{root}/config"),
            cwd: format!("{root}/cwd"),
            local_offset_ms: Arc::new(|_| 0),
            logger: create_service_logger(
                "claude-native-import",
                ServiceLoggerOptions {
                    sink: Some(sink),
                    ..ServiceLoggerOptions::default()
                },
            ),
        })
    }

    fn put(path: &str, text: &str) {
        fs::create_dir_all(Path::new(path).parent().expect("a parent")).expect("made");
        fs::write(path, text).expect("written");
    }

    /// Makes one entry of a row. What would lie outside `root` is not made.
    fn make(root: &str, entry: &Value) {
        let path = posix_path::normalize(entry["path"].as_str().expect("a path"));
        if !path.starts_with(&format!("{root}/")) {
            return;
        }
        if let Some(target) = entry["target"].as_str() {
            fs::create_dir_all(Path::new(&path).parent().expect("a parent")).expect("made");
            symlink(target, &path).expect("linked");
            return;
        }
        put(&path, entry["text"].as_str().expect("a text"));
        // Apart, because a float does not hold today in nanoseconds.
        let millis = entry["mtimeMs"].as_f64().expect("a time");
        let nanos = millis.trunc() as i64 * 1_000_000 + (millis.fract() * 1e6) as i64;
        let distance = Duration::from_nanos(nanos.unsigned_abs());
        let time = if nanos < 0 {
            UNIX_EPOCH - distance
        } else {
            UNIX_EPOCH + distance
        };
        let file = File::options().write(true).open(&path).expect("opened");
        file.set_modified(time).expect("the time is set");
        let mode = if entry["closed"] == true {
            0o000
        } else {
            0o640
        };
        file.set_permissions(Permissions::from_mode(mode))
            .expect("the mode is set");
    }

    fn text(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    /// The names below `path`, none when it is not there.
    fn names(path: &Path) -> Vec<String> {
        let Ok(entries) = fs::read_dir(path) else {
            return Vec::new();
        };
        entries
            .map(|entry| {
                let name = entry.expect("an entry").file_name();
                name.to_string_lossy().into_owned()
            })
            .collect()
    }

    /// The line of the port for one of the original's: no path, no id, no error.
    fn expected_log(row: &Value, line: &str) -> String {
        for place in [" path=", " sessionId="] {
            if let Some((before, _)) = line.split_once(place) {
                return before.to_owned();
            }
        }
        let (before, _) = line.split_once("workspaceFilter=").expect("the filter");
        let (_, counts) = line.split_once(" fileCount=").expect("the counts");
        let filter = match row["params"]["workspacePath"].as_str() {
            None | Some("") => "all",
            Some(_) => "set",
        };
        format!("{before}workspaceFilter={filter} fileCount={counts}")
    }

    /// What is wrong with the copy of one row; nothing when all is right.
    fn wrong_copy(root: &str, row: &Value, repo: &ClaudeNativeSessionImportRepo) -> Vec<String> {
        let params = CopySessionFileParams {
            workspace_path: text(&row["params"]["workspacePath"]).expect("a workspace"),
            workspace_identity: text(&row["params"]["workspaceIdentity"]),
            source_path: text(&row["params"]["sourcePath"]).expect("a source"),
        };
        let mut wrong = Vec::new();
        let mut say = |right: bool, what: &str| {
            if !right {
                wrong.push(what.to_owned());
            }
        };
        let blocked = row["name"] == "the rename is refused";
        let output = "agent-config/claude/017094432d2c/projects/w/s-1.jsonl";
        if blocked {
            // A directory with something in it stands where the copy is to go.
            put(&format!("{root}/config/{output}/in-the-way"), "");
        }
        let answer = repo.copy_session_file_to_workspace(&params, &CancelToken::new());
        let config = PathBuf::from(format!("{root}/config"));
        match (row["kind"].as_str().expect("a kind"), answer) {
            ("copy", Ok(copied)) => {
                let value = &row["answer"]["value"];
                say(value["outputPath"] == copied.output_path, "the place");
                let created: Vec<Value> = copied
                    .created_output_paths
                    .iter()
                    .map(|path| Value::from(path.as_str()))
                    .collect();
                say(
                    value["createdOutputPaths"].as_array() == Some(&created),
                    "what was made",
                );
                let place = Path::new(&copied.output_path);
                let bytes = fs::read(place).unwrap_or_default();
                say(
                    row["entries"][0]["text"].as_str().map(str::as_bytes) == Some(&bytes),
                    "the content",
                );
                let mode = fs::metadata(place).map(|meta| meta.permissions().mode() & 0o7777);
                say(mode.ok() == Some(0o640), "the permission bits");
                let beside = names(place.parent().expect("a parent"));
                say(beside.len() == 1, "what lies beside the copy");
            }
            ("copy-refused", Err(error)) => {
                let original = row["answer"]["error"].as_str().unwrap_or_default();
                if let Some((before, _)) = original.split_once(": /") {
                    say(error.to_string() == format!("{before}:"), "the text");
                }
                say(error == CopySessionFileError::InvalidSourcePath, "the kind");
                say(names(&config).is_empty(), "something was made");
            }
            ("copy-fails", Err(CopySessionFileError::ReadSource { code })) if !blocked => {
                say(row["answer"]["error"].as_str() == code, "the code");
                say(names(&config).is_empty(), "something was made");
            }
            ("copy-fails", Err(CopySessionFileError::WriteCopy { code })) if blocked => {
                say(code.is_some(), "no code");
                let parent = config.join(output);
                let beside = names(parent.parent().expect("a parent"));
                say(beside == ["s-1.jsonl"], "a temporary file is left");
            }
            (_, Ok(_)) => say(false, "it was copied"),
            (_, Err(error)) => say(false, &format!("the error {error:?}")),
        }
        wrong
    }

    fn play(record: &str, scratch: &str) -> (usize, Vec<String>) {
        let mut count = 0;
        let mut wrong = Vec::new();
        for (index, line) in record.lines().enumerate().skip(1) {
            let scratch = Scratch::new(&format!("{scratch}-{index}"));
            let root = scratch.root();
            let line = line
                .replace("@CONFIG@", &format!("{root}/config"))
                .replace("/invented", root);
            let row = js_json_parse(&line).expect("a row is JSON");
            count += 1;
            for entry in row["entries"].as_array().expect("entries") {
                make(root, entry);
            }
            let homes = native_session_homes(
                row["homes"]["home"].as_str().expect("a home"),
                row["homes"]["env"].as_str(),
                row["homes"]["base"].as_str().expect("a base"),
            );
            let sink = Arc::new(Sink::default());
            let repo = repo(root, homes, &sink);
            let params = &row["params"];
            let cancel = CancelToken::new();
            let kind = row["kind"].as_str().expect("a kind");
            let name = format!("{kind}/{}", row["name"].as_str().expect("a name"));
            let answer = match kind {
                "scan" => {
                    let params = ScanImportableSessionsParams {
                        workspace_path: text(&params["workspacePath"]),
                        modified_since: params["modifiedSince"].as_i64(),
                        limit: params["limit"].as_i64(),
                    };
                    let found = repo.scan_importable_sessions(&params, &cancel);
                    serde_json::to_value(found.expect("no token fired"))
                }
                "find" => {
                    let params = FindImportableSessionParams {
                        workspace_path: text(&params["workspacePath"]),
                        session_id: text(&params["sessionId"]).expect("an id"),
                    };
                    let found = repo.find_importable_session(&params, &cancel);
                    serde_json::to_value(found.expect("no token fired"))
                }
                _ => {
                    let parts = wrong_copy(root, &row, &repo);
                    wrong.extend(parts.iter().map(|part| format!("{name}: {part}")));
                    Ok(row["answer"]["value"].clone())
                }
            };
            if answer.expect("a value") != row["answer"]["value"] {
                wrong.push(format!("{name}: the answer"));
            }
            let logs = sink.taken();
            let expected = row["logs"].as_array().expect("logs");
            let same = logs.len() == expected.len()
                && logs.iter().zip(expected).all(|((level, line), original)| {
                    let original_line = original[1].as_str().expect("a line");
                    original[0] == *level && line.ends_with(&expected_log(&row, original_line))
                });
            if !same {
                wrong.push(format!("{name}: the log"));
            }
        }
        (count, wrong)
    }

    #[test]
    fn every_case_goes_as_its_row() {
        let (count, wrong) = play(RECORD, "rows");
        assert_eq!(count, 84);
        assert!(wrong.is_empty(), "{} parts: {wrong:?}", wrong.len());
    }

    #[test]
    fn a_head_line_that_is_no_object_goes_as_its_row() {
        let (count, wrong) = play(MORE, "more");
        assert_eq!(count, 18);
        assert!(wrong.is_empty(), "{} parts: {wrong:?}", wrong.len());
    }

    #[test]
    fn a_token_that_fired_ends_each_of_the_three() {
        let scratch = Scratch::new("token");
        let root = scratch.root();
        put(&scratch.session("s-1.jsonl"), GOOD);
        let sink = Arc::new(Sink::default());
        let repo = repo(root, vec![format!("{root}/a")], &sink);
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::User);
        let scanned = repo.scan_importable_sessions(&Default::default(), &cancel);
        assert!(scanned.is_err_and(|error| error.is_cancelled()), "scan");
        let find = FindImportableSessionParams {
            session_id: "s-1".to_owned(),
            ..Default::default()
        };
        let found = repo.find_importable_session(&find, &cancel);
        assert!(found.is_err_and(|error| error.is_cancelled()), "find");
        let copy = CopySessionFileParams {
            workspace_path: "/work/alpha".to_owned(),
            source_path: scratch.session("s-1.jsonl"),
            ..Default::default()
        };
        let copied = repo.copy_session_file_to_workspace(&copy, &cancel);
        let cancelled = matches!(copied, Err(CopySessionFileError::Cancelled(_)));
        assert!(cancelled, "copy");
        assert!(names(&scratch.0.join("config")).is_empty(), "nothing made");
        assert!(sink.taken().is_empty(), "no line");
    }

    #[test]
    fn a_token_that_fires_on_the_way_ends_the_scan_and_the_find() {
        let scratch = Scratch::new("way");
        let root = scratch.root();
        put(&scratch.session("s-1.jsonl"), "{broken\n");
        put(&format!("{root}/b/.claude/projects/w/s-1.jsonl"), GOOD);
        let homes = || vec![format!("{root}/a"), format!("{root}/b")];
        for method in ["scan", "find"] {
            let cancel = CancelToken::new();
            let sink = Arc::new(Sink {
                fires: Some(cancel.clone()),
                ..Sink::default()
            });
            let repo = repo(root, homes(), &sink);
            let error = if method == "scan" {
                let scanned = repo.scan_importable_sessions(&Default::default(), &cancel);
                scanned.err()
            } else {
                let find = FindImportableSessionParams {
                    session_id: "s-1".to_owned(),
                    ..Default::default()
                };
                repo.find_importable_session(&find, &cancel).err()
            };
            assert!(error.is_some_and(|error| error.is_cancelled()), "{method}");
            assert_eq!(sink.taken().len(), 1, "{method}: the first warning alone");
        }
    }

    #[test]
    fn a_source_that_is_no_regular_file_is_refused() {
        let scratch = Scratch::new("source");
        let root = scratch.root();
        put(&scratch.session("s-1.jsonl"), GOOD);
        symlink(scratch.session("s-1.jsonl"), scratch.session("link.jsonl")).expect("linked");
        fs::create_dir_all(scratch.session("dir.jsonl")).expect("made");
        let sink = Arc::new(Sink::default());
        let repo = repo(root, vec![format!("{root}/a")], &sink);
        for (name, expected) in [
            (
                "link.jsonl",
                CopySessionFileError::ReadSource {
                    code: Some("ELOOP"),
                },
            ),
            ("dir.jsonl", CopySessionFileError::SourceNotRegular),
        ] {
            let params = CopySessionFileParams {
                workspace_path: "/work/alpha".to_owned(),
                source_path: scratch.session(name),
                ..Default::default()
            };
            let copied = repo.copy_session_file_to_workspace(&params, &CancelToken::new());
            assert!(copied.err() == Some(expected), "{name}");
        }
        assert!(names(&scratch.0.join("config")).is_empty(), "nothing made");
    }

    #[test]
    fn a_name_that_is_no_text_is_passed_over() {
        let scratch = Scratch::new("name");
        let root = scratch.root();
        put(&scratch.session("s-1.jsonl"), GOOD);
        let odd = Path::new(&scratch.session("x")).with_file_name(OsStr::from_bytes(b"\xff.jsonl"));
        fs::write(odd, GOOD).expect("written");
        let sink = Arc::new(Sink::default());
        let repo = repo(root, vec![format!("{root}/a")], &sink);
        let found = repo.scan_importable_sessions(&Default::default(), &CancelToken::new());
        let ids: Vec<String> = found
            .expect("no token fired")
            .into_iter()
            .map(|one| one.session_id)
            .collect();
        assert!(ids == ["s-1"], "one session");
        let lines = sink.taken();
        assert!(lines.len() == 1, "one line");
        assert!(lines[0].1.ends_with(" fileCount=1 candidateCount=1"));
    }

    /// Nothing of the disk is touched: the roots are texts, and the copy is refused before it opens.
    #[test]
    fn a_home_that_is_no_absolute_path_is_left_out() {
        let sink = Arc::new(Sink::default());
        let homes = ["", "rel", "./dot", "/invented/a"]
            .map(str::to_owned)
            .to_vec();
        let repo = repo("/invented", homes, &sink);
        assert!(repo.roots == ["/invented/a/.claude/projects"], "one root");
        let params = CopySessionFileParams {
            workspace_path: "/work/alpha".to_owned(),
            workspace_identity: None,
            source_path: "rel/.claude/projects/w/s-1.jsonl".to_owned(),
        };
        let copied = repo.copy_session_file_to_workspace(&params, &CancelToken::new());
        assert!(
            copied.err() == Some(CopySessionFileError::InvalidSourcePath),
            "a source below a relative home is refused"
        );
    }
}
