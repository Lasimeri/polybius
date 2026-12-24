//! Port of `apps/zcode-cli/packages/core/src/browser-client/facade.ts` (1,166 lines): the objects
//! `agent.browsers`, browser, tabs and tab that the model's JavaScript holds. They share one state
//! of the connection: the choice of a browser, the transport and the identity of the objects.
//!
//! The values of the model are handed on as they are ([`JsValue`]): nothing is checked and nothing
//! converted that the original leaves alone. A command leaves as the object that the original
//! builds, in its key order; the schema behind the transport reads it.
//!
//! What differs:
//! - The original puts a `Proxy` around its objects. Here `shows` of an object answers whether the
//!   proxy shows a name; the wire that asks it belongs to `repl/node_repl_session.rs`. The names
//!   that every JavaScript object inherits (`toString`) are not among them. Where a member of the
//!   original reaches another one through the proxy, and the policy hides that one, it fails here
//!   with the same error.
//! - The texts of the engine's own errors are those recorded under node v26.15.0; 24.14.0, which the
//!   original's package names, is not measured.
//! - A function is its source text, so one that is given as the `path` of `cua.drag` has no length.
//! - `getForUrl` asks the browsers for their tabs from one thread each: the order in which these
//!   commands reach the transport is not fixed, as it is in the original.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::browser_control_port::{
    BROWSER_VIEWPORT_LIMITS, BrowserBackendCapabilities, BrowserBackendDescriptor,
    BrowserBackendType, BrowserCapabilityDescriptor, BrowserCommandError as BrowserResultError,
    BrowserCommandResult, BrowserDialog, BrowserDialogType, BrowserErrorCode, BrowserPageState,
    BrowserRecordingJob, BrowserSnapshot, BrowserSnapshotElement, BrowserTabSummary,
    BrowserUserTabInfo, BrowserViewportSize,
};
use zc_json::Maybe;
use zc_json::number::is_integer;
use zc_rt::par::par_map;

use super::documentation::load_browser_documentation;
use super::manifest::{BrowserApiManifest, BrowserApiPolicy, load_browser_api_manifest};
use super::playwright::{
    JsValue, ObjectWrapper, PlaywrightAPI, Run, configure_playwright_object_wrapper,
    create_playwright_api,
};
use super::result::{
    BrowserClientError, BrowserCommandError, base64_to_bytes, expect_ok, expect_payload,
};
use super::selection::{
    BrowserTabsByBrowserId, select_browser_for_url, select_default_browser, select_tab_for_url,
};

/// Sends one command to a browser and gives its result, also that of a command that failed.
pub type BrowserExecuteFn = Run;

/// Fails when the client may no longer be used.
pub type BrowserAvailabilityGuard = Arc<dyn Fn() -> Result<(), BrowserClientError> + Send + Sync>;

/// Sends one command to the browser of an id and a generation.
pub type BrowserTransportExecuteFn = Arc<
    dyn Fn(&str, i64, &JsValue) -> Result<BrowserCommandResult, BrowserClientError> + Send + Sync,
>;

/// The documentation: the whole, or one document by its name.
pub type ReadCapabilityDocumentation =
    Arc<dyn Fn(Option<&str>) -> Result<String, BrowserClientError> + Send + Sync>;

pub type BrowserCapabilityInfo = BrowserCapabilityDescriptor;
pub type BrowserInfo = BrowserBackendDescriptor;

/// [`BrowserInfo`] without its generation.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDescriptor {
    pub id: String,
    #[serde(rename = "type")]
    pub type_: BrowserBackendType,
    pub name: String,
    pub capabilities: BrowserBackendCapabilities,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_support_overrides: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
}

/// The browser client knows only a transport that is neutral to the backend: the built-in browser,
/// the Chrome extension and the CDP provider come in through the same descriptor and `execute`. The
/// facade never pretends that a backend is there.
pub trait BrowserClientTransport: Send + Sync {
    fn list(&self) -> Result<Vec<BrowserInfo>, BrowserClientError>;

    fn execute(
        &self,
        browser_id: &str,
        browser_generation: i64,
        command: &JsValue,
    ) -> Result<BrowserCommandResult, BrowserClientError>;
}

type Done = Result<(), BrowserClientError>;

type Sent = Result<BrowserCommandResult, BrowserClientError>;

/// The policy of one browser, which all its objects share.
type SharedPolicy = Arc<Mutex<BrowserApiPolicy>>;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The wrapper that a policy puts around the objects of a tab: it hides what the browser does not
/// support, and every name that the manifest does not have.
pub fn policy_object_wrapper(policy: SharedPolicy) -> ObjectWrapper {
    Arc::new(move |class, property| !locked(&policy).is_hidden(class, property, true))
}

/// The names that the objects of a class have, also those that are private in TypeScript alone.
fn own_members(class: &str) -> &'static [&'static str] {
    match class {
        "Browsers" => &[
            "asRuntimeObject",
            "browserFor",
            "current",
            "documentation",
            "get",
            "getDefault",
            "getForUrl",
            "list",
            "listAvailable",
            "listTabs",
            "open",
            "tab",
        ],
        "Browser" => &[
            "asRuntimeObject",
            "backend",
            "browserId",
            "capabilities",
            "createTab",
            "default",
            "defaultTab",
            "documentation",
            "execute",
            "executeCommand",
            "generation",
            "id",
            "info",
            "nameSession",
            "policy",
            "readDocumentation",
            "runtimeObject",
            "tabs",
            "type",
            "updateInfo",
            "user",
        ],
        "Tabs" => &[
            "capabilities",
            "execute",
            "finalize",
            "get",
            "list",
            "new",
            "readCapabilityDocumentation",
            "reuse",
            "selected",
            "summaries",
            "tab",
            "wrapTab",
        ],
        "BrowserUser" => &[
            "capabilities",
            "claimTab",
            "execute",
            "history",
            "openTabs",
            "readCapabilityDocumentation",
            "wrapTab",
        ],
        "Tab" => &[
            "action",
            "applyPlaywrightPolicy",
            "back",
            "capabilities",
            "check",
            "click",
            "close",
            "cua",
            "dom_cua",
            "drag",
            "elementInfo",
            "evaluate",
            "execute",
            "finalize",
            "forward",
            "getDialog",
            "getJsDialog",
            "getState",
            "goto",
            "handleDialog",
            "hover",
            "id",
            "markDeliverable",
            "markHandoff",
            "navigate",
            "playwright",
            "press",
            "raw",
            "recording",
            "reload",
            "run",
            "screenshot",
            "scroll",
            "select",
            "setViewportSize",
            "snapshot",
            "tabId",
            "title",
            "type",
            "url",
            "viewportSize",
            "viewportSizeValue",
            "wrapObject",
        ],
        "CUAAPI" => &[
            "click",
            "double_click",
            "downloadMedia",
            "drag",
            "keypress",
            "move",
            "scroll",
            "type",
        ],
        "DomCUAAPI" => &[
            "click",
            "double_click",
            "downloadMedia",
            "get_visible_dom",
            "keypress",
            "scroll",
            "type",
        ],
        "BrowserRecordingAPI" => &["cancel", "run", "start", "status"],
        "AlertDialog" | "BeforeUnloadDialog" => &["dismiss", "respond", "type"],
        "ConfirmDialog" | "PromptDialog" => &["accept", "dismiss", "respond", "type"],
        _ => &[],
    }
}

/// `property in object`, for an object of a class in the wrapper `wrap`.
fn wrapped_shows(wrap: Option<&ObjectWrapper>, class: &str, property: &str) -> bool {
    own_members(class).contains(&property) && wrap.is_none_or(|wrap| wrap(class, property))
}

/// What a browser can do besides its commands: its name and its documentation.
#[derive(Clone)]
pub struct BrowserCapability {
    pub id: String,
    pub description: String,
    read_documentation: ReadCapabilityDocumentation,
}

impl BrowserCapability {
    pub fn new(
        id: String,
        description: String,
        read_documentation: ReadCapabilityDocumentation,
    ) -> BrowserCapability {
        BrowserCapability {
            id,
            description,
            read_documentation,
        }
    }

    pub fn documentation(&self) -> Result<String, BrowserClientError> {
        (self.read_documentation)(Some(&self.id))
    }
}

/// The capability `visibility`: whether the browser is on the screen.
#[derive(Clone)]
pub struct VisibilityBrowserCapability {
    pub capability: BrowserCapability,
    execute: BrowserExecuteFn,
}

impl VisibilityBrowserCapability {
    pub fn new(
        info: BrowserCapabilityInfo,
        read_documentation: ReadCapabilityDocumentation,
        execute: BrowserExecuteFn,
    ) -> VisibilityBrowserCapability {
        VisibilityBrowserCapability {
            capability: BrowserCapability::new(info.id, info.description, read_documentation),
            execute,
        }
    }

    pub fn get(&self) -> Result<bool, BrowserClientError> {
        let command = JsValue::object([("method", "browserVisibilityGet".into())]);
        let result = expect_ok(&command, (self.execute)(&command)?)?;
        match result.value {
            Maybe::Value(Value::Bool(visible)) => Ok(visible),
            _ => Err(BrowserClientError::new(
                "Browser visibility result is missing a boolean value",
            )),
        }
    }

    pub fn set(&self, visible: &JsValue) -> Done {
        if !matches!(visible, JsValue::Bool(_)) {
            return Err(BrowserClientError::type_error(
                "visibility.set requires a boolean",
            ));
        }
        let command = JsValue::object([
            ("method", "browserVisibilitySet".into()),
            ("visible", visible.clone()),
        ]);
        expect_ok(&command, (self.execute)(&command)?).map(drop)
    }
}

/// What [`BrowserCapabilityCollection::get`] gives.
#[derive(Clone)]
pub enum AnyBrowserCapability {
    Plain(BrowserCapability),
    Visibility(VisibilityBrowserCapability),
}

/// The capabilities of a browser or of a tab.
#[derive(Clone)]
pub struct BrowserCapabilityCollection {
    read: Arc<dyn Fn() -> Vec<BrowserCapabilityInfo> + Send + Sync>,
    read_documentation: ReadCapabilityDocumentation,
    /// Of a browser alone; without it `visibility` is a plain capability.
    execute: Option<BrowserExecuteFn>,
    assert_available: BrowserAvailabilityGuard,
}

impl BrowserCapabilityCollection {
    pub fn new(
        read: Arc<dyn Fn() -> Vec<BrowserCapabilityInfo> + Send + Sync>,
        read_documentation: ReadCapabilityDocumentation,
        execute: Option<BrowserExecuteFn>,
        assert_available: Option<BrowserAvailabilityGuard>,
    ) -> BrowserCapabilityCollection {
        BrowserCapabilityCollection {
            read,
            read_documentation,
            execute,
            assert_available: assert_available.unwrap_or_else(|| Arc::new(|| Ok(()))),
        }
    }

    pub fn list(&self) -> Result<Vec<BrowserCapabilityInfo>, BrowserClientError> {
        (self.assert_available)()?;
        Ok((self.read)())
    }

    pub fn get(&self, id: &JsValue) -> Result<AnyBrowserCapability, BrowserClientError> {
        (self.assert_available)()?;
        let is_asked = |candidate: &BrowserCapabilityInfo| is_text(id, &candidate.id);
        let Some(capability) = (self.read)().into_iter().find(is_asked) else {
            let id = id.to_text();
            let message = format!("Browser capability '{id}' is unavailable");
            return Err(BrowserClientError::new(message));
        };
        let read_documentation = self.read_documentation.clone();
        if capability.id == "visibility"
            && let Some(execute) = self.execute.clone()
        {
            return Ok(AnyBrowserCapability::Visibility(
                VisibilityBrowserCapability::new(capability, read_documentation, execute),
            ));
        }
        Ok(AnyBrowserCapability::Plain(BrowserCapability::new(
            capability.id,
            capability.description,
            read_documentation,
        )))
    }
}

