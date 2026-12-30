//! Port of `packages/services/src/bots/repo.ts` (101 lines). THIS FILE WRITES TWO FILES OF A USER,
//! the bots' configuration and the bots' state, and it reads three older ones, which it never
//! writes and never removes.
//!
//! WHERE A PATH IS JOINED, A FILE OPENED AND A BYTE WRITTEN: every path is the directory that
//! [`BotsRepo::new`] was given and one of the five names of bots/config.rs, never an id;
//! [`BotsRepo::stored`] reads; [`BotsRepo::write`] writes, by `zc_libs::fsx::atomic_write_private`
//! (0600, a temporary file beside the target, then a rename), so the old file or the new one stands
//! whole. `zc_libs::fsx::with_file_lock` makes the directory if it is missing.
//!
//! THE FILE OF VERSION 3 ALONE COUNTS ONCE IT STANDS. One that is damaged is an error and is neither
//! replaced nor overwritten. Only where it is missing is an older file imported, or the default
//! taken, and written under the same lock. AN OLDER FILE THAT IS DAMAGED IS AN ERROR TOO AND NOTHING
//! IS WRITTEN: a default in its place would lose the user's bots for good.
//!
//! WHAT THE FILES HOLD: the names under which a bot's credential and its webhook's secret are kept,
//! never the secrets; an address that a user wrote, which can carry a key; and of a conversation its
//! open questions, its answers and its ids. So no type of this file derives a Debug, no error names a
//! value, a path or a bot's id, and nothing is logged; the debug text of [`BotsRepoError`] is its
//! display text, by the coordinator's change. `BotConfig` of zc-shared (bots/bots.rs 286)
//! derives a Debug that shows `webhook_url` (305): a debt of that file; this one formats none.
//!
//! NO BOUND: a file is read whole, whatever its size, as in the original.
//!
//! LOCKS: one for each of the two files, the queue of this process first and the lock between
//! processes behind it; the two files' locks are never held together, and no code of a caller runs
//! under one.
//!
//! RECORDED DEVIATIONS, by the coordinator's rulings:
//! 1. `update` OF [`BotsRepo::update_context`] CAN RUN MORE THAN ONCE AND MUST HAVE NO EFFECT BESIDE
//!    ITS ANSWER. The original runs it once, under the lock (the calls of every `update` row). Here
//!    it runs with nothing held; the state is then read again under the lock, and only if the bot's
//!    context is still the one that `update` saw is its answer written, else `update` is asked again
//!    with the new one. There is no limit of rounds: each one more means that another writer got
//!    through. The token ends them.
//! 2. An id that names what every JavaScript object inherits (`constructor`, `__proto__`) has no
//!    context until one is stored; the original hands `update` the inherited thing (4 rows).
//! 3. An import answers beside the value what it left out ([`BotsRead::left_out`]). It is empty but
//!    in the one call that imports.
//! 4. A blocking call takes a cancel token; it is asked before each round and before a write.
//! 5. The errors' texts are the port's own; the original hands on those of node, of the JSON parser
//!    and of the schema.
//! 6. The directory is handed in and must be absolute; the original asks `getAppConfigDir()`.
//!
//! KEPT: a member of a context that the schema does not know is dropped by the next write of any
//! context; an unknown member of a bot or of a file refuses the file.
//!
//! DEBT, the coordinator's: a process that is killed while it writes can leave
//! `.<name>.<pid>.<ms>.<hex>.tmp` (0600), which no sweep takes.
//!
//! Rows: lanes/t26/bots_repo_probe.out, 63 of node 26.15.0 (24.14.0, which the original pins, is not
//! measured). The original's lock and writer are doubles there and were not run.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use zc_json::js_parse::js_json_parse;
use zc_json::stringify::to_string_pretty;
use zc_libs::fsx::{FileLockOptions, FsxError, atomic_write_private, with_file_lock};
use zc_rt::{CancelReason, CancelToken};
use zc_schema::schema::Schema;
use zc_schema::typed;
use zc_shared::bots::{
    BotContextState, BotsConfigFile, BotsStateFile, bots_config_file_schema, bots_state_file_schema,
};
use zc_shared::errors::SharedError;

