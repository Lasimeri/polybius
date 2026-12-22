//! Port of `apps/zcode-cli/packages/adapters/src/storage/fs-fault-injection.ts`: storage file
//! system fault injection for end-to-end tests (rules from `ZCODE_E2E_FS_FAULTS`, active only
//! under `ZCODE_ENV=test` or `ZCODE_E2E_FS_FAULTS_ALLOW=1`).
//!
//! Differences from the TypeScript:
//! - The injected error is [`InjectedStorageFsFaultError`] (the `NodeJS.ErrnoException` fields
//!   `code`, `path`, `syscall` plus `zcodeFsFaultId`); throwing becomes returning it.
//! - The rule counters live behind a mutex (the injector is shared across threads); the
//!   process-wide injectors are `OnceLock<Mutex<..>>`.
//! - [`create_storage_fs_fault_injector_from_env`] takes the environment as a map; only
//!   [`maybe_throw_storage_fs_fault`] reads the process environment.
//! - `pathRegex` is a JavaScript regular expression (`zc_regex`); an invalid one is an error at
//!   rule normalization, as `new RegExp` throws.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_regex::JsRegex;

use super::session_store::errors::StorageError;

pub const ZCODE_E2E_FS_FAULTS_ENV: &str = "ZCODE_E2E_FS_FAULTS";
pub const ZCODE_E2E_FS_FAULTS_ALLOW_ENV: &str = "ZCODE_E2E_FS_FAULTS_ALLOW";

/// The storage operation a fault may target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageFsFaultOperation {
    AppendFile,
    Any,
    Mkdir,
    Rename,
    Rm,
    SqliteOpen,
    SqliteRun,
    WriteFile,
}

impl StorageFsFaultOperation {
    /// The operation name.
    pub fn as_str(self) -> &'static str {
        match self {
            StorageFsFaultOperation::AppendFile => "appendFile",
            StorageFsFaultOperation::Any => "any",
            StorageFsFaultOperation::Mkdir => "mkdir",
            StorageFsFaultOperation::Rename => "rename",
            StorageFsFaultOperation::Rm => "rm",
            StorageFsFaultOperation::SqliteOpen => "sqliteOpen",
            StorageFsFaultOperation::SqliteRun => "sqliteRun",
            StorageFsFaultOperation::WriteFile => "writeFile",
        }
    }

    fn parse(text: &str) -> Option<StorageFsFaultOperation> {
        SUPPORTED_OPERATIONS
            .iter()
            .copied()
            .find(|operation| operation.as_str() == text)
    }
}

/// One fault rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageFsFaultRule {
    pub id: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operations: Option<Vec<StorageFsFaultOperation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_includes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_ends_with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_regex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_matches: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The operation and path a storage call is about to touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageFsFaultInput<'a> {
    pub operation: StorageFsFaultOperation,
    pub path: &'a str,
}

struct NormalizedStorageFsFaultRule {
    code: String,
    id: String,
    max_matches: i64,
    message: Option<String>,
    operations: HashSet<StorageFsFaultOperation>,
    path_ends_with: Option<String>,
    path_includes: Option<String>,
    path_regex: Option<JsRegex>,
    matched_count: i64,
}

/// An injected fault (`NodeJS.ErrnoException` with the rule id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InjectedStorageFsFaultError {
    pub message: String,
    pub code: String,
    pub path: String,
    pub syscall: String,
    pub zcode_fs_fault_id: String,
}

impl InjectedStorageFsFaultError {
    /// The error object as JSON (`name`, `message`, `code`, `path`, `syscall`,
    /// `zcodeFsFaultId`), the form error classification reads.
    pub fn to_error_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), Value::from("Error"));
        map.insert("message".into(), Value::from(self.message.clone()));
        map.insert("code".into(), Value::from(self.code.clone()));
        map.insert("path".into(), Value::from(self.path.clone()));
        map.insert("syscall".into(), Value::from(self.syscall.clone()));
        map.insert(
            "zcodeFsFaultId".into(),
            Value::from(self.zcode_fs_fault_id.clone()),
        );
        Value::Object(map)
    }
}

impl std::fmt::Display for InjectedStorageFsFaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for InjectedStorageFsFaultError {}

impl From<InjectedStorageFsFaultError> for StorageError {
    fn from(error: InjectedStorageFsFaultError) -> Self {
        StorageError::error(error.message)
    }
}

