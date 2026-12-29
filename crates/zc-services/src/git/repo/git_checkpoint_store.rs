//! Port of `packages/services/src/git/repo/gitCheckpointStore.ts` (98 lines): the manifests of a
//! repository's checkpoints, one JSON file each.
//!
//! IT WRITES, OVERWRITES AND REMOVES ONE FILE,
//! `<app config directory>/checkpoints/<hash of the workspace>/<checkpoint id>.json`: the program's
//! own data, no file of a workspace.
//!
//! WHAT STANDS ON THE DISK WHEN A SAVE IS CUT: the old manifest whole or the new one whole, because
//! the save is `atomic_write_text` of fs/atomic_file_utils.rs, whose header says what a killed
//! process can leave.
//!
//! ORDER AND LOCKS. The calls for one file run one after the other in the order in which they came
//! ([`KeyTurns`] in the place of the original's `writeChains`); two files do not wait for each other.
//! A save holds its turn and then the file's lock; a load and a delete hold the turn alone. So a load
//! sees every save and delete that began before it in the same store. No thread is started. The
//! token cuts the wait for the turn and the waits of the write.
//!
//! RECORDED DEVIATIONS:
//! - AN ID IS ONE PLAIN SEGMENT: not empty, not `.` or `..`, without `/` and NUL. Else a save and a
//!   delete answer [`GitCheckpointStoreError::Id`] and touch nothing, and a load answers none. The
//!   original joins any id into the path, and the ids of a load and of a delete come from outside: its
//!   `../x` names a file in the directory above (`path` rows). For `.` and `..` it would name the
//!   harmless files `..json` and `...json`.
//! - A DELETE REMOVES LESS (`remove_file_if_exists` of git_checkpoint_helpers.rs): one file or one
//!   link, never a directory; nothing where the workspace's directory is a link that leads out of the
//!   checkpoints directory; nothing below a `root_dir` that is not absolute, where a save and a load
//!   work as in the original (row `relative`; the one caller, gitCheckpointService.ts, hands in no
//!   root).
//! - THE WRITE is the port's own: a flush, the file's lock, another temporary name.
//! - A MANIFEST THAT THE ORIGINAL WROTE CAN BE READ POORER OR NOT AT ALL. A `createdAt` that no i64
//!   holds (1.5, 1e21) makes the load answer none, where the original answers it; an unknown member is
//!   dropped, where the original keeps it (rows `difference`). Half of a surrogate pair is read as
//!   U+FFFD (row `half of a pair`). A load never rewrites the file.
//!
//! AS IN THE ORIGINAL: a load answers none for every manifest that cannot be read or is no
//! checkpoint. A DELETE TAKES NO FILE LOCK: a save of ANOTHER process that is under way can put the
//! manifest back behind it. A save and a load follow links.
//!
//! NO DEBUG: [`GitCheckpointStore`]. [`GitCheckpointStoreError`] has one by hand: neither of its texts
//! holds the id, a path or content. The errors inside it hold paths, and `Display` of an
//! [`AtomicFileError`] shows them: whoever shows an error shows this one.
//!
//! Proven by lanes/t26/checkpoint_store_probe.out (106 rows), node 26.15.0; 24.14.0, which the
//! original pins, is not measured. The original's file functions are doubled there: what its real
//! `rm` does is read, not probed.

use std::fmt;
use std::fs;
use std::io;
use std::sync::Arc;

use zc_libs::fsx::FsxError;
use zc_libs::posix_path::join;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_shared::git::GitCheckpointMeta;

use super::git_checkpoint_helpers::{
    GitCheckpointRemovalError, GitCheckpointRemovalStep, remove_file_if_exists,
};
use crate::bots::group_queue_card::{KeyTurn, KeyTurns};
use crate::fs::atomic_file_utils::{AtomicFileError, AtomicWriteTextOptions, atomic_write_text};
use crate::paths::get_app_config_dir;

/// Why a manifest was not saved, loaded or deleted.
pub enum GitCheckpointStoreError {
    /// The token fired.
    Cancelled(CancelReason),
    /// The checkpoint's id is no plain segment; nothing was touched.
    Id,
    /// The manifest was not written; the old one stands.
    Write(AtomicFileError),
    /// The manifest was not removed.
    Remove(GitCheckpointRemovalError),
}

