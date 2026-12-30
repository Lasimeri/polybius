//! Port of `packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts` (402 lines): the
//! service behind [`IPluginUiBridgeService`]. It reads the HTML page of a plugin's server through
//! the agent and hands it to the function that registers a sandbox; every other method hands on to
//! one function. It starts no program, opens no connection and touches no file: everything it does
//! outside itself is one of the fourteen functions of [`PluginUiBridgeServiceDependencies`].
//!
//! TWO CALLERS AT ONCE WITH THE SAME INSTANCE AND PAGE BUT ANOTHER SCOPE, WINDOW OR CSP GET ONE
//! SANDBOX, REGISTERED FOR THE FIRST CALLER'S. That is the original's key (runtime id, token,
//! generation, address of the page), kept as it is; the row `together/other-scope-and-csp` shows it
//! for the scope and the csp, for the window it is read, not probed.
//!
//! Threads and the lock. The shared work of a preparation (read, pick, list, register) runs on ONE
//! named thread, `plugin-ui-sandbox`, with a token of its own, which fires when the last caller has
//! left. Every caller waits with its own token, which ends that caller's wait alone. ONE lock (of
//! [`Preparations`]) guards the preparations in flight and their counts. NOTHING HANDED IN IS CALLED
//! UNDER IT; a caller's token is asked for its reason under it, never fired.
//!
//! Differences:
//! - A panic of the shared work is dropped unread, for it can quote a page: every waiting caller
//!   gets the text "Plugin UI sandbox preparation failed", and the instance is closed once unless
//!   its closing was begun. The same text where the thread cannot be started; the instance is then
//!   closed by the caller that tried. THAT CASE IS READ, NOT TESTED.
//! - The token is asked once more directly before the registration, which takes none itself. Where
//!   the last caller leaves during the registration, the instance is closed. THE SANDBOX STAYS
//!   REGISTERED: none of the fourteen functions gives one back by its handle.
//! - A preparation whose last caller has left stays in the map until its instance is closed. The
//!   agent can give a new caller the same instance, which the old work would close under it; the
//!   original has no cancellation and cannot get there. So a caller for the same workspace,
//!   session, plugin and server waits for that end before it opens anything, and one whose
//!   instance was opened just before waits and opens again. Its own token ends the wait. WHOEVER
//!   SUPPLIES `close_instance` BOUNDS HOW LONG SUCH A CALLER CAN WAIT. NOT CURED: A CALLER AT WORK
//!   ON ANOTHER PAGE OF THE SAME INSTANCE HAS IT CLOSED WHEN THE PREPARATION BESIDE IT FAILS (as in
//!   the original: read, not probed) OR IS LEFT; AND WHERE NO THREAD COULD BE STARTED A NEW CALLER
//!   CAN MEET THE CLOSING, WHICH THEN RUNS BEHIND THE ENTRY'S REMOVAL.
//! - A FUNCTION THAT IS HANDED IN AND ASKS THIS SERVICE AGAIN HANDS ON THE TOKEN IT WAS GIVEN: with
//!   another one it can wait for the end of its own preparation.
//! - The lookup in the list takes an error as "nothing declared", as the original does, but not a
//!   cancellation.
//! - The log holds the original's five messages at their levels with the bytes of the page, whether
//!   a declaration was found, the duration and the kind of an error; no id, no address, no text of
//!   an error. A cancellation writes no warning.
//! - The reading and the closing get the members that their types declare; the original's objects
//!   carry the other parameters of the call too.
//! - Behind the trait an error is a [`SharedError`] with the name `PluginUiBridgeError` and the
//!   original's message; its code is lost there.
//!
//! VALIDATE, RECYCLE, CLOSE, `cancel_tool_call`, `unsubscribe_resource` AND `list_surfaces` TAKE NO
//! TOKEN, AND NEITHER DOES THE REGISTRATION: WHOEVER SUPPLIES THE FUNCTION BOUNDS ITS TIME.
//!
//! THREE MESSAGES OF [`PluginUiBridgeError`] QUOTE AN ADDRESS OR A MIME TYPE OF A PLUGIN'S SERVER
//! ("MCP resource has no contents", "MCP resource mimeType is not HTML", "decodes to ... bytes").
//! THEY ARE NOT FOR A LOG.
//!
//! No Debug: the dependencies, the service, the preparations, the picked page. They hold the secret
//! of an instance or the content of a page. The debug text of the error shows its code and the
//! length of its message.
//!
//! Proven by lanes/t26/plugin_ui_bridge_service_probe.out (102 rows; node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_rt::registry::Registry;
use zc_rt::{CancelGuard, CancelToken};
use zc_shared::errors::SharedError;
use zc_shared::mcp_apps::contract::{
    MCP_APPS_HTML_MAX_BYTES, MCP_APPS_HTML_MIME_TYPES, McpAppResourceMeta, PluginSandboxHandle,
    PluginSandboxRegisterInput,
};
use zc_shared::mcp_apps::instance::McpAppInstance;
use zc_shared::mcp_apps::resource_mime::MCP_APPS_UI_READ_RESOURCE_MAX_BYTES;
use zc_shared::mcp_apps::tool_meta::normalize_mcp_app_resource_meta;
use zc_shared::zcode_protocol::index::ZCodeMcpReadResourceResult;

use super::contract::{
    IPluginUiBridgeService, PluginUiCallToolParams, PluginUiCallToolResult,
    PluginUiCancelToolCallParams, PluginUiCancelToolCallResult,
    PluginUiListResourceTemplatesResult, PluginUiListResourcesParams, PluginUiListResourcesResult,
    PluginUiPluginScope, PluginUiPrepareSandboxParams, PluginUiReadResourceParams,
    PluginUiReadResourceResult, PluginUiResourceSubscriptionParams, PluginUiSurfaceEntry,
    PluginUiWorkspaceTarget,
};
use crate::logger::service_logger::ServiceLogger;

/// How many pages of a list are asked for a declaration.
const LIST_LEVEL_META_MAX_PAGES: usize = 8;

/// A function that is handed in and takes no token.
pub type PluginUiFunction<P, R> = Arc<dyn Fn(&P) -> Result<R, SharedError> + Send + Sync>;

/// A function that is handed in and waits on another side: the token ends the wait.
pub type PluginUiWaitingFunction<P, R> =
    Arc<dyn Fn(&P, &CancelToken) -> Result<R, SharedError> + Send + Sync>;

/// What the service calls. Where a function is missing, its method fails as unavailable, or answers
/// that there was nothing to do.
#[derive(Clone, Default)]
pub struct PluginUiBridgeServiceDependencies {
    pub recycle_instance: Option<PluginUiFunction<PluginUiPluginScope, bool>>,
    pub validate_instance: Option<PluginUiFunction<PluginUiPluginScope, ()>>,
    pub open_instance:
        Option<PluginUiWaitingFunction<PluginUiPrepareSandboxParams, McpAppInstance>>,
    pub close_instance: Option<PluginUiFunction<PluginUiPluginScope, ()>>,
    /// Reads the page of an interface, with its `_meta`.
    pub read_mcp_resource:
        Option<PluginUiWaitingFunction<PluginUiReadResourceParams, ZCodeMcpReadResourceResult>>,
    pub call_mcp_tool_for_ui:
        Option<PluginUiWaitingFunction<PluginUiCallToolParams, PluginUiCallToolResult>>,
    /// Cancels a running call by its id.
    pub cancel_mcp_tool_call_for_ui:
        Option<PluginUiFunction<PluginUiCancelToolCallParams, PluginUiCancelToolCallResult>>,
    /// The `resources/read` of a page; the agent checks the owner and the mime type.
    pub read_mcp_resource_for_ui:
        Option<PluginUiWaitingFunction<PluginUiReadResourceParams, PluginUiReadResourceResult>>,
    pub list_mcp_resources_for_ui:
        Option<PluginUiWaitingFunction<PluginUiListResourcesParams, PluginUiListResourcesResult>>,
    pub list_mcp_resource_templates_for_ui: Option<
        PluginUiWaitingFunction<PluginUiListResourcesParams, PluginUiListResourceTemplatesResult>,
    >,
    pub subscribe_mcp_resource_for_ui:
        Option<PluginUiWaitingFunction<PluginUiResourceSubscriptionParams, ()>>,
    pub unsubscribe_mcp_resource_for_ui:
        Option<PluginUiFunction<PluginUiResourceSubscriptionParams, ()>>,
    pub register_sandbox: Option<PluginUiFunction<PluginSandboxRegisterInput, PluginSandboxHandle>>,
    /// The panels of a workspace's plugins.
    pub list_plugin_ui_surfaces:
        Option<PluginUiFunction<PluginUiWorkspaceTarget, Vec<PluginUiSurfaceEntry>>>,
}

/// The code of a [`PluginUiBridgeError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginUiBridgeErrorCode {
    Unavailable,
    ResourceNotFound,
    ResourceTooLarge,
    UnsupportedMimeType,
    /// Named by the original and used nowhere in it.
    InvalidServerUri,
}

impl PluginUiBridgeErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            PluginUiBridgeErrorCode::Unavailable => "unavailable",
            PluginUiBridgeErrorCode::ResourceNotFound => "resource_not_found",
            PluginUiBridgeErrorCode::ResourceTooLarge => "resource_too_large",
            PluginUiBridgeErrorCode::UnsupportedMimeType => "unsupported_mime_type",
            PluginUiBridgeErrorCode::InvalidServerUri => "invalid_server_uri",
        }
    }
}

/// An error of the bridge itself. Its message can quote an address: not for a log.
#[derive(Clone)]
pub struct PluginUiBridgeError {
    pub code: PluginUiBridgeErrorCode,
    pub message: String,
}

