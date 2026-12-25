//! Port of `packages/services/src/fs/fsFaultInjection.ts` (342 lines): file system faults that an
//! end-to-end test orders by rules in the environment.
//!
//! The rules come from the variable `ZCODE_E2E_FS_FAULTS`, read through `zc_shared::port_env`, and
//! only when `ZCODE_ENV` is `test` or `ZCODE_E2E_FS_FAULTS_ALLOW` is `1`: a variable left behind on
//! a user's machine must do no harm.
//!
//! NO DERIVED DEBUG, for a rule comes from the environment and holds a free message:
//! [`FsFaultRuleConfig`] and [`FsFaultHit`] have none; [`InjectedFsFaultError`] and
//! [`InvalidFsFaultRules`] must have one as errors, and theirs name no text of a rule. The message
//! for a rule list that is no JSON quotes a piece of the variable's value, as the original's does:
//! accepted for this variable, because it holds a test's rules and no secret.
//!
//! Differences:
//! - `maybeThrow` answers a `Result`. [`maybe_throw_injected_fs_fault`] can fail with either error
//!   of this file, as the original can, so it answers a boxed one;
//!   [`is_injected_fs_fault_error`] tells them apart, also inside an `std::io::Error`.
//! - The original casts the parsed rules and judges them in the factory. Here
//!   [`parse_fs_fault_rules_from_env_value`] judges them, in the same order and with the same
//!   words; the factory judges what a typed rule can still have wrong.
//! - The factory from the environment takes a lookup instead of a record.
//!
//! Proven by lanes/t26/fs_fault_probe.out: 55 `raw`, 16 `env` and 13 `steps` rows, which hold the
//! cases of the original's fsFaultInjection.test.ts (node 26.15.0; 24.14.0, which the original
//! pins, is not measured). Read, not probed: the injector of the process.

use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use zc_json::number::{is_js_whitespace, to_js_string};
use zc_regex::JsRegex;
use zc_shared::port_env;

/// The variable that holds the rules, a JSON list.
pub const ZCODE_E2E_FS_FAULTS_ENV: &str = "ZCODE_E2E_FS_FAULTS";
/// The variable that allows the rules outside the test environment.
pub const ZCODE_E2E_FS_FAULTS_ALLOW_ENV: &str = "ZCODE_E2E_FS_FAULTS_ALLOW";

/// An operation of the file system that can be made to fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsFaultOperation {
    /// Every operation.
    Any,
    /// `appendFile`
    AppendFile,
    /// `createWriteStream`
    CreateWriteStream,
    /// `mkdir`
    Mkdir,
    /// `open`
    Open,
    /// `readFile`
    ReadFile,
    /// `readdir`
    Readdir,
    /// `rename`
    Rename,
    /// `rm`
    Rm,
    /// `sqliteOpen`
    SqliteOpen,
    /// `sqliteRun`
    SqliteRun,
    /// `stat`
    Stat,
    /// `writeFile`
    WriteFile,
}

impl FsFaultOperation {
    const ALL: [FsFaultOperation; 13] = [
        FsFaultOperation::Any,
        FsFaultOperation::AppendFile,
        FsFaultOperation::CreateWriteStream,
        FsFaultOperation::Mkdir,
        FsFaultOperation::Open,
        FsFaultOperation::ReadFile,
        FsFaultOperation::Readdir,
        FsFaultOperation::Rename,
        FsFaultOperation::Rm,
        FsFaultOperation::SqliteOpen,
        FsFaultOperation::SqliteRun,
        FsFaultOperation::Stat,
        FsFaultOperation::WriteFile,
    ];

    /// The name of the operation in a rule and in an error.
    pub fn as_str(self) -> &'static str {
        match self {
            FsFaultOperation::Any => "any",
            FsFaultOperation::AppendFile => "appendFile",
            FsFaultOperation::CreateWriteStream => "createWriteStream",
            FsFaultOperation::Mkdir => "mkdir",
            FsFaultOperation::Open => "open",
            FsFaultOperation::ReadFile => "readFile",
            FsFaultOperation::Readdir => "readdir",
            FsFaultOperation::Rename => "rename",
            FsFaultOperation::Rm => "rm",
            FsFaultOperation::SqliteOpen => "sqliteOpen",
            FsFaultOperation::SqliteRun => "sqliteRun",
            FsFaultOperation::Stat => "stat",
            FsFaultOperation::WriteFile => "writeFile",
        }
    }

    fn from_name(name: &str) -> Option<FsFaultOperation> {
        Self::ALL
            .into_iter()
            .find(|operation| operation.as_str() == name)
    }
}