/// `value === text`.
fn is_text(value: &JsValue, text: &str) -> bool {
    matches!(value, JsValue::String(value) if value == text)
}

/// The recording of a tab.
#[derive(Clone)]
pub struct BrowserRecordingAPI {
    run: Run,
    wrap: Option<ObjectWrapper>,
}

impl BrowserRecordingAPI {
    pub const NAME: &'static str = "BrowserRecordingAPI";

    pub fn new(run: Run) -> BrowserRecordingAPI {
        BrowserRecordingAPI { run, wrap: None }
    }

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        wrapped_shows(self.wrap.as_ref(), Self::NAME, property)
    }

    fn job(&self, command: JsValue) -> Result<BrowserRecordingJob, BrowserClientError> {
        let result = (self.run)(&command)?;
        expect_payload(&command, &result, result.recording.clone(), "recording")
    }

    pub fn start(&self, options: &JsValue) -> Result<BrowserRecordingJob, BrowserClientError> {
        let options = match options {
            JsValue::Undefined => JsValue::object([]),
            options => options.clone(),
        };
        self.job(JsValue::object([
            ("method", "recordingStart".into()),
            ("options", options),
        ]))
    }

    pub fn status(
        &self,
        recording_id: &JsValue,
        options: &JsValue,
    ) -> Result<BrowserRecordingJob, BrowserClientError> {
        if !recording_id.is_truthy() {
            return Err(BrowserClientError::type_error(
                "recording.status requires a recording id",
            ));
        }
        let command = JsValue::object([
            ("method", "recordingStatus".into()),
            ("recordingId", recording_id.clone()),
        ]);
        self.job(command.spread(options))
    }

    pub fn cancel(
        &self,
        recording_id: &JsValue,
    ) -> Result<BrowserRecordingJob, BrowserClientError> {
        if !recording_id.is_truthy() {
            return Err(BrowserClientError::type_error(
                "recording.cancel requires a recording id",
            ));
        }
        self.job(JsValue::object([
            ("method", "recordingCancel".into()),
            ("recordingId", recording_id.clone()),
        ]))
    }
}

/// The bounds of a tab's size, as the free size of the built-in browser has them.
pub fn validate_viewport_size(viewport_size: &JsValue) -> Done {
    let limits = BROWSER_VIEWPORT_LIMITS;
    let within = |side: &str, least: i64, most: i64| {
        matches!(viewport_size.get(side), JsValue::Number(value)
            if is_integer(value) && value >= least as f64 && value <= most as f64)
    };
    if within("width", limits.min_width, limits.max_width)
        && within("height", limits.min_height, limits.max_height)
    {
        return Ok(());
    }
    Err(BrowserClientError::type_error(format!(
        "setViewportSize requires integer width {}..{} and height {}..{}",
        limits.min_width, limits.max_width, limits.min_height, limits.max_height
    )))
}

/// The pattern of a parameter, `{ first, ... }`, which fails on null and undefined. `named` is the
/// parameter's name where the original takes it apart in the body.
fn taken_apart(value: &JsValue, first: &str, named: Option<&str>) -> Done {
    let (of, is) = match value {
        JsValue::Undefined => ("undefined", "undefined"),
        JsValue::Null => ("object null", "null"),
        _ => return Ok(()),
    };
    let of = named.unwrap_or(of);
    Err(BrowserClientError::type_error(format!(
        "Cannot destructure property '{first}' of '{of}' as it is {is}."
    )))
}

/// `{ method }`.
fn plain_command(method: &str) -> JsValue {
    JsValue::object([("method", method.into())])
}

fn navigate_command(url: &JsValue) -> JsValue {
    JsValue::object([("method", "navigate".into()), ("url", url.clone())])
}

fn click_command(target: &JsValue, options: &JsValue) -> Result<JsValue, BrowserClientError> {
    if matches!(target, JsValue::String(_)) {
        let command = JsValue::object([("method", "click".into()), ("ref", target.clone())]);
        return Ok(command.spread(options));
    }
    taken_apart(target, "x", Some("target"))?;
    let command = JsValue::object([
        ("method", "click".into()),
        ("x", target.get("x")),
        ("y", target.get("y")),
    ]);
    // `x` and `y` keep place and value, so that the target can go over them whole.
    Ok(command.spread(target).spread(options))
}

fn type_command(text: &JsValue, options: &JsValue) -> JsValue {
    JsValue::object([
        ("method", "type".into()),
        ("text", text.clone()),
        ("ref", options.get("ref")),
    ])
}

fn press_command(key: &JsValue, options: &JsValue) -> JsValue {
    JsValue::object([
        ("method", "press".into()),
        ("key", key.clone()),
        ("ref", options.get("ref")),
        ("modifiers", options.get("modifiers")),
    ])
}

fn hover_command(target: &JsValue) -> Result<JsValue, BrowserClientError> {
    if matches!(target, JsValue::String(_)) {
        return Ok(JsValue::object([
            ("method", "hover".into()),
            ("ref", target.clone()),
        ]));
    }
    Ok(JsValue::object([
        ("method", "hover".into()),
        ("x", target.read("x")?),
        ("y", target.read("y")?),
    ]))
}

fn select_command(ref_: &JsValue, values: &JsValue) -> JsValue {
    JsValue::object([
        ("method", "select".into()),
        ("ref", ref_.clone()),
        ("values", values.clone()),
    ])
}

fn check_command(ref_: &JsValue, checked: &JsValue) -> JsValue {
    let checked = match checked {
        JsValue::Undefined => true.into(),
        checked => checked.clone(),
    };
    JsValue::object([
        ("method", "check".into()),
        ("ref", ref_.clone()),
        ("checked", checked),
    ])
}

fn drag_command(from: &JsValue, to: &JsValue, options: &JsValue) -> JsValue {
    let end = |place: &JsValue, by_ref: &str, by_point: &str| {
        let key = match place {
            JsValue::String(_) => by_ref,
            _ => by_point,
        };
        JsValue::object([(key, place.clone())])
    };
    plain_command("drag")
        .spread(&end(from, "fromRef", "from"))
        .spread(&end(to, "toRef", "to"))
        .spread(options)
}

fn element_info_command(x: &JsValue, y: &JsValue) -> JsValue {
    JsValue::object([
        ("method", "elementInfo".into()),
        ("x", x.clone()),
        ("y", y.clone()),
    ])
}

fn evaluate_command(expression_or_fn: &JsValue) -> JsValue {
    let expression = match expression_or_fn {
        JsValue::Function(source) => JsValue::String(format!("({source})()")),
        expression => expression.clone(),
    };
    JsValue::object([("method", "evaluate".into()), ("expression", expression)])
}

fn handle_dialog_command(accept: &JsValue, prompt_text: &JsValue) -> JsValue {
    JsValue::object([
        ("method", "handleDialog".into()),
        ("accept", accept.clone()),
        ("promptText", prompt_text.clone()),
    ])
}

/// The commands of a tab, each with its bare result.
#[derive(Clone)]
pub struct RawTab {
    run: Run,
}

impl RawTab {
    pub fn new(run: Run) -> RawTab {
        RawTab { run }
    }

    pub fn navigate(&self, url: &JsValue) -> Sent {
        (self.run)(&navigate_command(url))
    }

    pub fn get_state(&self) -> Sent {
        (self.run)(&plain_command("getState"))
    }

    pub fn screenshot(&self, options: &JsValue) -> Sent {
        (self.run)(&plain_command("screenshot").spread(options))
    }

    pub fn back(&self) -> Sent {
        (self.run)(&plain_command("back"))
    }

    pub fn forward(&self) -> Sent {
        (self.run)(&plain_command("forward"))
    }

    pub fn reload(&self) -> Sent {
        (self.run)(&plain_command("reload"))
    }

    pub fn snapshot(&self, options: &JsValue) -> Sent {
        (self.run)(&plain_command("snapshot").spread(options))
    }

    pub fn click(&self, target: &JsValue, options: &JsValue) -> Sent {
        (self.run)(&click_command(target, options)?)
    }

    pub fn type_(&self, text: &JsValue, options: &JsValue) -> Sent {
        (self.run)(&type_command(text, options))
    }

    pub fn press(&self, key: &JsValue, options: &JsValue) -> Sent {
        (self.run)(&press_command(key, options))
    }

    pub fn scroll(&self, options: &JsValue) -> Sent {
        (self.run)(&plain_command("scroll").spread(options))
    }

    pub fn hover(&self, target: &JsValue) -> Sent {
        (self.run)(&hover_command(target)?)
    }

    pub fn select(&self, ref_: &JsValue, values: &JsValue) -> Sent {
        (self.run)(&select_command(ref_, values))
    }

    /// `checked` is true when it is undefined.
    pub fn check(&self, ref_: &JsValue, checked: &JsValue) -> Sent {
        (self.run)(&check_command(ref_, checked))
    }

    pub fn drag(&self, from: &JsValue, to: &JsValue, options: &JsValue) -> Sent {
        (self.run)(&drag_command(from, to, options))
    }

    pub fn close(&self) -> Sent {
        (self.run)(&plain_command("close"))
    }

    pub fn element_info(&self, x: &JsValue, y: &JsValue) -> Sent {
        (self.run)(&element_info_command(x, y))
    }

    pub fn evaluate(&self, expression_or_fn: &JsValue) -> Sent {
        (self.run)(&evaluate_command(expression_or_fn))
    }

    pub fn get_dialog(&self) -> Sent {
        (self.run)(&plain_command("getDialog"))
    }

    pub fn handle_dialog(&self, accept: &JsValue, prompt_text: &JsValue) -> Sent {
        (self.run)(&handle_dialog_command(accept, prompt_text))
    }
}

/// Answers a dialog: whether it is accepted, and the text.
type Respond = Arc<dyn Fn(&JsValue, &JsValue) -> Done + Send + Sync>;

/// What the classes of dialogs have in common.
#[derive(Clone)]
struct DialogBase {
    respond: Respond,
    wrap: Option<ObjectWrapper>,
}

macro_rules! dialog_class {
    ($name:ident, $type_:ident) => {
        #[derive(Clone)]
        pub struct $name(DialogBase);

        impl $name {
            pub const NAME: &'static str = stringify!($name);
            /// `dialog.type`.
            pub const TYPE: BrowserDialogType = BrowserDialogType::$type_;

            /// Whether the object shows a name to the model.
            pub fn shows(&self, property: &str) -> bool {
                wrapped_shows(self.0.wrap.as_ref(), Self::NAME, property)
            }

            pub fn dismiss(&self) -> Done {
                (self.0.respond)(&false.into(), &JsValue::Undefined)
            }
        }
    };
}

dialog_class!(AlertDialog, Alert);
dialog_class!(BeforeUnloadDialog, Beforeunload);
dialog_class!(ConfirmDialog, Confirm);
dialog_class!(PromptDialog, Prompt);

impl ConfirmDialog {
    pub fn accept(&self) -> Done {
        (self.0.respond)(&true.into(), &JsValue::Undefined)
    }
}

impl PromptDialog {
    pub fn accept(&self, text: &JsValue) -> Done {
        (self.0.respond)(&true.into(), text)
    }
}

/// The dialog that a page has open.
#[derive(Clone)]
pub enum JsDialog {
    Alert(AlertDialog),
    Confirm(ConfirmDialog),
    Prompt(PromptDialog),
    BeforeUnload(BeforeUnloadDialog),
}

fn create_js_dialog(type_: BrowserDialogType, base: DialogBase) -> JsDialog {
    match type_ {
        BrowserDialogType::Confirm => JsDialog::Confirm(ConfirmDialog(base)),
        BrowserDialogType::Prompt => JsDialog::Prompt(PromptDialog(base)),
        BrowserDialogType::Beforeunload => JsDialog::BeforeUnload(BeforeUnloadDialog(base)),
        BrowserDialogType::Alert => JsDialog::Alert(AlertDialog(base)),
    }
}