impl PluginUiBridgeError {
    fn new(code: PluginUiBridgeErrorCode, message: impl Into<String>) -> Self {
        PluginUiBridgeError {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Debug for PluginUiBridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let PluginUiBridgeError { code, message } = self;
        f.debug_struct("PluginUiBridgeError")
            .field("code", code)
            .field("message_bytes", &message.len())
            .finish()
    }
}

impl fmt::Display for PluginUiBridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PluginUiBridgeError {}

impl From<PluginUiBridgeError> for SharedError {
    fn from(error: PluginUiBridgeError) -> Self {
        SharedError::Error {
            name: "PluginUiBridgeError".to_owned(),
            message: error.message,
        }
    }
}

fn unavailable(feature: &str) -> SharedError {
    let message = format!("Plugin UI {feature} unavailable in this runtime");
    PluginUiBridgeError::new(PluginUiBridgeErrorCode::Unavailable, message).into()
}

/// The page that [`pick_html_resource`] chose, and what the page declares of itself.
pub struct PickedHtmlResource<'a> {
    pub html: &'a str,
    pub meta: Option<McpAppResourceMeta>,
}

/// Refuses what a page reads above 8 MiB in all: a text by its bytes, a blob by the bytes it
/// decodes to. The agent holds the same bound; this one catches an older agent.
pub fn assert_ui_read_resource_size(
    result: &PluginUiReadResourceResult,
    uri: &str,
) -> Result<(), PluginUiBridgeError> {
    let mut total = 0_i64;
    for content in &result.contents {
        total += content.text.as_ref().map_or(0, |text| text.len() as i64);
        total += content.blob.as_deref().map_or(0, decoded_base64_length);
    }
    if total > MCP_APPS_UI_READ_RESOURCE_MAX_BYTES as i64 {
        return Err(PluginUiBridgeError::new(
            PluginUiBridgeErrorCode::ResourceTooLarge,
            format!(
                "MCP resource {uri} decodes to {total} bytes, exceeding the \
                 {MCP_APPS_UI_READ_RESOURCE_MAX_BYTES} byte limit for resources/read"
            ),
        ));
    }
    Ok(())
}

/// The original's sum over UTF-16 units; a lone "=" counts minus 1.
fn decoded_base64_length(value: &str) -> i64 {
    let (mut units, mut last) = (0_i64, [' '; 2]);
    for unit in value.chars().filter(|unit| !is_js_whitespace(*unit)) {
        units += unit.len_utf16() as i64;
        last = [last[1], unit];
    }
    let padding = match last {
        ['=', '='] => 2,
        [_, '='] => 1,
        _ => 0,
    };
    units * 3 / 4 - padding
}

/// The HTML text alone of [`pick_html_resource`].
pub fn pick_html_content<'a>(
    result: &'a ZCodeMcpReadResourceResult,
    uri: &str,
) -> Result<&'a str, PluginUiBridgeError> {
    pick_html_resource(result, uri).map(|page| page.html)
}

/// Chooses the first HTML content of the address, else the first HTML content of any, with that
/// content's own declaration. A blob and a page above the limit are refused, never cut.
pub fn pick_html_resource<'a>(
    result: &'a ZCodeMcpReadResourceResult,
    uri: &str,
) -> Result<PickedHtmlResource<'a>, PluginUiBridgeError> {
    let Some(first) = result.contents.first() else {
        return Err(PluginUiBridgeError::new(
            PluginUiBridgeErrorCode::ResourceNotFound,
            format!("MCP resource has no contents: {uri}"),
        ));
    };
    let mut pages = result
        .contents
        .iter()
        .filter(|content| is_html(content.mime_type.as_deref()));
    let chosen = pages.clone().find(|content| content.uri == uri);
    let Some(content) = chosen.or_else(|| pages.next()) else {
        let mime_type = first.mime_type.as_deref().unwrap_or("(missing)");
        return Err(PluginUiBridgeError::new(
            PluginUiBridgeErrorCode::UnsupportedMimeType,
            format!("MCP resource mimeType is not HTML: {mime_type}"),
        ));
    };
    let Some(html) = content.text.as_deref() else {
        return Err(PluginUiBridgeError::new(
            PluginUiBridgeErrorCode::UnsupportedMimeType,
            "MCP resource must return HTML as text, blob is not accepted",
        ));
    };
    if html.len() > MCP_APPS_HTML_MAX_BYTES {
        return Err(PluginUiBridgeError::new(
            PluginUiBridgeErrorCode::ResourceTooLarge,
            format!("MCP resource exceeds {MCP_APPS_HTML_MAX_BYTES} bytes"),
        ));
    }
    Ok(PickedHtmlResource {
        html,
        meta: declared(content.meta.as_ref()),
    })
}

/// Whether a mime type is one of an HTML page, without its charset and with its profile.
fn is_html(mime_type: Option<&str>) -> bool {
    let normalized = mime_type
        .unwrap_or_default()
        .split(';')
        .map(|part| part.trim_matches(is_js_whitespace).to_lowercase())
        .filter(|part| !part.is_empty() && !part.starts_with("charset="))
        .collect::<Vec<_>>()
        .join(";");
    MCP_APPS_HTML_MIME_TYPES.contains(&normalized.as_str())
}

fn declared(meta: Option<&Map<String, Value>>) -> Option<McpAppResourceMeta> {
    normalize_mcp_app_resource_meta(&Value::Object(meta?.clone()))
}

/// The service over the functions that are handed in.
pub fn create_plugin_ui_bridge_service(
    dependencies: PluginUiBridgeServiceDependencies,
    log: ServiceLogger,
) -> Arc<dyn IPluginUiBridgeService> {
    Arc::new(PluginUiBridgeService::new(dependencies, log))
}

type Outcome = Result<PluginSandboxHandle, SharedError>;

/// The text of a preparation that ended without an answer of its own.
fn preparation_failed() -> SharedError {
    SharedError::message("Plugin UI sandbox preparation failed")
}

/// One preparation in flight.
struct Flight {
    /// The first caller's; its instance is a part of the key.
    scope: PluginUiPluginScope,
    resource_uri: String,
    /// Of the shared work.
    token: CancelToken,
    callers: usize,
    /// Set once. A flight that has its outcome takes no further caller and goes with its last one.
    outcome: Option<Outcome>,
}

impl Flight {
    /// Its last caller has left, and its work has not yet ended.
    fn is_closing(&self) -> bool {
        self.callers == 0 && self.outcome.is_none()
    }

    /// Whether the agent can give the same instance to a caller with these parameters.
    fn is_beside(&self, params: &PluginUiPrepareSandboxParams) -> bool {
        self.scope.workspace == params.workspace
            && self.scope.session_id == params.session_id
            && self.scope.plugin_id == params.plugin_id
            && self.scope.server_name == params.server_name
    }

    /// The original's key but for the address. The app's identity is no part of it.
    fn has_instance(&self, instance: &McpAppInstance) -> bool {
        self.scope.instance.runtime_id == instance.runtime_id
            && self.scope.instance.token == instance.token
            && self.scope.instance.generation == instance.generation
    }
}

#[derive(Default)]
struct Flights {
    next: u64,
    by_id: HashMap<u64, Flight>,
    /// How many callers have waited for the end of a closing.
    #[cfg(test)]
    waits: usize,
}

/// The preparations in flight, under the one lock of this file.
#[derive(Default)]
struct Preparations {
    flights: Mutex<Flights>,
    changed: Condvar,
}

enum Joined {
    /// The first caller: it starts the work, which gets this token.
    First(u64, CancelToken),
    Another(u64),
    /// The instance is being closed.
    Closing,
}

impl Preparations {
    fn lock(&self) -> MutexGuard<'_, Flights> {
        // Nothing that can panic half way runs under this lock.
        self.flights
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait_for_change<'a>(&self, flights: MutexGuard<'a, Flights>) -> MutexGuard<'a, Flights> {
        self.changed
            .wait(flights)
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Wakes the waiting callers when `cancel` fires. Called with the lock let go, for a token that
    /// has fired already runs the callback at once.
    fn wake_on(self: &Arc<Self>, cancel: &CancelToken) -> CancelGuard {
        let preparations = Arc::clone(self);
        cancel.on_cancel(move |_| {
            // A caller that has asked its token under the lock is waiting once the lock is free.
            drop(preparations.lock());
            preparations.changed.notify_all();
        })
    }

    /// Waits until no matching preparation is closing its instance.
    fn wait_while_closing(
        self: &Arc<Self>,
        cancel: &CancelToken,
        matches: impl Fn(&Flight) -> bool,
    ) -> Result<(), SharedError> {
        let closes = |flights: &Flights| {
            let mut flights = flights.by_id.values();
            flights.any(|flight| flight.is_closing() && matches(flight))
        };
        if !closes(&self.lock()) {
            return Ok(());
        }
        let _wakes = self.wake_on(cancel);
        let mut flights = self.lock();
        #[cfg(test)]
        {
            flights.waits += 1;
        }
        while closes(&flights) {
            if let Some(reason) = cancel.reason() {
                return Err(reason.into());
            }
            flights = self.wait_for_change(flights);
        }
        Ok(())
    }

    fn join(&self, scope: &PluginUiPluginScope, resource_uri: &str) -> Joined {
        let mut flights = self.lock();
        let mut same = flights
            .by_id
            .iter_mut()
            .filter(|(_, flight)| flight.has_instance(&scope.instance));
        let mut found = None;
        for (id, flight) in &mut same {
            if flight.is_closing() {
                return Joined::Closing;
            }
            if flight.outcome.is_none() && flight.resource_uri == resource_uri {
                found = Some((*id, flight));
            }
        }
        if let Some((id, flight)) = found {
            flight.callers += 1;
            return Joined::Another(id);
        }
        let (id, token) = (flights.next, CancelToken::new());
        flights.next += 1;
        let flight = Flight {
            scope: scope.clone(),
            resource_uri: resource_uri.to_owned(),
            token: token.clone(),
            callers: 1,
            outcome: None,
        };
        flights.by_id.insert(id, flight);
        Joined::First(id, token)
    }

    /// A caller's wait for the outcome. An outcome that is there wins over a token that has fired:
    /// a sandbox that is registered goes to its caller.
    fn wait(self: &Arc<Self>, id: u64, cancel: &CancelToken) -> Outcome {
        let _wakes = self.wake_on(cancel);
        let mut flights = self.lock();
        loop {
            // The count of this caller keeps the flight in the map.
            let Some(flight) = flights.by_id.get_mut(&id) else {
                return Err(preparation_failed());
            };
            if let Some(outcome) = flight.outcome.clone() {
                flight.callers -= 1;
                if flight.callers == 0 {
                    flights.by_id.remove(&id);
                }
                return outcome;
            }
            if let Some(reason) = cancel.reason() {
                flight.callers -= 1;
                let last = (flight.callers == 0).then(|| flight.token.clone());
                drop(flights);
                if let Some(token) = last {
                    token.cancel(reason.clone());
                }
                return Err(reason.into());
            }
            flights = self.wait_for_change(flights);
        }
    }

    /// Gives the outcome to the waiting callers. False: nobody waits any more.
    fn settle(&self, id: u64, outcome: Outcome) -> bool {
        let mut flights = self.lock();
        let Some(flight) = flights.by_id.get_mut(&id) else {
            return false;
        };
        if flight.callers == 0 {
            return false;
        }
        flight.outcome = Some(outcome);
        drop(flights);
        self.changed.notify_all();
        true
    }

    /// The end of the work: a flight without callers goes, and one that got no outcome fails.
    fn end(&self, id: u64) {
        let mut flights = self.lock();
        if let Some(flight) = flights.by_id.get_mut(&id) {
            if flight.callers == 0 {
                flights.by_id.remove(&id);
            } else if flight.outcome.is_none() {
                flight.outcome = Some(Err(preparation_failed()));
            }
        }
        drop(flights);
        self.changed.notify_all();
    }
}