use super::config::{
    BOTS_CONFIG_FILE, BOTS_LEGACY_CONFIG_FILE, BOTS_LEGACY_STATE_FILE, BOTS_STATE_FILE,
    BOTS_V2_STATE_FILE, create_default_bots_config,
};
use super::storage_migration::{
    ImportedBotFile, LeftOut, import_legacy_bot_config, import_legacy_bot_state,
};

/// Which file an error speaks of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BotsFile {
    /// The configuration of version 3.
    Config,
    /// The state of version 3.
    State,
    /// The configuration of an older version.
    OldConfig,
    /// The state of an older version.
    OldState,
}

impl fmt::Display for BotsFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BotsFile::Config => "The bots' configuration file",
            BotsFile::State => "The bots' state file",
            BotsFile::OldConfig => "The bots' old configuration file",
            BotsFile::OldState => "The bots' old state file",
        })
    }
}

/// What a call of [`BotsRepo`] fails with. No text of it holds a path, an id or a content.
pub enum BotsRepoError {
    /// The caller's token fired.
    Cancelled(CancelReason),
    /// The directory handed to [`BotsRepo::new`] is not absolute.
    DirectoryNotAbsolute,
    /// The file stands and could not be read; the code is the system's.
    Read(BotsFile, Option<&'static str>),
    /// The file's lock could not be taken.
    Lock(BotsFile),
    /// The file could not be written; the code is the system's.
    Write(BotsFile, Option<&'static str>),
    /// The file holds no JSON.
    Json(BotsFile),
    /// The file, or what was to be written into it, has another form; with the number of the
    /// schema's issues where a schema judged it.
    Form(BotsFile, Option<usize>),
}

impl fmt::Display for BotsRepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let coded = |f: &mut fmt::Formatter<'_>, file: &BotsFile, what: &str, code: &Option<_>| {
            write!(f, "{file} could not be {what}")?;
            code.map_or(Ok(()), |code: &str| write!(f, " ({code})"))
        };
        match self {
            BotsRepoError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            BotsRepoError::DirectoryNotAbsolute => {
                f.write_str("The directory of the bots' files is not an absolute path")
            }
            BotsRepoError::Read(file, code) => coded(f, file, "read", code),
            BotsRepoError::Lock(file) => write!(f, "{file} could not be locked"),
            BotsRepoError::Write(file, code) => coded(f, file, "written", code),
            BotsRepoError::Json(file) => write!(f, "{file} is not valid JSON"),
            BotsRepoError::Form(file, issues) => {
                write!(f, "{file} does not have the expected form")?;
                match issues {
                    None => Ok(()),
                    Some(1) => f.write_str(" (1 issue)"),
                    Some(issues) => write!(f, " ({issues} issues)"),
                }
            }
        }
    }
}

/// The debug text is the display text: no variant holds a path, an id or a content.
impl fmt::Debug for BotsRepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for BotsRepoError {}

/// An answer, and beside it what the import of an older file left out.
pub struct BotsRead<T> {
    /// The answer.
    pub value: T,
    /// Places and reasons, never a value; empty in every call that imported nothing.
    pub left_out: Vec<LeftOut>,
}

/// One of the two files: its names, its form and what stands in its place while it is missing.
struct Kind {
    file: BotsFile,
    name: &'static str,
    old_file: BotsFile,
    /// The older files; the first that stands is imported.
    old_names: &'static [&'static str],
    schema: fn() -> Schema,
    default: fn() -> Result<Value, serde_json::Error>,
    import: fn(&Value) -> Result<ImportedBotFile, SharedError>,
}

const CONFIG: Kind = Kind {
    file: BotsFile::Config,
    name: BOTS_CONFIG_FILE,
    old_file: BotsFile::OldConfig,
    old_names: &[BOTS_LEGACY_CONFIG_FILE],
    schema: bots_config_file_schema,
    default: || serde_json::to_value(create_default_bots_config()),
    import: import_legacy_bot_config,
};

