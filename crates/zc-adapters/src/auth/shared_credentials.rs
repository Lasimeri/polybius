//! Port of `apps/zcode-cli/packages/adapters/src/auth/shared-credentials.ts` (383 lines): the
//! shared credential file `<base>/<data root>/v2/credentials.json` (a JSON object of encrypted
//! strings, mode 0600, every change a locked read-modify-write and an atomic write).
//!
//! Not ported by decision (the login of the Z.ai / Zhipu / BigModel account service; no account
//! code in this project): `clearZaiLoginCredentials`, `saveZaiLoginCredentials`, the
//! `ZaiLoginCredentialUser` / `ZaiLoginCredentialPayload` types and the account entries of
//! `SHARED_ZCODE_CREDENTIAL_KEYS` (`oauth:active_provider`, `oauth:bigmodel:*`, `oauth:zai:*`,
//! `zcodejwttoken`) with the `zai` provider id.
//!
//! Differences:
//! - The data root directory is `zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME` (this
//!   program's), not the original's.
//! - `options.env ?? process.env` and `homedir()`: the environment record and the home
//!   directory are fields of [`SharedZCodeCredentialStoreOptions`] (no process read).
//! - Methods are blocking and return `Result<_, SharedCredentialsError>`; the lock wait is not
//!   cancellable from outside (a fresh cancel token; the lock's own 8 s limit applies).
//! - `onDidChange` listeners are plain callbacks run on the writing thread after the write;
//!   a panic in one is caught (the original's `Promise.allSettled`).
//! - A key that names an inherited property of `Object.prototype` is an ordinary key here.
//!
//! Probe: lanes/t22/auth_probe.ts (store rows: 28 of 28 equal in the tests below).

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value};
use zc_rt::CancelToken;
use zc_shared::node::private_file_persistence::{
    SharedFileLockOptions, atomic_write_private_text_file, backup_corrupt_file, with_file_lock,
};

use super::credential_cipher::{
    ZCodeCredentialCipher, ZCodeCredentialCipherOptions, create_zcode_credential_cipher,
};
use crate::mcp::oauth_credentials::McpOAuthCredentialStore;
use crate::mcp::oauth_errors::McpOAuthError;

const ZCODE_DATA_BASE_DIR_ENV_KEY: &str = "ZCODE_DATA_BASE_DIR";

/// The error of the store: the original's `Error` message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedCredentialsError(pub String);

impl std::fmt::Display for SharedCredentialsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SharedCredentialsError {}

impl From<super::credential_cipher::CredentialCipherError> for SharedCredentialsError {
    fn from(error: super::credential_cipher::CredentialCipherError) -> Self {
        SharedCredentialsError(error.0)
    }
}

type Listener = Arc<dyn Fn() + Send + Sync>;

type ListenerMap = HashMap<String, Vec<(u64, Listener)>>;

fn listeners() -> &'static Mutex<ListenerMap> {
    static LISTENERS: OnceLock<Mutex<ListenerMap>> = OnceLock::new();
    LISTENERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `SharedZCodeCredentialStoreOptions`, with the process reads as fields.
#[derive(Clone, Default)]
pub struct SharedZCodeCredentialStoreOptions {
    pub base_dir: Option<String>,
    pub cipher: Option<Arc<dyn ZCodeCredentialCipher>>,
    pub env: BTreeMap<String, String>,
    pub file_path: Option<String>,
    /// `homedir()`.
    pub home: String,
}

/// The options of `createSharedZCodeCredentialStore()` without arguments in the running
/// program: the process environment through `zc_shared::port_env` and `HOME` as the home
/// directory. Tests never call it; they pass their own options.
pub fn process_shared_credential_store_options() -> SharedZCodeCredentialStoreOptions {
    SharedZCodeCredentialStoreOptions {
        env: zc_shared::port_env::process_env(),
        home: zc_shared::port_env::process_var("HOME").unwrap_or_default(),
        ..Default::default()
    }
}

