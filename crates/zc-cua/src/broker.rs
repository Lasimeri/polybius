//! Port of `packages/zcode-cua/broker.js` (96 lines) with the types of its `broker.d.ts` (150):
//! the errors of Computer Use, the lines its broker speaks, and answers that say it is not there.
//!
//! Nothing here opens a socket: every function that would act answers that Computer Use is not
//! available in this build, as in the original. A socket path is named, never created.
//!
//! Differences: a promise is a call that blocks; the calls of [`ICuaPermissionService`] take a
//! cancel token, which the original has not. `errorResponseFromException` takes what can be
//! displayed: an error shows its message alone, any other value its text. The two path functions
//! are handed the environment of the process and the source of the random id.
//!
//! No Debug: [`BrokerRequest`], [`BrokerResponse`] and [`CallBrokerMethodArgs`], which carry free
//! payloads, and [`SocketPathOptions`], which holds an environment. The Debug of [`BrokerError`]
//! names its details only as present.
//!
//! Proven by the rows `constant`, `error`, `factory`, `broker`, `response` and `socket` of
//! lanes/t26/cua_helper_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
//! measured). The types of the permission status are types only, proven by the files that use them.

use std::error::Error;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use zc_rt::CancelToken;

pub const BROKER_SOCKET_ENV: &str = "ZCODE_CUA_PERMISSION_BROKER_SOCKET";
pub const BROKER_UNAVAILABLE_ENV: &str = "ZCODE_CUA_PERMISSION_BROKER_UNAVAILABLE";

const UNAVAILABLE: &str = "Computer Use is not available in this build.";

/// The error of a callback or of a service, whatever its type.
pub type CallError = Box<dyn Error + Send + Sync>;

#[derive(Clone, PartialEq)]
pub struct BrokerError {
    pub message: String,
    pub code: String,
    pub details: Option<Value>,
}

impl BrokerError {
    pub fn new(message: Option<&str>, code: Option<&str>, details: Option<Value>) -> Self {
        Self {
            message: message
                .unwrap_or("Computer Use broker is unavailable.")
                .to_owned(),
            code: code.unwrap_or("unavailable").to_owned(),
            details,
        }
    }
}

impl fmt::Debug for BrokerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrokerError")
            .field("message", &self.message)
            .field("code", &self.code)
            .field("details", &self.details.as_ref().map(|_| "present"))
            .finish()
    }
}

impl fmt::Display for BrokerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for BrokerError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuaHelperError {
    pub message: String,
    pub code: String,
}

impl CuaHelperError {
    pub fn new(message: Option<&str>, code: Option<&str>) -> Self {
        Self {
            message: message
                .unwrap_or("Computer Use Helper is unavailable.")
                .to_owned(),
            code: code.unwrap_or("helper_unavailable").to_owned(),
        }
    }

    /// The answer of everything that would act.
    pub(crate) fn unavailable() -> Self {
        Self::new(Some(UNAVAILABLE), None)
    }
}

impl fmt::Display for CuaHelperError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for CuaHelperError {}

