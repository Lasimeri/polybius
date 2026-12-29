//! IT WRITES A USER'S FILE, AND IT OVERWRITES ONE THAT STANDS. Port of
//! `packages/services/src/session/claude-native/persistImportedClaudeTask.ts` (58 lines): the backup
//! of a session that is imported from another command line, and the text by which its task is found.
//!
//! THE FILE HOLDS A WHOLE CONVERSATION AND IS READABLE BY WHOEVER THE UMASK AND THE DIRECTORY LET
//! IN: a new file has the original's bits, 0666 less the umask, as the other session files beside
//! it have; a file that stands keeps its bits.
//!
//! WHERE A PATH IS JOINED: `legacy_task_session_snapshot_path_below` of paths.rs, and nowhere else:
//! `<app config dir>/sessions/<digest of the workspace>/<task id>.json`, from the metadata as the
//! schema answers it (blanks around a path or an id are gone). WHERE A BYTE IS WRITTEN:
//! `atomic_write_text` of fs/atomic_file_utils.rs, and nowhere else.
//!
//! Who reads the file, in the original: importedClaudeHistoryRepair.ts (line 95) and
//! zcodeTaskServiceAdapter.ts (line 1180), both through the schema of legacy_task_session_file.rs.
//!
//! RECORDED DEVIATIONS, each with its rows:
//! - AN ID THAT HOLDS `/` OR NUL IS REFUSED before the join, and nothing is written or made. The id
//!   is the answer of the agent's process (claudeNativeSessionImportService.ts, line 125), and only
//!   the schema judges it on its way: a text that is not blank. The original writes where such an id
//!   leads: `../x` beside the workspaces' directories, `../../x` into the config directory, `a/b`
//!   into a directory of its own. The ids `.` and `..` are written as the original writes them.
//! - A CUT INSIDE A PAIR of UTF-16 units leaves U+FFFD in the search text, where the original hands
//!   on half a pair (the 2 rows `search-difference`).
//! - AN ERROR NAMES THE STEP AND THE CODE, never a path, the id or content. The original's holds the
//!   path of a refused call or the finds of the schema, and its caller shows it to the user and logs
//!   it (lines 153 to 158). WHOEVER SHOWS AN ERROR SHOWS [`ImportedClaudeTaskError`] ALONE, never
//!   the error inside it, whose text can hold a path.
//!
//! WHAT `atomic_write_text` DOES MORE THAN THE ORIGINAL is the port's own: the file's lock, the
//! flush of the file and of its directory, the temporary file removed when a step fails (the
//! original leaves it behind a refused rename, 1 row `fail`), the sweep of old ones.
//!
//! WHAT THE CALLER MUST KNOW: A WRITE THAT FAILS LEAVES THE SESSION THAT WAS CREATED BEFORE IT. In
//! the original the session stands at line 125 and this file is written at line 127; the caller's
//! cleanup removes the copied files alone.
//!
//! Other differences: [`build_searchable_text_from_messages`] takes the contents, the one member of
//! a message that the original reads; the root can be handed in; the write takes a clock and a
//! token, and a token that fired is an answer of its own.
//!
//! NOT TESTED: the way without a root, which asks [`get_app_config_dir`].
//!
//! No Debug by derive: [`ImportedClaudeTaskError`]; its text by hand is its Display.
//!
//! Proven by lanes/t26/persist_imported_task_probe.out (69 rows, node 26.15.0; 24.14.0, which the
//! original pins, is not measured), whose file functions were doubles in memory.

use std::fmt;

use zc_json::number::is_js_whitespace;
use zc_json::stringify::to_string_pretty;
use zc_json::utf16;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_schema::SchemaError;

use crate::fs::atomic_file_utils::{AtomicFileError, AtomicWriteTextOptions, atomic_write_text};
use crate::paths::{get_app_config_dir, legacy_task_session_snapshot_path_below};
use crate::session::legacy_task_session_file::{
    LegacyTaskSessionFile, parse_legacy_task_session_file,
};

const TASK_SEARCH_TEXT_MAX_CHARS: usize = 200_000;

