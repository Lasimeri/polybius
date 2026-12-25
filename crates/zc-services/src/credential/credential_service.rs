//! Port of `packages/services/src/credential/credentialService.ts` (168 lines): the credentials of
//! the user in one JSON file, `credentials.json` in the application's config directory, each value
//! encrypted before it is written.
//!
//! A value of an older version that was stored plain is answered as it is. Saving another key writes
//! it back unchanged; only a save of its own key encrypts it.
//!
//! Differences:
//! - `save` and `delete` with the original's optional guard are
//!   [`LocalCredentialService::save_while_current`] and
//!   [`LocalCredentialService::delete_while_current`]. A guard refuses with an error.
//! - The errors of a store that cannot be read or is corrupt carry no `cause`. The text of a schema
//!   error stood nowhere else, so `formatZodError` is not called.
//! - The logger takes texts: the two paths of the warning are written as JSON.
//! - RECORDED DEVIATION: a key that every JavaScript object inherits (`constructor`, `toString`) is
//!   a key like any other here, and `__proto__` is answered as not there. The original answers a
//!   load of each with a TypeError (row `names-of-every-object`). A saved `__proto__` is lost in
//!   both: the record's schema drops it.
//!
//! NO CREDENTIAL IS LOGGED OR NAMED IN AN ERROR; no type here that holds one has a `Debug`.
//!
//! Proven by the 41 rows of lanes/t26/credential_service_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured): the 13 cases of the original's two test files and more. The rows
//! of several callers are compared without the state of the lock at a notice (`locked`), because
//! among threads the next caller can hold the lock already when the notice of the one before comes.

use std::io::ErrorKind;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_json::js_parse::js_json_parse;
use zc_json::stringify::{to_string, to_string_pretty};
use zc_rt::CancelToken;
use zc_schema::Schema;
use zc_shared::errors::SharedError;
use zc_shared::node::private_file_persistence::{
    SharedFileLockOptions, atomic_write_private_text_file, backup_corrupt_file, with_file_lock,
};
use zc_shared::oauth::is_credential_decrypt_error;
use zc_shared::validation::{
    credential_key_schema, credential_record_schema, credential_value_schema,
};

use super::credential::ICredentialService;
use super::providers::credential_cipher_provider::{
    CredentialCipherProvider, CredentialCipherProviderOptions, create_credential_cipher_provider,
};
use crate::logger::service_logger::{ServiceLogger, ServiceLoggerOptions, create_service_logger};
use crate::paths::get_app_config_dir;

fn get_credentials_file() -> String {
    zc_libs::posix_path::join(&[&get_app_config_dir(), "credentials.json"])
}

/// What was done to a credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialOperation {
    Save,
    Delete,
}

/// Told to the host after a change is on disk; it names the key and never the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialMutation {
    pub operation: CredentialOperation,
    pub key: String,
}

/// Fails when the request it stands for is no longer the current one.
pub type AssertCurrent<'a> = &'a dyn Fn() -> Result<(), SharedError>;

pub type OnDidMutate = Arc<dyn Fn(&CredentialMutation) + Send + Sync>;

#[derive(Clone, Default)]
pub struct CredentialServiceDependencies {
    /// The cipher over this process's own secret when absent.
    pub cipher_provider: Option<Arc<dyn CredentialCipherProvider>>,
    /// The host's own notice that a change is stored; no part of the contract that a screen sees.
    pub on_did_mutate: Option<OnDidMutate>,
}

/// What the host can do beyond the contract: recover a cache entry, and give up a change whose
/// request ended while it waited for the lock.
pub trait LocalCredentialService: ICredentialService {
    /// The value under `key`. One that cannot be decrypted is deleted and answered as `None`: only
    /// for an entry that its caller can make again, never for a login.
    fn recover_unreadable(
        &self,
        key: &str,
        assert_current: AssertCurrent,
    ) -> Result<Option<String>, SharedError>;
    fn save_while_current(
        &self,
        key: &str,
        value: &str,
        assert_current: AssertCurrent,
    ) -> Result<(), SharedError>;
    fn delete_while_current(
        &self,
        key: &str,
        assert_current: AssertCurrent,
    ) -> Result<(), SharedError>;
}

