//! Port of `packages/services/src/zcode-agent/modelTrajectoryFileTail.ts` (57 lines): the end of
//! a session's file of recorded model calls, and where such files lie.
//!
//! IT READS A FILE OF A USER THAT HOLDS A CONVERSATION, the requests and the answers of the model.
//! It writes nothing, removes nothing, starts nothing, and has no lock and no thread.
//! [`TrajectoryFileTail`] has no Debug for that reason, and NO CALLER PUTS ITS TEXT INTO A LOG
//! LINE; this file cannot enforce that. An error names the step and the kind, never the path and
//! never a byte of the file.
//!
//! Where a path is joined: [`resolve_model_io_dirs`] alone, from the two roots and fixed names.
//! Where a file is opened: `open_without_waiting` alone, with the path as the caller hands it in.
//! [`sanitize_session_segment`] makes a plain segment, which the caller joins; its answer can be
//! empty, and two ids can share one answer.
//!
//! RECORDED DEVIATIONS:
//! - The directories lie below this program's own data root name, never the original's.
//! - The cancel token is asked before the open and before each piece of `PIECE_BYTES`; the original
//!   has no signal and asks for the whole window in one read.
//! - A close that fails is not reported; the original rejects there (row `close`).
//! - The open does not wait (`O_NONBLOCK`), so that a pipe without a writer cannot hold the caller
//!   where no token reaches it. On a file the flag changes nothing. READ, NOT TESTED: such a pipe
//!   has no size, so nothing is read and the answer is an empty text that is not cut. A link is
//!   followed, as in the original.
//! - A system that names no home answers the directories of the data base directory alone; read,
//!   not probed.
//!
//! THE PORT'S OWN CHOICE, held by no row and no test: a read that a signal interrupts is asked
//! again, behind the token.
//!
//! The line break is looked for in the bytes and the rest is decoded once; the original decodes the
//! whole window first. A line break stands in no longer sign, so both cut at the same place (rows
//! `begins inside a sign`). In a cut window the first line goes even where the window begins exactly
//! at a line, as in the original.
//!
//! NO TEST CALLS [`resolve_model_io_dirs`]: it asks the process for its home. The tests drive
//! `model_io_dirs_of`, which is handed both roots.
//!
//! Proven by lanes/t26/model_trajectory_tail_probe.out (node 26.15.0; 24.14.0, which the original
//! pins, is not measured).

use std::fs::File;
use std::io;
use std::path::Path;

use zc_libs::posix_path::join;
use zc_rt::CancelToken;
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::errors::SharedError;

/// `MAX_TRAJECTORY_READ_BYTES`: 32 MiB cover the usual recent calls, and a diagnostic file of 64
/// or 256 MiB makes no peak in the memory of the host.
const MAX_TRAJECTORY_READ_BYTES: usize = 32 * 1024 * 1024;

/// The most that one read asks for: the token is heeded between two of them.
const PIECE_BYTES: usize = 1024 * 1024;

/// The end of a trajectory file. No Debug: `text` is a conversation.
pub struct TrajectoryFileTail {
    /// Whole lines, unless the file itself ends inside one.
    pub text: String,
    /// What was read, the dropped first line included.
    pub bytes_read: u64,
    /// The file is longer than the window.
    pub truncated: bool,
}

/// `resolveModelIODirs()`: `debug` (development) and `rollout` (production) are both tried, so that
/// a difference in the variable of the data directory does not hide a file.
pub fn resolve_model_io_dirs() -> Vec<String> {
    let home = zc_libs::fsx::home_dir().map(|home| home.display().to_string());
    model_io_dirs_of(home.as_deref(), &crate::paths::get_data_base_dir())
}

fn model_io_dirs_of(home: Option<&str>, data_base_dir: &str) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    for above in home.into_iter().chain([data_base_dir]) {
        let root = join(&[above, ZCODE_DATA_ROOT_DIR_NAME, "cli"]);
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
        .iter()
        .flat_map(|root| [join(&[root, "debug"]), join(&[root, "rollout"])])
        .collect()
}