/// `SharedZCodeCredentialStore`.
pub struct SharedZCodeCredentialStore {
    file_path: String,
    cipher: Arc<dyn ZCodeCredentialCipher>,
}

/// Unsubscribes an `onDidChange` listener.
pub struct ChangeSubscription {
    file_path: String,
    id: u64,
}

impl ChangeSubscription {
    pub fn unsubscribe(self) {
        let mut map = listeners().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(list) = map.get_mut(&self.file_path) {
            list.retain(|(id, _)| *id != self.id);
            if list.is_empty() {
                map.remove(&self.file_path);
            }
        }
    }
}

/// `createSharedZCodeCredentialStore(options)`.
pub fn create_shared_zcode_credential_store(
    options: &SharedZCodeCredentialStoreOptions,
) -> SharedZCodeCredentialStore {
    let file_path = resolve_shared_zcode_credentials_path(options);
    let cipher = options.cipher.clone().unwrap_or_else(|| {
        Arc::new(create_zcode_credential_cipher(
            &ZCodeCredentialCipherOptions {
                env: options.env.clone(),
                home: options.home.clone(),
                ..Default::default()
            },
        ))
    });
    SharedZCodeCredentialStore { file_path, cipher }
}

impl SharedZCodeCredentialStore {
    pub fn file_path(&self) -> &str {
        &self.file_path
    }

    pub fn delete(&self, key: &str) -> Result<(), SharedCredentialsError> {
        let key = validate_credential_key(key)?;
        self.mutate(|raw| {
            raw.remove(&key);
            Ok(())
        })
    }

    pub fn delete_if_value(
        &self,
        key: &str,
        expected_value: &str,
    ) -> Result<bool, SharedCredentialsError> {
        let key = validate_credential_key(key)?;
        let expected = validate_credential_value(expected_value)?;
        let mut deleted = false;
        self.mutate(|raw| {
            if let Some(value) = raw.get(&key)
                && self.cipher.decrypt(value.as_str().unwrap_or_default())? == expected
            {
                raw.remove(&key);
                deleted = true;
            }
            Ok(())
        })?;
        Ok(deleted)
    }

    pub fn delete_if_values(
        &self,
        expected_values: &[(String, String)],
    ) -> Result<BTreeMap<String, bool>, SharedCredentialsError> {
        let entries = expected_values
            .iter()
            .map(|(k, v)| Ok((validate_credential_key(k)?, validate_credential_value(v)?)))
            .collect::<Result<Vec<_>, SharedCredentialsError>>()?;
        let mut deleted = BTreeMap::new();
        if entries.is_empty() {
            return Ok(deleted);
        }
        self.mutate(|raw| {
            for (key, expected) in &entries {
                let matches = match raw.get(key) {
                    Some(value) => {
                        self.cipher.decrypt(value.as_str().unwrap_or_default())? == *expected
                    }
                    None => false,
                };
                deleted.insert(key.clone(), matches);
                if matches {
                    raw.remove(key);
                }
            }
            Ok(())
        })?;
        Ok(deleted)
    }

    /// Deletes every key of `keys_to_delete` only while `guard_key` holds the expected value.
    pub fn delete_many_if_value(
        &self,
        guard_key: &str,
        expected_guard_value: &str,
        keys_to_delete: &[String],
    ) -> Result<bool, SharedCredentialsError> {
        let guard = validate_credential_key(guard_key)?;
        let expected = validate_credential_value(expected_guard_value)?;
        let keys = keys_to_delete
            .iter()
            .map(|k| validate_credential_key(k))
            .collect::<Result<Vec<_>, _>>()?;
        let mut deleted = false;
        self.mutate(|raw| {
            match raw.get(&guard) {
                Some(value)
                    if self.cipher.decrypt(value.as_str().unwrap_or_default())? == expected => {}
                _ => return Ok(()),
            }
            for key in &keys {
                raw.remove(key);
            }
            deleted = true;
            Ok(())
        })?;
        Ok(deleted)
    }