const STATE: Kind = Kind {
    file: BotsFile::State,
    name: BOTS_STATE_FILE,
    old_file: BotsFile::OldState,
    old_names: &[BOTS_V2_STATE_FILE, BOTS_LEGACY_STATE_FILE],
    schema: bots_state_file_schema,
    default: || Ok(json!({ "version": 3, "bots": {} })),
    import: import_legacy_bot_state,
};

/// A file as the schema answers it, and as its type.
struct Loaded<T> {
    json: Value,
    value: T,
    left_out: Vec<LeftOut>,
}

/// What `kind`'s schema makes of `value`, and its type; an error speaks of `file`.
fn judge<T: DeserializeOwned>(
    kind: &Kind,
    file: BotsFile,
    value: &Value,
) -> Result<(Value, T), BotsRepoError> {
    let json = (kind.schema)()
        .parse(value)
        .map_err(|error| BotsRepoError::Form(file, Some(error.issues.len())))?;
    let typed = typed::from_value(json.clone()).map_err(|_| BotsRepoError::Form(file, None))?;
    Ok((json, typed))
}

/// The stored context of a bot.
fn context_of<'a>(state: &'a Value, bot_id: &str) -> Option<&'a Value> {
    state.get("bots")?.as_object()?.get(bot_id)
}

/// The type of a stored context.
fn typed_context(context: Option<&Value>) -> Result<Option<BotContextState>, BotsRepoError> {
    context
        .map(|context| typed::from_value(context.clone()))
        .transpose()
        .map_err(|_| BotsRepoError::Form(BotsFile::State, None))
}

fn check(cancel: &CancelToken) -> Result<(), BotsRepoError> {
    match cancel.reason() {
        Some(reason) => Err(BotsRepoError::Cancelled(reason)),
        None => Ok(()),
    }
}

/// How the disk is written; a test hands in one that refuses.
type WritePrivate = fn(&Path, &[u8], &CancelToken) -> Result<(), FsxError>;

/// One round of [`BotsRepo::update_context`] under the lock.
enum Round {
    Written(Option<Value>),
    Changed(Loaded<BotsStateFile>),
}

/// The bots' files (`BotsRepo`).
pub struct BotsRepo {
    config_dir: PathBuf,
    write_private: WritePrivate,
}

impl BotsRepo {
    /// A repository over the program's configuration directory, which must be an absolute path.
    pub fn new(config_dir: impl Into<PathBuf>) -> Result<Self, BotsRepoError> {
        let config_dir = config_dir.into();
        if !config_dir.is_absolute() {
            return Err(BotsRepoError::DirectoryNotAbsolute);
        }
        Ok(BotsRepo {
            config_dir,
            write_private: atomic_write_private,
        })
    }

    /// The JSON of a file (`readOptionalJson`); one that does not exist is none.
    fn stored(&self, name: &str, file: BotsFile) -> Result<Option<Value>, BotsRepoError> {
        let bytes = match std::fs::read(self.config_dir.join(name)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(BotsRepoError::Read(file, FsxError::Io(error).code())),
        };
        // node decodes with loss too; the parser's message can quote the file and is dropped.
        js_json_parse(&String::from_utf8_lossy(&bytes))
            .map(Some)
            .map_err(|_| BotsRepoError::Json(file))
    }

    /// Writes `json` as the original does: two spaces, one newline at the end.
    fn write(&self, kind: &Kind, json: &Value, cancel: &CancelToken) -> Result<(), BotsRepoError> {
        check(cancel)?;
        let text = format!("{}\n", to_string_pretty(json, 2));
        let path = self.config_dir.join(kind.name);
        match (self.write_private)(&path, text.as_bytes(), cancel) {
            Ok(()) => Ok(()),
            Err(FsxError::Cancelled(reason)) => Err(BotsRepoError::Cancelled(reason)),
            Err(error) => Err(BotsRepoError::Write(kind.file, error.code())),
        }
    }