const SUPPORTED_OPERATIONS: [StorageFsFaultOperation; 8] = [
    StorageFsFaultOperation::AppendFile,
    StorageFsFaultOperation::Any,
    StorageFsFaultOperation::Mkdir,
    StorageFsFaultOperation::Rename,
    StorageFsFaultOperation::Rm,
    StorageFsFaultOperation::SqliteOpen,
    StorageFsFaultOperation::SqliteRun,
    StorageFsFaultOperation::WriteFile,
];

fn normalize_path(path: &str) -> String {
    path.replace('\\', "/")
}

fn require_non_empty_string(
    value: Option<&Value>,
    field: &str,
    index: usize,
) -> Result<String, StorageError> {
    match value.and_then(Value::as_str) {
        Some(text) if !js_trim(text).is_empty() => Ok(js_trim(text).to_string()),
        _ => Err(StorageError::error(format!(
            "Invalid fs fault rule at index {index}: {field} must be a non-empty string"
        ))),
    }
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn optional_string(
    value: Option<&Value>,
    field: &str,
    index: usize,
) -> Result<Option<String>, StorageError> {
    match value {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(StorageError::error(format!(
            "Invalid fs fault rule at index {index}: {field} must be a string"
        ))),
    }
}

fn normalize_operations(
    value: Option<&Value>,
    index: usize,
) -> Result<Vec<StorageFsFaultOperation>, StorageError> {
    let Some(value) = value else {
        return Ok(vec![StorageFsFaultOperation::Any]);
    };
    let Some(operations) = value.as_array().filter(|operations| !operations.is_empty()) else {
        return Err(StorageError::error(format!(
            "Invalid fs fault rule at index {index}: operations must be a non-empty array"
        )));
    };
    operations
        .iter()
        .map(|operation| {
            operation
                .as_str()
                .and_then(StorageFsFaultOperation::parse)
                .ok_or_else(|| {
                    let shown = match operation {
                        Value::String(text) => text.clone(),
                        other => zc_json::stringify::to_string(other),
                    };
                    StorageError::error(format!(
                        "Invalid fs fault rule at index {index}: unsupported operation {shown}"
                    ))
                })
        })
        .collect()
}

fn normalize_rule(
    record: &Map<String, Value>,
    index: usize,
) -> Result<NormalizedStorageFsFaultRule, StorageError> {
    let max_matches = match record.get("maxMatches") {
        None => Some(1),
        Some(value) => value
            .as_f64()
            .filter(|value| zc_json::number::is_integer(*value) && *value >= 0.0)
            .map(|value| value as i64),
    };
    let Some(max_matches) = max_matches else {
        return Err(StorageError::error(format!(
            "Invalid fs fault rule at index {index}: maxMatches must be a non-negative integer"
        )));
    };
    let path_regex_raw = optional_string(record.get("pathRegex"), "pathRegex", index)?;

    Ok(NormalizedStorageFsFaultRule {
        code: require_non_empty_string(record.get("code"), "code", index)?,
        id: require_non_empty_string(record.get("id"), "id", index)?,
        matched_count: 0,
        max_matches,
        message: optional_string(record.get("message"), "message", index)?,
        operations: normalize_operations(record.get("operations"), index)?
            .into_iter()
            .collect(),
        path_ends_with: optional_string(record.get("pathEndsWith"), "pathEndsWith", index)?,
        path_includes: optional_string(record.get("pathIncludes"), "pathIncludes", index)?,
        path_regex: path_regex_raw
            .map(|raw| {
                JsRegex::new(&raw, "").map_err(|error| StorageError::Error {
                    name: "SyntaxError".to_string(),
                    message: format!("Invalid regular expression: /{raw}/: {error}"),
                })
            })
            .transpose()?,
    })
}

fn parse_rules(raw_value: &str) -> Result<Vec<Map<String, Value>>, StorageError> {
    let parsed: Value = serde_json::from_str(raw_value).map_err(|error| {
        StorageError::error(format!("Invalid {ZCODE_E2E_FS_FAULTS_ENV}: {error}"))
    })?;
    let Value::Array(rules) = parsed else {
        return Err(StorageError::error(format!(
            "Invalid {ZCODE_E2E_FS_FAULTS_ENV}: expected a JSON array"
        )));
    };
    rules
        .into_iter()
        .enumerate()
        .map(|(index, rule)| match rule {
            Value::Object(rule) => Ok(rule),
            _ => Err(StorageError::error(format!(
                "Invalid fs fault rule at index {index}: rule must be an object"
            ))),
        })
        .collect()
}

fn operation_matches(
    rule: &NormalizedStorageFsFaultRule,
    operation: StorageFsFaultOperation,
) -> bool {
    rule.operations.contains(&StorageFsFaultOperation::Any) || rule.operations.contains(&operation)
}

fn path_matches(rule: &NormalizedStorageFsFaultRule, path: &str) -> bool {
    let normalized_path = normalize_path(path);
    let includes = rule
        .path_includes
        .as_ref()
        .is_none_or(|includes| normalized_path.contains(&normalize_path(includes)));
    let ends_with = rule
        .path_ends_with
        .as_ref()
        .is_none_or(|suffix| normalized_path.ends_with(&normalize_path(suffix)));
    let regex = rule
        .path_regex
        .as_ref()
        .is_none_or(|regex| regex.is_match(&normalized_path));
    includes && ends_with && regex
}

fn create_injected_error(
    rule: &NormalizedStorageFsFaultRule,
    input: &StorageFsFaultInput<'_>,
) -> InjectedStorageFsFaultError {
    InjectedStorageFsFaultError {
        message: rule.message.clone().unwrap_or_else(|| {
            format!(
                "Injected fs fault {} for {}: {}",
                rule.code,
                input.operation.as_str(),
                input.path
            )
        }),
        code: rule.code.clone(),
        path: input.path.to_string(),
        syscall: input.operation.as_str().to_string(),
        zcode_fs_fault_id: rule.id.clone(),
    }
}

/// A set of fault rules with their match counters.
pub struct StorageFsFaultInjector {
    rules: Mutex<Vec<NormalizedStorageFsFaultRule>>,
}

impl std::fmt::Debug for StorageFsFaultInjector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageFsFaultInjector")
            .finish_non_exhaustive()
    }
}