    pub fn load(&self, key: &str) -> Result<Option<String>, SharedCredentialsError> {
        let raw = read_raw_credential_record(&self.file_path)?;
        match raw.get(&validate_credential_key(key)?) {
            Some(value) => Ok(Some(
                self.cipher.decrypt(value.as_str().unwrap_or_default())?,
            )),
            None => Ok(None),
        }
    }

    pub fn load_many(
        &self,
        keys: &[String],
    ) -> Result<BTreeMap<String, Option<String>>, SharedCredentialsError> {
        let keys = keys
            .iter()
            .map(|k| validate_credential_key(k))
            .collect::<Result<Vec<_>, _>>()?;
        let raw = read_raw_credential_record(&self.file_path)?;
        let mut out = BTreeMap::new();
        for key in keys {
            let value = match raw.get(&key) {
                Some(value) => Some(self.cipher.decrypt(value.as_str().unwrap_or_default())?),
                None => None,
            };
            out.insert(key, value);
        }
        Ok(out)
    }

    /// `onDidChange(listener)`: listeners of the same file path in this process, called after
    /// every change written through any store of that path.
    pub fn on_did_change(&self, listener: Listener) -> ChangeSubscription {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        listeners()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(self.file_path.clone())
            .or_default()
            .push((id, listener));
        ChangeSubscription {
            file_path: self.file_path.clone(),
            id,
        }
    }

    pub fn save(&self, key: &str, value: &str) -> Result<(), SharedCredentialsError> {
        self.save_many(&[(key.to_string(), value.to_string())])
    }

    pub fn save_many(&self, entries: &[(String, String)]) -> Result<(), SharedCredentialsError> {
        let encrypted = entries
            .iter()
            .map(|(k, v)| {
                Ok((
                    validate_credential_key(k)?,
                    self.cipher.encrypt(&validate_credential_value(v)?)?,
                ))
            })
            .collect::<Result<Vec<_>, SharedCredentialsError>>()?;
        self.mutate(|raw| {
            for (key, value) in &encrypted {
                raw.insert(key.clone(), Value::String(value.clone()));
            }
            Ok(())
        })
    }

    pub fn save_replacing(
        &self,
        key: &str,
        value: &str,
        replaced_keys: &[String],
    ) -> Result<(), SharedCredentialsError> {
        let key = validate_credential_key(key)?;
        let encrypted = self.cipher.encrypt(&validate_credential_value(value)?)?;
        let replaced = replaced_keys
            .iter()
            .map(|k| validate_credential_key(k))
            .collect::<Result<Vec<_>, _>>()?;
        self.mutate(|raw| {
            raw.insert(key.clone(), Value::String(encrypted.clone()));
            for other in &replaced {
                if *other != key {
                    raw.remove(other);
                }
            }
            Ok(())
        })
    }

    fn mutate(
        &self,
        mutation: impl FnOnce(&mut Map<String, Value>) -> Result<(), SharedCredentialsError>,
    ) -> Result<(), SharedCredentialsError> {
        let path = self.file_path.clone();
        let mut inner: Option<SharedCredentialsError> = None;
        let locked = with_file_lock(
            &path,
            || {
                let result = (|| {
                    let mut record = read_raw_credential_record(&path)?;
                    mutation(&mut record)?;
                    let text = serde_json::to_string_pretty(&Value::Object(record))
                        .map_err(|e| SharedCredentialsError(e.to_string()))?;
                    atomic_write_private_text_file(&path, &format!("{text}\n"), &CancelToken::new())
                        .map_err(|e| SharedCredentialsError(e.to_string()))
                })();
                if let Err(error) = result {
                    inner = Some(error);
                }
                Ok(())
            },
            &SharedFileLockOptions::default(),
            &CancelToken::new(),
        );
        if let Some(error) = inner {
            return Err(error);
        }
        locked.map_err(|e| SharedCredentialsError(e.to_string()))?;
        let current: Vec<Listener> = listeners()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&path)
            .map(|list| list.iter().map(|(_, l)| l.clone()).collect())
            .unwrap_or_default();
        for listener in current {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener()));
        }
        Ok(())
    }
}