/// Ends a flight on every way out of its work, a panic included.
struct Ending<'a> {
    preparations: &'a Preparations,
    id: u64,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.preparations.end(self.id);
    }
}

/// An error with the kind that the log may name.
struct Failure {
    kind: &'static str,
    error: SharedError,
}

impl From<SharedError> for Failure {
    fn from(error: SharedError) -> Self {
        let kind = match &error {
            SharedError::Cancelled(_) => "cancelled",
            SharedError::Error { .. } => "error",
            SharedError::Schema(_) => "schema",
            SharedError::Api(_) => "api",
        };
        Failure { kind, error }
    }
}

impl From<PluginUiBridgeError> for Failure {
    fn from(error: PluginUiBridgeError) -> Self {
        Failure {
            kind: error.code.as_str(),
            error: error.into(),
        }
    }
}

/// The shared work of one preparation, with the first caller's parameters.
struct Preparation {
    preparations: Arc<Preparations>,
    id: u64,
    token: CancelToken,
    params: PluginUiPrepareSandboxParams,
    scope: PluginUiPluginScope,
    read: PluginUiWaitingFunction<PluginUiReadResourceParams, ZCodeMcpReadResourceResult>,
    list: Option<PluginUiWaitingFunction<PluginUiListResourcesParams, PluginUiListResourcesResult>>,
    register: PluginUiFunction<PluginSandboxRegisterInput, PluginSandboxHandle>,
    close: Option<PluginUiFunction<PluginUiPluginScope, ()>>,
    log: ServiceLogger,
}

impl Preparation {
    fn run(self) {
        let _ending = Ending {
            preparations: &self.preparations,
            id: self.id,
        };
        let closing = Cell::new(false);
        let prepared = catch_unwind(AssertUnwindSafe(|| self.prepare(&closing)));
        let outcome = prepared.unwrap_or_else(|_unread| {
            if !closing.get() {
                let _ = catch_unwind(AssertUnwindSafe(|| self.close(&closing)));
            }
            Err(preparation_failed())
        });
        let registered = outcome.is_ok();
        if !self.preparations.settle(self.id, outcome) && registered {
            let _ = self.close(&closing);
        }
    }

    fn prepare(&self, closing: &Cell<bool>) -> Outcome {
        let started = Instant::now();
        self.log.info(Some("prepareSandbox start"), &[]);
        let page = PluginUiReadResourceParams {
            scope: self.scope.clone(),
            uri: self.params.resource_uri.clone(),
        };
        let result = (self.read)(&page, &self.token).map_err(|error| {
            self.fail("prepareSandbox readResource failed", error.into(), closing)
        })?;
        self.register_page(&result, started)
            .map_err(|failure| self.fail("prepareSandbox register failed", failure, closing))
    }

    /// Closes the instance behind a failure. An error of the closing takes the place of the first.
    fn fail(&self, step: &str, failure: Failure, closing: &Cell<bool>) -> SharedError {
        let Failure { kind, error } = failure;
        if !error.is_cancelled() {
            self.log.warn(Some(step), &[&format!("kind={kind}")]);
        }
        self.close(closing).err().unwrap_or(error)
    }

    fn close(&self, closing: &Cell<bool>) -> Result<(), SharedError> {
        closing.set(true);
        self.close
            .as_ref()
            .map_or(Ok(()), |close| close(&self.scope))
    }

    fn register_page(
        &self,
        result: &ZCodeMcpReadResourceResult,
        started: Instant,
    ) -> Result<PluginSandboxHandle, Failure> {
        let duration = || format!("durationMs={}", started.elapsed().as_millis());
        let page = pick_html_resource(result, &self.params.resource_uri)?;
        // What the page declares wins, then its entry in the list, then what the tool declares:
        // the csp and the border each for itself, a csp never mixed out of two.
        let meta = match page.meta {
            Some(meta) => Some(meta),
            None => self.list_level_meta()?,
        };
        self.log.info(
            Some("prepareSandbox resource ready"),
            &[
                &format!("htmlBytes={}", page.html.len()),
                &format!("hasResourceMeta={}", meta.is_some()),
                &duration(),
            ],
        );
        let meta = meta.unwrap_or_default();
        let input = PluginSandboxRegisterInput {
            instance: self.scope.instance.clone(),
            workspace_path: Some(self.params.workspace.workspace_path.clone()),
            workspace_identity: self.named_workspace().workspace_identity,
            owner_web_contents_id: self.params.owner_web_contents_id,
            session_id: self.params.session_id.clone(),
            content_kind: None,
            plugin_id: Some(self.params.plugin_id.clone()),
            server_name: Some(self.params.server_name.clone()),
            scope_id: self.params.scope_id.clone(),
            html: page.html.to_owned(),
            csp: meta.csp.or_else(|| self.params.csp.clone()),
            // Only the page itself can loosen its csp.
            csp_relaxations: meta.csp_relaxations,
            permissions: meta.permissions,
            prefers_border: meta.prefers_border.or(self.params.prefers_border),
            height_hint: meta.height_hint,
            min_frame_height: meta.min_frame_height,
            show_inline: meta.show_inline,
        };
        self.token.check().map_err(SharedError::from)?;
        let handle = (self.register)(&input)?;
        self.log
            .info(Some("prepareSandbox registered"), &[&duration()]);
        Ok(handle)
    }

    /// The workspace without an identity that is empty.
    fn named_workspace(&self) -> PluginUiWorkspaceTarget {
        let mut workspace = self.params.workspace.clone();
        workspace.workspace_identity = workspace
            .workspace_identity
            .filter(|identity| !identity.is_empty());
        workspace
    }

    /// Looks for the declaration in the page's entry of the server's list. A list that is missing or
    /// fails declares nothing and stops no preparation; a cancellation is no such error.
    fn list_level_meta(&self) -> Result<Option<McpAppResourceMeta>, SharedError> {
        let Some(list) = &self.list else {
            return Ok(None);
        };
        let mut asked = PluginUiListResourcesParams {
            scope: PluginUiPluginScope {
                workspace: self.named_workspace(),
                ..self.scope.clone()
            },
            cursor: None,
        };
        for _ in 0..LIST_LEVEL_META_MAX_PAGES {
            let page = match list(&asked, &self.token) {
                Ok(page) => page,
                Err(error) if error.is_cancelled() => return Err(error),
                Err(_) => return Ok(None),
            };
            let mut entries = page.resources.iter();
            if let Some(entry) = entries.find(|entry| entry.uri == self.params.resource_uri) {
                return Ok(declared(entry.meta.as_ref()));
            }
            asked.cursor = page.next_cursor.filter(|cursor| !cursor.is_empty());
            if asked.cursor.is_none() {
                break;
            }
        }
        Ok(None)
    }
}

struct PluginUiBridgeService {
    dependencies: PluginUiBridgeServiceDependencies,
    log: ServiceLogger,
    preparations: Arc<Preparations>,
}

impl PluginUiBridgeService {
    fn new(dependencies: PluginUiBridgeServiceDependencies, log: ServiceLogger) -> Self {
        PluginUiBridgeService {
            dependencies,
            log,
            preparations: Arc::default(),
        }
    }

    /// Starts the shared work. Where no thread can be started, the callers fail and the instance is
    /// closed here.
    fn start(&self, work: Preparation) {
        let (id, close, scope) = (work.id, work.close.clone(), work.scope.clone());
        let started = Registry::global().try_spawn("plugin-ui-sandbox", move || work.run());
        if started.is_err() {
            self.preparations.settle(id, Err(preparation_failed()));
            if let Some(close) = close {
                let _ = close(&scope);
            }
        }
    }

    /// How many callers wait for a preparation.
    #[cfg(test)]
    fn callers(&self) -> usize {
        let flights = self.preparations.lock();
        flights.by_id.values().map(|flight| flight.callers).sum()
    }

    #[cfg(test)]
    fn waits(&self) -> usize {
        self.preparations.lock().waits
    }
}

impl IPluginUiBridgeService for PluginUiBridgeService {
    fn validate_instance(&self, params: &PluginUiPluginScope) -> Result<(), SharedError> {
        match &self.dependencies.validate_instance {
            Some(validate) => validate(params),
            None => Ok(()),
        }
    }