/// `sanitizeSessionSegment(value)`: the same rule as the writer's `sanitize_file_segment`
/// (zc-adapters, model/runner_debug.rs): only signs that are safe in a file name stay.
pub fn sanitize_session_segment(value: &str) -> String {
    let mut replaced = String::with_capacity(value.len());
    let mut in_run = false;
    for sign in value.chars() {
        let safe = sign.is_ascii_alphanumeric() || matches!(sign, '_' | '-');
        if safe {
            replaced.push(sign);
        } else if !in_run {
            replaced.push('-');
        }
        in_run = !safe;
    }
    // Everything left is ASCII: 80 signs are the original's 80 UTF-16 units.
    replaced.trim_matches('-').chars().take(80).collect()
}

/// `readTrajectoryFileTail(filePath)`: the last 32 MiB of the file; a line that the window cuts at
/// its beginning is dropped.
pub fn read_trajectory_file_tail(
    file_path: &Path,
    cancel: &CancelToken,
) -> Result<TrajectoryFileTail, SharedError> {
    cancel.check()?;
    let file = open_without_waiting(file_path).map_err(|error| failed("opened", &error))?;
    read_tail(&file, cancel)
}

/// What the tail asks of an open file.
trait TailSource {
    fn size(&self) -> io::Result<u64>;
    fn read_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<usize>;
}

impl TailSource for File {
    fn size(&self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
        std::os::unix::fs::FileExt::read_at(self, buffer, offset)
    }
}