impl McpOAuthCredentialStore for SharedZCodeCredentialStore {
    fn file_path(&self) -> String {
        self.file_path.clone()
    }
    fn load(&self, key: &str) -> Result<Option<String>, McpOAuthError> {
        SharedZCodeCredentialStore::load(self, key).map_err(oauth_error)
    }
    fn load_many(
        &self,
        keys: &[String],
    ) -> Result<BTreeMap<String, Option<String>>, McpOAuthError> {
        SharedZCodeCredentialStore::load_many(self, keys).map_err(oauth_error)
    }
    fn save_many(&self, entries: &[(String, String)]) -> Result<(), McpOAuthError> {
        SharedZCodeCredentialStore::save_many(self, entries).map_err(oauth_error)
    }
    fn delete(&self, key: &str) -> Result<(), McpOAuthError> {
        SharedZCodeCredentialStore::delete(self, key).map_err(oauth_error)
    }
    fn delete_many_if_value(
        &self,
        guard_key: &str,
        expected_guard_value: &str,
        keys_to_delete: &[String],
    ) -> Result<bool, McpOAuthError> {
        SharedZCodeCredentialStore::delete_many_if_value(
            self,
            guard_key,
            expected_guard_value,
            keys_to_delete,
        )
        .map_err(oauth_error)
    }
    fn delete_if_values(
        &self,
        expected_values: &[(String, String)],
    ) -> Result<BTreeMap<String, bool>, McpOAuthError> {
        SharedZCodeCredentialStore::delete_if_values(self, expected_values).map_err(oauth_error)
    }
}

fn oauth_error(error: SharedCredentialsError) -> McpOAuthError {
    McpOAuthError::other(error.0)
}

/// `loadSharedZCodeCredentialSync(key, options)`: `None` on any failure or a blank value.
pub fn load_shared_zcode_credential_sync(
    key: &str,
    options: &SharedZCodeCredentialStoreOptions,
) -> Option<String> {
    let path = resolve_shared_zcode_credentials_path(options);
    let raw = std::fs::read_to_string(&path).ok()?;
    let record = parse_credential_record(&serde_json::from_str(&raw).ok()?).ok()?;
    let value = record
        .get(&validate_credential_key(key).ok()?)?
        .as_str()?
        .to_string();
    let cipher: Arc<dyn ZCodeCredentialCipher> = match &options.cipher {
        Some(cipher) => cipher.clone(),
        None => Arc::new(create_zcode_credential_cipher(
            &ZCodeCredentialCipherOptions {
                env: options.env.clone(),
                home: options.home.clone(),
                ..Default::default()
            },
        )),
    };
    let decrypted = cipher.decrypt(&value).ok()?;
    (!decrypted.trim().is_empty()).then_some(decrypted)
}

/// `resolveSharedZCodeCredentialsPath(options)`.
pub fn resolve_shared_zcode_credentials_path(
    options: &SharedZCodeCredentialStoreOptions,
) -> String {
    if let Some(file_path) = &options.file_path {
        return resolve_user_path(file_path, &options.home);
    }
    let base = options
        .base_dir
        .clone()
        .or_else(|| options.env.get(ZCODE_DATA_BASE_DIR_ENV_KEY).cloned())
        .unwrap_or_else(|| options.home.clone());
    PathBuf::from(resolve_user_path(&base, &options.home))
        .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
        .join("v2")
        .join("credentials.json")
        .to_string_lossy()
        .into_owned()
}

fn read_raw_credential_record(
    file_path: &str,
) -> Result<Map<String, Value>, SharedCredentialsError> {
    let raw = match std::fs::read_to_string(file_path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(_) => {
            return Err(SharedCredentialsError(format!(
                "Unable to read shared ZCode credentials: {file_path}"
            )));
        }
    };
    let parsed = serde_json::from_str::<Value>(&raw)
        .map_err(|e| e.to_string())
        .and_then(|value| parse_credential_record(&value));
    match parsed {
        Ok(record) => Ok(record),
        Err(_) => {
            let evidence = backup_corrupt_file(file_path)
                .map(|backup| format!(" Backup: {backup}"))
                .unwrap_or_default();
            Err(SharedCredentialsError(format!(
                "Shared ZCode credentials are corrupt: {file_path}.{evidence}"
            )))
        }
    }
}

