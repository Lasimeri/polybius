//! Port of `packages/services/src/onboarding/localUsageEvidence.ts` (163 lines): does this computer
//! hold work of this program already. The introduction is shown only where it does not.
//!
//! Why three kinds of evidence: the task index is a projection that the session synchroniser fills
//! after the agent and the providers are ready, and the question is asked before that. An empty
//! index alone once took users with a history for new ones. Any one of these is enough:
//! 1. the task index, with the tasks that were deleted;
//! 2. the agent's session database, at a place that can be told for certain: the environment's two
//!    names, `storage.sessionDbPath` of the user's config file, the default place. A relative path
//!    is resolved by the agent against each workspace's directory, and a project's own config can
//!    name another place: both are unknown here, and the database is then not asked;
//! 3. the directory of the old task snapshots (`v2/sessions`, `.deleted.json` files included).
//!
//! What is NO evidence: that the index file or the session database exists (either can be empty),
//! and the directory `cli/sessions` (the output of workflows). What cannot be read is not absent:
//! every failure but "no such file" is an error, and the screen then shows no introduction.
//!
//! Differences:
//! - The default database and the config file lie below THIS program's data root name. No data root
//!   of the original is looked for.
//! - RECORDED DEVIATION: a config file that is no JSON is said to be so with its line and column.
//!   The original passes on the engine's text, which quotes the file (rows `config-broken`), and
//!   such a file can hold a key.
//! - The environment, the user's directory, the reader of the config file and the opener of the
//!   database are handed in: nothing here reads the process. The original's defaults for them
//!   (lines 85 to 87) are its caller's to give.
//! - An environment holds no undefined value here; the original passes over one.
//!
//! No Debug: [`ResolveAgentSessionDbPathOptions`] (an environment) and
//! [`CreateHasExistingLocalTaskOptions`] (its answers are a user's tasks).
//!
//! Proven by the 99 `resolve`, `session` and `check` rows of lanes/t26/local_usage_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured). Rows in a write-ahead log and a
//! damaged file are proven as the original's own tests state them, without a row. Read, not probed:
//! node names no path when the config file is a directory, the text here does.

use std::io;

use serde::de::IgnoredAny;
use serde_json::Value;
use zc_json::js_parse::js_json_parse;
use zc_json::number::is_js_whitespace;
use zc_libs::fsx::{io_error_code, io_error_description};
use zc_libs::posix_path::{is_absolute, join};
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::errors::SharedError;
use zc_shared::sqlite_migrations::contract::{SqlValue, SqliteConnection, row_value};

const DEFAULT_SESSION_DB_PATH: &str =
    concat!("~/", zc_shared::data_root_dir_name!(), "/cli/db/db.sqlite");

/// An error of a file call in node's words.
fn file_failure(error: &io::Error, call: &str, path: &str) -> SharedError {
    SharedError::message(match io_error_code(error) {
        Some(code) => format!("{code}: {}, {call} '{path}'", io_error_description(code)),
        None => error.to_string(),
    })
}

/// Whether a directory holds anything. Only a directory that does not exist is no evidence.
fn has_dir_entry(dir: &str) -> Result<bool, SharedError> {
    let first = match std::fs::read_dir(dir) {
        Ok(mut entries) => entries.next().transpose(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => Err(error),
    };
    first
        .map(|entry| entry.is_some())
        .map_err(|error| file_failure(&error, "scandir", dir))
}

/// The place that the agent would open too: `~/` below the user's directory, an absolute path as it
/// stands. A relative path depends on the agent's working directory and is unknown here.
fn resolve_mirrored_session_db_path(path: &str, home: &str) -> Option<String> {
    if let Some(rest) = path.strip_prefix("~/") {
        return Some(join(&[home, rest]));
    }
    is_absolute(path).then(|| path.to_owned())
}

/// The text without JavaScript's white space at its ends; `None` when nothing is left.
fn trimmed(text: &str) -> Option<&str> {
    Some(text.trim_matches(is_js_whitespace)).filter(|text| !text.is_empty())
}

/// The later of the two names wins, as in the command line's reading of its environment; an empty
/// later one hides the earlier one.
fn pick_env_session_db_path(env: &[(String, String)]) -> Option<&str> {
    env.iter()
        .rev()
        .find(|(name, _)| name == "ZCODE_SESSION_DB_PATH" || name == "ZCODE_SESSION_DB")
        .and_then(|(_, value)| trimmed(value))
}

/// The error for a config file that is no JSON: its place, nothing of its content.
fn not_json(raw: &str) -> SharedError {
    let place = match serde_json::from_str::<IgnoredAny>(raw) {
        // An end that comes too early is named by the column behind the last character.
        Err(error) => {
            let column = error.column() + usize::from(error.is_eof());
            format!(": line {}, column {column}", error.line())
        }
        Ok(_) => String::new(),
    };
    SharedError::Error {
        name: "SyntaxError".to_owned(),
        message: format!("the config file is not JSON{place}"),
    }
}

fn type_error(message: &str) -> SharedError {
    SharedError::Error {
        name: "TypeError".to_owned(),
        message: message.to_owned(),
    }
}

/// What [`resolve_agent_session_db_path`] is given.
pub struct ResolveAgentSessionDbPathOptions<'a> {
    /// The environment, in its order.
    pub env: &'a [(String, String)],
    /// The user's directory.
    pub homedir_path: &'a str,
    /// The user's config file; by default `cli/config.json` below this program's data root.
    pub user_config_path: Option<&'a str>,
    /// Reads the config file as text (bytes that are no UTF-8 replaced, as node reads it).
    pub read_config_file: &'a dyn Fn(&str) -> io::Result<String>,
}