/// One tab. It is a persistent object: what one step has set, the next one sees.
pub struct Tab {
    /// Undefined for the tab that a browser takes by itself.
    pub tab_id: JsValue,
    pub raw: RawTab,
    pub capabilities: BrowserCapabilityCollection,
    pub playwright: PlaywrightAPI,
    pub recording: BrowserRecordingAPI,
    run: Run,
    /// Goes around the objects that the tab makes.
    wrap: Option<ObjectWrapper>,
    /// The policy of the proxy around the tab itself.
    policy: Option<SharedPolicy>,
    /// The size that was seen last, or null.
    viewport_size: Mutex<JsValue>,
}

impl Tab {
    pub const NAME: &'static str = "Tab";

    pub fn new(
        execute: BrowserExecuteFn,
        tab_id: JsValue,
        summary: Option<&BrowserTabSummary>,
        capability_descriptors: Vec<BrowserCapabilityInfo>,
        read_capability_documentation: ReadCapabilityDocumentation,
    ) -> Tab {
        let own_id = tab_id.clone();
        let run: Run = Arc::new(move |command| {
            if !own_id.is_truthy() {
                return execute(command);
            }
            let id = JsValue::object([("tabId", own_id.clone())]);
            execute(&command.clone().spread(&id))
        });
        let viewport = summary.map(|summary| JsValue::from(json!(summary.viewport)));
        Tab {
            tab_id,
            raw: RawTab::new(run.clone()),
            capabilities: BrowserCapabilityCollection::new(
                Arc::new(move || capability_descriptors.clone()),
                read_capability_documentation,
                None,
                None,
            ),
            playwright: create_playwright_api(run.clone()),
            recording: BrowserRecordingAPI::new(run.clone()),
            run,
            wrap: None,
            policy: None,
            viewport_size: Mutex::new(viewport.unwrap_or(JsValue::Null)),
        }
    }

    /// Puts the policy of the connection around the objects of the tab, once the tab is made.
    pub fn apply_playwright_policy(mut self, policy: SharedPolicy) -> Tab {
        let wrap = policy_object_wrapper(policy);
        self.playwright = configure_playwright_object_wrapper(self.playwright, wrap.clone());
        self.recording.wrap = Some(wrap.clone());
        self.wrap = Some(wrap);
        self
    }

    /// Puts the proxy around the tab itself.
    fn behind(mut self, policy: &SharedPolicy) -> Arc<Tab> {
        self.policy = Some(policy.clone());
        Arc::new(self)
    }

    fn hides(&self, property: &str) -> bool {
        let policy = self.policy.as_ref();
        policy.is_some_and(|policy| locked(policy).is_hidden(Self::NAME, property, false))
    }

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        own_members(Self::NAME).contains(&property) && !self.hides(property)
    }

    /// A call of the member `property` through the proxy, which the original writes as `written`.
    fn reach(&self, property: &str, written: &str) -> Done {
        if self.hides(property) {
            return Err(not_a_function(written));
        }
        Ok(())
    }

    /// `tab.id`: empty for a tab without an id.
    pub fn id(&self) -> JsValue {
        match self.tab_id.is_nullish() {
            true => "".into(),
            false => self.tab_id.clone(),
        }
    }

    /// `this.id`, read through the proxy.
    fn shown_id(&self) -> JsValue {
        match self.hides("id") {
            true => JsValue::Undefined,
            false => self.id(),
        }
    }

    fn sent(&self, command: &JsValue) -> Sent {
        expect_ok(command, (self.run)(command)?)
    }

    fn action(&self, command: JsValue) -> Done {
        self.sent(&command).map(drop)
    }

    pub fn goto(&self, url: &JsValue) -> Done {
        self.action(navigate_command(url))
    }

    pub fn url(&self) -> Result<Option<String>, BrowserClientError> {
        self.reach("getState", "this.getState")?;
        Ok(Some(self.get_state()?.url).filter(|url| !url.is_empty()))
    }

    pub fn title(&self) -> Result<Option<String>, BrowserClientError> {
        self.reach("getState", "this.getState")?;
        Ok(Some(self.get_state()?.title).filter(|title| !title.is_empty()))
    }

    pub fn navigate(&self, url: &JsValue) -> Done {
        self.reach("goto", "this.goto")?;
        self.goto(url)
    }

    pub fn get_state(&self) -> Result<BrowserPageState, BrowserClientError> {
        let command = plain_command("getState");
        let result = (self.run)(&command)?;
        expect_payload(&command, &result, result.state.clone(), "state")
    }

    /// Like Playwright's `Page.setViewportSize`, with the bounds of the built-in free size.
    pub fn set_viewport_size(&self, viewport_size: &JsValue) -> Done {
        validate_viewport_size(viewport_size)?;
        self.action(plain_command("browserViewportSet").spread(viewport_size))?;
        *locked(&self.viewport_size) = JsValue::object([]).spread(viewport_size);
        Ok(())
    }

    /// Like Playwright's `Page.viewportSize`: the size that this tab object has seen last, or null.
    pub fn viewport_size(&self) -> JsValue {
        locked(&self.viewport_size).clone()
    }

    pub fn screenshot(&self, options: &JsValue) -> Result<Vec<u8>, BrowserClientError> {
        let command = plain_command("screenshot").spread(options);
        let result = (self.run)(&command)?;
        let image = expect_payload(&command, &result, result.image.clone(), "image")?;
        Ok(base64_to_bytes(&image.base64))
    }

    pub fn back(&self) -> Done {
        self.action(plain_command("back"))
    }

    pub fn forward(&self) -> Done {
        self.action(plain_command("forward"))
    }

    pub fn reload(&self) -> Done {
        self.action(plain_command("reload"))
    }

    pub fn snapshot(&self, options: &JsValue) -> Result<BrowserSnapshot, BrowserClientError> {
        let command = plain_command("snapshot").spread(options);
        let result = (self.run)(&command)?;
        expect_payload(&command, &result, result.snapshot.clone(), "snapshot")
    }

    pub fn click(&self, target: &JsValue, options: &JsValue) -> Done {
        self.action(click_command(target, options)?)
    }

    pub fn type_(&self, text: &JsValue, options: &JsValue) -> Done {
        self.action(type_command(text, options))
    }

    pub fn press(&self, key: &JsValue, options: &JsValue) -> Done {
        self.action(press_command(key, options))
    }

    pub fn scroll(&self, options: &JsValue) -> Done {
        self.action(plain_command("scroll").spread(options))
    }

    pub fn hover(&self, target: &JsValue) -> Done {
        self.action(hover_command(target)?)
    }

    pub fn select(&self, ref_: &JsValue, values: &JsValue) -> Done {
        self.action(select_command(ref_, values))
    }

    /// `checked` is true when it is undefined.
    pub fn check(&self, ref_: &JsValue, checked: &JsValue) -> Done {
        self.action(check_command(ref_, checked))
    }

    pub fn drag(&self, from: &JsValue, to: &JsValue, options: &JsValue) -> Done {
        self.action(drag_command(from, to, options))
    }

    pub fn close(&self) -> Done {
        self.action(plain_command("close"))
    }

    pub fn finalize(&self, options: &JsValue) -> Done {
        let deliverable = JsValue::object([("deliverable", options.get("deliverable"))]);
        self.action(plain_command("finalize").spread(&deliverable))
    }

    pub fn mark_deliverable(&self) -> Done {
        let id = JsValue::object([("tabId", self.shown_id())]);
        self.action(plain_command("markDeliverable").spread(&id))
    }

    pub fn mark_handoff(&self) -> Done {
        let id = JsValue::object([("tabId", self.shown_id())]);
        self.action(plain_command("markHandoff").spread(&id))
    }

    pub fn element_info(
        &self,
        x: &JsValue,
        y: &JsValue,
    ) -> Result<Option<BrowserSnapshotElement>, BrowserClientError> {
        Ok(self.sent(&element_info_command(x, y))?.element)
    }

    pub fn evaluate(&self, expression_or_fn: &JsValue) -> Result<JsValue, BrowserClientError> {
        let result = self.sent(&evaluate_command(expression_or_fn))?;
        Ok(result.value.into())
    }

    pub fn get_dialog(&self) -> Result<Option<BrowserDialog>, BrowserClientError> {
        match self.sent(&plain_command("getDialog"))?.dialog {
            Maybe::Value(dialog) => Ok(Some(dialog)),
            Maybe::Null | Maybe::Absent => Ok(None),
        }
    }

    pub fn get_js_dialog(self: &Arc<Self>) -> Result<Option<JsDialog>, BrowserClientError> {
        self.reach("getDialog", "this.getDialog")?;
        let Some(dialog) = self.get_dialog()? else {
            return Ok(None);
        };
        let tab = self.clone();
        let respond: Respond = Arc::new(move |accept, prompt_text| {
            tab.reach("handleDialog", "this.handleDialog")?;
            tab.handle_dialog(accept, prompt_text)
        });
        let wrap = self.wrap.clone();
        Ok(Some(create_js_dialog(
            dialog.type_,
            DialogBase { respond, wrap },
        )))
    }

    pub fn handle_dialog(&self, accept: &JsValue, prompt_text: &JsValue) -> Done {
        self.action(handle_dialog_command(accept, prompt_text))
    }

    /// A new object at each reading, as in the original.
    pub fn cua(self: &Arc<Self>) -> CuaTab {
        CuaTab { tab: self.clone() }
    }

    /// A new object at each reading, as in the original.
    pub fn dom_cua(self: &Arc<Self>) -> DomCuaTab {
        DomCuaTab { tab: self.clone() }
    }
}

fn not_a_function(written: &str) -> BrowserClientError {
    BrowserClientError::type_error(format!("{written} is not a function"))
}

fn cua_button(button: &JsValue) -> Result<JsValue, BrowserClientError> {
    match button {
        JsValue::Undefined => Ok("left".into()),
        JsValue::Number(1.0) => Ok("left".into()),
        JsValue::Number(2.0) => Ok("middle".into()),
        JsValue::Number(3.0) => Ok("right".into()),
        button => Err(BrowserClientError::new(format!(
            "Unsupported CUA mouse button: {}",
            button.to_text()
        ))),
    }
}

/// The keys among `keys` that are modifiers, as the member `modifiers`; without one no member.
fn cua_modifiers(keys: &JsValue) -> Result<JsValue, BrowserClientError> {
    const MODIFIERS: [&str; 5] = ["Alt", "Control", "ControlOrMeta", "Meta", "Shift"];
    let keys = match keys {
        JsValue::Undefined => return Ok(JsValue::object([])),
        JsValue::Array(keys) => keys,
        keys => {
            keys.read("filter")?;
            return Err(not_a_function("keys.filter"));
        }
    };
    let is_modifier =
        |key: &&JsValue| matches!(key, JsValue::String(key) if MODIFIERS.contains(&key.as_str()));
    let modifiers: Vec<_> = keys.iter().filter(is_modifier).cloned().collect();
    if modifiers.is_empty() {
        return Ok(JsValue::object([]));
    }
    Ok(JsValue::object([("modifiers", JsValue::Array(modifiers))]))
}

/// A command at a point of the page.
fn at_point(method: &str, options: &JsValue) -> JsValue {
    JsValue::object([
        ("method", method.into()),
        ("x", options.get("x")),
        ("y", options.get("y")),
    ])
}

/// `tab.cua`: the mouse and the keyboard by coordinates.
#[derive(Clone)]
pub struct CuaTab {
    tab: Arc<Tab>,
}