    fn recycle_instance(&self, params: &PluginUiPluginScope) -> Result<bool, SharedError> {
        match &self.dependencies.recycle_instance {
            Some(recycle) => recycle(params),
            None => Ok(false),
        }
    }

    fn close_instance(&self, params: &PluginUiPluginScope) -> Result<(), SharedError> {
        match &self.dependencies.close_instance {
            Some(close) => close(params),
            None => Ok(()),
        }
    }

    fn prepare_sandbox(
        &self,
        params: &PluginUiPrepareSandboxParams,
        cancel: &CancelToken,
    ) -> Result<PluginSandboxHandle, SharedError> {
        let Some(open) = &self.dependencies.open_instance else {
            return Err(unavailable("instance identity are"));
        };
        loop {
            self.preparations
                .wait_while_closing(cancel, |flight| flight.is_beside(params))?;
            let instance = open(params, cancel)?;
            let (Some(read), Some(register)) = (
                &self.dependencies.read_mcp_resource,
                &self.dependencies.register_sandbox,
            ) else {
                return Err(unavailable("sandbox is"));
            };
            let scope = PluginUiPluginScope {
                workspace: params.workspace.clone(),
                instance,
                session_id: params.session_id.clone(),
                plugin_id: params.plugin_id.clone(),
                server_name: params.server_name.clone(),
            };
            match self.preparations.join(&scope, &params.resource_uri) {
                Joined::Another(id) => return self.preparations.wait(id, cancel),
                Joined::First(id, token) => {
                    self.start(Preparation {
                        preparations: Arc::clone(&self.preparations),
                        id,
                        token,
                        params: params.clone(),
                        scope,
                        read: Arc::clone(read),
                        list: self.dependencies.list_mcp_resources_for_ui.clone(),
                        register: Arc::clone(register),
                        close: self.dependencies.close_instance.clone(),
                        log: self.log.clone(),
                    });
                    return self.preparations.wait(id, cancel);
                }
                // The instance that was just opened goes with that closing: open another behind it.
                Joined::Closing => self
                    .preparations
                    .wait_while_closing(cancel, |flight| flight.has_instance(&scope.instance))?,
            }
        }
    }