pub fn is_cua_helper_error(error: &(dyn Error + 'static)) -> bool {
    error.is::<CuaHelperError>()
}

fn error_of(code: &str, message: Option<&str>, details: Option<Value>) -> BrokerError {
    BrokerError::new(Some(message.unwrap_or(code)), Some(code), details)
}

pub fn not_authorized(message: Option<&str>, details: Option<Value>) -> BrokerError {
    error_of("not_authorized", message, details)
}

pub fn not_selectable(message: Option<&str>, details: Option<Value>) -> BrokerError {
    error_of("not_selectable", message, details)
}

pub fn not_settable(message: Option<&str>, details: Option<Value>) -> BrokerError {
    error_of("not_settable", message, details)
}

pub fn element_unavailable(message: Option<&str>, details: Option<Value>) -> BrokerError {
    error_of("element_unavailable", message, details)
}

pub fn action_unavailable(message: Option<&str>, details: Option<Value>) -> BrokerError {
    error_of("action_unavailable", message, details)
}

pub fn foreground_required(message: Option<&str>, details: Option<Value>) -> BrokerError {
    error_of("foreground_required", message, details)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperHealth {
    pub bundle_id: Option<String>,
    pub pid: Option<u32>,
}

pub struct CallBrokerMethodArgs {
    pub socket_path: String,
    pub method: String,
    pub params: Option<Value>,
    pub timeout_ms: Option<u64>,
}

pub fn call_broker_method(_args: &CallBrokerMethodArgs) -> Result<Value, BrokerError> {
    Err(BrokerError::new(Some(UNAVAILABLE), None, None))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProbeHelperHealthOptions {
    pub timeout_ms: Option<u64>,
    pub poll_interval_ms: Option<u64>,
    pub per_try_timeout_ms: Option<u64>,
}

pub fn probe_helper_health(
    _socket_path: &str,
    _options: &ProbeHelperHealthOptions,
) -> HelperHealth {
    HelperHealth {
        bundle_id: None,
        pid: None,
    }
}

/// `env` stands in for the environment of the process, which the caller hands in beside it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SocketPathOptions {
    pub dir: Option<String>,
    pub env: Option<std::collections::BTreeMap<String, String>>,
}

/// Names a path and creates nothing. `random_uuid` is `crypto.randomUUID`, handed in.
pub fn mint_broker_socket_path(
    options: &SocketPathOptions,
    process_env: &std::collections::BTreeMap<String, String>,
    random_uuid: impl FnOnce() -> String,
) -> String {
    let dir = match &options.dir {
        Some(dir) => dir.clone(),
        None => zc_libs::node_os::tmpdir(process_env),
    };
    let name = format!("zcode-cua-broker-{}.sock", random_uuid());
    zc_libs::posix_path::join(&[&dir, &name])
}

/// The path that the environment names, else a minted one; `random_uuid` is asked only for that.
pub fn resolve_broker_socket_path(
    options: &SocketPathOptions,
    process_env: &std::collections::BTreeMap<String, String>,
    random_uuid: impl FnOnce() -> String,
) -> String {
    let env = options.env.as_ref().unwrap_or(process_env);
    match env.get(BROKER_SOCKET_ENV) {
        Some(path) if !path.chars().all(zc_json::number::is_js_whitespace) => path.clone(),
        _ => mint_broker_socket_path(options, process_env, random_uuid),
    }
}

/// A line a client sends to the broker.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct BrokerRequest {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub id: Option<Option<String>>,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// A line the broker answers.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct BrokerResponse {
    pub ok: bool,
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

/// Keeps a null apart from a member that is not there.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

pub fn parse_request_line(_line: &str) -> Option<BrokerRequest> {
    None
}

/// `result` is absent for a call that answered nothing.
pub fn ok_response(result: Option<Value>) -> BrokerResponse {
    BrokerResponse {
        ok: true,
        fields: result
            .into_iter()
            .map(|it| ("result".to_owned(), it))
            .collect(),
    }
}

pub fn error_response(message: &str, code: Option<&str>) -> BrokerResponse {
    let mut error = json!({ "message": message });
    if let Some(code) = code.filter(|it| !it.is_empty()) {
        error["code"] = json!(code);
    }
    BrokerResponse {
        ok: false,
        fields: Map::from_iter([("error".to_owned(), error)]),
    }
}

pub fn error_response_from_exception(error: &dyn fmt::Display) -> BrokerResponse {
    error_response(&error.to_string(), None)
}

/// The line that goes over the socket, with its line feed.
pub fn serialize_response(response: &BrokerResponse) -> String {
    let mut whole = Map::from_iter([("ok".to_owned(), json!(response.ok))]);
    whole.extend(response.fields.clone());
    format!("{}\n", zc_json::stringify::to_string(&Value::Object(whole)))
}

pub type BrokerErrorCode = String;
pub type BrokerMethod = String;
pub type CuaHelperErrorCode = String;
pub type NativeAutomationBackend = Map<String, Value>;

/// Answers one method: its parameters and its context.
pub type BrokerHandler =
    Box<dyn Fn(&Value, Option<&Value>) -> Result<Value, CallError> + Send + Sync>;

pub fn dispatch_request(
    _backend: &NativeAutomationBackend,
    _request: &BrokerRequest,
) -> Result<BrokerResponse, CuaHelperError> {
    Err(CuaHelperError::unavailable())
}

pub fn handle_request_line(
    _backend: &NativeAutomationBackend,
    _line: &str,
) -> Result<BrokerResponse, CuaHelperError> {
    Err(CuaHelperError::unavailable())
}

pub fn is_broker_method(_method: &str) -> bool {
    false
}

pub fn is_read_only_broker_method(_method: &str) -> bool {
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CuaPermissionState {
    Granted,
    Stale,
    Denied,
    Unknown,
}

/// The program that holds the grant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuaGrantOwner {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaPermissionStatus {
    /// True when it is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    pub grant_owner: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub owner: Option<Option<CuaGrantOwner>>,
    pub accessibility: CuaPermissionState,
    /// The older name of `accessibility_probe_ok`.
    #[serde(
        default,
        rename = "accessibility_probe_ok",
        skip_serializing_if = "Option::is_none"
    )]
    pub accessibility_probe_ok_snake: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility_probe_ok: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub grant_owner_display_name: Option<Option<String>>,
    pub screen_recording: CuaPermissionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_capture_probe_ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaPermissionStatusUnavailable {
    /// Always false.
    pub available: bool,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub grant_owner_display_name: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CuaPermissionStatusResult {
    Status(Box<CuaPermissionStatus>),
    Unavailable(CuaPermissionStatusUnavailable),
}

#[derive(Clone, Default, PartialEq)]
pub struct CuaPermissionStatusQueryOptions {
    pub probe_screen_capture: Option<bool>,
    pub extra: Map<String, Value>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CuaPermissionRestartResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Default)]
pub struct CuaPermissionRestartOptions<'a> {
    pub onboarding_session_id: Option<String>,
    pub reason: Option<String>,
    /// Called before a helper is started anew.
    pub before_fresh_start: Option<&'a (dyn Fn() + Sync)>,
    pub extra: Map<String, Value>,
}