fn open_without_waiting(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;

    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

/// The step and the kind alone: the text of an io error is not taken over.
fn failed(step: &str, error: &io::Error) -> SharedError {
    SharedError::message(format!(
        "the model trajectory file could not be {step}: {}",
        error.kind()
    ))
}

fn read_tail(
    source: &dyn TailSource,
    cancel: &CancelToken,
) -> Result<TrajectoryFileTail, SharedError> {
    let size = source.size().map_err(|error| failed("measured", &error))?;
    // A size beyond the address space is beyond the window too.
    let length = usize::try_from(size)
        .unwrap_or(usize::MAX)
        .min(MAX_TRAJECTORY_READ_BYTES);
    let start = size - length as u64;
    let mut bytes: Vec<u8> = Vec::with_capacity(length);
    while bytes.len() < length {
        cancel.check()?;
        let held = bytes.len();
        bytes.resize(held + PIECE_BYTES.min(length - held), 0);
        match source.read_at(&mut bytes[held..], start + held as u64) {
            // The file holds less than its size said.
            Ok(0) => {
                bytes.truncate(held);
                break;
            }
            Ok(read) => bytes.truncate(held + read),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => bytes.truncate(held),
            Err(error) => return Err(failed("read", &error)),
        }
    }
    let truncated = start > 0;
    let whole_lines = if truncated {
        let line_break = bytes.iter().position(|byte| *byte == b'\n');
        line_break.map_or(&[][..], |at| &bytes[at + 1..])
    } else {
        &bytes[..]
    };
    Ok(TrajectoryFileTail {
        text: String::from_utf8_lossy(whole_lines).into_owned(),
        bytes_read: bytes.len() as u64,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;

    use serde_json::Value;
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/model_trajectory_tail_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn text<'a>(row: &'a Value, member: &str) -> &'a str {
        row[member].as_str().expect("a text member of a row")
    }

    fn bytes_of_hex(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
            .collect()
    }

    /// The double of a file, built from a row's recipe as the probe builds its own. Its errors
    /// carry a marked text, which no error of the port may take over.
    #[derive(Default)]
    struct Recipe {
        size: u64,
        holds: u64,
        piece: Option<usize>,
        put: Vec<(u64, Vec<u8>)>,
        fails: Option<(String, u64)>,
        cancels: Option<CancelToken>,
        reads: Cell<u64>,
    }

    const MARKED: &str = "/invented/marked";

    impl Recipe {
        fn of(row: &Value) -> Recipe {
            let size = row["size"].as_u64().expect("a size");
            Recipe {
                size,
                holds: row["holds"].as_u64().unwrap_or(size),
                piece: row["piece"]
                    .as_u64()
                    .map(|piece| usize::try_from(piece).expect("a piece")),
                put: row["put"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|put| {
                        let hex = put[1].as_str().expect("bytes");
                        (put[0].as_u64().expect("an offset"), bytes_of_hex(hex))
                    })
                    .collect(),
                fails: row["fails"]
                    .as_str()
                    .map(|step| (step.to_owned(), row["at"].as_u64().unwrap_or(1))),
                ..Recipe::default()
            }
        }

        fn fault(&self, step: &str, count: u64) -> io::Result<()> {
            match &self.fails {
                Some((fails, at)) if fails == step && *at == count => Err(io::Error::other(MARKED)),
                _ => Ok(()),
            }
        }
    }

    impl TailSource for Recipe {
        fn size(&self) -> io::Result<u64> {
            self.fault("stat", 1)?;
            Ok(self.size)
        }

        fn read_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
            self.reads.set(self.reads.get() + 1);
            if let Some(token) = &self.cancels {
                token.cancel(CancelReason::User);
            }
            self.fault("read", self.reads.get())?;
            let left = usize::try_from(self.holds.saturating_sub(offset)).expect("a length");
            let given = buffer.len().min(left).min(self.piece.unwrap_or(left));
            buffer[..given].fill(b'a');
            for (at, bytes) in &self.put {
                for (place, byte) in (*at..).zip(bytes) {
                    let Some(place) = place.checked_sub(offset) else {
                        continue;
                    };
                    let place = usize::try_from(place).expect("a place");
                    if place < given {
                        buffer[place] = *byte;
                    }
                }
            }
            Ok(given)
        }
    }

    fn answers(tail: &TrajectoryFileTail, wanted: &Value) -> bool {
        let hash = ring::digest::digest(&ring::digest::SHA256, tail.text.as_bytes());
        let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        wanted["bytesRead"].as_u64() == Some(tail.bytes_read)
            && wanted["truncated"].as_bool() == Some(tail.truncated)
            && wanted["units"].as_u64() == Some(tail.text.encode_utf16().count() as u64)
            && wanted["sha256"].as_str() == Some(hash.as_str())
    }

    #[test]
    fn the_directories_are_the_originals_below_this_programs_root() {
        let rows = rows("dirs");
        assert_eq!(rows.len(), 13);
        let failed: Vec<usize> = (0..rows.len())
            .filter(|at| {
                let row = &rows[*at];
                let wanted: Vec<String> = row["dirs"]
                    .as_array()
                    .expect("directories")
                    .iter()
                    .map(|dir| dir.as_str().expect("a directory"))
                    .map(|dir| dir.replace("@ROOT@", ZCODE_DATA_ROOT_DIR_NAME))
                    .collect();
                model_io_dirs_of(Some(text(row, "home")), text(row, "base")) != wanted
            })
            .collect();
        assert!(failed.is_empty(), "dirs: {failed:?}");
    }

    #[test]
    fn without_a_home_the_data_base_directory_stands_alone() {
        let alone = model_io_dirs_of(None, "/invented/base");
        let twice = model_io_dirs_of(Some("/invented/base"), "/invented/base");
        assert_eq!(alone.len(), 2);
        assert_eq!(alone, twice);
    }

    #[test]
    fn a_segment_is_the_originals() {
        let rows = rows("segment");
        assert_eq!(rows.len(), 38);
        let failed: Vec<usize> = (0..rows.len())
            .filter(|at| {
                let row = &rows[*at];
                sanitize_session_segment(text(row, "value")) != text(row, "segment")
            })
            .collect();
        assert!(failed.is_empty(), "segment: {failed:?}");
    }

    #[test]
    fn a_tail_is_the_originals() {
        let rows = rows("tail");
        assert_eq!(rows.len(), 31);
        let failed: Vec<&str> = rows
            .iter()
            .filter(|row| {
                read_tail(&Recipe::of(row), &CancelToken::new())
                    .map_or(true, |tail| !answers(&tail, &row["answer"]))
            })
            .map(|row| text(row, "name"))
            .collect();
        assert!(failed.is_empty(), "tail: {failed:?}");
    }

    #[test]
    fn a_failure_names_its_step_and_nothing_of_the_file() {
        let rows = rows("failure");
        assert_eq!(rows.len(), 6);
        let mut played = 0;
        let mut failed = Vec::new();
        for row in &rows {
            let step = match text(row, "fails") {
                "stat" => "measured",
                "read" => "read",
                // The port reports no close; the open is no part of the double.
                _ => continue,
            };
            played += 1;
            let holds = read_tail(&Recipe::of(row), &CancelToken::new())
                .err()
                .map(|error| (error.is_cancelled(), error.to_string()))
                .is_some_and(|(cancelled, error)| {
                    !cancelled
                        && error.contains(&format!("could not be {step}: "))
                        && !error.contains(MARKED)
                });
            if !holds {
                failed.push(text(row, "name"));
            }
        }
        assert_eq!(played, 3);
        assert!(failed.is_empty(), "failure: {failed:?}");
    }

    #[test]
    fn a_token_that_fires_between_two_pieces_ends_the_read() {
        let cancel = CancelToken::new();
        let source = Recipe {
            size: 10,
            holds: 10,
            piece: Some(4),
            cancels: Some(cancel.clone()),
            ..Recipe::default()
        };
        let answer = read_tail(&source, &cancel);
        assert!(answer.is_err_and(|error| error.is_cancelled()), "the token");
        assert_eq!(source.reads.get(), 1, "the reads");
    }

    /// A directory of one test beside the test executable, removed at its end.
    struct OwnDirectory(PathBuf);

    impl OwnDirectory {
        fn new(name: &str) -> OwnDirectory {
            let executable = std::env::current_exe().expect("the test executable");
            let path = executable
                .with_file_name(format!("model-trajectory-{name}-{}", std::process::id()));
            std::fs::create_dir(&path).expect("the directory of the test");
            OwnDirectory(path)
        }
    }

    impl Drop for OwnDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_real_file_a_link_a_directory_and_nothing() {
        let own = OwnDirectory::new("real");
        let file = own.0.join("model-io-one.jsonl");
        let link = own.0.join("link");
        std::fs::write(&file, "one\ntwo\n").expect("the file");
        std::os::unix::fs::symlink(&file, &link).expect("the link");
        let never = CancelToken::new();
        let reads = |path: &Path| {
            read_trajectory_file_tail(path, &never)
                .is_ok_and(|tail| (tail.text.as_str(), tail.bytes_read) == ("one\ntwo\n", 8))
        };
        assert!(reads(&file), "a file");
        assert!(reads(&link), "a link");

        let missing = own.0.join("missing");
        let error = |path: &Path, cancel: &CancelToken| {
            read_trajectory_file_tail(path, cancel)
                .err()
                .map(|error| (error.is_cancelled(), error.to_string()))
        };
        let (cancelled, told) = error(&missing, &never).expect("nothing is there");
        assert!(!cancelled && told.contains("could not be opened: "), "none");
        assert!(!told.contains("missing"), "the path stands in the error");
        let (_, told) = error(&own.0, &never).expect("a directory is no file");
        assert!(told.contains("could not be read: "), "a directory");

        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        let (cancelled, _) = error(&missing, &fired).expect("the token has fired");
        assert!(cancelled, "the token before the open");
    }
}