/// Why the backup of an imported session was not written.
pub enum ImportedClaudeTaskError {
    /// The token fired.
    Cancelled(CancelReason),
    /// The session file breaks its schema; nothing was touched.
    Refused(SchemaError),
    /// The task's id cannot be a file's name; nothing was touched.
    Id,
    /// The file was not written; one that stood there stands unchanged.
    Write(AtomicFileError),
}

impl From<AtomicFileError> for ImportedClaudeTaskError {
    fn from(error: AtomicFileError) -> Self {
        match error {
            AtomicFileError::Cancelled(reason) => ImportedClaudeTaskError::Cancelled(reason),
            other => ImportedClaudeTaskError::Write(other),
        }
    }
}

impl fmt::Display for ImportedClaudeTaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportedClaudeTaskError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            ImportedClaudeTaskError::Refused(_) => {
                write!(f, "The imported session's file breaks its schema")
            }
            ImportedClaudeTaskError::Id => {
                write!(f, "The imported task's id cannot be a file's name")
            }
            ImportedClaudeTaskError::Write(error) => {
                write!(f, "The imported session's file was not written: ")?;
                match error.step() {
                    Some(step) => write!(f, "{step:?}")?,
                    None => write!(f, "Lock")?,
                }
                match error.code() {
                    Some(code) => write!(f, ", {code}"),
                    None => Ok(()),
                }
            }
        }
    }
}

impl fmt::Debug for ImportedClaudeTaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ImportedClaudeTaskError({self})")
    }
}

impl std::error::Error for ImportedClaudeTaskError {}

/// The contents of a session's messages as one text for the search: each without the blanks around
/// it, blank ones left out, one line break between two, cut at 200,000 UTF-16 units.
pub fn build_searchable_text_from_messages<'a>(
    contents: impl IntoIterator<Item = &'a str>,
) -> String {
    let mut text = String::new();
    let mut total = 0;
    for content in contents {
        let content = content.trim_matches(is_js_whitespace);
        if content.is_empty() {
            continue;
        }
        let separator = usize::from(total > 0);
        let room = TASK_SEARCH_TEXT_MAX_CHARS - total;
        let length = separator + utf16::len(content);
        if separator > 0 && room > 0 {
            text.push('\n');
        }
        if length > room {
            let left = i64::try_from(room.saturating_sub(separator)).unwrap_or(0);
            text.push_str(&utf16::slice(content, 0, left));
            break;
        }
        text.push_str(content);
        total += length;
    }
    text
}