struct FileCredentialService {
    cipher_provider: Arc<dyn CredentialCipherProvider>,
    on_did_mutate: Option<OnDidMutate>,
    /// Asked at every call: the data directory can change while the program runs.
    credentials_file: Box<dyn Fn() -> String + Send + Sync>,
    logger: ServiceLogger,
}

pub fn create_credential_service(
    dependencies: CredentialServiceDependencies,
) -> Arc<dyn LocalCredentialService> {
    Arc::new(FileCredentialService {
        cipher_provider: dependencies.cipher_provider.unwrap_or_else(|| {
            create_credential_cipher_provider(CredentialCipherProviderOptions::default())
        }),
        on_did_mutate: dependencies.on_did_mutate,
        credentials_file: Box::new(get_credentials_file),
        logger: create_service_logger("credentialService", ServiceLoggerOptions::default()),
    })
}

/// The text as the schema gives it back: a key loses the blanks at its ends.
fn validated(schema: Schema, text: &str) -> Result<String, SharedError> {
    match schema.parse(&json!(text))? {
        Value::String(text) => Ok(text),
        _ => unreachable!("a text schema answers a text"),
    }
}

fn while_locked<T>(
    credentials_file: &str,
    operation: impl FnOnce() -> Result<T, SharedError>,
) -> Result<T, SharedError> {
    with_file_lock(
        credentials_file,
        operation,
        &SharedFileLockOptions::default(),
        &CancelToken::new(),
    )
}

fn write_all(credentials_file: &str, data: Map<String, Value>) -> Result<(), SharedError> {
    let text = to_string_pretty(&Value::Object(data), 2) + "\n";
    atomic_write_private_text_file(credentials_file, &text, &CancelToken::new())
}

impl FileCredentialService {
    fn read_all(&self, credentials_file: &str) -> Result<Map<String, Value>, SharedError> {
        let raw = match std::fs::read(credentials_file) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Map::new()),
            Err(_) => {
                return Err(SharedError::message(format!(
                    "Unable to read ZCode credentials: {credentials_file}"
                )));
            }
        };
        let record = js_json_parse(&raw)
            .ok()
            .and_then(|value| credential_record_schema().parse(&value).ok());
        if let Some(Value::Object(record)) = record {
            return Ok(record);
        }
        // Taking a corrupt file for an empty store would make the next save erase every other
        // login. The file stays as evidence, a copy is kept beside it, and the caller is told.
        let mut paths = Map::new();
        if let Ok(backup_path) = backup_corrupt_file(credentials_file) {
            paths.insert("backupPath".to_string(), json!(backup_path));
        }
        paths.insert("credentialsFile".to_string(), json!(credentials_file));
        self.logger.warn(
            None,
            &[
                "read failed; refusing to overwrite corrupt credential store",
                &to_string(&Value::Object(paths)),
            ],
        );
        Err(SharedError::message(format!(
            "ZCode credentials are corrupt: {credentials_file}"
        )))
    }

    fn decrypt(
        &self,
        record: &Map<String, Value>,
        key: &str,
    ) -> Result<Option<String>, SharedError> {
        let Some(raw) = record.get(key).and_then(Value::as_str) else {
            return Ok(None);
        };
        self.cipher_provider.decrypt(raw).map(Some)
    }

    fn did_mutate(&self, operation: CredentialOperation, key: String) {
        if let Some(notice) = &self.on_did_mutate {
            notice(&CredentialMutation { operation, key });
        }
    }
}

impl ICredentialService for FileCredentialService {
    fn load(&self, key: &str) -> Result<Option<String>, SharedError> {
        let key = validated(credential_key_schema(), key)?;
        self.decrypt(&self.read_all(&(self.credentials_file)())?, &key)
    }

    fn save(&self, key: &str, value: &str) -> Result<(), SharedError> {
        self.save_while_current(key, value, &|| Ok(()))
    }

    fn delete(&self, key: &str) -> Result<(), SharedError> {
        self.delete_while_current(key, &|| Ok(()))
    }
}