impl StorageFsFaultInjector {
    /// Fails with the first matching rule that has matches left.
    pub fn maybe_throw(
        &self,
        input: &StorageFsFaultInput<'_>,
    ) -> Result<(), InjectedStorageFsFaultError> {
        let mut rules = self
            .rules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for rule in rules.iter_mut() {
            if (rule.max_matches > 0 && rule.matched_count >= rule.max_matches)
                || !operation_matches(rule, input.operation)
                || !path_matches(rule, input.path)
            {
                continue;
            }
            rule.matched_count += 1;
            return Err(create_injected_error(rule, input));
        }
        Ok(())
    }

    /// Resets every match counter.
    pub fn reset(&self) {
        let mut rules = self
            .rules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for rule in rules.iter_mut() {
            rule.matched_count = 0;
        }
    }
}

/// An injector over typed rules.
pub fn create_storage_fs_fault_injector(
    rules: &[StorageFsFaultRule],
) -> Result<StorageFsFaultInjector, StorageError> {
    let records: Vec<Map<String, Value>> = rules
        .iter()
        .map(|rule| match serde_json::to_value(rule) {
            Ok(Value::Object(record)) => Ok(record),
            Ok(_) => Ok(Map::new()),
            Err(error) => Err(StorageError::json(&error)),
        })
        .collect::<Result<_, _>>()?;
    injector_from_records(&records)
}

fn injector_from_records(
    records: &[Map<String, Value>],
) -> Result<StorageFsFaultInjector, StorageError> {
    let rules = records
        .iter()
        .enumerate()
        .map(|(index, record)| normalize_rule(record, index))
        .collect::<Result<_, _>>()?;
    Ok(StorageFsFaultInjector {
        rules: Mutex::new(rules),
    })
}

/// The injector the environment configures (empty unless the rules are allowed).
pub fn create_storage_fs_fault_injector_from_env(
    env: &HashMap<String, String>,
) -> Result<StorageFsFaultInjector, StorageError> {
    let raw_value = env
        .get(ZCODE_E2E_FS_FAULTS_ENV)
        .map(|value| js_trim(value))
        .unwrap_or("");
    let allowed = env.get("ZCODE_ENV").map(String::as_str) == Some("test")
        || env.get(ZCODE_E2E_FS_FAULTS_ALLOW_ENV).map(String::as_str) == Some("1");
    if raw_value.is_empty() || !allowed {
        return injector_from_records(&[]);
    }
    injector_from_records(&parse_rules(raw_value)?)
}

fn env_injector() -> &'static Mutex<Option<Arc<StorageFsFaultInjector>>> {
    static ENV_INJECTOR: OnceLock<Mutex<Option<Arc<StorageFsFaultInjector>>>> = OnceLock::new();
    ENV_INJECTOR.get_or_init(|| Mutex::new(None))
}