impl CuaTab {
    pub const NAME: &'static str = "CUAAPI";

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        wrapped_shows(self.tab.wrap.as_ref(), Self::NAME, property)
    }

    pub fn click(&self, options: &JsValue) -> Done {
        taken_apart(options, "x", None)?;
        let modifiers = cua_modifiers(&options.get("keypress"))?;
        let button = cua_button(&options.get("button"))?;
        let command = at_point("click", options).spread(&JsValue::object([("button", button)]));
        self.tab.action(command.spread(&modifiers))
    }

    pub fn double_click(&self, options: &JsValue) -> Done {
        taken_apart(options, "x", None)?;
        let modifiers = cua_modifiers(&options.get("keypress"))?;
        let double = JsValue::object([("doubleClick", true.into())]);
        let command = at_point("click", options).spread(&double);
        self.tab.action(command.spread(&modifiers))
    }

    pub fn download_media(&self, options: &JsValue) -> Done {
        taken_apart(options, "x", None)?;
        self.tab.action(at_point("click", options))
    }

    pub fn drag(&self, options: &JsValue) -> Done {
        taken_apart(options, "keys", None)?;
        let path = options.get("path");
        let is_empty = match &path {
            JsValue::Array(path) => path.is_empty(),
            JsValue::String(path) => path.is_empty(),
            path => matches!(path.read("length")?, JsValue::Number(0.0)),
        };
        if is_empty {
            return Err(BrowserClientError::new(
                "cua.drag requires a non-empty path",
            ));
        }
        let modifiers = cua_modifiers(&options.get("keys"))?;
        let command = JsValue::object([("method", "cuaDrag".into()), ("path", path)]);
        self.tab.action(command.spread(&modifiers))
    }

    pub fn keypress(&self, options: &JsValue) -> Done {
        self.tab.keypress(options)
    }

    pub fn move_(&self, options: &JsValue) -> Done {
        taken_apart(options, "x", None)?;
        let modifiers = cua_modifiers(&options.get("keys"))?;
        let command = at_point("hover", options);
        self.tab.action(command.spread(&modifiers))
    }

    pub fn scroll(&self, options: &JsValue) -> Done {
        taken_apart(options, "x", None)?;
        let modifiers = cua_modifiers(&options.get("keypress"))?;
        let distance = JsValue::object([
            ("scrollX", options.get("scrollX")),
            ("scrollY", options.get("scrollY")),
        ]);
        let command = at_point("cuaScroll", options).spread(&distance);
        self.tab.action(command.spread(&modifiers))
    }

    pub fn type_(&self, options: &JsValue) -> Done {
        self.tab.type_text(options)
    }
}

/// `tab.dom_cua`: the mouse and the keyboard by the nodes of the visible page.
#[derive(Clone)]
pub struct DomCuaTab {
    tab: Arc<Tab>,
}

impl DomCuaTab {
    pub const NAME: &'static str = "DomCUAAPI";

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        wrapped_shows(self.tab.wrap.as_ref(), Self::NAME, property)
    }

    /// A click on the node `node_id`.
    fn on_node(&self, options: &JsValue) -> Result<JsValue, BrowserClientError> {
        taken_apart(options, "node_id", None)?;
        Ok(JsValue::object([
            ("method", "click".into()),
            ("ref", options.get("node_id")),
        ]))
    }

    pub fn get_visible_dom(&self) -> Result<BrowserSnapshot, BrowserClientError> {
        self.tab.reach("snapshot", "this.snapshot")?;
        self.tab.snapshot(&JsValue::Undefined)
    }

    pub fn click(&self, options: &JsValue) -> Done {
        self.tab.action(self.on_node(options)?)
    }

    pub fn double_click(&self, options: &JsValue) -> Done {
        let double = JsValue::object([("doubleClick", true.into())]);
        self.tab.action(self.on_node(options)?.spread(&double))
    }

    pub fn download_media(&self, options: &JsValue) -> Done {
        self.tab.action(self.on_node(options)?)
    }

    pub fn type_(&self, options: &JsValue) -> Done {
        self.tab.type_text(options)
    }

    pub fn scroll(&self, options: &JsValue) -> Done {
        taken_apart(options, "node_id", None)?;
        self.tab.action(JsValue::object([
            ("method", "domCuaScroll".into()),
            ("nodeId", options.get("node_id")),
            ("scrollX", options.get("x")),
            ("scrollY", options.get("y")),
        ]))
    }

    pub fn keypress(&self, options: &JsValue) -> Done {
        self.tab.keypress(options)
    }
}

/// The two members that `cua` and `dom_cua` have alike.
impl Tab {
    fn keypress(&self, options: &JsValue) -> Done {
        taken_apart(options, "keys", None)?;
        let keys = JsValue::object([("keys", options.get("keys"))]);
        self.action(plain_command("cuaKeypress").spread(&keys))
    }

    fn type_text(&self, options: &JsValue) -> Done {
        taken_apart(options, "text", None)?;
        let text = JsValue::object([("text", options.get("text"))]);
        self.action(plain_command("type").spread(&text))
    }
}

/// What a browser puts around the tabs that it hands out.
type WrapTab = Arc<dyn Fn(Tab) -> Arc<Tab> + Send + Sync>;

/// One entry of `browser.tabs.list()`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct BrowserTabInfo {
    pub id: String,
    pub viewport: BrowserViewportSize,
    /// There only when it is true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// The error of a browser or a tab that is not there; the command that it names is `list`.
fn unavailable(message: String) -> BrowserClientError {
    let result = BrowserCommandResult {
        ok: false,
        state: None,
        snapshot: None,
        image: None,
        tabs: None,
        user_tabs: None,
        tab: None,
        value: Maybe::Absent,
        element: None,
        dialog: Maybe::Absent,
        recording: None,
        error: Some(BrowserResultError {
            code: BrowserErrorCode::BackendUnavailable,
            message,
            side_effect: None,
        }),
        meta: None,
        elapsed_ms: 0,
    };
    BrowserCommandError::new(&plain_command("list"), result, "backend_unavailable").into()
}

/// How a browser makes its tabs: `browser.tabs` and `browser.user` each hold one.
struct TabMaker {
    execute: BrowserExecuteFn,
    wrap_tab: WrapTab,
    capabilities: Vec<BrowserCapabilityInfo>,
    read_capability_documentation: ReadCapabilityDocumentation,
}

impl TabMaker {
    fn tab(&self, summary: &BrowserTabSummary) -> Arc<Tab> {
        (self.wrap_tab)(Tab::new(
            self.execute.clone(),
            summary.tab_id.as_str().into(),
            Some(summary),
            self.capabilities.clone(),
            self.read_capability_documentation.clone(),
        ))
    }

    /// Sends a command whose answer is a tab.
    fn tab_of(&self, command: &JsValue) -> Result<Arc<Tab>, BrowserClientError> {
        let result = (self.execute)(command)?;
        let summary = expect_payload(command, &result, result.tab.clone(), "tab")?;
        Ok(self.tab(&summary))
    }
}

/// Whether the proxy around an object of a browser hides a name; one that the manifest does not have
/// is not hidden there.
fn hidden_by(policy: &SharedPolicy, class: &str, property: &str) -> bool {
    locked(policy).is_hidden(class, property, false)
}

/// The tabs of a browser that belong to the agent.
pub struct BrowserTabs {
    maker: TabMaker,
    policy: SharedPolicy,
}

impl BrowserTabs {
    pub const NAME: &'static str = "Tabs";

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        own_members(Self::NAME).contains(&property) && !self.hides(property)
    }

    fn hides(&self, property: &str) -> bool {
        hidden_by(&self.policy, Self::NAME, property)
    }

    fn summaries(&self) -> Result<Vec<BrowserTabSummary>, BrowserClientError> {
        let command = plain_command("list");
        let result = expect_ok(&command, (self.maker.execute)(&command)?)?;
        Ok(result.tabs.unwrap_or_default())
    }

    fn activate(&self, tab_id: &str) -> Result<Arc<Tab>, BrowserClientError> {
        let id = JsValue::object([("tabId", tab_id.into())]);
        self.maker.tab_of(&plain_command("activateTab").spread(&id))
    }

    pub fn list(&self) -> Result<Vec<BrowserTabInfo>, BrowserClientError> {
        let info = |summary: BrowserTabSummary| BrowserTabInfo {
            id: summary.tab_id,
            viewport: summary.viewport,
            active: summary.active.filter(|active| *active),
            title: Some(summary.title).filter(|title| !title.is_empty()),
            url: Some(summary.url).filter(|url| !url.is_empty()),
        };
        Ok(self.summaries()?.into_iter().map(info).collect())
    }

    /// The tab that is active, else the last one.
    pub fn selected(&self) -> Result<Option<Arc<Tab>>, BrowserClientError> {
        let summaries = self.summaries()?;
        let active = summaries.iter().find(|tab| tab.active == Some(true));
        let selected = active.or(summaries.last());
        Ok(selected.map(|summary| self.maker.tab(summary)))
    }

    /// The tab of an id, which is brought to the front.
    pub fn get(&self, tab_id: &JsValue) -> Result<Arc<Tab>, BrowserClientError> {
        let summaries = self.summaries()?;
        match summaries.iter().find(|tab| is_text(tab_id, &tab.tab_id)) {
            Some(summary) => self.activate(&summary.tab_id),
            None => Err(unavailable(format!(
                "Browser tab '{}' is unavailable",
                tab_id.to_text()
            ))),
        }
    }

    /// `tabs.new()`.
    pub fn new_tab(&self) -> Result<Arc<Tab>, BrowserClientError> {
        self.maker.tab_of(&plain_command("newTab"))
    }

    /// The way of `open(url)` to a tab that is there already: a tab of the agent whose address
    /// matches is brought to the front (`activateTab`, the user sees it at once) and given; without
    /// a match there is none. A `list` or an activation that fails is the caller's error: `open`
    /// takes a new tab then, so that the reuse never stops a task.
    pub fn reuse(&self, url: &JsValue) -> Result<Option<Arc<Tab>>, BrowserClientError> {
        let summaries = self.summaries()?;
        let matched = select_tab_for_url(&url.to_text(), &summaries)?;
        matched.map(|tab| self.activate(&tab.tab_id)).transpose()
    }

    /// Ends the work on the tabs; `options.keep` names those that stay, each by its id or by an
    /// object with the member `id`.
    pub fn finalize(&self, options: &JsValue) -> Done {
        let keep = match options {
            JsValue::Undefined => JsValue::Undefined,
            options => options.read("keep")?,
        };
        let entries = match keep {
            JsValue::Undefined | JsValue::Null => Vec::new(),
            JsValue::Array(entries) => entries,
            _ => return Err(not_a_function("(options.keep ?? []).map")),
        };
        let kept = |entry: JsValue| {
            taken_apart(&entry, "tab", None)?;
            let tab = entry.get("tab");
            Ok(JsValue::object([
                ("tabId", id_of(&tab)?),
                ("status", entry.get("status")),
            ]))
        };
        let keep = entries.into_iter().map(kept);
        let keep = keep.collect::<Result<Vec<_>, BrowserClientError>>()?;
        let keep = JsValue::object([("keep", JsValue::Array(keep))]);
        let command = plain_command("finalizeTabs").spread(&keep);
        expect_ok(&command, (self.maker.execute)(&command)?).map(drop)
    }
}

/// `typeof tab === "string" ? tab : tab.id`.
fn id_of(tab: &JsValue) -> Result<JsValue, BrowserClientError> {
    match tab {
        JsValue::String(_) => Ok(tab.clone()),
        tab => tab.read("id"),
    }
}

/// The tabs that the user has open in their own browser.
pub struct BrowserUser {
    maker: TabMaker,
    policy: SharedPolicy,
}

impl BrowserUser {
    pub const NAME: &'static str = "BrowserUser";

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        own_members(Self::NAME).contains(&property)
            && !hidden_by(&self.policy, Self::NAME, property)
    }

    pub fn open_tabs(&self) -> Result<Vec<BrowserUserTabInfo>, BrowserClientError> {
        let command = plain_command("listUserTabs");
        let result = expect_ok(&command, (self.maker.execute)(&command)?)?;
        Ok(result.user_tabs.unwrap_or_default())
    }

    /// Takes over a tab of the user, given by its id or as an entry of [`Self::open_tabs`].
    pub fn claim_tab(&self, tab: &JsValue) -> Result<Arc<Tab>, BrowserClientError> {
        let id = JsValue::object([("tabId", id_of(tab)?)]);
        self.maker.tab_of(&plain_command("claimTab").spread(&id))
    }

    /// The built-in browser has no Chromium history, and its manifest hides this member. The method
    /// is there for a later extension backend with the same type of object, and never makes a
    /// history up.
    pub fn history(&self) -> BrowserClientError {
        BrowserClientError::new("Browser history is unavailable for the iab backend")
    }
}