impl From<AtomicFileError> for GitCheckpointStoreError {
    fn from(error: AtomicFileError) -> Self {
        match error {
            AtomicFileError::Cancelled(reason) => GitCheckpointStoreError::Cancelled(reason),
            other => GitCheckpointStoreError::Write(other),
        }
    }
}

impl fmt::Display for GitCheckpointStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitCheckpointStoreError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            GitCheckpointStoreError::Id => write!(f, "The checkpoint's id is no plain name"),
            GitCheckpointStoreError::Write(error) => {
                write!(f, "The checkpoint's manifest was not written: ")?;
                match error.step() {
                    Some(step) => write!(f, "{step:?}")?,
                    None => write!(f, "Lock")?,
                }
                match error.code() {
                    Some(code) => write!(f, ", {code}"),
                    None => Ok(()),
                }
            }
            GitCheckpointStoreError::Remove(error) => write!(
                f,
                "The checkpoint's manifest was not removed: {:?}, {:?}",
                error.step, error.kind
            ),
        }
    }
}

impl fmt::Debug for GitCheckpointStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GitCheckpointStoreError({self})")
    }
}

impl std::error::Error for GitCheckpointStoreError {}

/// What the store does to the disk, so that a test can hold or refuse a step.
trait ManifestFiles: Send + Sync {
    fn write(
        &self,
        file: &str,
        text: &str,
        clock: &dyn Clock,
        cancel: &CancelToken,
    ) -> Result<(), AtomicFileError>;
    fn read(&self, file: &str) -> io::Result<Vec<u8>>;
    fn remove(&self, root: &str, file: &str) -> Result<(), GitCheckpointRemovalError>;
}

struct RealFiles;

impl ManifestFiles for RealFiles {
    fn write(
        &self,
        file: &str,
        text: &str,
        clock: &dyn Clock,
        cancel: &CancelToken,
    ) -> Result<(), AtomicFileError> {
        atomic_write_text(file, text, AtomicWriteTextOptions::default(), clock, cancel)
    }

    fn read(&self, file: &str) -> io::Result<Vec<u8>> {
        fs::read(file)
    }

    fn remove(&self, root: &str, file: &str) -> Result<(), GitCheckpointRemovalError> {
        remove_file_if_exists(root, file)
    }
}

/// Where a manifest lies.
struct ManifestPlace {
    root: String,
    file: String,
}

/// The directory of all manifests.
fn checkpoints_dir(root_dir: Option<&str>, app_config_dir: impl FnOnce() -> String) -> String {
    match root_dir {
        Some(root_dir) => root_dir.to_string(),
        None => join(&[&app_config_dir(), "checkpoints"]),
    }
}

/// The place of a manifest below `root`; none for an id that is no plain segment.
fn manifest_place(
    root: String,
    workspace_path: &str,
    checkpoint_id: &str,
) -> Option<ManifestPlace> {
    if matches!(checkpoint_id, "" | "." | "..") || checkpoint_id.contains(['/', '\0']) {
        return None;
    }
    let hash = crate::paths::get_workspace_hash(workspace_path, None);
    let file = join(&[&root, &hash, &format!("{checkpoint_id}.json")]);
    Some(ManifestPlace { root, file })
}

/// `JSON.stringify(meta, null, 2)` and a line break.
fn manifest_text(meta: &GitCheckpointMeta) -> String {
    let value = serde_json::to_value(meta).expect("texts and whole numbers are JSON");
    format!("{}\n", zc_json::stringify::to_string_pretty(&value, 2))
}

/// The checkpoint that a manifest holds; none for everything else.
fn read_manifest(content: &[u8]) -> Option<GitCheckpointMeta> {
    let text = String::from_utf8_lossy(content);
    let mut value = zc_json::js_parse::js_json_parse(&text).ok()?;
    // A list of eight values would be taken for the struct, and `1e3` is a whole number too.
    let created_at = value.as_object_mut()?.get_mut("createdAt")?;
    *created_at = whole_number(created_at)?.into();
    serde_json::from_value(value).ok()
}