    /// Runs `task` under the lock of `kind`'s file.
    fn locked<T>(
        &self,
        kind: &Kind,
        cancel: &CancelToken,
        task: impl FnOnce() -> Result<T, BotsRepoError>,
    ) -> Result<T, BotsRepoError> {
        check(cancel)?;
        let path = self.config_dir.join(kind.name);
        match with_file_lock(&path, cancel, &FileLockOptions::default(), task) {
            Ok(answer) => answer,
            Err(FsxError::Cancelled(reason)) => Err(BotsRepoError::Cancelled(reason)),
            Err(_) => Err(BotsRepoError::Lock(kind.file)),
        }
    }

    /// The file of version 3; where it is missing, what an older one or the default gives, written
    /// in its place. The caller holds the lock.
    fn load<T: DeserializeOwned>(
        &self,
        kind: &Kind,
        cancel: &CancelToken,
    ) -> Result<Loaded<T>, BotsRepoError> {
        if let Some(current) = self.stored(kind.name, kind.file)? {
            let (json, value) = judge(kind, kind.file, &current)?;
            return Ok(Loaded {
                json,
                value,
                left_out: Vec::new(),
            });
        }
        let mut old = None;
        for name in kind.old_names {
            old = self.stored(name, kind.old_file)?;
            if old.is_some() {
                break;
            }
        }
        let (file, start) = match old {
            Some(old) => {
                let imported = (kind.import)(&old);
                let start = imported.map_err(|_| BotsRepoError::Form(kind.old_file, None))?;
                (kind.old_file, start)
            }
            None => {
                let value = (kind.default)().map_err(|_| BotsRepoError::Form(kind.file, None))?;
                let left_out = Vec::new();
                (kind.file, ImportedBotFile { value, left_out })
            }
        };
        let (json, value) = judge(kind, file, &start.value)?;
        self.write(kind, &json, cancel)?;
        Ok(Loaded {
            json,
            value,
            left_out: start.left_out,
        })
    }

    fn read<T: DeserializeOwned>(
        &self,
        kind: &Kind,
        cancel: &CancelToken,
    ) -> Result<BotsRead<T>, BotsRepoError> {
        let loaded = self.locked(kind, cancel, || self.load(kind, cancel))?;
        Ok(BotsRead {
            value: loaded.value,
            left_out: loaded.left_out,
        })
    }

    /// Judges `value` first and takes the lock only for the write; what stood is not read.
    fn replace<T: DeserializeOwned>(
        &self,
        kind: &Kind,
        value: Result<Value, serde_json::Error>,
        cancel: &CancelToken,
    ) -> Result<T, BotsRepoError> {
        let value = value.map_err(|_| BotsRepoError::Form(kind.file, None))?;
        let (json, typed) = judge(kind, kind.file, &value)?;
        self.locked(kind, cancel, || self.write(kind, &json, cancel))?;
        Ok(typed)
    }

    /// The configuration (`readConfig`).
    pub fn read_config(
        &self,
        cancel: &CancelToken,
    ) -> Result<BotsRead<BotsConfigFile>, BotsRepoError> {
        self.read(&CONFIG, cancel)
    }

    /// Overwrites the configuration and answers what was written (`writeConfig`).
    pub fn write_config(
        &self,
        config: &BotsConfigFile,
        cancel: &CancelToken,
    ) -> Result<BotsConfigFile, BotsRepoError> {
        self.replace(&CONFIG, serde_json::to_value(config), cancel)
    }

    /// The state of every bot (`readState`).
    pub fn read_state(
        &self,
        cancel: &CancelToken,
    ) -> Result<BotsRead<BotsStateFile>, BotsRepoError> {
        self.read(&STATE, cancel)
    }