/// One rule: which operation on which path fails, how, and how often.
#[derive(Clone, PartialEq, Default)]
pub struct FsFaultRuleConfig {
    /// The rule's name; not blank.
    pub id: String,
    /// The error code, for example `ENOSPC`; not blank.
    pub code: String,
    /// The operations; every one when absent, never an empty list.
    pub operations: Option<Vec<FsFaultOperation>>,
    /// A text that the path contains. A backslash counts as a slash, here and in the path.
    pub path_includes: Option<String>,
    /// A text that the path ends with; backslashes as in `path_includes`.
    pub path_ends_with: Option<String>,
    /// A regular expression that the path, written with slashes, matches.
    pub path_regex: Option<String>,
    /// How often the rule strikes: once when absent, without a limit when 0.
    pub max_matches: Option<u64>,
    /// The text of the error; one is made when absent.
    pub message: Option<String>,
}

/// What is about to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsFaultCheckInput {
    /// The operation.
    pub operation: FsFaultOperation,
    /// The path it works on.
    pub path: String,
}

/// One strike of a rule.
#[derive(Clone, PartialEq, Eq)]
pub struct FsFaultHit {
    /// The rule.
    pub id: String,
    /// The error code.
    pub code: String,
    /// The operation that failed.
    pub operation: FsFaultOperation,
    /// The path as it was given.
    pub path: String,
    /// The number of the strike, from 1, counted for the rule.
    pub match_index: u64,
    /// The moment, as an ISO text.
    pub matched_at: String,
}

/// The error of an operation that a rule made fail.
#[derive(Clone, PartialEq, Eq)]
pub struct InjectedFsFaultError {
    /// The text.
    pub message: String,
    /// The error code.
    pub code: String,
    /// The path.
    pub path: String,
    /// The operation (`syscall` in the original).
    pub operation: FsFaultOperation,
    /// The rule.
    pub zcode_fs_fault_id: String,
}

impl fmt::Debug for InjectedFsFaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InjectedFsFaultError")
            .field("operation", &self.operation)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for InjectedFsFaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for InjectedFsFaultError {}

/// Why rules were refused.
#[derive(Clone, PartialEq, Eq)]
pub struct InvalidFsFaultRules(String);

impl fmt::Debug for InvalidFsFaultRules {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InvalidFsFaultRules")
            .finish_non_exhaustive()
    }
}

impl fmt::Display for InvalidFsFaultRules {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for InvalidFsFaultRules {}

fn invalid_rule(index: usize, reason: &str) -> InvalidFsFaultRules {
    InvalidFsFaultRules(format!("Invalid fs fault rule at index {index}: {reason}"))
}

/// Decides before each operation whether it fails.
pub trait FsFaultInjector: Send + Sync {
    /// Whether there is any rule.
    fn is_enabled(&self) -> bool;
    /// Fails when a rule strikes: the first in order that has strikes left and matches.
    fn maybe_throw(&self, input: &FsFaultCheckInput) -> Result<(), InjectedFsFaultError>;
    /// The strikes since the start or the last reset.
    fn get_hits(&self) -> Vec<FsFaultHit>;
    /// Forgets the strikes; every rule has all of its own again.
    fn reset(&self);
}

/// A rule that was judged: trimmed names, patterns with slashes.
struct NormalizedFsFaultRule {
    id: String,
    code: String,
    operations: Vec<FsFaultOperation>,
    path_includes: Option<String>,
    path_ends_with: Option<String>,
    path_regex: Option<JsRegex>,
    max_matches: u64,
    message: Option<String>,
}

fn normalize_path_for_fault_match(path: &str) -> String {
    path.replace('\\', "/")
}

fn assert_non_empty_string(
    value: Option<&str>,
    field: &str,
    index: usize,
) -> Result<String, InvalidFsFaultRules> {
    value
        .map(|text| text.trim_matches(is_js_whitespace))
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| invalid_rule(index, &format!("{field} must be a non-empty string")))
}

fn operations_must_be_a_list(index: usize) -> InvalidFsFaultRules {
    invalid_rule(index, "operations must be a non-empty array")
}