fn injected_for_tests() -> &'static Mutex<Option<Arc<StorageFsFaultInjector>>> {
    static INJECTED: OnceLock<Mutex<Option<Arc<StorageFsFaultInjector>>>> = OnceLock::new();
    INJECTED.get_or_init(|| Mutex::new(None))
}

fn get_storage_fs_fault_injector() -> Result<Arc<StorageFsFaultInjector>, StorageError> {
    if let Some(injector) = injected_for_tests()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
    {
        return Ok(injector);
    }
    let mut env = env_injector()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(injector) = env.as_ref() {
        return Ok(injector.clone());
    }
    let injector = Arc::new(create_storage_fs_fault_injector_from_env(
        &zc_shared::port_env::process_env(),
    )?);
    *env = Some(injector.clone());
    Ok(injector)
}

/// Fails when an active fault rule matches the operation and path. A rule set that does not
/// parse is an error as well (the TypeScript throws while building the injector).
pub fn maybe_throw_storage_fs_fault(input: &StorageFsFaultInput<'_>) -> Result<(), StorageError> {
    get_storage_fs_fault_injector()?
        .maybe_throw(input)
        .map_err(StorageError::from)
}

/// Replaces the injector (tests); `None` restores the environment's.
pub fn set_storage_fs_fault_injector_for_tests(injector: Option<Arc<StorageFsFaultInjector>>) {
    *injected_for_tests()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = injector;
}

/// Forgets both injectors (tests).
pub fn reset_storage_fs_fault_injector_for_tests() {
    *env_injector()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    *injected_for_tests()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(json: &str) -> StorageFsFaultRule {
        serde_json::from_str(json).expect("a valid rule")
    }

    #[test]
    fn a_rule_fires_until_its_matches_are_spent() {
        let injector = create_storage_fs_fault_injector(&[rule(
            r#"{"id":"r1","code":"ENOSPC","operations":["sqliteRun"],"pathEndsWith":"db.sqlite"}"#,
        )])
        .expect("valid");
        let input = StorageFsFaultInput {
            operation: StorageFsFaultOperation::SqliteRun,
            path: r"C:\x\db.sqlite",
        };
        let error = injector.maybe_throw(&input).expect_err("fires");
        assert_eq!(error.code, "ENOSPC");
        assert_eq!(
            error.message,
            r"Injected fs fault ENOSPC for sqliteRun: C:\x\db.sqlite"
        );
        assert_eq!(error.zcode_fs_fault_id, "r1");
        assert!(
            injector.maybe_throw(&input).is_ok(),
            "maxMatches defaults to 1"
        );
        injector.reset();
        assert!(injector.maybe_throw(&input).is_err());
        let other = StorageFsFaultInput {
            operation: StorageFsFaultOperation::Mkdir,
            path: "/db.sqlite",
        };
        assert!(injector.maybe_throw(&other).is_ok());
    }

    #[test]
    fn invalid_rules_are_rejected_with_the_typescript_messages() {
        let mut env = HashMap::new();
        env.insert(
            ZCODE_E2E_FS_FAULTS_ENV.to_string(),
            r#"[{"id":"x","code":" "}]"#.to_string(),
        );
        env.insert("ZCODE_ENV".to_string(), "test".to_string());
        let error = create_storage_fs_fault_injector_from_env(&env).expect_err("blank code");
        assert_eq!(
            error.message(),
            "Invalid fs fault rule at index 0: code must be a non-empty string"
        );
        env.insert(
            ZCODE_E2E_FS_FAULTS_ENV.to_string(),
            r#"[{"id":"x","code":"E","operations":["nope"]}]"#.to_string(),
        );
        let error = create_storage_fs_fault_injector_from_env(&env).expect_err("bad op");
        assert_eq!(
            error.message(),
            "Invalid fs fault rule at index 0: unsupported operation nope"
        );
        env.insert(ZCODE_E2E_FS_FAULTS_ENV.to_string(), "{}".to_string());
        let error = create_storage_fs_fault_injector_from_env(&env).expect_err("not array");
        assert_eq!(
            error.message(),
            "Invalid ZCODE_E2E_FS_FAULTS: expected a JSON array"
        );
        env.remove("ZCODE_ENV");
        assert!(
            create_storage_fs_fault_injector_from_env(&env).is_ok(),
            "ignored when not allowed"
        );
    }
}