    /// Changes the context of one bot and leaves every other as it stands (`updateContext`). A none
    /// that `update` answers removes the context. The answer is the context as it was written.
    ///
    /// `update` CAN RUN MORE THAN ONCE AND MUST HAVE NO EFFECT BESIDE ITS ANSWER: it is asked with
    /// no lock held, and again with the new context where another writer changed this bot's context
    /// meanwhile.
    pub fn update_context(
        &self,
        bot_id: &str,
        mut update: impl FnMut(Option<&BotContextState>) -> Option<BotContextState>,
        cancel: &CancelToken,
    ) -> Result<BotsRead<Option<BotContextState>>, BotsRepoError> {
        let mut loaded: Loaded<BotsStateFile> =
            self.locked(&STATE, cancel, || self.load(&STATE, cancel))?;
        let mut left_out = Vec::new();
        loop {
            left_out.append(&mut loaded.left_out);
            let seen = context_of(&loaded.json, bot_id);
            check(cancel)?;
            let next = update(typed_context(seen)?.as_ref())
                .map(serde_json::to_value)
                .transpose()
                .map_err(|_| BotsRepoError::Form(BotsFile::State, None))?;
            let round = self.locked(&STATE, cancel, || {
                let mut now: Loaded<BotsStateFile> = self.load(&STATE, cancel)?;
                if context_of(&now.json, bot_id) != seen {
                    return Ok(Round::Changed(now));
                }
                if let Some(bots) = now.json.get_mut("bots").and_then(Value::as_object_mut) {
                    match next {
                        Some(next) => bots.insert(bot_id.to_string(), next),
                        // `remove` would put the last bot into the gap.
                        None => bots.shift_remove(bot_id),
                    };
                }
                let (json, _) = judge::<BotsStateFile>(&STATE, BotsFile::State, &now.json)?;
                self.write(&STATE, &json, cancel)?;
                Ok(Round::Written(context_of(&json, bot_id).cloned()))
            })?;
            match round {
                Round::Written(context) => {
                    let value = typed_context(context.as_ref())?;
                    return Ok(BotsRead { value, left_out });
                }
                Round::Changed(now) => loaded = now,
            }
        }
    }

    /// Overwrites the state and answers what was written (`writeState`).
    pub fn write_state(
        &self,
        state: &BotsStateFile,
        cancel: &CancelToken,
    ) -> Result<BotsStateFile, BotsRepoError> {
        self.replace(&STATE, serde_json::to_value(state), cancel)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs::{self, Permissions};
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    use zc_json::stringify::to_string;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/bots_repo_probe.out");

    /// A directory of its own beside the test executable, removed at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable has a path")
                .with_file_name(format!("bots-repo-{}-{name}", std::process::id()));
            fs::create_dir_all(&path).expect("the test's directory is made");
            Scratch(path)
        }

        fn put(&self, name: &str, text: &str) {
            fs::write(self.0.join(name), text).expect("a file of the test is written");
        }

        fn repo(&self) -> BotsRepo {
            built(BotsRepo::new(&self.0))
        }