/// `String(value)` of JavaScript, for a value read from JSON.
pub(crate) fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number
            .as_f64()
            .map_or_else(|| number.to_string(), to_js_string),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn parse_operations(
    value: Option<&Value>,
    index: usize,
) -> Result<Option<Vec<FsFaultOperation>>, InvalidFsFaultRules> {
    let Some(value) = value else {
        return Ok(None);
    };
    let items = value
        .as_array()
        .filter(|items| !items.is_empty())
        .ok_or_else(|| operations_must_be_a_list(index))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .and_then(FsFaultOperation::from_name)
                .ok_or_else(|| {
                    invalid_rule(index, &format!("unsupported operation {}", js_string(item)))
                })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn parse_max_matches(
    value: Option<&Value>,
    index: usize,
) -> Result<Option<u64>, InvalidFsFaultRules> {
    let Some(value) = value else {
        return Ok(None);
    };
    value
        .as_f64()
        .filter(|number| number.fract() == 0.0 && *number >= 0.0)
        // A limit beyond u64 becomes the largest one: no run reaches it.
        .map(|number| Some(number as u64))
        .ok_or_else(|| invalid_rule(index, "maxMatches must be a non-negative integer"))
}

fn parse_optional_string(
    rule: &Map<String, Value>,
    field: &str,
    index: usize,
) -> Result<Option<String>, InvalidFsFaultRules> {
    match rule.get(field) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(invalid_rule(index, &format!("{field} must be a string"))),
    }
}

/// Reads one rule of the variable; what is wrong first, in the original's order, is the error.
fn read_rule(
    rule: &Map<String, Value>,
    index: usize,
) -> Result<FsFaultRuleConfig, InvalidFsFaultRules> {
    let name = |field: &str| {
        assert_non_empty_string(rule.get(field).and_then(Value::as_str), field, index)
    };
    let config = FsFaultRuleConfig {
        id: name("id")?,
        code: name("code")?,
        operations: parse_operations(rule.get("operations"), index)?,
        max_matches: parse_max_matches(rule.get("maxMatches"), index)?,
        path_includes: parse_optional_string(rule, "pathIncludes", index)?,
        path_ends_with: parse_optional_string(rule, "pathEndsWith", index)?,
        path_regex: parse_optional_string(rule, "pathRegex", index)?,
        message: parse_optional_string(rule, "message", index)?,
    };
    normalize_rule(&config, index)?;
    Ok(config)
}

fn normalize_rule(
    input: &FsFaultRuleConfig,
    index: usize,
) -> Result<NormalizedFsFaultRule, InvalidFsFaultRules> {
    let id = assert_non_empty_string(Some(&input.id), "id", index)?;
    let code = assert_non_empty_string(Some(&input.code), "code", index)?;
    let operations = match &input.operations {
        None => vec![FsFaultOperation::Any],
        Some(operations) if operations.is_empty() => {
            return Err(operations_must_be_a_list(index));
        }
        Some(operations) => operations.clone(),
    };
    let path_regex = input
        .path_regex
        .as_deref()
        .map(|pattern| JsRegex::new(pattern, ""))
        .transpose()
        .map_err(|error| invalid_rule(index, &format!("pathRegex is invalid: {error}")))?;
    Ok(NormalizedFsFaultRule {
        id,
        code,
        operations,
        path_includes: input
            .path_includes
            .as_deref()
            .map(normalize_path_for_fault_match),
        path_ends_with: input
            .path_ends_with
            .as_deref()
            .map(normalize_path_for_fault_match),
        path_regex,
        max_matches: input.max_matches.unwrap_or(1),
        message: input.message.clone(),
    })
}

fn operation_matches(rule: &NormalizedFsFaultRule, operation: FsFaultOperation) -> bool {
    rule.operations.contains(&FsFaultOperation::Any) || rule.operations.contains(&operation)
}

fn path_matches(rule: &NormalizedFsFaultRule, path: &str) -> bool {
    let path = normalize_path_for_fault_match(path);
    rule.path_includes
        .as_ref()
        .is_none_or(|part| path.contains(part.as_str()))
        && rule
            .path_ends_with
            .as_ref()
            .is_none_or(|end| path.ends_with(end.as_str()))
        && rule
            .path_regex
            .as_ref()
            .is_none_or(|regex| regex.is_match(&path))
}

/// The error of a strike; its text is made from the rest when `message` is absent.
pub fn create_injected_fs_fault_error(
    code: &str,
    id: &str,
    message: Option<&str>,
    operation: FsFaultOperation,
    path: &str,
) -> InjectedFsFaultError {
    InjectedFsFaultError {
        message: message.map_or_else(
            || {
                format!(
                    "Injected fs fault {code} for {}: {path}",
                    operation.as_str()
                )
            },
            str::to_owned,
        ),
        code: code.to_owned(),
        path: path.to_owned(),
        operation,
        zcode_fs_fault_id: id.to_owned(),
    }
}