pub trait ICuaPermissionService: Send + Sync {
    fn get_status(
        &self,
        workspace_path: &str,
        workspace_identity: Option<&str>,
        options: Option<&CuaPermissionStatusQueryOptions>,
        cancel: &CancelToken,
    ) -> Result<CuaPermissionStatusResult, CallError>;

    fn restart_helper(
        &self,
        workspace_path: Option<&str>,
        workspace_identity: Option<&str>,
        options: Option<&CuaPermissionRestartOptions<'_>>,
        cancel: &CancelToken,
    ) -> Result<CuaPermissionRestartResult, CallError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/cua_helper_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    /// The error as a row writes it.
    fn written(name: &str, message: &str, code: &str, details: Option<&Value>) -> Value {
        let mut error = json!({ "name": name, "message": message, "code": code });
        if let Some(details) = details {
            error["details"] = details.clone();
        }
        error
    }

    fn broker_error(error: &BrokerError) -> Value {
        let details = error.details.as_ref();
        written("BrokerError", &error.message, &error.code, details)
    }

    fn helper_error(error: &CuaHelperError) -> Value {
        written("CuaHelperError", &error.message, &error.code, None)
    }

    #[test]
    fn the_errors_are_those_of_the_original() {
        for (at, row) in rows("error", 15).iter().enumerate() {
            let message = row["args"][0].as_str();
            let code = row["args"][1]["code"].as_str();
            let (error, is) = match row["name"].as_str() {
                Some("BrokerError") => {
                    let details = row["args"][1].get("details").cloned();
                    let error = BrokerError::new(message, code, details);
                    (broker_error(&error), is_cua_helper_error(&error))
                }
                Some("CuaHelperError") => {
                    let error = CuaHelperError::new(message, code);
                    (helper_error(&error), is_cua_helper_error(&error))
                }
                _ => {
                    let error = fmt::Error;
                    (row["error"].clone(), is_cua_helper_error(&error))
                }
            };
            assert_eq!(error, row["error"], "row {at}");
            assert_eq!(is, row["is"], "row {at}");
        }
        for (at, row) in rows("factory", 18).iter().enumerate() {
            let factory = match row["name"].as_str().expect("a name") {
                "notAuthorized" => not_authorized,
                "notSelectable" => not_selectable,
                "notSettable" => not_settable,
                "elementUnavailable" => element_unavailable,
                "actionUnavailable" => action_unavailable,
                _ => foreground_required,
            };
            let error = factory(row["args"][0].as_str(), row["args"].get(1).cloned());
            assert_eq!(broker_error(&error), row["error"], "factory row {at}");
        }
    }