/// The documentation for a browser: the whole, or one document by its name.
pub type ReadDocumentation = Arc<
    dyn Fn(Option<&str>, Option<&BrowserInfo>) -> Result<String, BrowserClientError> + Send + Sync,
>;

/// One browser. The object stays while the connection has the same generation.
pub struct Browser {
    pub tabs: Arc<BrowserTabs>,
    pub user: Arc<BrowserUser>,
    pub capabilities: BrowserCapabilityCollection,
    default_tab: Arc<Tab>,
    info: Arc<Mutex<BrowserInfo>>,
    execute: BrowserExecuteFn,
    policy: SharedPolicy,
    read_documentation: ReadDocumentation,
    /// The documentation of a capability, for the present state of the browser.
    capability_documentation: ReadCapabilityDocumentation,
}

impl Browser {
    pub const NAME: &'static str = "Browser";

    pub fn new(
        info: BrowserInfo,
        execute: BrowserTransportExecuteFn,
        read_documentation: ReadDocumentation,
        manifest: Arc<BrowserApiManifest>,
        assert_available: BrowserAvailabilityGuard,
    ) -> Browser {
        let policy = Arc::new(Mutex::new(BrowserApiPolicy::new(manifest, info.clone())));
        let tab_capabilities = info.capabilities.tab.clone().unwrap_or_default();
        let info = Arc::new(Mutex::new(info));

        let present = info.clone();
        let execute: BrowserExecuteFn = Arc::new(move |command| {
            let (id, generation) = {
                let info = locked(&present);
                (info.id.clone(), info.generation)
            };
            execute(&id, generation, command)
        });
        let (present, read) = (info.clone(), read_documentation.clone());
        let capability_documentation: ReadCapabilityDocumentation = Arc::new(move |name| {
            let info = locked(&present).clone();
            read(name, Some(&info))
        });
        let around = policy.clone();
        let wrap_tab: WrapTab =
            Arc::new(move |tab| tab.apply_playwright_policy(around.clone()).behind(&around));

        let present = info.clone();
        let capabilities = BrowserCapabilityCollection::new(
            Arc::new(move || {
                let info = locked(&present);
                info.capabilities.browser.clone().unwrap_or_default()
            }),
            capability_documentation.clone(),
            Some(execute.clone()),
            Some(assert_available),
        );
        let maker = || TabMaker {
            execute: execute.clone(),
            wrap_tab: wrap_tab.clone(),
            capabilities: tab_capabilities.clone(),
            read_capability_documentation: capability_documentation.clone(),
        };
        let default_tab = wrap_tab(Tab::new(
            execute.clone(),
            JsValue::Undefined,
            None,
            tab_capabilities.clone(),
            capability_documentation.clone(),
        ));
        Browser {
            tabs: Arc::new(BrowserTabs {
                maker: maker(),
                policy: policy.clone(),
            }),
            user: Arc::new(BrowserUser {
                maker: maker(),
                policy: policy.clone(),
            }),
            capabilities,
            default_tab,
            info,
            execute,
            policy,
            read_documentation,
            capability_documentation,
        }
    }

    fn hides(&self, property: &str) -> bool {
        hidden_by(&self.policy, Self::NAME, property)
    }

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        own_members(Self::NAME).contains(&property) && !self.hides(property)
    }

    /// `browser.tabs`, for a call of its member `member`, both read through their proxies.
    fn reach_tabs(&self, member: &str) -> Result<&BrowserTabs, BrowserClientError> {
        if self.hides("tabs") {
            JsValue::Undefined.read(member)?;
        }
        if self.tabs.hides(member) {
            return Err(not_a_function(&format!("browser.tabs.{member}")));
        }
        Ok(&self.tabs)
    }

    pub fn browser_id(&self) -> String {
        locked(&self.info).id.clone()
    }

    pub fn type_(&self) -> BrowserBackendType {
        locked(&self.info).type_
    }

    pub fn generation(&self) -> i64 {
        locked(&self.info).generation
    }

    /// Deprecated in the original, for older code: `browserId`, read through the proxy.
    pub fn id(&self) -> Option<String> {
        (!self.hides("browserId")).then(|| self.browser_id())
    }

    /// Deprecated in the original, for older code: `type`, read through the proxy.
    pub fn backend(&self) -> Option<BrowserBackendType> {
        (!self.hides("type")).then(|| self.type_())
    }

    /// `browser.default`: the tab that the browser takes by itself.
    pub fn default_tab(&self) -> &Arc<Tab> {
        &self.default_tab
    }

    pub fn documentation(&self) -> Result<String, BrowserClientError> {
        let info = locked(&self.info).clone();
        (self.read_documentation)(None, Some(&info))
    }

    pub fn name_session(&self, name: &JsValue) -> Done {
        let JsValue::String(text) = name else {
            name.read("trim")?;
            return Err(not_a_function("name.trim"));
        };
        // What `String.prototype.trim` takes off, unlike Rust: U+FEFF, and not U+0085.
        let is_space = |c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}');
        if text.chars().all(is_space) {
            return Err(BrowserClientError::new(
                "browser.nameSession requires a non-empty name",
            ));
        }
        let command = JsValue::object([("method", "nameSession".into()), ("name", name.clone())]);
        expect_ok(&command, self.execute_command(&command)?).map(drop)
    }

    /// Takes a new state of the same connection; the object stays the same.
    pub fn update_info(&self, info: BrowserInfo) {
        *locked(&self.info) = info.clone();
        locked(&self.policy).update_descriptor(info);
    }

    pub fn execute_command(&self, command: &JsValue) -> Sent {
        (self.execute)(command)
    }

    /// A tab by its id, without asking for it. The objects that it makes have no policy around them.
    pub fn create_tab(&self, tab_id: &JsValue) -> Arc<Tab> {
        let capabilities = locked(&self.info).capabilities.tab.clone();
        let documentation = self.capability_documentation.clone();
        Tab::new(
            self.execute.clone(),
            tab_id.clone(),
            None,
            capabilities.unwrap_or_default(),
            documentation,
        )
        .behind(&self.policy)
    }

    pub fn as_runtime_object(self: &Arc<Self>) -> Arc<Browser> {
        self.clone()
    }
}

/// `info.type`.
fn type_name(info: &BrowserInfo) -> &'static str {
    match info.type_ {
        BrowserBackendType::Iab => "iab",
        BrowserBackendType::Extension => "extension",
        BrowserBackendType::Cdp => "cdp",
    }
}

/// The options of [`BrowsersFacade::new`].
#[derive(Clone, Default)]
pub struct BrowsersFacadeOptions {
    pub documentation_root: Option<PathBuf>,
    pub assert_available: Option<BrowserAvailabilityGuard>,
}

/// `agent.browsers`: the client itself and, as far as [`Self::shows`] says, what the model holds.
pub struct BrowsersFacade {
    assert_available: BrowserAvailabilityGuard,
    transport: Arc<dyn BrowserClientTransport>,
    read_documentation: ReadDocumentation,
    manifest: Arc<BrowserApiManifest>,
    /// The known browsers by their ids.
    browsers: Mutex<std::collections::HashMap<String, Arc<Browser>>>,
    wrap: ObjectWrapper,
}

impl BrowsersFacade {
    pub const NAME: &'static str = "Browsers";

    pub fn new(
        transport: Arc<dyn BrowserClientTransport>,
        options: BrowsersFacadeOptions,
    ) -> BrowsersFacade {
        // A browser object is a persistent reference, and an old binding must fail once the kernel is
        // reset. So the guard goes around every call of the transport and of the documentation that a
        // persistent object makes, and is not asked at the start alone.
        let assert_available = options
            .assert_available
            .unwrap_or_else(|| Arc::new(|| Ok(())));
        let root = options.documentation_root;
        let manifest = load_browser_api_manifest(root.as_deref());
        let guard = assert_available.clone();
        let top_level = BrowserInfo {
            id: "browser-client".to_string(),
            generation: 0,
            type_: BrowserBackendType::Iab,
            name: "Browser client".to_string(),
            capabilities: BrowserBackendCapabilities::default(),
            api_support_overrides: None,
            metadata: None,
        };
        let policy = BrowserApiPolicy::new(manifest.clone(), top_level);
        BrowsersFacade {
            assert_available,
            transport,
            read_documentation: Arc::new(move |name, descriptor| {
                guard()?;
                load_browser_documentation(root.as_deref(), name, descriptor)
            }),
            manifest,
            browsers: Mutex::default(),
            wrap: policy_object_wrapper(Arc::new(Mutex::new(policy))),
        }
    }

    /// Whether the object shows a name to the model.
    pub fn shows(&self, property: &str) -> bool {
        wrapped_shows(Some(&self.wrap), Self::NAME, property)
    }

    fn list_available(&self) -> Result<Vec<BrowserInfo>, BrowserClientError> {
        (self.assert_available)()?;
        self.transport.list()
    }

    pub fn list(&self) -> Result<Vec<BrowserDescriptor>, BrowserClientError> {
        let descriptor = |info: BrowserInfo| BrowserDescriptor {
            id: info.id,
            type_: info.type_,
            name: info.name,
            capabilities: info.capabilities,
            api_support_overrides: info.api_support_overrides,
            metadata: info.metadata,
        };
        Ok(self.list_available()?.into_iter().map(descriptor).collect())
    }

    /// The browser of an id, else the first of a type.
    pub fn get(&self, id_or_type: &JsValue) -> Result<Arc<Browser>, BrowserClientError> {
        let infos = self.list_available()?;
        let by_id = infos.iter().find(|info| is_text(id_or_type, &info.id));
        let by_type = || {
            infos
                .iter()
                .find(|info| is_text(id_or_type, type_name(info)))
        };
        if let Some(info) = by_id.or_else(by_type) {
            return Ok(self.browser_for(info));
        }
        let asked = id_or_type.to_text();
        let mut message = format!("Browser backend '{asked}' is unavailable");
        let available = infos
            .iter()
            .map(|info| format!("{}:{}", type_name(info), info.id));
        let available = available.collect::<Vec<_>>().join(", ");
        if !available.is_empty() {
            message.push_str(&format!("; available: {available}"));
        }
        Err(unavailable(message))
    }

    /// The error for a client without a browser; the transport is asked once more, as in the
    /// original.
    fn no_browser(&self) -> Result<Arc<Browser>, BrowserClientError> {
        self.get(&"__no_browser_backend__".into())
    }

    pub fn get_default(&self) -> Result<Arc<Browser>, BrowserClientError> {
        match select_default_browser(&self.list_available()?) {
            Some(info) => Ok(self.browser_for(info)),
            None => self.no_browser(),
        }
    }

    /// The browser that suits an address: the one with a tab that matches it best.
    pub fn get_for_url(&self, url: &JsValue) -> Result<Arc<Browser>, BrowserClientError> {
        let infos = self.list_available()?;
        match infos.as_slice() {
            [] => return self.no_browser(),
            [info] => return Ok(self.browser_for(info)),
            _ => {}
        }
        let browsers = infos
            .iter()
            .map(|info| (info.id.clone(), self.browser_for(info)));
        let addresses = |(id, browser): (String, Arc<Browser>)| {
            let tabs = browser.reach_tabs("list").and_then(BrowserTabs::list);
            // A browser that does not answer counts as one without tabs.
            let tabs = tabs.unwrap_or_default();
            let urls = tabs.into_iter().filter_map(|tab| tab.url).collect();
            (id, urls)
        };
        let tabs_by_browser_id: BrowserTabsByBrowserId =
            par_map(browsers.collect(), infos.len(), addresses)
                .into_iter()
                .collect();
        let info = select_browser_for_url(&infos, &url.to_text(), &tabs_by_browser_id)?;
        Ok(self.browser_for(info))
    }