/// Whether `error` is one that a rule injected, itself or inside an `std::io::Error`.
pub fn is_injected_fs_fault_error(error: &(dyn Error + 'static)) -> bool {
    error.is::<InjectedFsFaultError>()
        || error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
            .is_some_and(|inner| inner.is::<InjectedFsFaultError>())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The present moment as an ISO text.
fn now_iso() -> String {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    zc_json::date::to_iso(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
}

struct Strikes {
    /// How often each rule struck, in the order of the rules.
    counts: Vec<u64>,
    hits: Vec<FsFaultHit>,
}

struct RuleInjector {
    rules: Vec<NormalizedFsFaultRule>,
    strikes: Mutex<Strikes>,
}

impl FsFaultInjector for RuleInjector {
    fn is_enabled(&self) -> bool {
        !self.rules.is_empty()
    }

    fn maybe_throw(&self, input: &FsFaultCheckInput) -> Result<(), InjectedFsFaultError> {
        let mut strikes = lock(&self.strikes);
        let Strikes { counts, hits } = &mut *strikes;
        for (rule, count) in self.rules.iter().zip(counts) {
            let has_remaining = rule.max_matches == 0 || *count < rule.max_matches;
            if !has_remaining
                || !operation_matches(rule, input.operation)
                || !path_matches(rule, &input.path)
            {
                continue;
            }
            *count += 1;
            hits.push(FsFaultHit {
                id: rule.id.clone(),
                code: rule.code.clone(),
                operation: input.operation,
                path: input.path.clone(),
                match_index: *count,
                matched_at: now_iso(),
            });
            return Err(create_injected_fs_fault_error(
                &rule.code,
                &rule.id,
                rule.message.as_deref(),
                input.operation,
                &input.path,
            ));
        }
        Ok(())
    }

    fn get_hits(&self) -> Vec<FsFaultHit> {
        lock(&self.strikes).hits.clone()
    }

    fn reset(&self) {
        let mut strikes = lock(&self.strikes);
        strikes.counts.fill(0);
        strikes.hits.clear();
    }
}

/// An injector with these rules; one without rules never strikes.
pub fn create_fs_fault_injector(
    rules: &[FsFaultRuleConfig],
) -> Result<Arc<dyn FsFaultInjector>, InvalidFsFaultRules> {
    let rules = rules
        .iter()
        .enumerate()
        .map(|(index, rule)| normalize_rule(rule, index))
        .collect::<Result<Vec<_>, _>>()?;
    let strikes = Mutex::new(Strikes {
        counts: vec![0; rules.len()],
        hits: Vec::new(),
    });
    Ok(Arc::new(RuleInjector { rules, strikes }))
}

/// Reads the rules from the value of the variable.
pub fn parse_fs_fault_rules_from_env_value(
    raw_value: &str,
) -> Result<Vec<FsFaultRuleConfig>, InvalidFsFaultRules> {
    let invalid =
        |reason: &str| InvalidFsFaultRules(format!("Invalid {ZCODE_E2E_FS_FAULTS_ENV}: {reason}"));
    let parsed = zc_json::js_parse::js_json_parse(raw_value).map_err(|error| invalid(&error))?;
    let values = parsed
        .as_array()
        .ok_or_else(|| invalid("expected a JSON array"))?;
    let rules = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value
                .as_object()
                .ok_or_else(|| invalid_rule(index, "rule must be an object"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    rules
        .into_iter()
        .enumerate()
        .map(|(index, rule)| read_rule(rule, index))
        .collect()
}

/// An injector with the rules of the environment that `variable` looks up.
pub fn create_fs_fault_injector_from_env(
    variable: impl Fn(&str) -> Option<String>,
) -> Result<Arc<dyn FsFaultInjector>, InvalidFsFaultRules> {
    let raw_value = variable(ZCODE_E2E_FS_FAULTS_ENV).unwrap_or_default();
    let raw_value = raw_value.trim_matches(is_js_whitespace);
    if raw_value.is_empty() {
        return create_fs_fault_injector(&[]);
    }
    // Production is closed to injected faults by default: a variable left behind on a user's
    // machine must not hurt real settings and sessions. The value is not even parsed.
    if variable("ZCODE_ENV").as_deref() != Some("test")
        && variable(ZCODE_E2E_FS_FAULTS_ALLOW_ENV).as_deref() != Some("1")
    {
        return create_fs_fault_injector(&[]);
    }
    create_fs_fault_injector(&parse_fs_fault_rules_from_env_value(raw_value)?)
}

/// The injector of the process: the one set for tests goes before the one of the environment.
struct ProcessInjector {
    from_env: Option<Arc<dyn FsFaultInjector>>,
    for_tests: Option<Arc<dyn FsFaultInjector>>,
}

static PROCESS: Mutex<ProcessInjector> = Mutex::new(ProcessInjector {
    from_env: None,
    for_tests: None,
});

/// The injector of the process: the one set for tests, else one made from the environment at the
/// first call and kept. Rules that are refused are read again at the next call.
pub fn get_process_fs_fault_injector() -> Result<Arc<dyn FsFaultInjector>, InvalidFsFaultRules> {
    let mut process = lock(&PROCESS);
    if let Some(injector) = process.for_tests.as_ref().or(process.from_env.as_ref()) {
        return Ok(Arc::clone(injector));
    }
    let injector = create_fs_fault_injector_from_env(port_env::process_var)?;
    process.from_env = Some(Arc::clone(&injector));
    Ok(injector)
}

/// Fails when a rule of the process's injector strikes, or when its rules are refused.
pub fn maybe_throw_injected_fs_fault(
    input: &FsFaultCheckInput,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    get_process_fs_fault_injector()?.maybe_throw(input)?;
    Ok(())
}

/// Puts an injector in the place of the environment's, or takes it away again.
pub fn set_fs_fault_injector_for_tests(injector: Option<Arc<dyn FsFaultInjector>>) {
    lock(&PROCESS).for_tests = injector;
}

/// Forgets both injectors of the process: the environment is read again at the next call.
pub fn reset_process_fs_fault_injector_for_tests() {
    let mut process = lock(&PROCESS);
    process.from_env = None;
    process.for_tests = None;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/fs_fault_probe.out");

    /// The rows of one kind; `count` is how many the record holds.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    /// The form of a row's `answer`: whether the injector is enabled, or the error's text.
    fn answer(made: Result<Arc<dyn FsFaultInjector>, InvalidFsFaultRules>) -> Value {
        match made {
            Ok(injector) => json!({ "value": injector.is_enabled() }),
            Err(error) => json!({ "error": error.to_string() }),
        }
    }

    #[test]
    fn rules_are_taken_and_refused_as_by_the_original() {
        let names = &rows("constants", 1)[0]["values"];
        assert!(*names == json!([ZCODE_E2E_FS_FAULTS_ENV, ZCODE_E2E_FS_FAULTS_ALLOW_ENV]));
        for (index, row) in rows("raw", 55).iter().enumerate() {
            let raw = row["raw"].as_str().expect("a text");
            let made = parse_fs_fault_rules_from_env_value(raw)
                .and_then(|rules| create_fs_fault_injector(&rules));
            assert!(answer(made) == row["answer"], "raw row {index}");
        }
    }

    #[test]
    fn the_environment_is_gated_as_in_the_original() {
        for (index, row) in rows("env", 16).iter().enumerate() {
            let made = create_fs_fault_injector_from_env(|name| {
                row["env"][name].as_str().map(str::to_owned)
            });
            assert!(answer(made) == row["answer"], "env row {index}");
        }
    }

    fn hit_row(hit: &FsFaultHit) -> Value {
        json!({
            "code": hit.code,
            "id": hit.id,
            "matchIndex": hit.match_index,
            "matchedAt": zc_json::date::parse_iso(&hit.matched_at).is_some(),
            "operation": hit.operation.as_str(),
            "path": hit.path,
        })
    }

    fn thrown_row(thrown: Result<(), InjectedFsFaultError>) -> Value {
        thrown.map_or_else(
            |error| {
                json!({
                    "message": error.to_string(),
                    "code": error.code,
                    "path": error.path,
                    "syscall": error.operation.as_str(),
                    "id": error.zcode_fs_fault_id,
                    "injected": is_injected_fs_fault_error(&error),
                })
            },
            |()| Value::Null,
        )
    }

    #[test]
    fn checks_strike_as_in_the_original() {
        for row in rows("steps", 13) {
            let rules = parse_fs_fault_rules_from_env_value(&row["rules"].to_string());
            let injector = rules
                .and_then(|rules| create_fs_fault_injector(&rules))
                .expect("the rules of a steps row are valid");
            assert!(
                injector.is_enabled() == (row["enabled"] == true),
                "{}: enabled",
                row["name"]
            );
            for (index, case) in row["answers"]
                .as_array()
                .expect("a list")
                .iter()
                .enumerate()
            {
                let step = &case["step"];
                let thrown = if step == "reset" {
                    injector.reset();
                    Value::Null
                } else {
                    let name = step["operation"].as_str().expect("a name");
                    thrown_row(injector.maybe_throw(&FsFaultCheckInput {
                        operation: FsFaultOperation::from_name(name).expect("a known operation"),
                        path: step["path"].as_str().expect("a path").to_owned(),
                    }))
                };
                assert!(thrown == case["thrown"], "{}: step {index}", row["name"]);
                let hits: Value = injector.get_hits().iter().map(hit_row).collect();
                assert!(hits == case["hits"], "{}: hits {index}", row["name"]);
            }
        }
    }

    #[test]
    fn a_typed_rule_is_judged_by_the_factory() {
        let rule = FsFaultRuleConfig {
            id: "a".to_owned(),
            code: "EIO".to_owned(),
            ..FsFaultRuleConfig::default()
        };
        let cases = [
            (
                FsFaultRuleConfig {
                    id: " ".to_owned(),
                    ..rule.clone()
                },
                "id must be a non-empty string",
            ),
            (
                FsFaultRuleConfig {
                    operations: Some(Vec::new()),
                    ..rule.clone()
                },
                "operations must be a non-empty array",
            ),
            (
                FsFaultRuleConfig {
                    path_regex: Some("*".to_owned()),
                    ..rule.clone()
                },
                "pathRegex is invalid: Invalid regular expression: /*/: Nothing to repeat",
            ),
        ];
        for (index, (case, reason)) in cases.into_iter().enumerate() {
            let expected = format!("Invalid fs fault rule at index 1: {reason}");
            let made = create_fs_fault_injector(&[rule.clone(), case]);
            assert!(
                answer(made) == json!({ "error": expected }),
                "typed rule {index}"
            );
        }
    }

    /// Holds the injector of the process as a test found it and puts it back at the end, also when
    /// the test fails.
    struct AsFound(ProcessInjector);

    impl AsFound {
        fn take() -> AsFound {
            let mut process = lock(&PROCESS);
            AsFound(ProcessInjector {
                from_env: process.from_env.take(),
                for_tests: process.for_tests.take(),
            })
        }
    }

    impl Drop for AsFound {
        fn drop(&mut self) {
            let mut process = lock(&PROCESS);
            process.from_env = self.0.from_env.take();
            process.for_tests = self.0.for_tests.take();
        }
    }

    /// The one test that touches the injector of the process. Its rule strikes a path that no
    /// other test uses.
    #[test]
    fn the_process_has_one_injector_and_a_test_can_replace_it() {
        let _as_found = AsFound::take();
        let get = || get_process_fs_fault_injector().expect("the test run orders no faults");
        let of_env = get();
        assert!(Arc::ptr_eq(&of_env, &get()), "made once and kept");

        let rule = FsFaultRuleConfig {
            id: "process".to_owned(),
            code: "EIO".to_owned(),
            path_includes: Some("fs-fault-injection-of-the-process".to_owned()),
            max_matches: Some(0),
            ..FsFaultRuleConfig::default()
        };
        let own = create_fs_fault_injector(&[rule]).expect("the rule is valid");
        set_fs_fault_injector_for_tests(Some(Arc::clone(&own)));
        assert!(Arc::ptr_eq(&own, &get()), "the test's goes first");

        let input = FsFaultCheckInput {
            operation: FsFaultOperation::Rename,
            path: "/w/fs-fault-injection-of-the-process".to_owned(),
        };
        let error = maybe_throw_injected_fs_fault(&input).expect_err("the rule strikes");
        assert!(is_injected_fs_fault_error(&*error), "told apart");
        assert!(
            is_injected_fs_fault_error(&std::io::Error::other(error)),
            "told apart inside an error of the file system"
        );
        assert!(!is_injected_fs_fault_error(&std::io::Error::other("else")));

        set_fs_fault_injector_for_tests(None);
        assert!(Arc::ptr_eq(&of_env, &get()), "the environment's again");
        assert!(maybe_throw_injected_fs_fault(&input).is_ok(), "no rule");

        reset_process_fs_fault_injector_for_tests();
        assert!(!Arc::ptr_eq(&of_env, &get()), "made anew after a reset");
    }
}