/// The whole number that a JSON number stands for, whatever its form.
fn whole_number(value: &serde_json::Value) -> Option<i64> {
    const BOUND: f64 = 9_223_372_036_854_775_808.0;
    value.as_i64().or_else(|| {
        let number = value.as_f64()?;
        let held = number.fract() == 0.0 && (-BOUND..BOUND).contains(&number);
        held.then_some(number as i64)
    })
}

/// Blocks until every call for the same file that came before has ended.
fn wait_for_turn(turn: &KeyTurn, cancel: &CancelToken) -> Result<(), GitCheckpointStoreError> {
    turn.wait(cancel)
        .map_err(|error| AtomicFileError::from(FsxError::from(error)).into())
}

/// The manifests of the checkpoints below one directory.
pub struct GitCheckpointStore {
    root_dir: Option<String>,
    clock: Arc<dyn Clock>,
    files: Arc<dyn ManifestFiles>,
    turns: KeyTurns,
}

impl GitCheckpointStore {
    /// A store below `root_dir`, else below the program's config directory, which is asked at each
    /// call.
    pub fn new(root_dir: Option<String>, clock: Arc<dyn Clock>) -> GitCheckpointStore {
        GitCheckpointStore::with_files(root_dir, clock, Arc::new(RealFiles))
    }

    fn with_files(
        root_dir: Option<String>,
        clock: Arc<dyn Clock>,
        files: Arc<dyn ManifestFiles>,
    ) -> GitCheckpointStore {
        GitCheckpointStore {
            root_dir,
            clock,
            files,
            turns: KeyTurns::default(),
        }
    }

    fn place(&self, workspace_path: &str, checkpoint_id: &str) -> Option<ManifestPlace> {
        let root = checkpoints_dir(self.root_dir.as_deref(), get_app_config_dir);
        manifest_place(root, workspace_path, checkpoint_id)
    }

    /// Writes the manifest of a checkpoint, in the place of an older one.
    pub fn save(
        &self,
        meta: &GitCheckpointMeta,
        cancel: &CancelToken,
    ) -> Result<(), GitCheckpointStoreError> {
        let place = self
            .place(&meta.workspace_path, &meta.checkpoint_id)
            .ok_or(GitCheckpointStoreError::Id)?;
        self.save_in(&self.turns.take(&place.file), &place, meta, cancel)
    }

    fn save_in(
        &self,
        turn: &KeyTurn,
        place: &ManifestPlace,
        meta: &GitCheckpointMeta,
        cancel: &CancelToken,
    ) -> Result<(), GitCheckpointStoreError> {
        wait_for_turn(turn, cancel)?;
        let text = manifest_text(meta);
        self.files
            .write(&place.file, &text, self.clock.as_ref(), cancel)
            .map_err(GitCheckpointStoreError::from)
    }