    /// Opens an address in the browser that is taken by default.
    pub fn open(&self, url: &JsValue, options: &JsValue) -> Result<Arc<Tab>, BrowserClientError> {
        let browser = self.get_default()?;
        let reuse = match options {
            JsValue::Undefined => JsValue::Undefined,
            options if url.is_truthy() => options.read("reuseTab")?,
            _ => JsValue::Undefined,
        };
        if url.is_truthy() && !matches!(reuse, JsValue::Bool(false)) {
            // Known problem: the model opens a new tab at every `open()`, and after the task the
            // built-in browser is full of tabs. By default a tab of the agent with this address is
            // taken again (`tabs.list` has the tabs of this scope alone, never one of the user's):
            // it comes to the front and is loaded anew in place. Any failure on this way gives a new
            // tab. For tabs side by side the model passes `reuseTab: false`.
            let reusable = browser.reach_tabs("reuse")?.reuse(url).unwrap_or_default();
            if let Some(reusable) = reusable {
                reusable.reach("goto", "reusable.goto")?;
                reusable.goto(url)?;
                return Ok(reusable);
            }
        }
        let tab = browser.reach_tabs("new")?.new_tab()?;
        if url.is_truthy() {
            tab.reach("goto", "tab.goto")?;
            tab.goto(url)?;
        }
        Ok(tab)
    }

    /// The tab that is selected in the default browser, else a new one.
    pub fn current(&self) -> Result<Arc<Tab>, BrowserClientError> {
        let browser = self.get_default()?;
        match browser.reach_tabs("selected")?.selected()? {
            Some(tab) => Ok(tab),
            None => browser.reach_tabs("new")?.new_tab(),
        }
    }

    pub fn list_tabs(&self) -> Result<Vec<Arc<Tab>>, BrowserClientError> {
        let browser = self.get_default()?;
        // This older member lists bindings alone and must not call `tabs.get()` for each: `get`
        // brings a tab to the front, so the calls would take the active tab from one another.
        let tabs = browser.reach_tabs("list")?.list()?;
        let tab = |tab: BrowserTabInfo| browser.create_tab(&tab.id.as_str().into());
        Ok(tabs.into_iter().map(tab).collect())
    }

    /// A tab by its id, for older code. The browser is chosen now, beside the caller, and stays: a
    /// choice at each command could send the same tab id to another connection once a backend goes or
    /// comes. An error of the choice is the error of each command.
    pub fn tab(self: &Arc<Self>, tab_id: &JsValue) -> Arc<Tab> {
        let client = self.clone();
        let choice = zc_rt::registry::spawn("browser of a tab", move || client.get_default());
        let choice = Mutex::new(Some(choice));
        let chosen = std::sync::OnceLock::new();
        let execute: BrowserExecuteFn = Arc::new(move |command| {
            let browser: &Result<Arc<Browser>, BrowserClientError> = chosen.get_or_init(|| {
                let choice = locked(&choice).take();
                let made = choice.and_then(|choice| choice.join().ok());
                made.unwrap_or_else(|| Err(BrowserClientError::new("The browser was not chosen")))
            });
            browser.clone()?.execute_command(command)
        });
        let no_documentation: ReadCapabilityDocumentation = Arc::new(|_| Ok(String::new()));
        Arc::new(Tab::new(
            execute,
            tab_id.clone(),
            None,
            Vec::new(),
            no_documentation,
        ))
    }

    pub fn documentation(&self, name: Option<&str>) -> Result<String, BrowserClientError> {
        (self.read_documentation)(name, None)
    }

    /// The object of a browser: the known one while its generation is the same, else a new one.
    fn browser_for(&self, info: &BrowserInfo) -> Arc<Browser> {
        let mut browsers = locked(&self.browsers);
        if let Some(known) = browsers.get(&info.id)
            && known.generation() == info.generation
        {
            known.update_info(info.clone());
            return known.clone();
        }
        let (transport, guard) = (self.transport.clone(), self.assert_available.clone());
        let execute: BrowserTransportExecuteFn = Arc::new(move |id, generation, command| {
            guard()?;
            transport.execute(id, generation, command)
        });
        let browser = Arc::new(Browser::new(
            info.clone(),
            execute,
            self.read_documentation.clone(),
            self.manifest.clone(),
            self.assert_available.clone(),
        ));
        browsers.insert(info.id.clone(), browser.clone());
        browser
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use crate::browser_client::playwright::PlaywrightLocator;

    use super::*;

    /// lanes/t18/browser_facade_probe.mjs gives the three records and describes their form.
    const SHOWN: &str = include_str!("../../../../lanes/t18/browser_facade_probe.out");
    /// The bodies of the members that the policy hides, called on the client itself.
    const HIDDEN: &str = include_str!("../../../../lanes/t18/browser_facade_hidden_probe.out");
    /// Members that call a member which the policy hides.
    const INNER: &str = include_str!("../../../../lanes/t18/browser_facade_inner_probe.out");

    fn rows(record: &str, kind: &str) -> Vec<Value> {
        let rows = record.lines().map(serde_json::from_str);
        let rows = rows.collect::<Result<Vec<Value>, _>>().unwrap();
        rows.into_iter().filter(|row| row["kind"] == kind).collect()
    }

    /// What a step gives. A field of an object is that object with the name of the field.
    #[derive(Clone)]
    enum Given {
        Plain(JsValue),
        Bytes(Vec<u8>),
        List(Vec<Given>),
        Api(Arc<BrowsersFacade>),
        Browser(Arc<Browser>),
        BrowserCapabilities(Arc<Browser>),
        Tabs(Arc<BrowserTabs>),
        User(Arc<BrowserUser>),
        Tab(Arc<Tab>),
        TabCapabilities(Arc<Tab>),
        Raw(Arc<Tab>),
        Recording(Arc<Tab>),
        Playwright(Arc<Tab>),
        Locator(PlaywrightLocator),
        Capability(AnyBrowserCapability),
        Dialog(JsDialog),
        Cua(CuaTab),
        DomCua(DomCuaTab),
    }

    type Outcome = Result<Given, BrowserClientError>;

    fn undefined() -> Given {
        Given::Plain(JsValue::Undefined)
    }

    fn done(result: Done) -> Outcome {
        result.map(|()| undefined())
    }

    /// A value of a type of the contract.
    fn plain<T: serde::Serialize>(result: Result<T, BrowserClientError>) -> Outcome {
        result.map(|value| Given::Plain(JsValue::from(json!(value))))
    }

    /// The same where none is undefined.
    fn maybe<T: serde::Serialize>(result: Result<Option<T>, BrowserClientError>) -> Outcome {
        match result? {
            Some(value) => plain(Ok(value)),
            None => Ok(undefined()),
        }
    }

    fn tab(result: Result<Arc<Tab>, BrowserClientError>) -> Outcome {
        result.map(Given::Tab)
    }

    fn encode(value: &JsValue) -> Value {
        match value {
            JsValue::Undefined => json!({ "$undefined": true }),
            JsValue::Number(value) if !value.is_finite() => {
                json!({ "$number": zc_json::number::to_js_string(*value) })
            }
            JsValue::String(text) if zc_json::utf16::len(text) > 300 => {
                let start: String = text.chars().take(60).collect();
                json!({ "$text": [zc_json::utf16::len(text), start] })
            }
            JsValue::Function(source) => json!({ "$function": source }),
            JsValue::Array(values) => values.iter().map(encode).collect(),
            JsValue::Object(members) => {
                let members = members.iter().map(|(key, one)| (key.clone(), encode(one)));
                Value::Object(zc_json::stringify::js_ordered(members.collect()))
            }
            value => value.to_json().unwrap_or(Value::Null),
        }
    }

    /// An argument of a step. A tab goes over as an object with its id.
    fn decode(value: &Value, made: &[Given]) -> JsValue {
        if let Value::Array(values) = value {
            return JsValue::Array(values.iter().map(|one| decode(one, made)).collect());
        }
        let Value::Object(members) = value else {
            return value.clone().into();
        };
        match members.iter().next().map(|(key, one)| (key.as_str(), one)) {
            Some(("$undefined", _)) => JsValue::Undefined,
            Some(("$number", text)) => text.as_str().unwrap().parse::<f64>().unwrap().into(),
            Some(("$function", text)) => JsValue::Function(text.as_str().unwrap().to_string()),
            Some(("$object", step)) => match &made[step.as_u64().unwrap() as usize] {
                Given::Tab(tab) => JsValue::object([("id", tab.id())]),
                _ => panic!("no tab"),
            },
            _ => {
                let members = members.iter();
                JsValue::Object(
                    members
                        .map(|(key, one)| (key.clone(), decode(one, made)))
                        .collect(),
                )
            }
        }
    }

    /// The scripted transport.
    struct Script {
        infos: Vec<Value>,
        answers: Map<String, Value>,
        state: Mutex<(Vec<Value>, HashMap<String, usize>)>,
        closed: Mutex<bool>,
    }

    impl Script {
        /// Logs a call and gives the next of its answers; the last one stays.
        fn next(
            &self,
            log: Value,
            key: &str,
            answers: &[Value],
        ) -> Result<Value, BrowserClientError> {
            let mut state = locked(&self.state);
            state.0.push(log);
            let count = state.1.entry(key.to_string()).or_default();
            *count += 1;
            let answer = &answers[(*count - 1).min(answers.len() - 1)];
            match answer.get("$throws") {
                Some(message) => Err(BrowserClientError::new(message.as_str().unwrap())),
                None => Ok(answer.clone()),
            }
        }

        fn take_log(&self) -> Vec<Value> {
            std::mem::take(&mut locked(&self.state).0)
        }
    }

    impl BrowserClientTransport for Script {
        fn list(&self) -> Result<Vec<BrowserInfo>, BrowserClientError> {
            let infos = self.next(json!(["list"]), "the transport's list", &self.infos)?;
            Ok(serde_json::from_value(infos).unwrap())
        }

        fn execute(&self, id: &str, generation: i64, command: &JsValue) -> Sent {
            let method = command.get("method").to_text();
            let keys = [format!("{id} {method}"), method];
            let key = keys.iter().find(|key| self.answers.contains_key(*key));
            let log = json!(["execute", id, generation, encode(command)]);
            let good = json!([{ "ok": true, "elapsedMs": 0 }]);
            let answers = key.map_or(&good, |key| &self.answers[key]);
            let key = key.unwrap_or(&keys[1]);
            let answer = self.next(log, key, answers.as_array().unwrap())?;
            Ok(serde_json::from_value(answer).unwrap())
        }
    }

    fn client(infos: &Value, answers: &Value) -> (Arc<Script>, Arc<BrowsersFacade>) {
        let script = Arc::new(Script {
            infos: infos.as_array().unwrap().clone(),
            answers: answers.as_object().unwrap().clone(),
            state: Mutex::default(),
            closed: Mutex::new(false),
        });
        let asked = script.clone();
        let options = BrowsersFacadeOptions {
            documentation_root: None,
            assert_available: Some(Arc::new(move || match *locked(&asked.closed) {
                true => Err(BrowserClientError::new("The browser client is closed")),
                false => Ok(()),
            })),
        };
        let api = Arc::new(BrowsersFacade::new(script.clone(), options));
        (script, api)
    }

    impl Given {
        /// The class, as the record names it.
        fn class(&self) -> &'static str {
            match self {
                Given::Plain(_) | Given::Bytes(_) | Given::List(_) => "",
                Given::Api(_) => BrowsersFacade::NAME,
                Given::Browser(_) => Browser::NAME,
                Given::BrowserCapabilities(_) | Given::TabCapabilities(_) => {
                    "BrowserCapabilityCollection"
                }
                Given::Tabs(_) => BrowserTabs::NAME,
                Given::User(_) => BrowserUser::NAME,
                Given::Tab(_) => Tab::NAME,
                Given::Raw(_) => "RawTab",
                Given::Recording(_) => BrowserRecordingAPI::NAME,
                Given::Playwright(_) => PlaywrightAPI::NAME,
                Given::Locator(_) => PlaywrightLocator::NAME,
                Given::Capability(AnyBrowserCapability::Plain(_)) => "BrowserCapability",
                Given::Capability(AnyBrowserCapability::Visibility(_)) => {
                    "VisibilityBrowserCapability"
                }
                Given::Dialog(JsDialog::Alert(_)) => AlertDialog::NAME,
                Given::Dialog(JsDialog::Confirm(_)) => ConfirmDialog::NAME,
                Given::Dialog(JsDialog::Prompt(_)) => PromptDialog::NAME,
                Given::Dialog(JsDialog::BeforeUnload(_)) => BeforeUnloadDialog::NAME,
                Given::Cua(_) => CuaTab::NAME,
                Given::DomCua(_) => DomCuaTab::NAME,
            }
        }

        fn shows(&self, name: &str) -> bool {
            match self {
                Given::Plain(_) | Given::Bytes(_) | Given::List(_) => false,
                Given::Api(api) => api.shows(name),
                Given::Browser(browser) => browser.shows(name),
                Given::Tabs(tabs) => tabs.shows(name),
                Given::User(user) => user.shows(name),
                Given::Tab(tab) => tab.shows(name),
                Given::Recording(tab) => tab.recording.shows(name),
                Given::Playwright(tab) => tab.playwright.shows(name),
                Given::Locator(locator) => locator.shows(name),
                Given::Dialog(JsDialog::Alert(dialog)) => dialog.shows(name),
                Given::Dialog(JsDialog::Confirm(dialog)) => dialog.shows(name),
                Given::Dialog(JsDialog::Prompt(dialog)) => dialog.shows(name),
                Given::Dialog(JsDialog::BeforeUnload(dialog)) => dialog.shows(name),
                Given::Cua(cua) => cua.shows(name),
                Given::DomCua(cua) => cua.shows(name),
                // These have no proxy.
                Given::BrowserCapabilities(_)
                | Given::TabCapabilities(_)
                | Given::Raw(_)
                | Given::Capability(_) => true,
            }
        }

        /// What tells one persistent object from another; none for an object that is new each time.
        fn identity(&self) -> Option<usize> {
            fn of<T>(object: &T) -> Option<usize> {
                Some(std::ptr::from_ref(object).addr())
            }
            match self {
                Given::Browser(browser) => of(&browser.default_tab),
                Given::BrowserCapabilities(browser) => of(&browser.capabilities),
                Given::Tabs(tabs) => of(&tabs.maker),
                Given::User(user) => of(&user.maker),
                Given::Tab(tab) => of(&tab.viewport_size),
                Given::TabCapabilities(tab) => of(&tab.capabilities),
                Given::Raw(tab) => of(&tab.raw),
                Given::Recording(tab) => of(&tab.recording),
                Given::Playwright(tab) => of(&tab.playwright),
                _ => None,
            }
        }

        fn fields(&self) -> Value {
            let shown = |name: &str, value: Value| match self.shows(name) {
                true => value,
                false => encode(&JsValue::Undefined),
            };
            let or_undefined =
                |value: Option<Value>| value.unwrap_or_else(|| encode(&JsValue::Undefined));
            let capability =
                |one: &BrowserCapability| json!({ "id": one.id, "description": one.description });
            match self {
                Given::Browser(one) => json!({
                    "browserId": shown("browserId", json!(one.browser_id())),
                    "type": shown("type", json!(one.type_())),
                    "generation": one.generation(),
                    "id": or_undefined(one.id().map(Value::from)),
                    "backend": or_undefined(one.backend().map(|type_| json!(type_))),
                }),
                Given::Tab(tab) => json!({
                    "id": shown("id", encode(&tab.id())),
                    "viewport": encode(&tab.viewport_size()),
                }),
                Given::Capability(AnyBrowserCapability::Plain(one)) => capability(one),
                Given::Capability(AnyBrowserCapability::Visibility(one)) => {
                    capability(&one.capability)
                }
                Given::Dialog(dialog) => json!({ "type": shown("type", json!(type_of(dialog))) }),
                _ => json!({}),
            }
        }
    }