        /// Every entry of the directory; one that is no readable file has no text.
        fn files(&self) -> BTreeMap<String, Option<String>> {
            let entries = fs::read_dir(&self.0).expect("the test's directory is read");
            entries
                .map(|entry| entry.expect("an entry is read"))
                .map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    (name, fs::read_to_string(entry.path()).ok())
                })
                .collect()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn built<T>(answer: Result<T, BotsRepoError>) -> T {
        answer.unwrap_or_else(|error| panic!("{error}"))
    }

    fn failure<T>(answer: Result<T, BotsRepoError>) -> String {
        answer
            .err()
            .map_or("no error".to_string(), |error| error.to_string())
    }

    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, Permissions::from_mode(mode)).expect("the rights are set");
    }

    fn refuse_to_write(_: &Path, _: &[u8], _: &CancelToken) -> Result<(), FsxError> {
        Err(FsxError::Io(io::Error::from_raw_os_error(28)))
    }

    /// The port's text for the error of a row: the step and the file are those of its last call.
    fn text_of_the_error(row: &Value) -> String {
        let calls = row["calls"].as_array().expect("calls");
        let mut last = calls.iter().filter_map(Value::as_str);
        let last = last.rfind(|call| !call.starts_with("unlock") && *call != "update");
        let of_the_op = if row["op"] == "writeConfig" {
            "read bot-config.v3.json"
        } else {
            "read bot-state.v3.json"
        };
        let (step, name) = last.unwrap_or(of_the_op).split_once(' ').expect("a call");
        let file = match name {
            "bot-config.v3.json" => "The bots' configuration file",
            "bot-config.json" => "The bots' old configuration file",
            "bot-state.v3.json" => "The bots' state file",
            _ => "The bots' old state file",
        };
        match (row["error"].as_str().expect("an error"), step) {
            ("SyntaxError", _) => format!("{file} is not valid JSON"),
            ("ZodError", _) => match row["issues"].as_u64().expect("issues") {
                1 => format!("{file} does not have the expected form (1 issue)"),
                issues => format!("{file} does not have the expected form ({issues} issues)"),
            },
            (_, "lock") => format!("{file} could not be locked"),
            (code, "read") => format!("{file} could not be read ({code})"),
            (code, _) => format!("{file} could not be written ({code})"),
        }
    }

    /// An answer of the original; what a bot's id inherits counts as absent.
    fn wanted_context(value: &Value) -> String {
        match value.as_str() {
            Some(_) => "absent".to_string(),
            None => to_string(value),
        }
    }

    fn text_of_context(context: Option<&BotContextState>) -> String {
        context.map_or("absent".to_string(), |context| {
            to_string(&serde_json::to_value(context).expect("a context is JSON"))
        })
    }

    #[test]
    fn every_case_goes_as_its_row() {
        let mut wrong = Vec::new();
        let mut seen_rows = 0;
        for (line, text) in RECORD.lines().enumerate().skip(1) {
            let row: Value = serde_json::from_str(text).expect("a row is JSON");
            seen_rows += 1;
            let mut say = |part: &str| wrong.push(format!("{} / {part}", row["name"]));
            let scratch = Scratch::new(&format!("row-{line}"));
            let stored = row["files"].as_object().expect("files");
            for (name, text) in stored {
                scratch.put(name, text.as_str().expect("a file is a text"));
            }
            let mut repo = scratch.repo();
            for (call, _) in row["refuse"].as_object().into_iter().flatten() {
                match call.split_once(' ').expect("a call") {
                    ("read", name) => mode(&scratch.0.join(name), 0o000),
                    ("lock", _) => mode(&scratch.0, 0o555),
                    _ => repo.write_private = refuse_to_write,
                }
            }

            let cancel = CancelToken::new();
            let mut seen = Vec::new();
            let answer = match row["op"].as_str().expect("an op") {
                "readConfig" => repo.read_config(&cancel).map(|read| {
                    let value = serde_json::to_value(read.value).expect("JSON");
                    (to_string(&value), read.left_out)
                }),
                "readState" => repo.read_state(&cancel).map(|read| {
                    let value = serde_json::to_value(read.value).expect("JSON");
                    (to_string(&value), read.left_out)
                }),
                "writeConfig" => {
                    let input = typed::from_value(row["input"].clone())
                        .ok()
                        .unwrap_or_else(|| panic!("the row's input has its type"));
                    repo.write_config(&input, &cancel).map(|config| {
                        let value = serde_json::to_value(config).expect("JSON");
                        (to_string(&value), Vec::new())
                    })
                }
                "writeState" => {
                    let input = typed::from_value(row["input"].clone())
                        .ok()
                        .unwrap_or_else(|| panic!("the row's input has its type"));
                    repo.write_state(&input, &cancel).map(|state| {
                        let value = serde_json::to_value(state).expect("JSON");
                        (to_string(&value), Vec::new())
                    })
                }
                _ => {
                    let update = |current: Option<&BotContextState>| {
                        seen.push(text_of_context(current));
                        match row["give"].as_str() {
                            Some("none") => None,
                            Some(_) => current.cloned(),
                            None => typed::from_value(row["give"].clone()).ok(),
                        }
                    };
                    repo.update_context(row["bot"].as_str().expect("a bot"), update, &cancel)
                        .map(|read| (text_of_context(read.value.as_ref()), read.left_out))
                }
            };

            mode(&scratch.0, 0o755);
            for name in stored.keys() {
                mode(&scratch.0.join(name), 0o644);
            }
            match answer {
                Err(error) if row["error"].is_string() => {
                    if error.to_string() != text_of_the_error(&row) {
                        say("the error's text");
                    }
                }
                Err(_) => say("an error where the original answers"),
                Ok(_) if row["error"].is_string() => say("an answer where the original fails"),
                Ok((answer, left_out)) => {
                    let wanted = match row["kind"].as_str() {
                        Some("update") => wanted_context(&row["answer"]),
                        _ => to_string(&row["answer"]),
                    };
                    if answer != wanted {
                        say("the answer");
                    }
                    let loses = row["name"]
                        .as_str()
                        .is_some_and(|name| name.contains("loses"));
                    if left_out.is_empty() == loses {
                        say("what was left out");
                    }
                }
            }
            if let Some(wanted) = row["seen"].as_array() {
                let wanted: Vec<String> = wanted.iter().map(wanted_context).collect();
                if seen != wanted {
                    say("what the update saw");
                }
            }
            // The bytes of every file, and no lock and no temporary file beside them.
            let after = row["after"].as_object().expect("after");
            let mut files = BTreeMap::new();
            for (name, text) in stored.iter().chain(after) {
                files.insert(name.clone(), text.as_str().map(str::to_string));
            }
            if scratch.files() != files {
                say("the files");
            }
            for name in after.keys() {
                // A file that was not replaced has the rights that the lines above gave it.
                let path = scratch.0.join(name);
                let made = fs::metadata(&path).map(|meta| meta.permissions().mode() & 0o777);
                if !stored.contains_key(name) && made.ok() != Some(0o600) {
                    say("the rights");
                }
            }
        }
        assert_eq!(seen_rows, 62, "rows");
        assert!(wrong.is_empty(), "{} parts: {wrong:#?}", wrong.len());
    }

    fn context(bot: &str, workspace: &str) -> Value {
        json!({
            "botId": bot, "workspacePath": workspace, "mode": "draft", "activeTaskId": null,
            "updatedAt": 1_700_000_000_000_i64,
        })
    }

    fn typed_of(context: Value) -> BotContextState {
        typed::from_value(context)
            .ok()
            .unwrap_or_else(|| panic!("a context of the test has its type"))
    }

    /// The stored contexts as pairs of id and workspace, in the file's order.
    fn workspaces(scratch: &Scratch) -> Vec<(String, String)> {
        let text = scratch.files().remove("bot-state.v3.json").flatten();
        let state: Value = serde_json::from_str(&text.expect("a state stands")).expect("JSON");
        let bots = state["bots"].as_object().expect("bots");
        let pair = |(id, context): (&String, &Value)| {
            let workspace = context["workspacePath"].as_str().unwrap_or_default();
            (id.clone(), workspace.to_string())
        };
        bots.iter().map(pair).collect()
    }

    fn pairs(wanted: &[(&str, &str)]) -> Vec<(String, String)> {
        let pair = |(id, workspace): &(&str, &str)| (id.to_string(), workspace.to_string());
        wanted.iter().map(pair).collect()
    }

    fn three_bots() -> String {
        let bots = json!({
            "a": context("a", "/work/a"), "b": context("b", "/work/b"), "c": context("c", "/work/c"),
        });
        json!({ "version": 3, "bots": bots }).to_string()
    }

    #[test]
    fn an_update_that_another_writer_overtook_is_asked_again() {
        let scratch = Scratch::new("overtaken");
        scratch.put("bot-state.v3.json", &three_bots());
        let (repo, other) = (scratch.repo(), scratch.repo());
        let cancel = CancelToken::new();
        let mut seen = Vec::new();
        let read = built(repo.update_context(
            "a",
            |current| {
                seen.push(current.map(|context| context.workspace_path.clone()));
                if seen.len() == 1 {
                    for (id, workspace) in
                        [("a", "/work/other"), ("b", "/work/b2"), ("d", "/work/d")]
                    {
                        let given = |_: Option<&_>| Some(typed_of(context(id, workspace)));
                        built(other.update_context(id, given, &cancel));
                    }
                }
                let mut next = current.cloned()?;
                next.workspace_path.push_str("/mine");
                Some(next)
            },
            &cancel,
        ));
        let wanted = ["/work/a", "/work/other"].map(|path| Some(path.to_string()));
        assert!(
            seen == wanted,
            "the update sees the first value, then the other writer's"
        );
        let answer = read.value.map(|context| context.workspace_path);
        assert!(
            answer.as_deref() == Some("/work/other/mine"),
            "the answer is the second"
        );
        let wanted = pairs(&[
            ("a", "/work/other/mine"),
            ("b", "/work/b2"),
            ("c", "/work/c"),
            ("d", "/work/d"),
        ]);
        assert!(
            workspaces(&scratch) == wanted,
            "the entries of both writers stand"
        );
    }

    #[test]
    fn a_context_that_is_removed_leaves_the_order_of_the_others() {
        let scratch = Scratch::new("removed");
        scratch.put("bot-state.v3.json", &three_bots());
        let read = built(
            scratch
                .repo()
                .update_context("a", |_| None, &CancelToken::new()),
        );
        assert!(read.value.is_none(), "no context is answered");
        let wanted = pairs(&[("b", "/work/b"), ("c", "/work/c")]);
        assert!(
            workspaces(&scratch) == wanted,
            "the others stand in their order"
        );
    }

    #[test]
    fn a_token_that_fired_ends_every_call_and_nothing_is_written() {
        let scratch = Scratch::new("token");
        let repo = scratch.repo();
        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        let config = create_default_bots_config();
        let state = BotsStateFile {
            version: 3,
            bots: serde_json::Map::new(),
        };
        let asked = |_: Option<&BotContextState>| -> Option<BotContextState> {
            panic!("the update is asked behind the token")
        };
        let answers = [
            ("read_config", repo.read_config(&fired).err()),
            ("write_config", repo.write_config(&config, &fired).err()),
            ("read_state", repo.read_state(&fired).err()),
            ("write_state", repo.write_state(&state, &fired).err()),
            (
                "update_context",
                repo.update_context("a", asked, &fired).err(),
            ),
        ];
        for (name, error) in answers {
            let cancelled = matches!(error, Some(BotsRepoError::Cancelled(CancelReason::User)));
            assert!(cancelled, "{name} is cancelled");
        }
        assert!(scratch.files().is_empty(), "nothing is written");

        // A token that fires while the update runs: its answer is not written.
        scratch.put("bot-state.v3.json", &three_bots());
        let token = CancelToken::new();
        let update = |current: Option<&BotContextState>| {
            token.cancel(CancelReason::User);
            let _ = current;
            None
        };
        let answer = repo.update_context("a", update, &token);
        let cancelled = matches!(answer, Err(BotsRepoError::Cancelled(CancelReason::User)));
        assert!(cancelled, "the update's round is cancelled");
        let text = scratch.files().remove("bot-state.v3.json").flatten();
        assert!(text == Some(three_bots()), "the state stands as it was");
    }

    #[test]
    fn a_directory_that_is_not_absolute_is_refused() {
        for directory in ["", "config", "./config", "../config"] {
            let text = failure(BotsRepo::new(directory));
            let wanted = "The directory of the bots' files is not an absolute path";
            assert_eq!(text, wanted, "a relative directory");
        }
    }

    #[test]
    fn the_debug_text_of_an_error_is_its_display_text() {
        let errors = [
            BotsRepoError::Cancelled(CancelReason::User),
            BotsRepoError::DirectoryNotAbsolute,
            BotsRepoError::Read(BotsFile::Config, Some("EACCES")),
            BotsRepoError::Lock(BotsFile::State),
            BotsRepoError::Write(BotsFile::OldConfig, None),
            BotsRepoError::Json(BotsFile::OldState),
            BotsRepoError::Form(BotsFile::State, Some(2)),
        ];
        for error in errors {
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(format!("{as_error:?}"), error.to_string(), "the two texts");
        }
    }
}