fn parse_credential_record(value: &Value) -> Result<Map<String, Value>, String> {
    let Value::Object(map) = value else {
        return Err("Credential record must be an object".into());
    };
    for (key, entry) in map {
        if !entry.is_string() {
            return Err(format!("Credential record value must be a string: {key}"));
        }
    }
    Ok(map.clone())
}

fn validate_credential_key(key: &str) -> Result<String, SharedCredentialsError> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(SharedCredentialsError(
            "Credential key must not be empty".into(),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_credential_value(value: &str) -> Result<String, SharedCredentialsError> {
    if value.is_empty() {
        return Err(SharedCredentialsError(
            "Credential value must not be empty".into(),
        ));
    }
    Ok(value.to_string())
}

/// `resolveUserPath`: `~` and `~/...` against `home`, else `path.resolve` (absolute against the
/// working directory, `.` and `..` folded).
fn resolve_user_path(value: &str, home: &str) -> String {
    if value == "~" {
        return home.to_string();
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return Path::new(home).join(rest).to_string_lossy().into_owned();
    }
    let joined = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("/"))
        .join(value);
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::current_exe()
            .unwrap()
            .with_file_name(format!("shared-credentials-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn env() -> BTreeMap<String, String> {
        BTreeMap::from([(
            "ZCODE_CREDENTIAL_SECRET".to_string(),
            "  probe-secret  ".to_string(),
        )])
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rows_of_the_probe() {
        let base = scratch("rows");
        let b = base.to_string_lossy().into_owned();
        let home = base.join("home").to_string_lossy().into_owned();
        let rel = |p: String| p[b.len()..].to_string();
        let root = zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
        let expected = format!("/home/{root}/v2/credentials.json");
        let opts = |base_dir: Option<String>, env: BTreeMap<String, String>| {
            SharedZCodeCredentialStoreOptions {
                base_dir,
                env,
                home: "/nowhere".into(),
                ..Default::default()
            }
        };
        assert_eq!(
            rel(resolve_shared_zcode_credentials_path(&opts(
                Some(home.clone()),
                BTreeMap::new()
            ))),
            expected
        );
        let env_base = BTreeMap::from([(ZCODE_DATA_BASE_DIR_ENV_KEY.to_string(), home.clone())]);
        assert_eq!(
            rel(resolve_shared_zcode_credentials_path(&opts(None, env_base))),
            expected
        );
        let mut with_file = opts(None, BTreeMap::new());
        with_file.file_path = Some(format!("{home}/a/../f.json"));
        assert_eq!(
            rel(resolve_shared_zcode_credentials_path(&with_file)),
            "/home/f.json"
        );

        let s = create_shared_zcode_credential_store(&opts(Some(home.clone()), env()));
        assert_eq!(s.load("k").unwrap(), None);
        s.save_many(&[(" k1 ".into(), "v1".into()), ("k2".into(), "v2".into())])
            .unwrap();
        let raw = std::fs::read_to_string(s.file_path()).unwrap();
        let parsed: Map<String, Value> = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            parsed.keys().cloned().collect::<Vec<_>>(),
            keys(&["k1", "k2"])
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(s.file_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(format!("{mode:o}"), "600");
        }
        let shape = zc_regex_free_shape(&raw);
        assert_eq!(shape, "{\n  \"k1\": \"E\",\n  \"k2\": \"E\"\n}\n");
        assert!(
            parsed
                .values()
                .all(|v| v.as_str().unwrap().starts_with("enc:v1:"))
        );
        assert_eq!(s.load("k1 ").unwrap().as_deref(), Some("v1"));
        assert_eq!(
            s.load_many(&keys(&["k1", "k3"])).unwrap(),
            BTreeMap::from([("k1".into(), Some("v1".into())), ("k3".into(), None)])
        );
        assert_eq!(
            s.delete_if_values(&[("k1".into(), "no".into()), ("k2".into(), "v2".into())])
                .unwrap(),
            BTreeMap::from([("k1".into(), false), ("k2".into(), true)])
        );
        assert!(s.delete_if_values(&[]).unwrap().is_empty());
        s.save("g", "gv").unwrap();
        s.save("a", "av").unwrap();
        assert!(!s.delete_many_if_value("g", "x", &keys(&["a"])).unwrap());
        assert!(
            s.delete_many_if_value("g", "gv", &keys(&["g", "a", "missing"]))
                .unwrap()
        );
        let after = s.load_many(&keys(&["k1", "k2", "g", "a"])).unwrap();
        assert_eq!(
            after,
            BTreeMap::from([
                ("k1".into(), Some("v1".into())),
                ("k2".into(), None),
                ("g".into(), None),
                ("a".into(), None),
            ])
        );
        assert_eq!(
            (
                s.delete_if_value("k1", "v1").unwrap(),
                s.delete_if_value("k1", "v1").unwrap()
            ),
            (true, false)
        );
        s.save("r1", "x").unwrap();
        s.save("r2", "y").unwrap();
        s.save_replacing("r1", "z", &keys(&["r1", "r2"])).unwrap();
        assert_eq!(
            s.load_many(&keys(&["r1", "r2"])).unwrap(),
            BTreeMap::from([("r1".into(), Some("z".into())), ("r2".into(), None)])
        );
        s.delete("r1").unwrap();
        assert_eq!(s.load("r1").unwrap(), None);
        assert_eq!(
            s.load("  ").unwrap_err().0,
            "Credential key must not be empty"
        );
        assert_eq!(
            s.save("k", "").unwrap_err().0,
            "Credential value must not be empty"
        );
        let left: Map<String, Value> =
            serde_json::from_str(&std::fs::read_to_string(s.file_path()).unwrap()).unwrap();
        assert!(left.is_empty());

        let plain = base.join("plain.json");
        std::fs::write(&plain, r#"{"k":"plain"}"#).unwrap();
        let mut plain_opts = opts(None, env());
        plain_opts.file_path = Some(plain.to_string_lossy().into_owned());
        assert_eq!(
            create_shared_zcode_credential_store(&plain_opts)
                .load("k")
                .unwrap()
                .as_deref(),
            Some("plain")
        );
        let home_opts = opts(Some(home.clone()), env());
        assert_eq!(
            (
                load_shared_zcode_credential_sync("r2", &home_opts),
                load_shared_zcode_credential_sync("nope", &home_opts)
            ),
            (None, None)
        );

        for (name, content, id) in [
            ("corrupt", "{bad", "17eed55d881c0dd5fe0935a9"),
            ("nonstr", r#"{"a":1}"#, "015abd7f5cc57a2dd94b7590"),
            ("arr", "[]", "4f53cda18c2baa0c0354bb5f"),
        ] {
            let file = base.join(format!("{name}.json"));
            std::fs::write(&file, content).unwrap();
            let mut o = opts(None, env());
            o.file_path = Some(file.to_string_lossy().into_owned());
            let error = create_shared_zcode_credential_store(&o)
                .load("k")
                .unwrap_err()
                .0;
            assert_eq!(
                error.replace(&b, "<BASE>"),
                format!(
                    "Shared ZCode credentials are corrupt: <BASE>/{name}.json. Backup: <BASE>/{name}.json.corrupt-{id}.bak"
                )
            );
        }

        let fired = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = fired.clone();
        let sub = s.on_did_change(Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        s.save("w", "1").unwrap();
        sub.unsubscribe();
        s.save("w", "2").unwrap();
        assert_eq!(fired.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// The probe's `raw.replace(/"enc:v1:[^"]*"/g, '"E"')`.
    fn zc_regex_free_shape(raw: &str) -> String {
        let mut out = String::new();
        let mut rest = raw;
        while let Some(start) = rest.find("\"enc:v1:") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            let end = after.find('"').unwrap();
            out.push_str("\"E\"");
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }
}