/// Where the agent's session database lies. `None` is "cannot be told" (a relative path): the
/// caller then leaves this evidence out and guesses no default. A config file that cannot be read,
/// but for one that does not exist, is an error.
pub fn resolve_agent_session_db_path(
    options: &ResolveAgentSessionDbPathOptions<'_>,
) -> Result<Option<String>, SharedError> {
    let home = options.homedir_path;
    if let Some(from_env) = pick_env_session_db_path(options.env) {
        return Ok(resolve_mirrored_session_db_path(from_env, home));
    }

    // The command line keeps the user's config file in the user's directory, wherever the
    // application's own data directory lies.
    let default_config = join(&[home, ZCODE_DATA_ROOT_DIR_NAME, "cli", "config.json"]);
    let user_config_path = options.user_config_path.unwrap_or(&default_config);
    let raw = match (options.read_config_file)(user_config_path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(resolve_mirrored_session_db_path(
                DEFAULT_SESSION_DB_PATH,
                home,
            ));
        }
        Err(error) => return Err(file_failure(&error, "open", user_config_path)),
    };
    let parsed = js_json_parse(&raw).map_err(|_| not_json(&raw))?;
    if parsed.is_null() {
        return Err(type_error(
            "Cannot read properties of null (reading 'storage')",
        ));
    }
    let configured = match parsed
        .get("storage")
        .and_then(|storage| storage.get("sessionDbPath"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(path)) => trimmed(path),
        Some(_) => {
            return Err(type_error(
                "parsed.storage?.sessionDbPath?.trim is not a function",
            ));
        }
    };
    Ok(resolve_mirrored_session_db_path(
        configured.unwrap_or(DEFAULT_SESSION_DB_PATH),
        home,
    ))
}

/// Opens the database at a path, READ ONLY. Rows that are still in the write-ahead log are visible
/// to such a connection.
pub type OpenReadOnly<'a> = &'a dyn Fn(&str) -> Result<Box<dyn SqliteConnection>, SharedError>;

/// Whether the agent's session database holds at least one session. A database that does not exist
/// or has no table `session` holds none; every other failure is an error.
pub fn has_any_agent_session_row(
    db_path: &str,
    open: OpenReadOnly<'_>,
) -> Result<bool, SharedError> {
    match std::fs::metadata(db_path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(file_failure(&error, "stat", db_path)),
    }
    let db = open(db_path)?;
    // A command line that is writing just now is waited for shortly, not taken for a failure.
    db.exec("PRAGMA busy_timeout = 2000")?;
    let has_table = db.get(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'session') AS has",
        &[],
    )?;
    let has_table = has_table
        .as_ref()
        .and_then(|row| row_value(row, "has"))
        .and_then(SqlValue::as_integer);
    if has_table.unwrap_or(0) == 0 {
        return Ok(false);
    }
    Ok(db.get("SELECT 1 FROM session LIMIT 1", &[])?.is_some())
}

/// A question that is asked when its answer is needed.
pub type Ask<T> = Box<dyn Fn() -> Result<T, SharedError> + Send + Sync>;