impl LocalCredentialService for FileCredentialService {
    fn recover_unreadable(
        &self,
        key: &str,
        assert_current: AssertCurrent,
    ) -> Result<Option<String>, SharedError> {
        let key = validated(credential_key_schema(), key)?;
        let credentials_file = (self.credentials_file)();
        let mut deleted = false;
        let value = while_locked(&credentials_file, || {
            assert_current()?;
            let mut record = self.read_all(&credentials_file)?;
            assert_current()?;
            match self.decrypt(&record, &key) {
                Err(error)
                    if is_credential_decrypt_error(&json!({ "message": error.to_string() })) => {}
                answer => return answer,
            }
            // The second look and the delete stand under one lock with every other process: a load
            // and a delete apart could remove what another window has repaired meanwhile.
            assert_current()?;
            record.shift_remove(&key);
            write_all(&credentials_file, record)?;
            deleted = true;
            Ok(None)
        })?;
        if deleted {
            self.did_mutate(CredentialOperation::Delete, key);
        }
        Ok(value)
    }

    fn save_while_current(
        &self,
        key: &str,
        value: &str,
        assert_current: AssertCurrent,
    ) -> Result<(), SharedError> {
        let key = validated(credential_key_schema(), key)?;
        let value = validated(credential_value_schema(), value)?;
        let encrypted = self.cipher_provider.encrypt(&value);
        let credentials_file = (self.credentials_file)();
        // The desktop's host and the command line are processes of their own: the lock covers the
        // read, the change and the replacement, or one of two changes is lost.
        while_locked(&credentials_file, || {
            let mut record = self.read_all(&credentials_file)?;
            // The request can have ended while it waited for the lock.
            assert_current()?;
            record.insert(key.clone(), Value::String(encrypted));
            write_all(&credentials_file, record)
        })?;
        self.did_mutate(CredentialOperation::Save, key);
        Ok(())
    }