    fn type_of(dialog: &JsDialog) -> BrowserDialogType {
        match dialog {
            JsDialog::Alert(_) => AlertDialog::TYPE,
            JsDialog::Confirm(_) => ConfirmDialog::TYPE,
            JsDialog::Prompt(_) => PromptDialog::TYPE,
            JsDialog::BeforeUnload(_) => BeforeUnloadDialog::TYPE,
        }
    }

    fn get(on: &Given, name: &str) -> Given {
        match (on, name) {
            (on, name) if !on.shows(name) => undefined(),
            (Given::Browser(browser), "default") => Given::Tab(browser.default_tab().clone()),
            (Given::Browser(browser), "tabs") => Given::Tabs(browser.tabs.clone()),
            (Given::Browser(browser), "user") => Given::User(browser.user.clone()),
            (Given::Browser(browser), "capabilities") => {
                Given::BrowserCapabilities(browser.clone())
            }
            (Given::Browser(browser), "id") => maybe(Ok(browser.id())).ok().unwrap(),
            (Given::Browser(browser), "backend") => maybe(Ok(browser.backend())).ok().unwrap(),
            (Given::Tab(tab), "id") => Given::Plain(tab.id()),
            (Given::Tab(tab), "cua") => Given::Cua(tab.cua()),
            (Given::Tab(tab), "dom_cua") => Given::DomCua(tab.dom_cua()),
            (Given::Tab(tab), "raw") => Given::Raw(tab.clone()),
            (Given::Tab(tab), "recording") => Given::Recording(tab.clone()),
            (Given::Tab(tab), "playwright") => Given::Playwright(tab.clone()),
            (Given::Tab(tab), "capabilities") => Given::TabCapabilities(tab.clone()),
            (Given::Dialog(dialog), "type") => plain(Ok(type_of(dialog))).ok().unwrap(),
            _ => panic!("{}.{name}", on.class()),
        }
    }

    fn call(on: &Given, name: &str, args: &[JsValue]) -> Outcome {
        let arg = |index: usize| args.get(index).cloned().unwrap_or(JsValue::Undefined);
        let (a, b, c) = (&arg(0), &arg(1), &arg(2));
        match on {
            Given::Api(api) => call_api(api, name, a, b),
            Given::Browser(browser) => match name {
                "asRuntimeObject" => Ok(Given::Browser(browser.as_runtime_object())),
                "documentation" => plain(browser.documentation()),
                "nameSession" => done(browser.name_session(a)),
                "executeCommand" => plain(browser.execute_command(a)),
                "createTab" => Ok(Given::Tab(browser.create_tab(a))),
                _ => panic!("Browser.{name}"),
            },
            Given::BrowserCapabilities(browser) => {
                call_capabilities(&browser.capabilities, name, a)
            }
            Given::TabCapabilities(tab) => call_capabilities(&tab.capabilities, name, a),
            Given::Capability(AnyBrowserCapability::Plain(one)) => plain(one.documentation()),
            Given::Capability(AnyBrowserCapability::Visibility(one)) => match name {
                "get" => plain(one.get()),
                "set" => done(one.set(a)),
                "documentation" => plain(one.capability.documentation()),
                _ => panic!("VisibilityBrowserCapability.{name}"),
            },
            Given::Tabs(tabs) => match name {
                "list" => plain(tabs.list()),
                "selected" => tabs
                    .selected()
                    .map(|one| one.map_or(undefined(), Given::Tab)),
                "get" => tab(tabs.get(a)),
                "new" => tab(tabs.new_tab()),
                "reuse" => tabs.reuse(a).map(|one| one.map_or(undefined(), Given::Tab)),
                "finalize" => done(tabs.finalize(a)),
                _ => panic!("Tabs.{name}"),
            },
            Given::User(user) => match name {
                "openTabs" => plain(user.open_tabs()),
                "claimTab" => tab(user.claim_tab(a)),
                "history" => Err(user.history()),
                _ => panic!("BrowserUser.{name}"),
            },
            Given::Tab(tab) => call_tab(tab, name, a, b, c),
            Given::Raw(tab) => plain(call_raw(&tab.raw, name, a, b, c)),
            Given::Recording(tab) => plain(match name {
                "start" => tab.recording.start(a),
                "status" => tab.recording.status(a, b),
                "cancel" => tab.recording.cancel(a),
                _ => panic!("BrowserRecordingAPI.{name}"),
            }),
            Given::Playwright(tab) => tab.playwright.locator(a).map(Given::Locator),
            Given::Locator(locator) => match name {
                "count" => locator.count().map(Given::Plain),
                "click" => done(locator.click(a)),
                _ => panic!("PlaywrightLocator.{name}"),
            },
            Given::Dialog(dialog) => done(match (dialog, name) {
                (JsDialog::Alert(dialog), "dismiss") => dialog.dismiss(),
                (JsDialog::BeforeUnload(dialog), "dismiss") => dialog.dismiss(),
                (JsDialog::Confirm(dialog), "dismiss") => dialog.dismiss(),
                (JsDialog::Confirm(dialog), "accept") => dialog.accept(),
                (JsDialog::Prompt(dialog), "dismiss") => dialog.dismiss(),
                (JsDialog::Prompt(dialog), "accept") => dialog.accept(a),
                _ => panic!("a dialog's {name}"),
            }),
            Given::Cua(cua) => done(match name {
                "click" => cua.click(a),
                "double_click" => cua.double_click(a),
                "downloadMedia" => cua.download_media(a),
                "drag" => cua.drag(a),
                "keypress" => cua.keypress(a),
                "move" => cua.move_(a),
                "scroll" => cua.scroll(a),
                "type" => cua.type_(a),
                _ => panic!("CUAAPI.{name}"),
            }),
            Given::DomCua(cua) => done(match name {
                "get_visible_dom" => return plain(cua.get_visible_dom()),
                "click" => cua.click(a),
                "double_click" => cua.double_click(a),
                "downloadMedia" => cua.download_media(a),
                "type" => cua.type_(a),
                "scroll" => cua.scroll(a),
                "keypress" => cua.keypress(a),
                _ => panic!("DomCUAAPI.{name}"),
            }),
            Given::Plain(_) | Given::Bytes(_) | Given::List(_) => panic!("{name} of a value"),
        }
    }

    fn call_api(api: &Arc<BrowsersFacade>, name: &str, a: &JsValue, b: &JsValue) -> Outcome {
        match name {
            "list" => plain(api.list()),
            "get" => api.get(a).map(Given::Browser),
            "getDefault" => api.get_default().map(Given::Browser),
            "getForUrl" => api.get_for_url(a).map(Given::Browser),
            "open" => tab(api.open(a, b)),
            "current" => tab(api.current()),
            "listTabs" => {
                let tabs = api.list_tabs()?.into_iter();
                Ok(Given::List(tabs.map(Given::Tab).collect()))
            }
            "tab" => Ok(Given::Tab(api.tab(a))),
            "documentation" => plain(match a {
                JsValue::String(name) => api.documentation(Some(name)),
                _ => api.documentation(None),
            }),
            _ => panic!("Browsers.{name}"),
        }
    }

    fn call_capabilities(on: &BrowserCapabilityCollection, name: &str, a: &JsValue) -> Outcome {
        match name {
            "list" => plain(on.list()),
            "get" => on.get(a).map(Given::Capability),
            _ => panic!("BrowserCapabilityCollection.{name}"),
        }
    }