    /// The checkpoint of a manifest; none where it is absent, unreadable or no checkpoint. The only
    /// error is a cancel.
    pub fn load(
        &self,
        workspace_path: &str,
        checkpoint_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<GitCheckpointMeta>, GitCheckpointStoreError> {
        match self.place(workspace_path, checkpoint_id) {
            Some(place) => self.load_in(&self.turns.take(&place.file), &place, cancel),
            None => Ok(None),
        }
    }

    fn load_in(
        &self,
        turn: &KeyTurn,
        place: &ManifestPlace,
        cancel: &CancelToken,
    ) -> Result<Option<GitCheckpointMeta>, GitCheckpointStoreError> {
        wait_for_turn(turn, cancel)?;
        let content = self.files.read(&place.file).ok();
        Ok(content.and_then(|content| read_manifest(&content)))
    }

    /// Removes the manifest of a checkpoint; an absent one is no failure.
    pub fn delete(
        &self,
        workspace_path: &str,
        checkpoint_id: &str,
        cancel: &CancelToken,
    ) -> Result<(), GitCheckpointStoreError> {
        let place = self
            .place(workspace_path, checkpoint_id)
            .ok_or(GitCheckpointStoreError::Id)?;
        self.delete_in(&self.turns.take(&place.file), &place, cancel)
    }

    fn delete_in(
        &self,
        turn: &KeyTurn,
        place: &ManifestPlace,
        cancel: &CancelToken,
    ) -> Result<(), GitCheckpointStoreError> {
        wait_for_turn(turn, cancel)?;
        match self.files.remove(&place.root, &place.file) {
            // No checkpoints directory: there is nothing to remove.
            Err(GitCheckpointRemovalError {
                step: GitCheckpointRemovalStep::Root,
                kind: io::ErrorKind::NotFound,
                ..
            }) => Ok(()),
            other => other.map_err(GitCheckpointStoreError::Remove),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::sync::{Condvar, Mutex, MutexGuard};
    use std::thread;
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rt::SystemClock;

    use super::*;
    use crate::fs::atomic_file_utils::AtomicWriteStep;

    const LIMIT: Duration = Duration::from_secs(10);
    const RECORD: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../lanes/t26/checkpoint_store_probe.out"
    ));

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "the rows of the kind {kind}");
        rows
    }

    fn text<'a>(row: &'a Value, member: &str) -> &'a str {
        row[member].as_str().expect("a text")
    }

    fn assert_none(wrong: &[String]) {
        assert!(wrong.is_empty(), "wrong: {wrong:#?}");
    }

    fn meta(checkpoint_id: &str, created_at: i64) -> GitCheckpointMeta {
        let mut value = rows("text", 4)[0]["meta"].clone();
        value["checkpointId"] = json!(checkpoint_id);
        value["createdAt"] = json!(created_at);
        serde_json::from_value(value).expect("a checkpoint")
    }

    fn clock() -> Arc<dyn Clock> {
        Arc::new(SystemClock::new())
    }

    const WORKSPACE: &str = "/work/alpha";
    const REFUSED: [&str; 8] = ["", ".", "..", "../x", "../../x", "a/b", "/x", "a/"];

    #[test]
    fn a_manifest_lies_where_the_original_puts_it_and_a_strange_id_nowhere() {
        let mut wrong = Vec::new();
        for row in rows("path", 22) {
            let id = text(&row, "id");
            let root = checkpoints_dir(row["root"].as_str(), || "HOME/@ROOT@/v2".to_string());
            let found = manifest_place(root, text(&row, "workspace"), id).map(|place| place.file);
            let refused = REFUSED.contains(&id) || id == "./a";
            let expected = (!refused).then(|| row["calls"][3][1].as_str().expect("a path"));
            if found.as_deref() != expected || row["calls"][4][1] != row["calls"][3][1] {
                wrong.push(format!("{} below {}", row["id"], row["root"]));
            }
        }
        if manifest_place("/root".to_string(), WORKSPACE, "a\0b").is_some() {
            wrong.push("a NUL".to_string());
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_manifest_has_the_text_of_the_original() {
        let mut wrong = Vec::new();
        for row in rows("text", 4) {
            let meta = serde_json::from_value(row["meta"].clone()).expect("a checkpoint");
            if manifest_text(&meta) != text(&row, "text") {
                wrong.push(text(&row, "name").to_string());
            }
        }
        assert_none(&wrong);
    }

    fn content(row: &Value) -> Vec<u8> {
        match row["raw"].as_str() {
            Some(raw) => raw.as_bytes().to_vec(),
            None => serde_json::from_value(row["bytes"].clone()).expect("bytes"),
        }
    }

    #[test]
    fn a_manifest_is_read_as_the_original_reads_it() {
        let mut wrong = Vec::new();
        for row in rows("load", 65) {
            let mut value = row["answer"]["value"].clone();
            if let Some(member) = row["member"].as_str() {
                let units: Vec<u16> = serde_json::from_value(row["units"].clone()).expect("units");
                value[member] = json!(String::from_utf16_lossy(&units));
            }
            let expected: Option<GitCheckpointMeta> =
                serde_json::from_value(value).expect("a checkpoint or null");
            if read_manifest(&content(&row)) != expected {
                wrong.push(text(&row, "name").to_string());
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn what_the_type_cannot_hold_is_the_recorded_difference() {
        let rows = rows("difference", 3);
        for row in &rows {
            assert!(row["answer"]["value"].is_object(), "the original reads it");
        }
        assert!(read_manifest(&content(&rows[0])).is_none(), "1.5");
        assert!(read_manifest(&content(&rows[1])).is_none(), "1e21");
        assert!(rows[2]["answer"]["value"]["note"].is_string(), "kept there");
        let found = read_manifest(&content(&rows[2]));
        assert!(found == Some(meta("c-1", 1_700_000_000_000)), "dropped");
    }

    #[derive(Default)]
    struct Play {
        calls: Vec<&'static str>,
        files: HashMap<String, String>,
        /// The original's call that is held or refused at its first turn, and how.
        script: Option<(String, String)>,
        held: bool,
        released: bool,
    }

    /// Files in memory that hold or refuse one step, as the double of the probe does.
    #[derive(Default)]
    struct PlayFiles {
        play: Mutex<Play>,
        moved: Condvar,
    }

    impl PlayFiles {
        fn lock(&self) -> MutexGuard<'_, Play> {
            self.play.lock().unwrap_or_else(|p| p.into_inner())
        }

        fn wait_until(&self, done: impl Fn(&Play) -> bool) -> bool {
            let (_play, waited) = self
                .moved
                .wait_timeout_while(self.lock(), LIMIT, |play| !done(play))
                .unwrap_or_else(|p| p.into_inner());
            !waited.timed_out()
        }

        fn change(&self, change: impl FnOnce(&mut Play)) {
            change(&mut self.lock());
            self.moved.notify_all();
        }

        /// Notes a call and answers the refusal that the script has for one of `names`.
        fn enter(&self, call: &'static str, names: &[&str]) -> Option<(String, io::Error)> {
            let mut play = self.lock();
            play.calls.push(call);
            let (name, how) = play
                .script
                .take_if(|(name, _)| names.contains(&name.as_str()))?;
            drop(play);
            match how.as_str() {
                "hold" => {
                    self.change(|play| play.held = true);
                    assert!(self.wait_until(|play| play.released), "never released");
                    None
                }
                "EACCES" => Some((name, io::Error::from_raw_os_error(13))),
                "EPERM" => Some((name, io::Error::from_raw_os_error(1))),
                _ => panic!("an unknown step of a script"),
            }
        }
    }

    impl ManifestFiles for PlayFiles {
        fn write(
            &self,
            file: &str,
            text: &str,
            _clock: &dyn Clock,
            _cancel: &CancelToken,
        ) -> Result<(), AtomicFileError> {
            if let Some((name, error)) = self.enter("write", &["mkdir", "writeFile", "rename"]) {
                let step = match name.as_str() {
                    "mkdir" => AtomicWriteStep::MakeDirectory,
                    "writeFile" => AtomicWriteStep::WriteTemp,
                    _ => AtomicWriteStep::Rename,
                };
                return Err(AtomicFileError::System {
                    step,
                    path: file.to_string(),
                    to: None,
                    error,
                });
            }
            self.change(|play| {
                play.files.insert(file.to_string(), text.to_string());
            });
            Ok(())
        }

        fn read(&self, file: &str) -> io::Result<Vec<u8>> {
            if let Some((_, error)) = self.enter("read", &["readFile"]) {
                return Err(error);
            }
            let found = self.lock().files.get(file).cloned();
            found
                .map(String::into_bytes)
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        }

        fn remove(&self, _root: &str, file: &str) -> Result<(), GitCheckpointRemovalError> {
            if let Some((_, error)) = self.enter("remove", &["rm"]) {
                return Err(GitCheckpointRemovalError {
                    step: GitCheckpointRemovalStep::Remove,
                    kind: error.kind(),
                    path: file.to_string(),
                });
            }
            self.change(|play| {
                play.files.remove(file);
            });
            Ok(())
        }
    }

    /// The original's calls as this store makes them: its three calls of a save are one write.
    fn calls_of(calls: &Value) -> Vec<&'static str> {
        let calls = calls.as_array().expect("calls");
        calls
            .iter()
            .filter_map(|call| match call.as_str().expect("a name") {
                "mkdir" => Some("write"),
                "readFile" => Some("read"),
                "rm" => Some("remove"),
                _ => None,
            })
            .collect()
    }

    fn failure(error: &GitCheckpointStoreError) -> Value {
        match error {
            GitCheckpointStoreError::Write(error) => json!({ "error": error.code() }),
            GitCheckpointStoreError::Remove(error)
                if error.kind == io::ErrorKind::PermissionDenied =>
            {
                json!({ "error": "EACCES" })
            }
            other => json!({ "error": other.to_string() }),
        }
    }

    /// One step of a script, in the turn that was taken for it.
    fn play_step(
        store: &GitCheckpointStore,
        turn: &KeyTurn,
        place: &ManifestPlace,
        step: &Value,
    ) -> Value {
        let cancel = CancelToken::new();
        let nothing = json!({ "value": "undefined" });
        match text_at(step, 0) {
            "save" => {
                let meta = meta(text_at(step, 1), step[2].as_i64().expect("a time"));
                let saved = store.save_in(turn, place, &meta, &cancel);
                saved.map_or_else(|error| failure(&error), |()| nothing)
            }
            "delete" => {
                let deleted = store.delete_in(turn, place, &cancel);
                deleted.map_or_else(|error| failure(&error), |()| nothing)
            }
            _ => match store.load_in(turn, place, &cancel) {
                Ok(Some(meta)) => json!({ "createdAt": meta.created_at }),
                Ok(None) => json!({ "value": null }),
                Err(error) => failure(&error),
            },
        }
    }

    fn text_at(step: &Value, at: usize) -> &str {
        step[at].as_str().expect("a text")
    }

    #[test]
    fn the_calls_for_one_file_run_in_their_order() {
        let mut wrong = Vec::new();
        for row in rows("order", 11) {
            let name = text(&row, "name");
            let files = Arc::new(PlayFiles::default());
            let script = row["script"].as_object().expect("a script");
            let script = script
                .iter()
                .next()
                .map(|(call, steps)| (call.clone(), text_at(steps, 0).to_string()));
            let holds = script.as_ref().is_some_and(|(_, how)| how == "hold");
            files.lock().script = script;
            let store =
                GitCheckpointStore::with_files(Some("/root".to_string()), clock(), files.clone());
            let steps = row["steps"].as_array().expect("steps");
            let mut answers = vec![Value::Null; steps.len()];
            let (sender, ended) = mpsc::channel();
            thread::scope(|scope| {
                for (index, step) in steps.iter().enumerate() {
                    // The turns are taken here, so that their order is the script's.
                    let Some(place) = store.place(WORKSPACE, text_at(step, 1)) else {
                        wrong.push(format!("{name}: no place"));
                        continue;
                    };
                    let turn = store.turns.take(&place.file);
                    let (store, sender) = (&store, sender.clone());
                    scope.spawn(move || {
                        let answer = play_step(store, &turn, &place, step);
                        drop(turn);
                        let _ = sender.send((index, answer));
                    });
                    if holds && index == 0 && !files.wait_until(|play| play.held) {
                        wrong.push(format!("{name}: nothing is held"));
                    }
                }
                let mut left = steps.len();
                if holds {
                    let early = row["whileHeld"]["ended"].as_array().expect("a list");
                    for _ in early {
                        match ended.recv_timeout(LIMIT) {
                            Ok((index, answer)) => {
                                if !early.contains(&json!(index)) {
                                    wrong.push(format!("{name}: step {index} did not wait"));
                                }
                                answers[index] = answer;
                                left -= 1;
                            }
                            Err(_) => wrong.push(format!("{name}: a step waits for another file")),
                        }
                    }
                    // An end that must not come: this wait only gives a fault the time to show.
                    match ended.recv_timeout(Duration::from_millis(50)) {
                        Err(RecvTimeoutError::Timeout) => {}
                        Ok((index, answer)) => {
                            wrong.push(format!("{name}: step {index} did not wait"));
                            answers[index] = answer;
                            left -= 1;
                        }
                        Err(RecvTimeoutError::Disconnected) => {}
                    }
                    if files.lock().calls != calls_of(&row["whileHeld"]["calls"]) {
                        wrong.push(format!("{name}: the calls while one is held"));
                    }
                    files.change(|play| play.released = true);
                }
                for _ in 0..left {
                    match ended.recv_timeout(LIMIT) {
                        Ok((index, answer)) => answers[index] = answer,
                        Err(_) => wrong.push(format!("{name}: a step has not ended")),
                    }
                }
            });
            if files.lock().calls != calls_of(&row["calls"]) {
                wrong.push(format!("{name}: the calls"));
            }
            if json!(answers) != row["answers"] {
                wrong.push(format!("{name}: the answers"));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_token_ends_the_wait_for_the_turn_and_nothing_is_touched() {
        let files = Arc::new(PlayFiles::default());
        let store =
            GitCheckpointStore::with_files(Some("/root".to_string()), clock(), files.clone());
        let place = store.place(WORKSPACE, "c-1").expect("a place");
        let before = store.turns.take(&place.file);
        let mut wrong = Vec::new();
        for method in ["save", "load", "delete"] {
            let cancel = CancelToken::new();
            let (sender, ended) = mpsc::channel();
            thread::scope(|scope| {
                scope.spawn(|| {
                    let error = match method {
                        "save" => store.save(&meta("c-1", 1), &cancel).err(),
                        "load" => store.load(WORKSPACE, "c-1", &cancel).err(),
                        _ => store.delete(WORKSPACE, "c-1", &cancel).err(),
                    };
                    let _ = sender.send(matches!(
                        error,
                        Some(GitCheckpointStoreError::Cancelled(CancelReason::Shutdown))
                    ));
                });
                cancel.cancel(CancelReason::Shutdown);
                if ended.recv_timeout(LIMIT) != Ok(true) {
                    wrong.push(method.to_string());
                }
            });
        }
        drop(before);
        assert_none(&wrong);
        assert!(files.lock().calls.is_empty(), "nothing is touched");
    }

    /// A directory beside the test executable, gone with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable")
                .with_file_name(format!("checkpoint-store-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).expect("made");
            Scratch(path)
        }

        fn at(&self, path: &str) -> String {
            let path = self.0.join(path);
            path.to_str().expect("a text").to_string()
        }

        fn store(&self) -> GitCheckpointStore {
            GitCheckpointStore::new(Some(self.at("checkpoints")), clock())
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

    /// The directory of [`WORKSPACE`], by the `path` rows.
    const DIRECTORY: &str = "checkpoints/017094432d2c";

    fn removal_step(
        result: Result<(), GitCheckpointStoreError>,
    ) -> Option<GitCheckpointRemovalStep> {
        match result {
            Err(GitCheckpointStoreError::Remove(error)) => Some(error.step),
            _ => None,
        }
    }

    #[test]
    fn a_manifest_is_saved_replaced_loaded_and_deleted_on_the_disk() {
        let scratch = Scratch::new("whole");
        let store = scratch.store();
        let cancel = CancelToken::new();
        let load = || store.load(WORKSPACE, "c-1", &cancel).expect("no cancel");

        assert!(store.delete(WORKSPACE, "c-1", &cancel).is_ok(), "no root");
        assert!(load().is_none(), "nothing yet");
        assert!(!scratch.stands("checkpoints"), "neither makes a directory");

        for created_at in [1, 2] {
            store
                .save(&meta("c-1", created_at), &cancel)
                .expect("saved");
            assert!(load() == Some(meta("c-1", created_at)), "read back");
        }
        let names: Vec<_> = fs::read_dir(scratch.at(DIRECTORY))
            .expect("the directory")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(names, ["c-1.json"], "no lock and no temporary file is left");

        store.delete(WORKSPACE, "c-1", &cancel).expect("deleted");
        assert!(load().is_none(), "deleted");
        assert!(scratch.stands(DIRECTORY), "the directory stays");
        assert!(store.delete(WORKSPACE, "c-1", &cancel).is_ok(), "again");
    }

    #[test]
    fn a_strange_id_touches_nothing() {
        let scratch = Scratch::new("ids");
        let store = scratch.store();
        let cancel = CancelToken::new();
        store.save(&meta("c-1", 1), &cancel).expect("a plain id");
        let manifest = fs::read(scratch.at(&format!("{DIRECTORY}/c-1.json"))).expect("read");
        fs::create_dir(scratch.at(&format!("{DIRECTORY}/a"))).expect("made");
        let others = [
            "checkpoints/x.json",
            "x.json",
            &format!("{DIRECTORY}/a/b.json"),
        ];
        for other in others {
            fs::write(scratch.at(other), &manifest).expect("written");
        }
        let mut wrong = Vec::new();
        for id in REFUSED.into_iter().chain(["./a", "a\0b"]) {
            let saved = store.save(&meta(id, 2), &cancel);
            let deleted = store.delete(WORKSPACE, id, &cancel);
            let refused = |result| matches!(result, Err(GitCheckpointStoreError::Id));
            if !refused(saved) || !refused(deleted) {
                wrong.push(format!("{id:?} is not refused"));
            }
            if !matches!(store.load(WORKSPACE, id, &cancel), Ok(None)) {
                wrong.push(format!("{id:?} is loaded"));
            }
        }
        for other in others {
            if fs::read(scratch.at(other)).ok().as_ref() != Some(&manifest) {
                wrong.push(format!("{other} has changed"));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_delete_takes_one_file_or_one_link_and_nothing_behind_it() {
        let scratch = Scratch::new("links");
        let store = scratch.store();
        let cancel = CancelToken::new();
        let delete = |workspace, id| store.delete(workspace, id, &cancel);
        store.save(&meta("c-1", 1), &cancel).expect("saved");
        fs::create_dir(scratch.at("outside")).expect("made");
        fs::write(scratch.at("outside/c-1.json"), "kept").expect("written");

        let link = format!("{DIRECTORY}/link.json");
        symlink(scratch.at("outside/c-1.json"), scratch.at(&link)).expect("linked");
        assert!(delete(WORKSPACE, "link").is_ok(), "a link");
        assert!(!scratch.stands(&link), "the link is gone");
        assert!(scratch.stands("outside/c-1.json"), "its target stands");

        let directory = format!("{DIRECTORY}/dir.json");
        fs::create_dir(scratch.at(&directory)).expect("made");
        let step = removal_step(delete(WORKSPACE, "dir"));
        assert_eq!(step, Some(GitCheckpointRemovalStep::Directory));
        assert!(scratch.stands(&directory), "the directory stands");
        let loaded = store.load(WORKSPACE, "dir", &cancel);
        assert!(matches!(loaded, Ok(None)), "a directory is no manifest");

        let place = store.place("/work/beta", "c-1").expect("a place");
        let beta = PathBuf::from(place.file);
        symlink(scratch.at("outside"), beta.parent().expect("a parent")).expect("linked");
        let step = removal_step(delete("/work/beta", "c-1"));
        assert_eq!(step, Some(GitCheckpointRemovalStep::Outside));
        assert!(scratch.stands("outside/c-1.json"), "it stands");

        let relative = GitCheckpointStore::new(Some("relative".to_string()), clock());
        let step = removal_step(relative.delete(WORKSPACE, "c-1", &cancel));
        assert_eq!(step, Some(GitCheckpointRemovalStep::Arguments));
    }

    #[test]
    fn no_text_of_an_error_holds_a_path() {
        const MARK: &str = "marked-id";
        let path = format!("/root/{MARK}.json");
        let written = GitCheckpointStoreError::from(AtomicFileError::System {
            step: AtomicWriteStep::Rename,
            path: path.clone(),
            to: Some(path.clone()),
            error: io::Error::from_raw_os_error(13),
        });
        let renamed = AtomicFileError::NotRenamed { path: path.clone() }.into();
        let removed = GitCheckpointStoreError::Remove(GitCheckpointRemovalError {
            step: GitCheckpointRemovalStep::Directory,
            kind: io::ErrorKind::IsADirectory,
            path,
        });
        let mut wrong = Vec::new();
        for (name, error, shown) in [
            ("a write", written, "Rename, EACCES"),
            ("no rename", renamed, "Rename"),
            ("a removal", removed, "Directory, IsADirectory"),
            ("an id", GitCheckpointStoreError::Id, "no plain name"),
        ] {
            for (form, text) in [
                ("Display", error.to_string()),
                ("Debug", format!("{error:?}")),
            ] {
                if text.contains(MARK) {
                    wrong.push(format!("{name}: the {form} holds the path"));
                }
                if !text.contains(shown) {
                    wrong.push(format!("{name}: the {form} lacks the step or the kind"));
                }
            }
        }
        assert_none(&wrong);
    }
}