/// Writes the backup of an imported session, below `app_config_dir` or else below the program's own
/// config directory. The session itself is the agent's; this file is a filtered copy of what was
/// imported.
pub fn write_imported_claude_task_snapshot(
    app_config_dir: Option<&str>,
    session_file: &LegacyTaskSessionFile,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> Result<(), ImportedClaudeTaskError> {
    let parsed = parse_legacy_task_session_file(&session_file.0)
        .map_err(ImportedClaudeTaskError::Refused)?;
    let member = |name: &str| parsed.0["meta"][name].as_str();
    let root = app_config_dir.map_or_else(get_app_config_dir, str::to_owned);
    let path = legacy_task_session_snapshot_path_below(
        &root,
        member("workspacePath").unwrap_or_default(),
        member("taskId").unwrap_or_default(),
        member("workspaceIdentity"),
    )
    .ok_or(ImportedClaudeTaskError::Id)?;
    let text = format!("{}\n", to_string_pretty(&parsed.0, 2));
    let options = AtomicWriteTextOptions::default();
    atomic_write_text(&path, &text, options, clock, cancel)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use ring::digest::{SHA256, digest};
    use serde_json::{Value, json};
    use zc_rt::SystemClock;

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/persist_imported_task_probe.out");
    const CONFIG_DIR: &str = "HOME/@ROOT@/v2/";

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// A directory beside the test executable that is gone when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test's own path")
                .with_file_name(format!("persist-imported-{}-{name}", std::process::id()));
            fs::create_dir_all(path.join("data/v2")).expect("made");
            Scratch(path)
        }

        /// The config directory of the case, two levels below the directory that is compared.
        fn config(&self) -> String {
            self.0.join("data/v2").display().to_string()
        }

        fn write(&self, input: &Value) -> Result<(), ImportedClaudeTaskError> {
            write_imported_claude_task_snapshot(
                Some(&self.config()),
                &LegacyTaskSessionFile(input.clone()),
                &SystemClock::new(),
                &CancelToken::new(),
            )
        }

        /// Everything below the directory: a file with its bytes, a directory with none.
        fn tree(&self) -> Vec<(String, Option<Vec<u8>>)> {
            let mut found = Vec::new();
            walk(&self.0, &self.0, &mut found);
            found.sort();
            found
        }

        /// The files below the config directory, each by its path from there.
        fn files(&self) -> Vec<(String, String)> {
            self.tree()
                .into_iter()
                .filter_map(|(path, bytes)| {
                    let text = String::from_utf8(bytes?).expect("a text");
                    Some((path.trim_start_matches("data/v2/").to_owned(), text))
                })
                .collect()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn walk(root: &Path, directory: &Path, found: &mut Vec<(String, Option<Vec<u8>>)>) {
        for entry in fs::read_dir(directory).expect("read") {
            let path = entry.expect("an entry").path();
            let name = path
                .strip_prefix(root)
                .expect("below the root")
                .display()
                .to_string();
            if path.is_dir() {
                found.push((name, None));
                walk(root, &path, found);
            } else {
                found.push((name, Some(fs::read(&path).expect("read"))));
            }
        }
    }

    fn file(task_id: &str) -> Value {
        json!({
            "meta": { "taskId": task_id, "traceId": "trace-1", "title": "marked title",
                "workspacePath": "/work/marked", "createdAt": 1, "updatedAt": 2 },
            "messages": [{ "role": "user", "content": "marked words", "timestamp": 1 }],
        })
    }

    /// What a call of the original named, from its config directory on.
    fn below_config(path: &Value) -> &str {
        path.as_str()
            .and_then(|path| path.strip_prefix(CONFIG_DIR))
            .expect("a path below the config directory")
    }

    #[test]
    fn the_search_text_is_the_originals() {
        let mut wrong = Vec::new();
        let mut counts = [0, 0];
        for (at, kind) in ["search", "search-difference"].into_iter().enumerate() {
            for (index, row) in rows(kind).iter().enumerate() {
                counts[at] += 1;
                let contents: Vec<String> = row["messages"]
                    .as_array()
                    .expect("messages")
                    .iter()
                    .map(|pieces| {
                        let pieces = pieces.as_array().expect("pieces");
                        pieces
                            .iter()
                            .map(|piece| {
                                let times = piece[1].as_u64().expect("a count");
                                let times = usize::try_from(times).expect("a count");
                                piece[0].as_str().expect("a text").repeat(times)
                            })
                            .collect()
                    })
                    .collect();
                let answer =
                    build_searchable_text_from_messages(contents.iter().map(String::as_str));
                let units: Vec<u16> = answer.encode_utf16().collect();
                let head: Vec<u8> = units[..units.len().saturating_sub(1)]
                    .iter()
                    .flat_map(|unit| unit.to_le_bytes())
                    .collect();
                let head: String = digest(&SHA256, &head)
                    .as_ref()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                // The original ends in half a pair there, which no text of the port can hold.
                let last = if kind == "search" {
                    row["last"].clone()
                } else {
                    json!(0xfffd)
                };
                if row["length"] != json!(units.len())
                    || row["head"] != head.as_str()
                    || last != json!(units.last())
                {
                    wrong.push(format!("{kind} {index}"));
                }
            }
        }
        assert_eq!(counts, [24, 2]);
        assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
    }

    #[test]
    fn a_file_is_written_or_refused_as_by_the_original() {
        let mut wrong = Vec::new();
        let rows = rows("write");
        for (index, row) in rows.iter().enumerate() {
            let scratch = Scratch::new(&format!("write-{index}"));
            let before = scratch.tree();
            let answer = scratch.write(&row["input"]);
            let right = if row["answer"] == "written" {
                let path = below_config(&row["calls"][2][2]).to_owned();
                let text = row["calls"][1][2].as_str().expect("a text").to_owned();
                answer.is_ok() && scratch.files() == [(path, text)]
            } else {
                matches!(answer, Err(ImportedClaudeTaskError::Refused(_)))
                    && scratch.tree() == before
            };
            if !right {
                wrong.push(row["name"].as_str().expect("a name").to_owned());
            }
        }
        assert_eq!(rows.len(), 17);
        assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
    }

    #[test]
    fn a_file_that_stands_is_overwritten() {
        let rows = rows("overwrite");
        let row = &rows[0];
        let scratch = Scratch::new("overwrite");
        for input in ["first", "second"] {
            assert!(scratch.write(&row[input]).is_ok(), "the {input} write");
        }
        let path = below_config(&row["files"][0][0]).to_owned();
        let text = row["files"][0][1].as_str().expect("a text").to_owned();
        assert!(scratch.files() == [(path, text)], "the second file alone");
    }

    /// An id with `/` or NUL is refused, and nothing at all is made for it, inside the config
    /// directory or outside; every other id leads where the original's does.
    #[test]
    fn an_id_never_leads_out_of_its_directory() {
        let (mut written, mut unsafe_ids, mut blank) = (0, 0, 0);
        let mut wrong = Vec::new();
        for (index, row) in rows("id").iter().enumerate() {
            let id = row["id"].as_str().expect("an id");
            let scratch = Scratch::new(&format!("id-{index}"));
            let before = scratch.tree();
            let mut input = file(id);
            input["meta"]["workspacePath"] = json!("/work/alpha");
            let answer = scratch.write(&input);
            let right = if row["answer"] != "written" {
                blank += 1;
                matches!(answer, Err(ImportedClaudeTaskError::Refused(_)))
                    && scratch.tree() == before
            } else if id.contains(['/', '\0']) {
                unsafe_ids += 1;
                matches!(answer, Err(ImportedClaudeTaskError::Id)) && scratch.tree() == before
            } else {
                written += 1;
                let files = scratch.files();
                answer.is_ok()
                    && files.len() == 1
                    && files[0].0 == below_config(&row["calls"][2][2])
            };
            if !right {
                wrong.push(id.to_owned());
            }
        }
        assert_eq!((written, unsafe_ids, blank), (12, 7, 2));
        assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
    }

    /// No text of an error holds a path, the id or content, and a failed write leaves nothing.
    #[test]
    fn an_error_names_the_step_and_the_code_alone() {
        let blocked = Scratch::new("blocked");
        fs::write(blocked.0.join("data/v2/sessions"), "in the way").expect("written");
        let taken = Scratch::new("taken");
        assert!(taken.write(&file("marked")).is_ok(), "the file that stands");
        let target = taken.0.join("data/v2").join(&taken.files()[0].0);
        fs::remove_file(&target).expect("removed");
        fs::create_dir(&target).expect("a directory in the file's place");
        let whole = Scratch::new("whole");
        let mut broken = file("marked");
        broken["messages"][0]["role"] = json!("marked role");
        for (name, scratch, input, text) in [
            (
                "a file in the directory's place",
                &blocked,
                file("marked"),
                "The imported session's file was not written: MakeDirectory, ENOTDIR",
            ),
            (
                "a directory in the file's place",
                &taken,
                file("marked"),
                "The imported session's file was not written: Rename, EISDIR",
            ),
            (
                "an id",
                &whole,
                file("../marked"),
                "The imported task's id cannot be a file's name",
            ),
            (
                "a broken file",
                &whole,
                broken,
                "The imported session's file breaks its schema",
            ),
        ] {
            let before = scratch.tree();
            let error = scratch.write(&input).expect_err(name);
            // Compared and not printed: a wrong text could hold what it must not.
            assert!(error.to_string() == text, "the text of {name}");
            assert!(
                format!("{error:?}") == format!("ImportedClaudeTaskError({text})"),
                "the debug text of {name}"
            );
            assert!(scratch.tree() == before, "what stands after {name}");
        }
    }

    #[test]
    fn a_token_that_fired_writes_nothing() {
        let scratch = Scratch::new("cancelled");
        let before = scratch.tree();
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::Shutdown);
        let answer = write_imported_claude_task_snapshot(
            Some(&scratch.config()),
            &LegacyTaskSessionFile(file("t-1")),
            &SystemClock::new(),
            &cancel,
        );
        assert!(
            matches!(answer, Err(ImportedClaudeTaskError::Cancelled(_))),
            "the answer"
        );
        assert!(scratch.tree() == before, "nothing is made");
    }
}