    fn call_tab(on: &Arc<Tab>, name: &str, a: &JsValue, b: &JsValue, c: &JsValue) -> Outcome {
        done(match name {
            "url" => return maybe(on.url()),
            "title" => return maybe(on.title()),
            "getState" => return plain(on.get_state()),
            "viewportSize" => return Ok(Given::Plain(on.viewport_size())),
            "screenshot" => return on.screenshot(a).map(Given::Bytes),
            "snapshot" => return plain(on.snapshot(a)),
            "elementInfo" => return maybe(on.element_info(a, b)),
            "evaluate" => return on.evaluate(a).map(Given::Plain),
            "getDialog" => return plain(on.get_dialog()),
            "getJsDialog" => {
                let dialog = on.get_js_dialog()?;
                return Ok(dialog.map_or(undefined(), Given::Dialog));
            }
            "goto" => on.goto(a),
            "navigate" => on.navigate(a),
            "setViewportSize" => on.set_viewport_size(a),
            "back" => on.back(),
            "forward" => on.forward(),
            "reload" => on.reload(),
            "click" => on.click(a, b),
            "type" => on.type_(a, b),
            "press" => on.press(a, b),
            "scroll" => on.scroll(a),
            "hover" => on.hover(a),
            "select" => on.select(a, b),
            "check" => on.check(a, b),
            "drag" => on.drag(a, b, c),
            "close" => on.close(),
            "finalize" => on.finalize(a),
            "markDeliverable" => on.mark_deliverable(),
            "markHandoff" => on.mark_handoff(),
            "handleDialog" => on.handle_dialog(a, b),
            _ => panic!("Tab.{name}"),
        })
    }

    fn call_raw(on: &RawTab, name: &str, a: &JsValue, b: &JsValue, c: &JsValue) -> Sent {
        match name {
            "navigate" => on.navigate(a),
            "getState" => on.get_state(),
            "screenshot" => on.screenshot(a),
            "back" => on.back(),
            "forward" => on.forward(),
            "reload" => on.reload(),
            "snapshot" => on.snapshot(a),
            "click" => on.click(a, b),
            "type" => on.type_(a, b),
            "press" => on.press(a, b),
            "scroll" => on.scroll(a),
            "hover" => on.hover(a),
            "select" => on.select(a, b),
            "check" => on.check(a, b),
            "drag" => on.drag(a, b, c),
            "close" => on.close(),
            "elementInfo" => on.element_info(a, b),
            "evaluate" => on.evaluate(a),
            "getDialog" => on.get_dialog(),
            "handleDialog" => on.handle_dialog(a, b),
            _ => panic!("RawTab.{name}"),
        }
    }

    /// One step on an object. What the script itself does with a missing object or a hidden name is
    /// done here, with the engine's texts.
    fn play_step(step: &Value, on: &Given, bare: bool, made: &[Given]) -> Outcome {
        let missing = matches!(on, Given::Plain(JsValue::Undefined));
        if let Some(name) = step["shows"].as_str() {
            if missing {
                return Err(BrowserClientError::type_error(format!(
                    "Cannot use 'in' operator to search for '{name}' in undefined"
                )));
            }
            return Ok(Given::Plain(on.shows(name).into()));
        }
        let member = ["get", "item", "method"].map(|kind| &step[kind]);
        let member = member.into_iter().find(|member| !member.is_null()).unwrap();
        let name = JsValue::from(member.clone()).to_text();
        if missing {
            JsValue::Undefined.read(&name)?;
        }
        if let (Given::List(items), Some(index)) = (on, step["item"].as_u64()) {
            return Ok(items[index as usize].clone());
        }
        if step["get"].is_string() {
            return Ok(get(on, &name));
        }
        if !bare && !on.shows(&name) {
            return Err(not_a_function("on[one.method]"));
        }
        let args = step["args"].as_array().unwrap();
        let args: Vec<_> = args.iter().map(|arg| decode(arg, made)).collect();
        call(on, &name, &args)
    }

    fn shown(given: &Given, index: usize, known: &mut HashMap<usize, usize>) -> Value {
        match given {
            Given::Plain(value) => encode(value),
            Given::Bytes(bytes) => json!({ "$bytes": bytes }),
            Given::List(items) => items.iter().map(|one| shown(one, index, known)).collect(),
            object => {
                if let Some(identity) = object.identity() {
                    if let Some(step) = known.get(&identity) {
                        return json!({ "$same": step });
                    }
                    known.insert(identity, index);
                }
                json!({ "$class": object.class(), "fields": object.fields() })
            }
        }
    }

    fn texts(log: &[Value], in_order: bool) -> Vec<String> {
        let mut texts: Vec<_> = log.iter().map(Value::to_string).collect();
        if !in_order {
            texts.sort();
        }
        texts
    }

    /// Plays a chain and gives its steps that differ, each in a line.
    fn play(row: &Value, bare: bool) -> Vec<String> {
        let name = row["name"].as_str().unwrap();
        let bare = bare || name.ends_with("of the client");
        let (script, api) = client(&row["infos"], &row["answers"]);
        let api = Given::Api(api);
        let (mut made, mut known) = (Vec::new(), HashMap::new());
        let mut differences = Vec::new();
        for (index, step) in row["steps"].as_array().unwrap().iter().enumerate() {
            let on = match &step["on"] {
                Value::String(on) if on == "api" => Some(api.clone()),
                Value::String(_) => None,
                on => Some(Given::clone(&made[on.as_u64().unwrap() as usize])),
            };
            let outcome = match &on {
                Some(on) => play_step(step, on, bare && step["on"] == "api", &made),
                None => {
                    *locked(&script.closed) = true;
                    Ok(undefined())
                }
            };
            // `tab` asks for its browser beside the caller: what it sends is part of this step.
            let wanted = step["log"].as_array().unwrap();
            let start = Instant::now();
            while locked(&script.state).0.len() < wanted.len()
                && start.elapsed() < Duration::from_secs(10)
            {
                std::thread::sleep(Duration::from_micros(50));
            }
            let found = match &outcome {
                Ok(given) => json!({ "value": shown(given, index, &mut known) }),
                Err(error) => {
                    let mut found = json!({ "name": error.name(), "message": error.message() });
                    if let Some(cause) = error.cause() {
                        found["cause"] = cause.name().into();
                    }
                    json!({ "error": found })
                }
            };
            let in_order = step["method"] != "getForUrl";
            let log = texts(&script.take_log(), in_order);
            if log != texts(wanted, in_order) {
                let log: String = log.join(" ").chars().take(300).collect();
                differences.push(format!("{name}, step {index}: sent {log}"));
            }
            if found != step["outcome"] {
                let found: String = found.to_string().chars().take(300).collect();
                differences.push(format!("{name}, step {index}: gave {found}"));
            }
            made.push(outcome.unwrap_or_else(|_| undefined()));
        }
        differences
    }

    fn assert_chains(record: &str, bare: bool, chains: usize, steps: usize) {
        let rows = rows(record, "calls");
        let count = |row: &Value| row["steps"].as_array().unwrap().len();
        assert_eq!(rows.len(), chains);
        assert_eq!(rows.iter().map(count).sum::<usize>(), steps);
        let differences: Vec<_> = rows.iter().flat_map(|row| play(row, bare)).collect();
        let first = &differences[..differences.len().min(5)];
        assert!(first.is_empty(), "{} differ: {first:#?}", differences.len());
    }

    #[test]
    fn every_step_of_the_model_goes_as_in_the_original() {
        assert_chains(SHOWN, false, 34, 473);
    }

    #[test]
    fn the_members_that_a_policy_hides_do_the_same_as_the_originals() {
        assert_chains(HIDDEN, true, 11, 122);
    }

    #[test]
    fn a_hidden_member_fails_the_members_that_call_it() {
        assert_chains(INNER, false, 11, 41);
    }

    /// The manifest that is built in does not know these four names, so that no override hides them
    /// there; an `api.json` can name them.
    #[test]
    fn a_member_that_an_api_json_hides_fails_the_others_read_not_probed() {
        let hidden = ["getState", "getDialog", "handleDialog", "snapshot"];
        let mut manifest = json!(*load_browser_api_manifest(None));
        let members = manifest["objects"]["Tab"]["members"]
            .as_array_mut()
            .unwrap();
        for name in hidden {
            let mut member = members[0].clone();
            member["name"] = name.into();
            members.push(member);
        }
        let manifest: BrowserApiManifest = serde_json::from_value(manifest).unwrap();
        let page = |names: &[&str]| {
            let overrides = names
                .iter()
                .map(|name| (format!("Tab.{name}"), false.into()));
            let info = json!({
                "id": "iab-1", "generation": 1, "type": "iab", "name": "In-app",
                "capabilities": {}, "apiSupportOverrides": Map::from_iter(overrides),
            });
            let policy = BrowserApiPolicy::new(
                Arc::new(manifest.clone()),
                serde_json::from_value(info).unwrap(),
            );
            let answer = json!({
                "ok": true, "elapsedMs": 0, "dialog": { "type": "confirm", "message": "Say" },
            });
            let execute: Run =
                Arc::new(move |_| Ok(serde_json::from_value(answer.clone()).unwrap()));
            let documentation: ReadCapabilityDocumentation = Arc::new(|_| Ok(String::new()));
            Tab::new(execute, "t1".into(), None, Vec::new(), documentation)
                .behind(&Arc::new(Mutex::new(policy)))
        };
        let message = |outcome: Outcome| outcome.err().unwrap().message().to_string();
        let all = page(&hidden);
        let missing = |name: &str| format!("this.{name} is not a function");
        assert_eq!(message(maybe(all.url())), missing("getState"));
        assert_eq!(message(maybe(all.title())), missing("getState"));
        let dialog = all.get_js_dialog().map(|_| undefined());
        assert_eq!(message(dialog), missing("getDialog"));
        assert_eq!(
            message(plain(all.dom_cua().get_visible_dom())),
            missing("snapshot")
        );
        let dialog = page(&["handleDialog"]).get_js_dialog().unwrap().unwrap();
        let answered = call(&Given::Dialog(dialog), "accept", &[]);
        assert_eq!(message(answered), missing("handleDialog"));
    }

    #[test]
    fn the_objects_show_the_names_of_the_original() {
        let rows = rows(SHOWN, "members");
        assert_eq!(rows.len(), 40);
        let dialog = |type_: &str| json!({ "ok": true, "elapsedMs": 0, "dialog": { "type": type_, "message": "Say" } });
        for row in &rows {
            let class = row["class"].as_str().unwrap();
            let kind = match class {
                "ConfirmDialog" => "confirm",
                "PromptDialog" => "prompt",
                "BeforeUnloadDialog" => "beforeunload",
                _ => "alert",
            };
            let answers = json!({ "getDialog": [dialog(kind)] });
            let (_, api) = client(&json!([[row["info"]]]), &answers);
            let browser = api.get_default().unwrap();
            // The script took this tab from `createTab`, for `open` was hidden there.
            let page = match row["descriptor"] == "override" {
                true => browser.create_tab(&"t1".into()),
                false => browser.default_tab().clone(),
            };
            let object = match class {
                "Browsers" => Given::Api(api),
                "Browser" => Given::Browser(browser),
                "Tabs" => Given::Tabs(browser.tabs.clone()),
                "BrowserUser" => Given::User(browser.user.clone()),
                "Tab" => Given::Tab(page),
                "CUAAPI" => Given::Cua(page.cua()),
                "DomCUAAPI" => Given::DomCua(page.dom_cua()),
                "BrowserRecordingAPI" => Given::Recording(page),
                "PlaywrightAPI" => Given::Playwright(page),
                "PlaywrightLocator" => {
                    Given::Locator(page.playwright.locator(&"a".into()).unwrap())
                }
                _ => Given::Dialog(page.get_js_dialog().unwrap().unwrap()),
            };
            assert_eq!(object.class(), class);
            let names = |key: &str| row[key].as_array().unwrap().clone();
            // Our own list has every name that the original's object has, and no other one.
            let own = own_members(class).iter().map(|name| Value::from(*name));
            let all: Vec<Value> = match own_members(class) {
                [] => [names("shown"), names("hidden")].concat(),
                _ => own.collect(),
            };
            let shown = |name: &&Value| object.shows(name.as_str().unwrap());
            let shown: Vec<_> = all.iter().filter(shown).cloned().collect();
            assert_eq!(shown, names("shown"), "{} {class}", row["descriptor"]);
            assert!(names("hidden").iter().all(|name| all.contains(name)));
        }
    }
}