    fn delete_while_current(
        &self,
        key: &str,
        assert_current: AssertCurrent,
    ) -> Result<(), SharedError> {
        let key = validated(credential_key_schema(), key)?;
        let credentials_file = (self.credentials_file)();
        while_locked(&credentials_file, || {
            let mut record = self.read_all(&credentials_file)?;
            assert_current()?;
            record.shift_remove(&key);
            write_all(&credentials_file, record)
        })?;
        self.did_mutate(CredentialOperation::Delete, key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::logger::service_logger::ServiceLogSink;

    /// Written by the original. Node 26.15.0; 24.14.0, which the original pins, is not measured.
    const RECORD: &str = include_str!("../../../../lanes/t26/credential_service_probe.out");
    const LIMIT: Duration = Duration::from_secs(20);

    fn rows(kind: &str) -> Vec<Value> {
        let rows = RECORD.lines();
        let rows = rows.map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"));
        rows.filter(|row| row["kind"] == kind).collect()
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("the field is a text")
    }

    /// The probe's cipher, which hides nothing.
    struct OpenCipher;

    impl CredentialCipherProvider for OpenCipher {
        fn encrypt(&self, value: &str) -> String {
            format!("sealed:{value}")
        }
        fn decrypt(&self, value: &str) -> Result<String, SharedError> {
            use zc_shared::oauth::CREDENTIAL_DECRYPT_ERROR_PREFIX as PREFIX;
            match value {
                "broken" => Err(SharedError::message(format!("{PREFIX}broken"))),
                "failing" => Err(SharedError::message("the cipher failed")),
                _ => Ok(value.strip_prefix("sealed:").unwrap_or(value).to_string()),
            }
        }
    }

    #[derive(Default)]
    struct Warnings(Mutex<Vec<String>>);

    impl ServiceLogSink for Warnings {
        fn log(&self, line: &str) {
            panic!("no plain line is expected: {line}");
        }
        fn warn(&self, line: &str) {
            self.0.lock().expect("the warnings").push(line.to_string());
        }
        fn error(&self, line: &str) {
            panic!("no error line is expected: {line}");
        }
    }

    /// A store of its own beside the test executable, gone with the value.
    struct World {
        root: PathBuf,
        file: String,
        warnings: Arc<Warnings>,
        events: Arc<Mutex<Vec<Value>>>,
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn entries(directory: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(directory).expect("the store's directory is read");
        let mut names: Vec<String> = entries
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    impl World {
        /// `before` is the store's text, `null` for no store, or `directory`.
        fn new(before: &Value) -> World {
            static NUMBER: AtomicU64 = AtomicU64::new(0);
            let number = NUMBER.fetch_add(1, Ordering::Relaxed);
            let name = format!("credential-service-{}-{number}", std::process::id());
            let root = std::env::current_exe()
                .expect("the test executable's path")
                .with_file_name(name);
            let file = root.join("credentials.json");
            match before.as_str() {
                Some("directory") => std::fs::create_dir_all(&file).expect("the directory is made"),
                Some(before) => {
                    std::fs::create_dir_all(&root).expect("the directory is made");
                    std::fs::write(&file, before).expect("the store is written");
                }
                None => {}
            }
            World {
                root,
                file: file.to_string_lossy().into_owned(),
                warnings: Arc::default(),
                events: Arc::default(),
            }
        }

        fn service_with(&self, cipher: Arc<dyn CredentialCipherProvider>) -> FileCredentialService {
            let (file, root) = (self.file.clone(), self.root.clone());
            let events = self.events.clone();
            FileCredentialService {
                cipher_provider: cipher,
                on_did_mutate: Some(Arc::new(move |event| {
                    let stored = std::fs::read_to_string(root.join("credentials.json"));
                    let stored: Value =
                        serde_json::from_str(&stored.expect("the store is read")).expect("JSON");
                    let names = entries(&root);
                    let is_other = |name: &&String| !name.starts_with("credentials.json");
                    events.lock().expect("the events").push(json!({
                        "operation": match event.operation {
                            CredentialOperation::Save => "save",
                            CredentialOperation::Delete => "delete",
                        },
                        "key": event.key,
                        "stored": stored.get(&event.key).is_some(),
                        "others": names.iter().filter(is_other).collect::<Vec<_>>(),
                        "locked": names.iter().any(|name| name.contains("lock")),
                    }));
                })),
                credentials_file: Box::new(move || file.clone()),
                logger: create_service_logger(
                    "credentialService",
                    ServiceLoggerOptions {
                        sink: Some(self.warnings.clone()),
                        ..ServiceLoggerOptions::default()
                    },
                ),
            }
        }

        fn service(&self) -> FileCredentialService {
            self.service_with(Arc::new(OpenCipher))
        }

        /// The form of a result in the record.
        fn result(&self, result: Result<Value, SharedError>) -> Value {
            let error = match result {
                Ok(answer) => return json!({ "answer": answer }),
                Err(error) => error,
            };
            let name = match &error {
                SharedError::Error { name, .. } => name.as_str(),
                SharedError::Schema(_) => "ZodError",
                _ => "another error",
            };
            let message = error.to_string().replace(&self.file, "FILE");
            json!({ "error": { "name": name, "message": message } })
        }

        /// What differs from the row in the store, its directory, the events and the warnings.
        fn differences(&self, row: &Value) -> Vec<String> {
            let after = match std::fs::read_to_string(&self.file) {
                Ok(text) => json!(text),
                Err(_) => Value::Null,
            };
            let files = if self.root.exists() {
                json!(entries(&self.root))
            } else {
                Value::Null
            };
            let mut wrong = Vec::new();
            for (field, ours) in [("after", after), ("files", files)] {
                if row[field] != ours {
                    wrong.push(format!("{}: {field} is {ours}", row["name"]));
                }
            }
            // Among threads the next caller can have the lock already when a notice comes.
            let mut events = self.events.lock().expect("the events").clone();
            let mut theirs = row["events"]
                .as_array()
                .expect("the events are a list")
                .clone();
            if row["kind"] == "concurrent" {
                for event in events.iter_mut().chain(&mut theirs) {
                    event["locked"] = Value::Null;
                }
            }
            if events != theirs {
                wrong.push(format!("{}: the events are {events:?}", row["name"]));
            }
            #[cfg(unix)]
            if row["before"] != row["after"] && !row["after"].is_null() {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&self.file)
                    .expect("the store")
                    .permissions()
                    .mode();
                if row["mode"] != format!("{:o}", mode & 0o777).as_str() {
                    wrong.push(format!("{}: the mode is {mode:o}", row["name"]));
                }
            }
            let ours = self.warnings.0.lock().expect("the warnings");
            let theirs = row["warnings"].as_array().expect("the warnings are a list");
            let equal = |(ours, theirs): (&String, &Value)| {
                let theirs = format!(" {} {}", text(&theirs[0]), to_string(&theirs[1]));
                ours.contains("[credentialService")
                    && ours.replace(&self.file, "FILE").ends_with(&theirs)
            };
            if ours.len() != theirs.len() || !ours.iter().zip(theirs).all(equal) {
                wrong.push(format!("{}: the warnings are {ours:?}", row["name"]));
            }
            wrong
        }
    }

    fn answered(value: Option<String>) -> Value {
        value.map_or(Value::Null, Value::String)
    }

    /// Plays one step and counts how often its guard was asked.
    fn play(world: &World, service: &FileCredentialService, step: &Value) -> (Value, u64) {
        let calls = AtomicU64::new(0);
        let refuse_at = step["refuseAt"].as_u64();
        let guard = || {
            if refuse_at == Some(calls.fetch_add(1, Ordering::Relaxed) + 1) {
                return Err(SharedError::message("invalidated"));
            }
            Ok(())
        };
        let key = text(&step["key"]);
        let nothing = |()| json!("nothing");
        let result = match (text(&step["op"]), refuse_at) {
            ("load", _) => service.load(key).map(answered),
            ("save", None) => service.save(key, text(&step["value"])).map(nothing),
            ("save", Some(_)) => service
                .save_while_current(key, text(&step["value"]), &guard)
                .map(nothing),
            ("delete", None) => service.delete(key).map(nothing),
            ("delete", Some(_)) => service.delete_while_current(key, &guard).map(nothing),
            ("recover", _) => service.recover_unreadable(key, &guard).map(answered),
            (other, _) => panic!("a step of an unknown kind: {other}"),
        };
        (world.result(result), calls.into_inner())
    }

    #[test]
    fn each_case_ends_as_the_originals() {
        let rows = rows("case");
        let mut wrong = Vec::new();
        for row in &rows {
            if row["name"] == "names-of-every-object" {
                continue;
            }
            let world = World::new(&row["before"]);
            let service = world.service();
            for step in row["steps"].as_array().expect("the steps are a list") {
                let (result, calls) = play(&world, &service, step);
                if step["result"] != result || step["guardCalls"] != calls {
                    let (name, op, key) = (&row["name"], &step["op"], &step["key"]);
                    wrong.push(format!("{name}, {op} {key}: {result}, asked {calls} times"));
                }
            }
            wrong.extend(world.differences(row));
        }
        assert_eq!(rows.len(), 34);
        assert!(
            wrong.is_empty(),
            "{} wrong: {:?}",
            wrong.len(),
            wrong.first()
        );
    }

    /// The recorded deviation: the original fails or forgets at each of these.
    #[test]
    fn a_name_that_every_object_has_is_a_key_like_any_other() {
        let world = World::new(&json!(r#"{"a":"1"}"#));
        let service = world.service();
        assert_eq!(service.load("constructor"), Ok(None));
        assert_eq!(service.recover_unreadable("toString", &|| Ok(())), Ok(None));
        assert_eq!(service.save("constructor", "x"), Ok(()));
        assert_eq!(service.load("constructor"), Ok(Some("x".to_string())));
        assert_eq!(service.save("__proto__", "x"), Ok(()));
        assert_eq!(service.load("__proto__"), Ok(None));
    }

    /// Runs `act` on a thread of its own while another holder has the store's lock; `meanwhile`
    /// runs before the holder lets go.
    fn while_another_holds(
        world: &World,
        act: impl FnOnce() -> Result<Value, SharedError> + Send,
        meanwhile: impl FnOnce() + Send,
    ) -> Value {
        let (entered, inside) = mpsc::channel();
        let (release, released) = mpsc::channel();
        std::thread::scope(|scope| {
            let holder = scope.spawn(move || {
                while_locked(&world.file, || {
                    entered.send(()).expect("the test waits");
                    released.recv_timeout(LIMIT).expect("the holder is let go");
                    meanwhile();
                    Ok(())
                })
            });
            inside.recv_timeout(LIMIT).expect("the holder has the lock");
            let acting = scope.spawn(act);
            release.send(()).expect("the holder waits");
            holder
                .join()
                .expect("the holder ends")
                .expect("the lock is given back");
            world.result(acting.join().expect("the caller ends"))
        })
    }

    /// Runs every act on a thread of its own.
    fn together<F>(world: &World, acts: Vec<F>) -> Vec<Value>
    where
        F: FnOnce() -> Result<Value, SharedError> + Send,
    {
        std::thread::scope(|scope| {
            let running: Vec<_> = acts.into_iter().map(|act| scope.spawn(act)).collect();
            let results = running
                .into_iter()
                .map(|act| act.join().expect("an act ends"));
            results.map(|result| world.result(result)).collect()
        })
    }

    #[test]
    fn callers_at_one_time_end_as_the_originals() {
        let rows = rows("concurrent");
        let mut wrong = Vec::new();
        for row in &rows {
            let name = text(&row["name"]);
            let world = World::new(&row["before"]);
            let (one, two) = (world.service(), world.service());
            let current = AtomicBool::new(true);
            let guard = || {
                if current.load(Ordering::SeqCst) {
                    return Ok(());
                }
                Err(SharedError::message("invalidated"))
            };
            let end = || current.store(false, Ordering::SeqCst);
            let nothing = |()| json!("nothing");
            let recover = |service: &FileCredentialService| {
                service.recover_unreadable("bad", &guard).map(answered)
            };
            let results = match name {
                "two-recoveries" => together(
                    &world,
                    [&one, &two].map(|service| move || recover(service)).into(),
                ),
                "repaired-while-waiting" => vec![while_another_holds(
                    &world,
                    || recover(&one),
                    || {
                        let repaired = json!({ "bad": "sealed:repaired" });
                        let text = to_string(&repaired);
                        atomic_write_private_text_file(&world.file, &text, &CancelToken::new())
                            .expect("the store is repaired");
                    },
                )],
                "recover-refused-while-waiting" => {
                    vec![while_another_holds(&world, || recover(&one), end)]
                }
                "save-refused-while-waiting" => vec![while_another_holds(
                    &world,
                    || one.save_while_current("a", "2", &guard).map(nothing),
                    end,
                )],
                "delete-refused-while-waiting" => vec![while_another_holds(
                    &world,
                    || one.delete_while_current("a", &guard).map(nothing),
                    end,
                )],
                "thirty-saves" => {
                    let one = &one;
                    let act = |index| {
                        move || {
                            let (key, value) = (format!("key-{index}"), format!("value-{index}"));
                            one.save(&key, &value).map(nothing)
                        }
                    };
                    together(&world, (0..30).map(act).collect())
                }
                "eight-loads-of-a-corrupt-store" => {
                    let act = |_| || one.load("a").map(answered);
                    together(&world, (0..8).map(act).collect())
                }
                other => panic!("a row of an unknown name: {other}"),
            };
            if row["results"] != json!(results) {
                wrong.push(format!("{name}: {results:?}"));
            }
            if name == "thirty-saves" {
                // Threads save in any order: the keys and the values count, not their order.
                let stored = std::fs::read_to_string(&world.file).expect("the store is read");
                let stored: Value = serde_json::from_str(&stored).expect("the store is JSON");
                let theirs: Value = serde_json::from_str(text(&row["after"])).expect("JSON");
                let events = world.events.lock().expect("the events").len();
                assert_eq!((stored, events), (theirs, 30));
            } else {
                wrong.extend(world.differences(row));
            }
        }
        assert_eq!(rows.len(), 7);
        assert!(
            wrong.is_empty(),
            "{} wrong: {:?}",
            wrong.len(),
            wrong.first()
        );
    }

    /// With the cipher that the program uses, over an invented secret.
    #[test]
    fn a_stored_credential_is_encrypted_and_lies_in_the_config_directory() {
        let file = get_credentials_file();
        assert!(file == format!("{}/credentials.json", get_app_config_dir()));

        let world = World::new(&Value::Null);
        let secret = ("ZCODE_CREDENTIAL_SECRET", "invented-secret");
        let options = CredentialCipherProviderOptions {
            env: Some(
                [secret]
                    .map(|(name, value)| (name.into(), value.into()))
                    .into(),
            ),
            ..CredentialCipherProviderOptions::default()
        };
        let service = world.service_with(create_credential_cipher_provider(options));
        for value in ["plain-access-token", ""] {
            assert_eq!(service.save("oauth:test:access_token", value), Ok(()));
            let stored = std::fs::read_to_string(&world.file).expect("the store is read");
            assert!(stored.contains(r#""oauth:test:access_token": "enc:v1:"#));
            assert!(!stored.contains("plain-access-token"));
            assert_eq!(
                service.load("oauth:test:access_token"),
                Ok(Some(value.to_string()))
            );
        }
    }
}