/// What [`create_has_existing_local_task`] is given.
pub struct CreateHasExistingLocalTaskOptions<T> {
    /// The task index of the whole device. The caller asks it for deleted tasks too: they are
    /// evidence as well.
    pub list_index_tasks: Ask<Vec<T>>,
    /// Whether the agent's session database holds a session
    /// ([`resolve_agent_session_db_path`], then [`has_any_agent_session_row`]).
    pub has_agent_session_row: Ask<bool>,
    /// The directory of the old task snapshots (`v2/sessions` below the data root).
    pub resolve_legacy_task_sessions_dir: Ask<String>,
}

/// Whether this computer holds work of this program already.
pub type HasExistingLocalTask = Ask<bool>;

/// Joins the three kinds of evidence into one question. They are asked in their order, and none
/// after the first that answers yes or fails.
pub fn create_has_existing_local_task<T: 'static>(
    options: CreateHasExistingLocalTaskOptions<T>,
) -> HasExistingLocalTask {
    Box::new(move || {
        if !(options.list_index_tasks)()?.is_empty() || (options.has_agent_session_row)()? {
            return Ok(true);
        }
        has_dir_entry(&(options.resolve_legacy_task_sessions_dir)()?)
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use rusqlite::types::ValueRef;
    use serde_json::{Value, json};
    use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
    use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/local_usage_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text")
    }

    /// A directory beside the test executable, removed with its content.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let mut path = std::env::current_exe().expect("the test's own path");
            path.set_file_name(format!("local-usage-{name}-{}", std::process::id()));
            for part in ["empty", "full"] {
                fs::create_dir_all(path.join(part)).expect("a directory of the test");
            }
            fs::write(path.join("full/task-2.deleted.json"), "{}").expect("a file of the test");
            fs::write(path.join("file"), "definitely not a sqlite file").expect("a file");
            Scratch(path)
        }

        /// A path or a text of the record, in this directory.
        fn at(&self, masked: &str) -> String {
            masked.replace("SCRATCH", self.0.to_str().expect("a path in UTF-8"))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The same answer as the row's: the value, or the error's name and message.
    fn same(row: &Value, got: Result<Value, SharedError>, place: impl Fn(&str) -> String) -> bool {
        let answer = &row["answer"];
        match got {
            Ok(value) => {
                let expected = match &answer["value"] {
                    Value::String(path) => json!(place(path)),
                    other => other.clone(),
                };
                answer["error"].is_null() && value == expected
            }
            Err(SharedError::Error { name, message }) => {
                !answer["error"].is_null()
                    && name == text(&answer["error"]["name"])
                    && message == place(text(&answer["error"]["message"]))
            }
            Err(_) => false,
        }
    }

    fn own_root(masked: &str) -> String {
        masked.replace("@ROOT@", ZCODE_DATA_ROOT_DIR_NAME)
    }

    /// Runs one `resolve` row; answers what the function said and which files it asked for.
    fn resolve(row: &Value) -> (Result<Option<String>, SharedError>, Vec<String>) {
        let env: Vec<(String, String)> = row["env"]
            .as_array()
            .expect("pairs")
            .iter()
            .filter_map(|pair| Some((text(&pair[0]).to_owned(), pair[1].as_str()?.to_owned())))
            .collect();
        let read = Mutex::new(Vec::new());
        let got = resolve_agent_session_db_path(&ResolveAgentSessionDbPathOptions {
            env: &env,
            homedir_path: text(&row["place"]),
            user_config_path: row["userConfigPath"].as_str(),
            read_config_file: &|path| {
                read.lock().expect("one thread").push(path.to_owned());
                let config = &row["config"];
                let kind = match config["code"].as_str() {
                    None => return Ok(text(&config["text"]).to_owned()),
                    Some("ENOENT") => io::ErrorKind::NotFound,
                    Some("EACCES") => io::ErrorKind::PermissionDenied,
                    Some(_) => io::ErrorKind::NotADirectory,
                };
                Err(io::Error::new(kind, text(&config["message"])))
            },
        });
        (got, read.into_inner().expect("one thread"))
    }

    fn asked_for(row: &Value) -> Vec<String> {
        let read = row["read"].as_array().expect("paths");
        read.iter().map(|path| own_root(text(path))).collect()
    }

    #[test]
    fn the_path_of_the_session_database_is_the_originals_below_the_own_root() {
        let rows = rows("resolve");
        assert_eq!(rows.len(), 75);
        for row in rows {
            let name = text(&row["name"]);
            let (got, read) = resolve(&row);
            assert!(read == asked_for(&row), "the files asked for: {name}");
            if name.starts_with("config-broken") {
                continue;
            }
            let got = got.map(|path| path.map_or(Value::Null, Value::String));
            assert!(same(&row, got, own_root), "{name}");
        }
    }

    #[test]
    fn a_config_file_that_is_no_json_is_named_by_its_place_and_never_quoted() {
        let mut placed = 0;
        let rows = rows("resolve");
        let broken = rows
            .iter()
            .filter(|row| text(&row["name"]).starts_with("config-broken"));
        for row in broken {
            let name = text(&row["name"]);
            let Err(SharedError::Error {
                name: class,
                message,
            }) = resolve(row).0
            else {
                panic!("no error: {name}");
            };
            assert!(class == text(&row["answer"]["error"]["name"]), "{name}");
            let place = message.strip_prefix("the config file is not JSON: ");
            let place = place.unwrap_or_else(|| panic!("another text: {name}"));
            let numbers = place
                .strip_prefix("line ")
                .and_then(|rest| rest.split_once(", column "));
            let (line, column) = numbers.unwrap_or_else(|| panic!("no place: {name}"));
            let is_number = |digits: &str| digits.parse::<usize>().is_ok_and(|at| at > 0);
            assert!(is_number(line) && is_number(column), "{name}");
            // Where V8 names the place as well, it is the same one.
            let original = text(&row["answer"]["error"]["message"]);
            if original.contains("(line ") {
                placed += 1;
                let same = original.ends_with(&format!("(line {line} column {column})"));
                assert!(same, "another place: {name}");
            }
        }
        assert_eq!(placed, 4);
    }

    #[test]
    fn the_default_places_as_texts() {
        let read = Mutex::new(Vec::new());
        let got = resolve_agent_session_db_path(&ResolveAgentSessionDbPathOptions {
            env: &[],
            homedir_path: "/invented/place",
            user_config_path: None,
            read_config_file: &|path| {
                read.lock().expect("one thread").push(path.to_owned());
                Err(io::ErrorKind::NotFound.into())
            },
        });
        let root = format!("/invented/place/{ZCODE_DATA_ROOT_DIR_NAME}/cli");
        assert!(got == Ok(Some(format!("{root}/db/db.sqlite"))));
        assert!(*read.lock().expect("one thread") == [format!("{root}/config.json")]);
    }

    type Calls = Arc<Mutex<Vec<Value>>>;

    /// A base that records its calls and refuses one step.
    struct Base {
        db: rusqlite::Connection,
        calls: Calls,
        fail: Option<String>,
    }

    impl Base {
        fn step(&self, step: &str, call: Value) -> Result<(), SharedError> {
            self.calls.lock().expect("one thread").push(call);
            if self.fail.as_deref() == Some(step) {
                return Err(SharedError::message(format!("refused at {step}")));
            }
            Ok(())
        }
    }

    fn failure(error: rusqlite::Error) -> SharedError {
        SharedError::message(error.to_string())
    }

    impl SqliteConnection for Base {
        fn exec(&self, sql: &str) -> Result<(), SharedError> {
            self.step("exec", json!(["exec", sql]))?;
            self.db.execute_batch(sql).map_err(failure)
        }

        fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError> {
            assert!(params.is_empty(), "the two questions bind nothing");
            let step = if sql.contains("sqlite_master") {
                "master"
            } else {
                "rows"
            };
            self.step(step, json!(["prepare", sql]))?;
            let mut statement = self.db.prepare(sql).map_err(failure)?;
            let name = statement
                .column_names()
                .next()
                .expect("a column")
                .to_owned();
            let mut found = statement.query([]).map_err(failure)?;
            let mut answer = Vec::new();
            while let Some(row) = found.next().map_err(failure)? {
                let ValueRef::Integer(number) = row.get_ref(0).map_err(failure)? else {
                    panic!("both questions answer a whole number");
                };
                answer.push(vec![(name.clone(), SqlValue::Integer(number))]);
            }
            Ok(answer)
        }

        fn run(&self, _: &str, _: &[SqlValue]) -> Result<(), SharedError> {
            panic!("the check writes nothing")
        }

        fn is_transaction(&self) -> bool {
            !self.db.is_autocommit()
        }

        fn open(&self, _: &str, _: bool) -> Result<Box<dyn SqliteConnection>, SharedError> {
            panic!("the check opens one base")
        }
    }

    impl Drop for Base {
        fn drop(&mut self) {
            self.calls
                .lock()
                .expect("one thread")
                .push(json!(["close"]));
        }
    }

    #[test]
    fn the_session_table_is_asked_as_the_original_asks_it() {
        let scratch = Scratch::new("session");
        let rows = rows("session");
        assert_eq!(rows.len(), 14);
        for row in rows {
            let name = text(&row["name"]);
            let calls = Calls::default();
            let got = has_any_agent_session_row(&scratch.at(text(&row["path"])), &|path| {
                calls
                    .lock()
                    .expect("one thread")
                    .push(json!(["open", path]));
                if row["fail"] == "open" {
                    return Err(SharedError::message("refused at open"));
                }
                let db = rusqlite::Connection::open_in_memory().expect("a base in memory");
                for sql in row["before"].as_array().expect("statements") {
                    db.execute_batch(text(sql)).expect("the row's base");
                }
                Ok(Box::new(Base {
                    db,
                    calls: Arc::clone(&calls),
                    fail: row["fail"].as_str().map(str::to_owned),
                }))
            });
            let expected: Vec<Value> = row["calls"]
                .as_array()
                .expect("calls")
                .iter()
                .map(|call| match text(&call[0]) {
                    "open" => {
                        assert!(call[2] == json!({ "readOnly": true }), "{name}");
                        json!(["open", scratch.at(text(&call[1]))])
                    }
                    _ => call.clone(),
                })
                .collect();
            assert!(*calls.lock().expect("one thread") == expected, "{name}");
            let answer = same(&row, got.map(Value::Bool), |masked| scratch.at(masked));
            assert!(answer, "{name}");
        }
    }

    /// The two cases of the original's test file that need a base on the disk: rows that are still
    /// in the write-ahead log are seen, a damaged file is an error and no "nothing there".
    #[test]
    fn a_base_on_the_disk() {
        let scratch = Scratch::new("disk");
        let open = |path: &str| -> Result<Box<dyn SqliteConnection>, SharedError> {
            let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
            Ok(Box::new(Base {
                db: rusqlite::Connection::open_with_flags(path, flags).map_err(failure)?,
                calls: Calls::default(),
                fail: None,
            }))
        };
        let path = scratch.at("SCRATCH/db.sqlite");
        let writer = rusqlite::Connection::open(&path).expect("a base of the test");
        writer
            .execute_batch(
                "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;
                 CREATE TABLE session (id TEXT); INSERT INTO session VALUES ('s1');",
            )
            .expect("a row in the write-ahead log");
        assert!(has_any_agent_session_row(&path, &open) == Ok(true));
        drop(writer);
        assert!(has_any_agent_session_row(&scratch.at("SCRATCH/file"), &open).is_err());
    }

    #[test]
    fn the_three_kinds_of_evidence_are_asked_in_order() {
        let scratch = Scratch::new("check");
        let rows = rows("check");
        assert_eq!(rows.len(), 10);
        for row in rows {
            let name = text(&row["name"]).to_owned();
            let asked = Arc::new(Mutex::new(Vec::new()));
            let note = |what: &'static str| {
                let asked = Arc::clone(&asked);
                move || asked.lock().expect("one thread").push(what)
            };
            let (index, session, directory) = (note("index"), note("session"), note("directory"));
            let (tasks, found) = (row["tasks"].clone(), row["row"].clone());
            let place = row["directory"].as_str().map(|masked| scratch.at(masked));
            let check = create_has_existing_local_task(CreateHasExistingLocalTaskOptions {
                list_index_tasks: Box::new(move || {
                    index();
                    match tasks.as_u64() {
                        Some(count) => Ok(vec![(); usize::try_from(count).expect("a count")]),
                        None => Err(SharedError::message(text(&tasks))),
                    }
                }),
                has_agent_session_row: Box::new(move || {
                    session();
                    found
                        .as_bool()
                        .ok_or_else(|| SharedError::message(text(&found)))
                }),
                resolve_legacy_task_sessions_dir: Box::new(move || {
                    directory();
                    place
                        .clone()
                        .ok_or_else(|| SharedError::message("no directory"))
                }),
            });
            assert!(asked.lock().expect("one thread").is_empty(), "{name}");
            let got = check().map(Value::Bool);
            assert!(same(&row, got, |masked| scratch.at(masked)), "{name}");
            assert!(
                json!(*asked.lock().expect("one thread")) == row["asked"],
                "{name}"
            );
        }
    }
}