    #[test]
    fn the_names_of_the_variables_are_those_of_the_original() {
        let value = |name: &str| {
            let rows = rows("constant", 9);
            let row = rows.iter().find(|row| row["name"] == name);
            row.expect("the row")["value"].clone()
        };
        assert_eq!(value("BROKER_SOCKET_ENV"), BROKER_SOCKET_ENV);
        assert_eq!(value("BROKER_UNAVAILABLE_ENV"), BROKER_UNAVAILABLE_ENV);
    }

    #[test]
    fn an_error_never_prints_its_details() {
        let error = not_authorized(Some("text"), Some(json!("a-private-text")));
        let printed = format!("{error:?} {error}");
        assert!(!printed.contains("a-private-text") && printed.contains("present"));
    }

    #[test]
    fn every_function_says_that_there_is_no_broker() {
        for (at, row) in rows("broker", 13).iter().enumerate() {
            let text = row["args"][0].as_str().unwrap_or_default();
            let request = BrokerRequest {
                id: None,
                method: "click".to_owned(),
                params: None,
            };
            let (answer, error) = match row["name"].as_str().expect("a name") {
                "callBrokerMethod" => {
                    let args = CallBrokerMethodArgs {
                        socket_path: "/s".to_owned(),
                        method: "click".to_owned(),
                        params: None,
                        timeout_ms: None,
                    };
                    let error = call_broker_method(&args).err();
                    (None, error.map(|it| broker_error(&it)))
                }
                "probeHelperHealth" => {
                    let health = probe_helper_health(text, &ProbeHelperHealthOptions::default());
                    (serde_json::to_value(health).ok(), None)
                }
                "dispatchRequest" => {
                    let error = dispatch_request(&Map::new(), &request).err();
                    (None, error.map(|it| helper_error(&it)))
                }
                "handleRequestLine" => {
                    let error = handle_request_line(&Map::new(), "{}").err();
                    (None, error.map(|it| helper_error(&it)))
                }
                "parseRequestLine" => {
                    let request = parse_request_line(text);
                    (request.and_then(|it| serde_json::to_value(it).ok()), None)
                }
                "isBrokerMethod" => (Some(json!(is_broker_method(text))), None),
                _ => (Some(json!(is_read_only_broker_method(text))), None),
            };
            assert_eq!(answer.as_ref(), row.get("answer"), "row {at}");
            assert_eq!(error.as_ref(), row.get("error"), "row {at}");
        }
    }

    /// The rows hold the random id as the token UUID; it is asked for a minted path alone.
    #[test]
    fn the_socket_paths_are_those_of_the_original() {
        let texts = |value: &Value| -> Option<std::collections::BTreeMap<String, String>> {
            serde_json::from_value(value.clone()).expect("an environment is a map of texts")
        };
        for (at, row) in rows("socket", 54).iter().enumerate() {
            let process_env = texts(&row["processEnv"]).expect("the environment of the process");
            let options = SocketPathOptions {
                dir: row["options"]["dir"].as_str().map(str::to_owned),
                env: texts(&row["options"]["env"]),
            };
            let asked = std::cell::Cell::new(0);
            let random_uuid = || {
                asked.set(asked.get() + 1);
                "UUID".to_owned()
            };
            let answer = match row["name"].as_str().expect("a name") {
                "mintBrokerSocketPath" => {
                    mint_broker_socket_path(&options, &process_env, random_uuid)
                }
                _ => resolve_broker_socket_path(&options, &process_env, random_uuid),
            };
            let original = row["answer"].as_str().expect("a path");
            assert!(answer == original, "socket row {at}: another path");
            let minted = usize::from(original.ends_with("-UUID.sock"));
            assert_eq!(asked.get(), minted, "socket row {at}: the random id");
        }
    }

    #[test]
    fn the_lines_are_the_text_of_the_original() {
        for (at, row) in rows("response", 10).iter().enumerate() {
            let line = row["line"].as_str().expect("a line");
            let response: BrokerResponse = serde_json::from_str(line).expect("a response is read");
            assert!(serialize_response(&response) == line, "row {at}: read");
            let (args, text) = (&row["args"], row["args"][0].as_str().unwrap_or_default());
            let made = match row["name"].as_str().expect("a name") {
                "okResponse" => ok_response(args.get(0).cloned()),
                "errorResponse" => error_response(text, args[1]["code"].as_str()),
                _ => error_response_from_exception(&BrokerError::new(Some(text), None, None)),
            };
            assert!(serialize_response(&made) == line, "row {at}: made");
            assert!(response == made, "row {at}: another response is read");
        }
    }
}