    fn call_tool(
        &self,
        params: &PluginUiCallToolParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiCallToolResult, SharedError> {
        match &self.dependencies.call_mcp_tool_for_ui {
            Some(call) => call(params, cancel),
            None => Err(unavailable("tool calls are")),
        }
    }

    fn cancel_tool_call(
        &self,
        params: &PluginUiCancelToolCallParams,
    ) -> Result<PluginUiCancelToolCallResult, SharedError> {
        match &self.dependencies.cancel_mcp_tool_call_for_ui {
            Some(cancel_call) => cancel_call(params),
            None => Ok(PluginUiCancelToolCallResult { cancelled: false }),
        }
    }

    fn read_resource(
        &self,
        params: &PluginUiReadResourceParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiReadResourceResult, SharedError> {
        let Some(read) = &self.dependencies.read_mcp_resource_for_ui else {
            return Err(unavailable("resource reads are"));
        };
        let result = read(params, cancel)?;
        assert_ui_read_resource_size(&result, &params.uri)?;
        Ok(result)
    }

    fn list_resources(
        &self,
        params: &PluginUiListResourcesParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiListResourcesResult, SharedError> {
        match &self.dependencies.list_mcp_resources_for_ui {
            Some(list) => list(params, cancel),
            None => Err(unavailable("resource listing are")),
        }
    }

    fn list_resource_templates(
        &self,
        params: &PluginUiListResourcesParams,
        cancel: &CancelToken,
    ) -> Result<PluginUiListResourceTemplatesResult, SharedError> {
        match &self.dependencies.list_mcp_resource_templates_for_ui {
            Some(list) => list(params, cancel),
            None => Err(unavailable("resource listing are")),
        }
    }

    fn subscribe_resource(
        &self,
        params: &PluginUiResourceSubscriptionParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        match &self.dependencies.subscribe_mcp_resource_for_ui {
            Some(subscribe) => subscribe(params, cancel),
            None => Err(unavailable("resource subscriptions are")),
        }
    }

    fn unsubscribe_resource(
        &self,
        params: &PluginUiResourceSubscriptionParams,
    ) -> Result<(), SharedError> {
        match &self.dependencies.unsubscribe_mcp_resource_for_ui {
            Some(unsubscribe) => unsubscribe(params),
            None => Ok(()),
        }
    }

    fn list_surfaces(
        &self,
        params: &PluginUiWorkspaceTarget,
    ) -> Result<Vec<PluginUiSurfaceEntry>, SharedError> {
        match &self.dependencies.list_plugin_ui_surfaces {
            Some(list) => list(params),
            None => Ok(Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock, Weak, mpsc};
    use std::time::{Duration, Instant};

    use serde::Serialize;
    use serde_json::{Map, Value, json};
    use zc_rt::CancelReason;
    use zc_rt::registry::Registry;

    use super::*;
    use crate::logger::service_logger::{
        ServiceLogSink, ServiceLoggerOptions, create_service_logger,
    };

    const RECORD: &str = include_str!("../../../../lanes/t26/plugin_ui_bridge_service_probe.out");
    const URI: &str = "ui://name/page";
    const OTHER_URI: &str = "ui://name/other";
    const FAILED: &str = "Plugin UI sandbox preparation failed";
    /// The limit of every wait of these tests.
    const LIMIT: Duration = Duration::from_secs(10);

    // The rows.

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// Writes a long text out: one character, how often, and what follows it.
    fn expand(value: &Value) -> Value {
        match value {
            Value::Object(members) => match members.get("fill").and_then(Value::as_str) {
                Some(fill) => {
                    let count = members["count"].as_u64().expect("a count") as usize;
                    let then = members.get("then").and_then(Value::as_str).unwrap_or("");
                    Value::String(fill.repeat(count) + then)
                }
                None => members
                    .iter()
                    .map(|(name, member)| (name.clone(), expand(member)))
                    .collect::<Map<_, _>>()
                    .into(),
            },
            Value::Array(items) => items.iter().map(expand).collect(),
            other => other.clone(),
        }
    }

    /// Writes a whole number as JavaScript does, also where Rust holds a float.
    fn plain(value: Value) -> Value {
        match value {
            Value::Number(number) => match number.as_f64() {
                Some(float) if number.is_f64() && float.fract() == 0.0 => json!(float as i64),
                _ => Value::Number(number),
            },
            Value::Array(items) => items.into_iter().map(plain).collect(),
            Value::Object(members) => members
                .into_iter()
                .map(|(name, member)| (name, plain(member)))
                .collect::<Map<_, _>>()
                .into(),
            other => other,
        }
    }

    fn json_of<T: Serialize>(value: &T) -> Value {
        plain(serde_json::to_value(value).expect("the value is written"))
    }

    /// The answer or the error of a row. Behind the trait an error has no code.
    fn expected(row: &Value, with_code: bool) -> Value {
        let mut result = Map::new();
        for name in ["answer", "undefined", "error"] {
            if let Some(member) = row.get(name) {
                result.insert(name.to_owned(), expand(member));
            }
        }
        if !with_code && let Some(Value::Object(error)) = result.get_mut("error") {
            error.remove("code");
        }
        Value::Object(result)
    }

    fn error_of(error: SharedError) -> Value {
        match error {
            SharedError::Error { name, message } => json!({ "name": name, "message": message }),
            _ => json!({ "another": true }),
        }
    }

    fn answered<T: Serialize>(result: Result<T, SharedError>) -> Value {
        match result {
            Ok(value) => json!({ "answer": json_of(&value) }),
            Err(error) => json!({ "error": error_of(error) }),
        }
    }

    fn ended(result: Result<(), SharedError>) -> Value {
        match result {
            Ok(()) => json!({ "undefined": true }),
            Err(error) => json!({ "error": error_of(error) }),
        }
    }

    fn own_error(error: PluginUiBridgeError) -> Value {
        json!({ "error": {
            "name": "PluginUiBridgeError",
            "code": error.code.as_str(),
            "message": error.message,
        } })
    }

    // The values.

    fn instance() -> McpAppInstance {
        McpAppInstance {
            runtime_id: "runtime".to_owned(),
            generation: 1,
            app_identity: "a".repeat(64),
            token: "invented-token".to_owned(),
        }
    }

    fn workspace() -> PluginUiWorkspaceTarget {
        PluginUiWorkspaceTarget {
            workspace_path: "/work".to_owned(),
            workspace_identity: None,
        }
    }

    fn scope() -> PluginUiPluginScope {
        PluginUiPluginScope {
            workspace: workspace(),
            instance: instance(),
            session_id: "session".to_owned(),
            plugin_id: "plugin".to_owned(),
            server_name: "plugin:name:server".to_owned(),
        }
    }

    /// The parameters of a preparation, with the members that a row changes.
    fn params(more: &Value) -> PluginUiPrepareSandboxParams {
        let text = |name: &str, or: &str| more[name].as_str().unwrap_or(or).to_owned();
        PluginUiPrepareSandboxParams {
            workspace: PluginUiWorkspaceTarget {
                workspace_path: "/work".to_owned(),
                workspace_identity: more["workspaceIdentity"].as_str().map(str::to_owned),
            },
            session_id: "session".to_owned(),
            plugin_id: "plugin".to_owned(),
            server_name: "plugin:name:server".to_owned(),
            scope_id: text("scopeId", "surface:one"),
            resource_uri: text("resourceUri", URI),
            owner_web_contents_id: 7,
            csp: more
                .get("csp")
                .map(|csp| serde_json::from_value(csp.clone()).expect("a csp")),
            prefers_border: more["prefersBorder"].as_bool(),
        }
    }

    fn scope_json(scope: &PluginUiPluginScope) -> Value {
        let mut written = json!({
            "workspacePath": scope.workspace.workspace_path,
            "instance": json_of(&scope.instance),
            "sessionId": scope.session_id,
            "pluginId": scope.plugin_id,
            "serverName": scope.server_name,
        });
        if let Some(identity) = &scope.workspace.workspace_identity {
            written["workspaceIdentity"] = json!(identity);
        }
        written
    }

    fn params_json(params: &PluginUiPrepareSandboxParams) -> Value {
        let mut written = json!({
            "workspacePath": params.workspace.workspace_path,
            "sessionId": params.session_id,
            "pluginId": params.plugin_id,
            "serverName": params.server_name,
            "scopeId": params.scope_id,
            "resourceUri": params.resource_uri,
            "ownerWebContentsId": params.owner_web_contents_id,
        });
        if let Some(identity) = &params.workspace.workspace_identity {
            written["workspaceIdentity"] = json!(identity);
        }
        if let Some(csp) = &params.csp {
            written["csp"] = json_of(csp);
        }
        if let Some(border) = params.prefers_border {
            written["prefersBorder"] = json!(border);
        }
        written
    }

    // The doubles.

    #[derive(Clone, Default)]
    struct Calls(Arc<Mutex<Vec<(&'static str, Value)>>>);

    impl Calls {
        fn push(&self, name: &'static str, given: Value) {
            self.0.lock().expect("the calls").push((name, given));
        }
        fn all(&self) -> Vec<(&'static str, Value)> {
            self.0.lock().expect("the calls").clone()
        }
        fn names(&self) -> Vec<&'static str> {
            self.all().into_iter().map(|(name, _)| name).collect()
        }
        fn count(&self, name: &str) -> usize {
            self.names()
                .into_iter()
                .filter(|called| *called == name)
                .count()
        }
    }

    #[derive(Default)]
    struct Lines(Mutex<Vec<(&'static str, String)>>);

    impl ServiceLogSink for Lines {
        fn log(&self, line: &str) {
            self.0
                .lock()
                .expect("the lines")
                .push(("log", line.to_owned()));
        }
        fn warn(&self, line: &str) {
            self.0
                .lock()
                .expect("the lines")
                .push(("warn", line.to_owned()));
        }
        fn error(&self, line: &str) {
            self.0
                .lock()
                .expect("the lines")
                .push(("error", line.to_owned()));
        }
    }

    fn service(
        dependencies: PluginUiBridgeServiceDependencies,
    ) -> (Arc<PluginUiBridgeService>, Arc<Lines>) {
        let lines = Arc::new(Lines::default());
        let options = ServiceLoggerOptions {
            pid: Some(7),
            sink: Some(lines.clone()),
            is_debug_enabled: None,
        };
        let log = create_service_logger("plugin-ui-bridge", options);
        (
            Arc::new(PluginUiBridgeService::new(dependencies, log)),
            lines,
        )
    }

    fn page(more: &Value) -> Value {
        let mut page = json!({ "uri": URI, "mimeType": "text/html", "text": "<p></p>" });
        for (name, member) in more.as_object().into_iter().flatten() {
            page[name] = member.clone();
        }
        json!([page])
    }

    fn read_answer(contents: &Value) -> ZCodeMcpReadResourceResult {
        serde_json::from_value(json!({ "contents": expand(contents) })).expect("contents")
    }

    type Answer<T> = Result<T, SharedError>;

    fn fails<T>(message: &str) -> Answer<T> {
        Err(SharedError::message(message))
    }

    fn opening(
        calls: &Calls,
        answer: impl Fn(usize) -> Answer<McpAppInstance> + Send + Sync + 'static,
    ) -> Option<PluginUiWaitingFunction<PluginUiPrepareSandboxParams, McpAppInstance>> {
        let (calls, opened) = (calls.clone(), AtomicUsize::new(0));
        Some(Arc::new(move |given, _| {
            let at = opened.fetch_add(1, Ordering::SeqCst);
            calls.push("openInstance", params_json(given));
            answer(at)
        }))
    }

    fn reading(
        calls: &Calls,
        answer: impl Fn(&PluginUiReadResourceParams, &CancelToken) -> Answer<Value>
        + Send
        + Sync
        + 'static,
    ) -> Option<PluginUiWaitingFunction<PluginUiReadResourceParams, ZCodeMcpReadResourceResult>>
    {
        let calls = calls.clone();
        Some(Arc::new(move |given, cancel| {
            let mut written = scope_json(&given.scope);
            written["uri"] = json!(given.uri);
            calls.push("readMcpResource", written);
            answer(given, cancel).map(|contents| read_answer(&contents))
        }))
    }

    fn listing(
        calls: &Calls,
        answer: impl Fn(usize) -> Answer<Value> + Send + Sync + 'static,
    ) -> Option<PluginUiWaitingFunction<PluginUiListResourcesParams, PluginUiListResourcesResult>>
    {
        let calls = calls.clone();
        Some(Arc::new(move |given, _| {
            let mut written = scope_json(&given.scope);
            if let Some(cursor) = &given.cursor {
                written["cursor"] = json!(cursor);
            }
            calls.push("listMcpResourcesForUi", written);
            let at = given.cursor.as_deref().unwrap_or("0").parse();
            answer(at.expect("a cursor of the double"))
                .map(|page| serde_json::from_value(page).expect("a page of the list"))
        }))
    }

    fn registering(
        calls: &Calls,
        then: impl Fn() -> Answer<()> + Send + Sync + 'static,
    ) -> Option<PluginUiFunction<PluginSandboxRegisterInput, PluginSandboxHandle>> {
        let (calls, registered) = (calls.clone(), AtomicI64::new(0));
        Some(Arc::new(move |given| {
            calls.push("registerSandbox", json_of(given));
            let init_id = registered.fetch_add(1, Ordering::SeqCst) + 1;
            then()?;
            Ok(PluginSandboxHandle {
                instance: given.instance.clone(),
                sandbox_id: format!("sandbox {}", given.scope_id),
                init_id,
                shell_url: "https://shell.test/".to_owned(),
                partition: "partition".to_owned(),
                resource_meta: None,
            })
        }))
    }

    fn closing(
        calls: &Calls,
        answer: impl Fn() -> Answer<()> + Send + Sync + 'static,
    ) -> Option<PluginUiFunction<PluginUiPluginScope, ()>> {
        let calls = calls.clone();
        Some(Arc::new(move |given| {
            calls.push("closeInstance", scope_json(given));
            answer()
        }))
    }

    /// The doubles of a preparation that succeeds.
    fn preparing(calls: &Calls) -> PluginUiBridgeServiceDependencies {
        PluginUiBridgeServiceDependencies {
            open_instance: opening(calls, |_| Ok(instance())),
            read_mcp_resource: reading(calls, |_, _| Ok(page(&json!({})))),
            register_sandbox: registering(calls, || Ok(())),
            close_instance: closing(calls, || Ok(())),
            ..Default::default()
        }
    }

    // Callers on threads of their own.

    struct Caller {
        token: CancelToken,
        answer: mpsc::Receiver<Answer<PluginSandboxHandle>>,
    }

    impl Caller {
        fn answer(&self) -> Answer<PluginSandboxHandle> {
            let answer = self.answer.recv_timeout(LIMIT);
            answer.expect("the caller is answered within the limit")
        }
    }

    fn call(service: &Arc<PluginUiBridgeService>, more: Value) -> Caller {
        let (sender, answer) = mpsc::channel();
        let token = CancelToken::new();
        let (service, cancel) = (service.clone(), token.clone());
        let _caller = Registry::global()
            .try_spawn("test-caller", move || {
                let _ = sender.send(service.prepare_sandbox(&params(&more), &cancel));
            })
            .expect("the thread starts");
        Caller { token, answer }
    }

    /// Whether a condition is met within the limit.
    fn until(met: impl Fn() -> bool) -> bool {
        let end = Instant::now() + LIMIT;
        while !met() {
            if Instant::now() > end {
                return false;
            }
            std::thread::yield_now();
        }
        true
    }

    fn is_cancelled(answer: &Answer<PluginSandboxHandle>) -> bool {
        matches!(answer, Err(SharedError::Cancelled(CancelReason::User)))
    }

    fn message(answer: Answer<PluginSandboxHandle>) -> String {
        answer
            .err()
            .map_or("none".to_owned(), |error| error.to_string())
    }

    // The page and the size.

    #[test]
    fn the_page_is_picked_as_the_original_picks_it() {
        let rows = rows("pick");
        assert_eq!(rows.len(), 25);
        let mut failed: Vec<String> = rows
            .iter()
            .filter(|row| {
                let result = read_answer(&row["contents"]);
                let picked = match pick_html_resource(&result, URI) {
                    Ok(PickedHtmlResource { html, meta }) => {
                        json!({ "answer": { "html": html, "meta": json_of(&meta) } })
                    }
                    Err(error) => own_error(error),
                };
                picked != expected(row, true)
            })
            .map(|row| row["form"].to_string())
            .collect();
        let content = &self::rows("pick-content")[0];
        let result = read_answer(&page(&json!({})));
        if pick_html_content(&result, URI).ok() != content["answer"].as_str() {
            failed.push("pick-content".to_owned());
        }
        assert!(failed.is_empty(), "rows: {}", failed.join(", "));
    }

    #[test]
    fn what_a_page_reads_is_bound_as_in_the_original() {
        let rows = rows("size");
        assert_eq!(rows.len(), 16);
        let read = |contents: &Value| -> PluginUiReadResourceResult {
            serde_json::from_value(json!({ "contents": expand(contents) })).expect("contents")
        };
        let mut failed: Vec<String> = rows
            .iter()
            .filter(|row| {
                let judged = match assert_ui_read_resource_size(&read(&row["contents"]), URI) {
                    Ok(()) => json!({ "undefined": true }),
                    Err(error) => own_error(error),
                };
                judged != expected(row, true)
            })
            .map(|row| row["form"].to_string())
            .collect();
        let above = json!([{ "uri": URI, "text": { "fill": "a", "count": 8_388_609 } }]);
        let above = read(&above);
        let (service, _) = service(PluginUiBridgeServiceDependencies {
            read_mcp_resource_for_ui: Some(Arc::new(move |_, _| Ok(above.clone()))),
            ..Default::default()
        });
        let asked = PluginUiReadResourceParams {
            scope: scope(),
            uri: URI.to_owned(),
        };
        let through = answered(service.read_resource(&asked, &CancelToken::new()));
        if through != expected(&self::rows("size-through")[0], false) {
            failed.push("size-through".to_owned());
        }
        assert!(failed.is_empty(), "rows: {}", failed.join(", "));
    }

    // The methods that hand on.

    fn call_params() -> PluginUiCallToolParams {
        PluginUiCallToolParams {
            scope: scope(),
            tool_name: "tool".to_owned(),
            arguments: None,
            call_id: "call".to_owned(),
        }
    }

    fn cancel_params() -> PluginUiCancelToolCallParams {
        PluginUiCancelToolCallParams {
            scope: scope(),
            call_id: "call".to_owned(),
        }
    }

    fn read_params() -> PluginUiReadResourceParams {
        PluginUiReadResourceParams {
            scope: scope(),
            uri: URI.to_owned(),
        }
    }

    fn list_params(cursor: Option<&str>) -> PluginUiListResourcesParams {
        PluginUiListResourcesParams {
            scope: scope(),
            cursor: cursor.map(str::to_owned),
        }
    }

    fn subscription() -> PluginUiResourceSubscriptionParams {
        PluginUiResourceSubscriptionParams {
            scope: scope(),
            scope_id: "surface:one".to_owned(),
            generation: 1,
            uri: URI.to_owned(),
        }
    }

    fn ask(service: &PluginUiBridgeService, method: &str, cancel: &CancelToken) -> Value {
        match method {
            "recycleInstance" => answered(service.recycle_instance(&scope())),
            "validateInstance" => ended(service.validate_instance(&scope())),
            "closeInstance" => ended(service.close_instance(&scope())),
            "callTool" => answered(service.call_tool(&call_params(), cancel)),
            "cancelToolCall" => answered(service.cancel_tool_call(&cancel_params())),
            "readResource" => answered(service.read_resource(&read_params(), cancel)),
            "listResources" => answered(service.list_resources(&list_params(Some("next")), cancel)),
            "listResourceTemplates" => {
                answered(service.list_resource_templates(&list_params(None), cancel))
            }
            "subscribeResource" => ended(service.subscribe_resource(&subscription(), cancel)),
            "unsubscribeResource" => ended(service.unsubscribe_resource(&subscription())),
            "listSurfaces" => answered(service.list_surfaces(&workspace())),
            "prepareSandbox" => answered(service.prepare_sandbox(&params(&json!({})), cancel)),
            _ => json!("no such method"),
        }
    }

    fn quick<P, R>(
        calls: &Calls,
        name: &'static str,
        expected: P,
        answer: Answer<R>,
    ) -> Option<PluginUiFunction<P, R>>
    where
        P: PartialEq + Send + Sync + 'static,
        R: Clone + Send + Sync + 'static,
    {
        let calls = calls.clone();
        Some(Arc::new(move |given: &P| {
            calls.push(name, json!({ "same": *given == expected }));
            answer.clone()
        }))
    }

    fn waiting<P, R>(
        calls: &Calls,
        name: &'static str,
        expected: P,
        answer: Answer<R>,
    ) -> Option<PluginUiWaitingFunction<P, R>>
    where
        P: PartialEq + Send + Sync + 'static,
        R: Clone + Send + Sync + 'static,
    {
        let calls = calls.clone();
        Some(Arc::new(move |given: &P, cancel: &CancelToken| {
            // The caller's token has fired already, so a token of another making shows itself.
            let same = *given == expected && cancel.is_cancelled();
            calls.push(name, json!({ "same": same }));
            answer.clone()
        }))
    }

    /// Every function but those of a preparation, each with the answer of its row or an error.
    fn handing_on(calls: &Calls, failing: bool) -> PluginUiBridgeServiceDependencies {
        fn or<T>(failing: bool, value: T) -> Answer<T> {
            if failing {
                fails("the agent failed")
            } else {
                Ok(value)
            }
        }
        let called = PluginUiCallToolResult {
            content: Vec::new(),
            structured_content: zc_json::Maybe::Absent,
            is_error: None,
            meta: None,
        };
        let listed = PluginUiListResourcesResult {
            resources: Vec::new(),
            next_cursor: None,
        };
        let templates = PluginUiListResourceTemplatesResult {
            resource_templates: Vec::new(),
            next_cursor: None,
        };
        let read = PluginUiReadResourceResult {
            contents: Vec::new(),
        };
        let cancelled = PluginUiCancelToolCallResult { cancelled: true };
        PluginUiBridgeServiceDependencies {
            recycle_instance: quick(calls, "recycleInstance", scope(), or(failing, true)),
            validate_instance: quick(calls, "validateInstance", scope(), or(failing, ())),
            close_instance: quick(calls, "closeInstance", scope(), or(failing, ())),
            call_mcp_tool_for_ui: waiting(
                calls,
                "callMcpToolForUi",
                call_params(),
                or(failing, called),
            ),
            cancel_mcp_tool_call_for_ui: quick(
                calls,
                "cancelMcpToolCallForUi",
                cancel_params(),
                or(failing, cancelled),
            ),
            read_mcp_resource_for_ui: waiting(
                calls,
                "readMcpResourceForUi",
                read_params(),
                or(failing, read),
            ),
            list_mcp_resources_for_ui: waiting(
                calls,
                "listMcpResourcesForUi",
                list_params(Some("next")),
                or(failing, listed),
            ),
            list_mcp_resource_templates_for_ui: waiting(
                calls,
                "listMcpResourceTemplatesForUi",
                list_params(None),
                or(failing, templates),
            ),
            subscribe_mcp_resource_for_ui: waiting(
                calls,
                "subscribeMcpResourceForUi",
                subscription(),
                or(failing, ()),
            ),
            unsubscribe_mcp_resource_for_ui: quick(
                calls,
                "unsubscribeMcpResourceForUi",
                subscription(),
                or(failing, ()),
            ),
            list_plugin_ui_surfaces: quick(
                calls,
                "listPluginUiSurfaces",
                workspace(),
                or(failing, Vec::new()),
            ),
            ..Default::default()
        }
    }

    #[test]
    fn a_missing_function_is_answered_as_in_the_original() {
        let rows = rows("absent");
        assert_eq!(rows.len(), 12);
        let failed: Vec<String> = rows
            .iter()
            .filter(|row| {
                let (service, lines) = service(PluginUiBridgeServiceDependencies::default());
                let method = row["method"].as_str().expect("a method");
                ask(&service, method, &CancelToken::new()) != expected(row, false)
                    || !lines.0.lock().expect("the lines").is_empty()
            })
            .map(|row| row["method"].to_string())
            .collect();
        assert!(failed.is_empty(), "rows: {}", failed.join(", "));
    }

    #[test]
    fn a_given_function_gets_the_parameters_and_its_answer_and_its_error_come_back() {
        let rows = rows("through");
        assert_eq!(rows.len(), 11);
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::User);
        let failed: Vec<String> = rows
            .iter()
            .filter(|row| {
                let method = row["method"].as_str().expect("a method");
                let calls = Calls::default();
                let (good, lines) = service(handing_on(&calls, false));
                let answer = ask(&good, method, &cancel);
                let called = calls.all();
                let (bad, warned) = service(handing_on(&calls, true));
                let error = ask(&bad, method, &cancel);
                answer != expected(row, false)
                    || called.len() != 1
                    || row["calls"][0]["name"] != called[0].0
                    || called[0].1["same"] != true
                    || error != json!({ "error": row["failed"] })
                    || !lines.0.lock().expect("the lines").is_empty()
                    || !warned.0.lock().expect("the lines").is_empty()
            })
            .map(|row| row["method"].to_string())
            .collect();
        assert!(failed.is_empty(), "rows: {}", failed.join(", "));
    }

    // One preparation.

    fn doubles_of(form: &str, calls: &Calls) -> PluginUiBridgeServiceDependencies {
        let ui = json!({ "ui": { "prefersBorder": true } });
        let found = json!({ "resources": [{ "uri": OTHER_URI }, { "uri": URI, "_meta": ui }] });
        let reads = |more: Value| reading(calls, move |_, _| Ok(page(&more)));
        // A list whose entry stands on one page, with empty pages in front of it.
        let found_at = |last: usize| {
            let found = found.clone();
            listing(calls, move |at| {
                let empty = json!({ "resources": [], "nextCursor": (at + 1).to_string() });
                Ok(if at == last { found.clone() } else { empty })
            })
        };
        let mut given = preparing(calls);
        match form {
            "least" => given.close_instance = None,
            "page-declares-all" => {
                given.read_mcp_resource = reads(json!({ "_meta": {
                    "ui": {
                        "csp": { "connectDomains": ["https://page.test"] },
                        "permissions": { "camera": {} },
                        "prefersBorder": true,
                        "showInline": true,
                    },
                    "zcode/csp": { "unsafeEval": true },
                    "openai/widgetHeightHint": 400,
                    "openai/widgetMinFrameHeight": 200,
                } }));
            }
            "page-declares-border" => {
                given.read_mcp_resource = reads(json!({ "_meta": ui }));
                given.list_mcp_resources_for_ui = found_at(0);
            }
            "page-declares-nothing" => {
                given.read_mcp_resource = reads(json!({ "_meta": {} }));
                given.list_mcp_resources_for_ui = found_at(0);
            }
            "list-entry-without-meta" => {
                given.list_mcp_resources_for_ui = listing(calls, move |at| {
                    let bare = json!({ "resources": [{ "uri": URI }], "nextCursor": "1" });
                    Ok(if at == 0 { bare } else { found.clone() })
                });
            }
            "list-third-page" => given.list_mcp_resources_for_ui = found_at(2),
            "list-eighth-page" => given.list_mcp_resources_for_ui = found_at(7),
            "list-ninth-page" => given.list_mcp_resources_for_ui = found_at(8),
            "list-empty-cursor" => {
                given.list_mcp_resources_for_ui =
                    listing(calls, |_| Ok(json!({ "resources": [], "nextCursor": "" })));
            }
            "list-fails" => {
                given.list_mcp_resources_for_ui = listing(calls, |at| match at {
                    1 => fails("the list failed"),
                    _ => Ok(json!({ "resources": [], "nextCursor": "1" })),
                });
            }
            "identity" | "identity-empty" => given.list_mcp_resources_for_ui = found_at(0),
            "empty-page" => given.read_mcp_resource = reads(json!({ "text": "" })),
            "no-register" => given.register_sandbox = None,
            "no-read" => given.read_mcp_resource = None,
            "open-fails" => given.open_instance = opening(calls, |_| fails("the opening failed")),
            "no-page" => given.read_mcp_resource = reading(calls, |_, _| Ok(json!([]))),
            _ => {}
        }
        if form.starts_with("read-") {
            given.read_mcp_resource = reading(calls, |_, _| fails("the reading failed"));
        }
        if form.starts_with("register-") {
            given.register_sandbox = registering(calls, || fails("the registration failed"));
        }
        if form.ends_with("-no-close") {
            given.close_instance = None;
        }
        if form.ends_with("-close-fail") {
            given.close_instance = closing(calls, || fails("the closing failed"));
        }
        given
    }

    /// The calls of a row. The original hands its reading and its closing more members than their
    /// types declare; the port hands on the declared ones.
    fn calls_of(row: &Value) -> Vec<(String, Value)> {
        let calls = row["calls"].as_array().expect("the calls of a row");
        calls
            .iter()
            .map(|call| {
                let name = call[0].as_str().expect("a name").to_owned();
                let mut given = call[1].clone();
                if name == "readMcpResource" || name == "closeInstance" {
                    let members = given.as_object_mut().expect("parameters");
                    for more in [
                        "scopeId",
                        "resourceUri",
                        "ownerWebContentsId",
                        "csp",
                        "prefersBorder",
                    ] {
                        members.remove(more);
                    }
                }
                (name, given)
            })
            .collect()
    }

    fn step_of(line: &str) -> (&str, &str) {
        line.split_once("[trace:")
            .and_then(|(_, rest)| rest.split_once(']'))
            .expect("a line with its step")
    }

    /// Whether the port logs the steps of a row at their levels, with nothing that names an id, an
    /// address or the text of an error.
    fn logs_alike(row: &Value, lines: &Lines) -> bool {
        let lines = lines.0.lock().expect("the lines");
        let logs = row["logs"].as_array().expect("the lines of a row");
        logs.len() == lines.len()
            && logs.iter().zip(lines.iter()).all(|(log, (level, line))| {
                let (step, _) = step_of(log[1].as_str().expect("a line"));
                let (own, rest) = step_of(line);
                let more = &log[2];
                let begins = match step.rsplit(' ').next() {
                    Some("start") => return own == step && rest.is_empty() && log[0] == *level,
                    Some("ready") => format!(
                        " htmlBytes={} hasResourceMeta={} durationMs=",
                        more["htmlBytes"], more["hasResourceMeta"]
                    ),
                    Some("registered") => " durationMs=".to_owned(),
                    _ => " kind=".to_owned(),
                };
                let allowed = |unit: char| unit.is_ascii_alphanumeric() || " =_".contains(unit);
                own == step
                    && log[0] == *level
                    && rest.strip_prefix(begins.as_str()).is_some_and(|last| {
                        !last.is_empty() && !last.contains(' ') && !last.contains("failed")
                    })
                    && rest.chars().all(allowed)
            })
    }

    #[test]
    fn a_preparation_goes_as_in_the_original() {
        let rows = rows("prepare");
        assert_eq!(rows.len(), 24);
        let mut failed = Vec::new();
        for row in &rows {
            let form = row["form"].as_str().expect("a form");
            let calls = Calls::default();
            let (service, lines) = service(doubles_of(form, &calls));
            let answer = service.prepare_sandbox(&params(&row["params"]), &CancelToken::new());
            if answered(answer) != expected(row, false) {
                failed.push(format!("{form}: the answer"));
            }
            let called = calls.all().into_iter();
            let called: Vec<_> = called
                .map(|(name, given)| (name.to_owned(), given))
                .collect();
            if called != calls_of(row) {
                failed.push(format!("{form}: the calls"));
            }
            if !logs_alike(row, &lines) {
                failed.push(format!("{form}: the log"));
            }
            if service.callers() != 0 {
                failed.push(format!("{form}: something is kept"));
            }
        }
        assert!(failed.is_empty(), "rows: {}", failed.join(", "));
    }

    #[test]
    fn nothing_is_kept_behind_a_success_and_behind_a_failure() {
        for row in rows("again") {
            let form = row["form"].as_str().expect("a form").to_owned();
            let fails_first = form == "after-failure";
            let (calls, asked) = (Calls::default(), AtomicUsize::new(0));
            let mut given = preparing(&calls);
            given.read_mcp_resource = reading(&calls, move |_, _| {
                if asked.fetch_add(1, Ordering::SeqCst) == 0 && fails_first {
                    return fails("the reading failed");
                }
                Ok(page(&json!({})))
            });
            let (service, _) = service(given);
            for name in ["one", "two"] {
                let answer = service.prepare_sandbox(&params(&json!({})), &CancelToken::new());
                assert!(
                    answered(answer) == expected(&row[name], false),
                    "{form}: {name}"
                );
            }
            assert_eq!(json!(calls.names()), row["called"], "{form}");
        }
    }

    // Callers at the same time.

    /// Takes the number of the registration out of an answer.
    fn without_number(mut answer: Value) -> (Value, Value) {
        let number = match answer.get_mut("answer").and_then(Value::as_object_mut) {
            Some(handle) => handle.remove("initId").unwrap_or(Value::Null),
            None => Value::Null,
        };
        (answer, number)
    }

    #[test]
    fn callers_at_the_same_time_share_a_preparation_as_in_the_original() {
        let rows = rows("together");
        assert_eq!(rows.len(), 9);
        for row in &rows {
            let form = row["form"].as_str().expect("a form");
            let (calls, gate) = (Calls::default(), CancelToken::new());
            let instances: Vec<McpAppInstance> =
                serde_json::from_value(row["instances"].clone()).expect("instances");
            let mut given = preparing(&calls);
            given.open_instance = opening(&calls, move |at| Ok(instances[at].clone()));
            let (held, fails_then) = (gate.clone(), form == "same-and-fails");
            if form == "same-while-registering" {
                given.register_sandbox = registering(&calls, move || {
                    held.wait(LIMIT);
                    Ok(())
                });
            } else {
                given.read_mcp_resource = reading(&calls, move |_, _| {
                    held.wait(LIMIT);
                    if fails_then {
                        return fails("the reading failed");
                    }
                    Ok(page(&json!({})))
                });
            }
            let (service, _) = service(given);
            let before = row["before"].as_array().expect("the calls before").clone();
            let in_front = before.iter().rposition(|name| name == "openInstance");
            let in_front = json!(before[..in_front.expect("a second opening")]);
            let first = call(&service, json!({}));
            assert!(until(|| json!(calls.names()) == in_front), "{form}: first");
            let second = call(&service, row["second"].clone());
            assert!(
                until(|| json!(calls.names()) == row["before"] && service.callers() == 2),
                "{form}: both"
            );
            gate.cancel(CancelReason::User);
            let answers = [answered(first.answer()), answered(second.answer())];
            let expected = [expected(&row["one"], false), expected(&row["two"], false)];
            let mut called = calls.names();
            let mut original: Vec<&str> = row["called"]
                .as_array()
                .expect("the calls")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            if calls.count("readMcpResource") == 1 {
                assert!(answers == expected, "{form}: the answers");
                assert_eq!(answers[0] == answers[1], row["same"] == true || fails_then);
            } else {
                // Two threads: which of them registers first is open.
                let [one, two] = answers.map(without_number);
                let [first, second] = expected.map(without_number);
                assert!(one.0 == first.0 && two.0 == second.0, "{form}: the answers");
                assert!(one.1 != two.1, "{form}: one registration");
                called.sort_unstable();
                original.sort_unstable();
            }
            assert_eq!(called, original, "{form}");
            assert_eq!(service.callers(), 0, "{form}");
        }
    }

    // What the port adds: the tokens and the threads.

    #[test]
    fn a_caller_that_leaves_does_not_end_the_work_of_another() {
        let (calls, gate) = (Calls::default(), CancelToken::new());
        let held = gate.clone();
        let mut given = preparing(&calls);
        given.read_mcp_resource = reading(&calls, move |_, cancel| {
            held.wait(LIMIT);
            match cancel.reason() {
                Some(reason) => Err(reason.into()),
                None => Ok(page(&json!({}))),
            }
        });
        let (service, _) = service(given);
        let stays = call(&service, json!({}));
        let leaves = call(&service, json!({}));
        assert!(until(|| service.callers() == 2), "both wait");
        leaves.token.cancel(CancelReason::User);
        assert!(is_cancelled(&leaves.answer()), "the one that left");
        assert_eq!(service.callers(), 1);
        gate.cancel(CancelReason::User);
        assert!(stays.answer().is_ok(), "the one that stayed");
        assert_eq!(calls.count("closeInstance"), 0);
        assert_eq!(calls.count("registerSandbox"), 1);
    }

    #[test]
    fn the_last_caller_that_leaves_ends_the_work_and_nothing_is_registered() {
        // The second reading heeds no token and answers its page all the same.
        for heeds in [true, false] {
            let (calls, asked) = (Calls::default(), AtomicUsize::new(0));
            let mut given = preparing(&calls);
            given.read_mcp_resource = reading(&calls, move |_, cancel| {
                if asked.fetch_add(1, Ordering::SeqCst) == 0 {
                    let fired = cancel.wait(LIMIT);
                    if heeds && fired {
                        return Err(SharedError::Cancelled(CancelReason::User));
                    }
                }
                Ok(page(&json!({})))
            });
            let (service, _) = service(given);
            let caller = call(&service, json!({}));
            assert!(until(|| calls.count("readMcpResource") == 1), "it reads");
            assert!(until(|| service.callers() == 1), "it waits");
            caller.token.cancel(CancelReason::User);
            assert!(is_cancelled(&caller.answer()), "heeds {heeds}");
            assert_eq!(service.callers(), 0, "heeds {heeds}");
            assert!(until(|| calls.count("closeInstance") == 1), "it is closed");
            assert_eq!(calls.count("registerSandbox"), 0, "heeds {heeds}");
            // The next caller begins anew.
            assert!(call(&service, json!({})).answer().is_ok(), "heeds {heeds}");
            assert_eq!(calls.count("readMcpResource"), 2, "heeds {heeds}");
            assert_eq!(calls.count("closeInstance"), 1, "heeds {heeds}");
        }
    }

    #[test]
    fn an_instance_is_closed_whose_last_caller_leaves_during_the_registration() {
        let (calls, gate) = (Calls::default(), CancelToken::new());
        let held = gate.clone();
        let mut given = preparing(&calls);
        given.register_sandbox = registering(&calls, move || {
            held.wait(LIMIT);
            Ok(())
        });
        let (service, _) = service(given);
        let caller = call(&service, json!({}));
        assert!(
            until(|| calls.count("registerSandbox") == 1),
            "it registers"
        );
        assert!(until(|| service.callers() == 1), "it waits");
        caller.token.cancel(CancelReason::User);
        assert!(is_cancelled(&caller.answer()));
        assert_eq!(
            calls.count("closeInstance"),
            0,
            "the registration still runs"
        );
        gate.cancel(CancelReason::User);
        assert!(until(|| calls.count("closeInstance") == 1), "it is closed");
    }

    #[test]
    fn a_cancellation_of_the_list_is_no_missing_declaration() {
        let calls = Calls::default();
        let mut given = preparing(&calls);
        given.list_mcp_resources_for_ui = listing(&calls, |_| Err(CancelReason::Timeout.into()));
        let (service, _) = service(given);
        let answer = service.prepare_sandbox(&params(&json!({})), &CancelToken::new());
        assert!(matches!(
            answer,
            Err(SharedError::Cancelled(CancelReason::Timeout))
        ));
        assert_eq!(calls.count("registerSandbox"), 0);
        assert_eq!(calls.count("closeInstance"), 1);
    }

    #[test]
    fn a_panic_of_the_shared_work_reaches_every_caller_as_one_fixed_text() {
        let (calls, gate) = (Calls::default(), CancelToken::new());
        let (held, asked) = (gate.clone(), AtomicUsize::new(0));
        let mut given = preparing(&calls);
        given.read_mcp_resource = reading(&calls, move |_, _| {
            if asked.fetch_add(1, Ordering::SeqCst) == 0 {
                held.wait(LIMIT);
                panic!("a panic of the test's double");
            }
            Ok(page(&json!({})))
        });
        let (service, _) = service(given);
        let callers = [call(&service, json!({})), call(&service, json!({}))];
        assert!(until(|| service.callers() == 2), "both wait");
        gate.cancel(CancelReason::User);
        for caller in callers {
            assert_eq!(message(caller.answer()), FAILED);
        }
        assert_eq!(service.callers(), 0);
        assert_eq!(calls.count("closeInstance"), 1);
        assert!(call(&service, json!({})).answer().is_ok(), "the next one");
        assert_eq!(calls.count("closeInstance"), 1);
    }

    #[test]
    fn a_closing_that_panics_is_not_begun_twice() {
        // Behind a panic of the reading, and behind an error of it.
        for panics in [true, false] {
            let calls = Calls::default();
            let mut given = preparing(&calls);
            given.read_mcp_resource = reading(&calls, move |_, _| {
                assert!(!panics, "a panic of the test's double");
                fails("the reading failed")
            });
            given.close_instance = closing(&calls, || panic!("a panic of the test's double"));
            let (service, _) = service(given);
            let caller = call(&service, json!({}));
            assert_eq!(message(caller.answer()), FAILED, "panics {panics}");
            assert_eq!(calls.count("closeInstance"), 1, "panics {panics}");
        }
    }

    /// The outcome is there and its caller has not yet taken it when the next caller joins.
    #[test]
    fn a_preparation_that_has_its_outcome_takes_no_further_caller() {
        let preparations = Preparations::default();
        let Joined::First(first, _) = preparations.join(&scope(), URI) else {
            panic!("the first caller starts the work");
        };
        let taken = preparations.settle(first, Err(preparation_failed()));
        assert!(taken, "a caller waits for the outcome");
        let next = preparations.join(&scope(), URI);
        assert!(
            matches!(next, Joined::First(id, _) if id != first),
            "the next caller starts work of its own"
        );
    }

    #[test]
    fn a_cancellation_writes_no_warning() {
        for at_reading in [true, false] {
            let calls = Calls::default();
            let mut given = preparing(&calls);
            if at_reading {
                given.read_mcp_resource = reading(&calls, |_, _| Err(CancelReason::Timeout.into()));
            } else {
                given.list_mcp_resources_for_ui =
                    listing(&calls, |_| Err(CancelReason::Timeout.into()));
            }
            let (service, lines) = service(given);
            let answer = call(&service, json!({})).answer();
            assert!(matches!(answer, Err(SharedError::Cancelled(_))));
            assert_eq!(calls.count("closeInstance"), 1);
            let lines = lines.0.lock().expect("the lines");
            assert_eq!(lines.len(), 1, "at the reading: {at_reading}");
            assert_eq!(lines[0].0, "log");
        }
    }

    /// Doubles whose first reading ends with its token and whose first closing is held.
    fn held_closing(
        calls: &Calls,
        gate: &CancelToken,
        panics: bool,
    ) -> PluginUiBridgeServiceDependencies {
        let (asked, closed, held) = (AtomicUsize::new(0), AtomicUsize::new(0), gate.clone());
        let mut given = preparing(calls);
        given.read_mcp_resource = reading(calls, move |_, cancel| {
            if asked.fetch_add(1, Ordering::SeqCst) == 0 && cancel.wait(LIMIT) {
                return Err(CancelReason::User.into());
            }
            Ok(page(&json!({})))
        });
        given.close_instance = closing(calls, move || {
            if closed.fetch_add(1, Ordering::SeqCst) == 0 {
                held.wait(LIMIT);
                assert!(!panics, "a panic of the test's double");
            }
            Ok(())
        });
        given
    }

    #[test]
    fn a_new_caller_opens_nothing_while_the_work_of_the_last_one_is_closing() {
        for panics in [false, true] {
            let (calls, gate) = (Calls::default(), CancelToken::new());
            let (service, _) = service(held_closing(&calls, &gate, panics));
            let first = call(&service, json!({}));
            assert!(until(|| service.callers() == 1), "the first waits");
            assert!(until(|| calls.count("readMcpResource") == 1), "it reads");
            first.token.cancel(CancelReason::User);
            assert!(is_cancelled(&first.answer()));
            assert!(until(|| calls.count("closeInstance") == 1), "it is closing");
            let leaves = call(&service, json!({}));
            let stays = call(&service, json!({ "resourceUri": OTHER_URI }));
            assert!(until(|| service.waits() == 2), "both wait for the end");
            assert_eq!(calls.count("openInstance"), 1, "nothing is opened");
            leaves.token.cancel(CancelReason::User);
            assert!(is_cancelled(&leaves.answer()), "a token ends that wait");
            assert_eq!(calls.count("openInstance"), 1, "nothing is opened");
            gate.cancel(CancelReason::User);
            assert!(stays.answer().is_ok(), "panics {panics}");
            assert_eq!(calls.count("openInstance"), 2, "it opens once");
            assert_eq!(calls.count("closeInstance"), 1, "it is not closed");
        }
    }

    #[test]
    fn a_caller_whose_instance_is_being_closed_opens_another() {
        let (calls, gate) = (Calls::default(), CancelToken::new());
        let opened = CancelToken::new();
        let held = opened.clone();
        let mut given = held_closing(&calls, &gate, false);
        given.open_instance = opening(&calls, move |at| {
            if at == 1 {
                held.wait(LIMIT);
            }
            Ok(instance())
        });
        let (service, _) = service(given);
        let first = call(&service, json!({}));
        assert!(until(|| service.callers() == 1), "the first waits");
        assert!(until(|| calls.count("readMcpResource") == 1), "it reads");
        let second = call(&service, json!({}));
        assert!(
            until(|| calls.count("openInstance") == 2),
            "the second opens"
        );
        first.token.cancel(CancelReason::User);
        assert!(is_cancelled(&first.answer()));
        assert!(until(|| calls.count("closeInstance") == 1), "it is closing");
        opened.cancel(CancelReason::User);
        assert!(
            until(|| service.waits() == 1),
            "the second waits for the end"
        );
        gate.cancel(CancelReason::User);
        assert!(second.answer().is_ok());
        assert_eq!(calls.count("openInstance"), 3, "it opens again");
        assert_eq!(calls.count("closeInstance"), 1);
    }

    #[test]
    fn a_function_that_is_handed_in_may_ask_the_service_again() {
        let calls = Calls::default();
        let again: Arc<OnceLock<Weak<PluginUiBridgeService>>> = Arc::default();
        let asks = again.clone();
        let mut given = preparing(&calls);
        given.read_mcp_resource = reading(&calls, move |given, cancel| {
            if given.uri == URI {
                let service = asks.get().and_then(Weak::upgrade).expect("the service");
                service.prepare_sandbox(&params(&json!({ "resourceUri": OTHER_URI })), cancel)?;
            }
            Ok(page(&json!({})))
        });
        let (service, _) = service(given);
        assert!(again.set(Arc::downgrade(&service)).is_ok());
        assert!(call(&service, json!({})).answer().is_ok());
        assert_eq!(calls.count("registerSandbox"), 2);
    }
}
