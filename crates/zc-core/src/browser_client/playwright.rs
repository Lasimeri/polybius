//! Port of `apps/zcode-cli/packages/core/src/browser-client/playwright.ts` (789 lines): the
//! Playwright objects that the model's JavaScript holds. They build selectors and send commands.
//!
//! The values of the model are handed on as they are: nothing is checked and nothing converted that
//! the original leaves alone. A command is therefore a [`JsValue`] in the original's key order, with
//! the options spread over it, and not the typed `BrowserCommand`; the schema behind the transport
//! reads it. [`JsValue::to_json`] is what `JSON.stringify` makes of it there: NaN is null, and a
//! member that is undefined falls away.
//!
//! What differs:
//! - The boundary to the model's JavaScript: a function is its source text, a `RegExp` its source and
//!   its flags. An object of these classes is a Rust object; the wire that gives it a number, and the
//!   proxy that hides its private names, belong to `repl/node_repl_session.rs`. Here an
//!   [`ObjectWrapper`] says which names a class shows.
//! - An error has no stack, so `withContext` has none to carry over.
//! - The texts of the engine's own errors are those recorded under node v26.15.0; 24.14.0, which the
//!   original's package names, is not measured.
//! - `expectNavigation` waits and acts on two threads. The action starts when the wait is about to
//!   send its command; in the original the command is on its way by then.

use std::sync::Arc;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};
use zc_contracts::interfaces::browser_control_port::BrowserCommandResult;
use zc_json::Maybe;
use zc_json::number::{canonical, is_integer, parse_js_number, to_js_string};
use zc_json::stringify::{js_ordered, quote, to_string};
use zc_rt::CancelToken;
use zc_rt::mailbox::mailbox;
use zc_rt::registry::spawn;

use super::result::{BrowserClientError, base64_to_bytes, expect_ok};

/// A value of the model's JavaScript.
#[derive(Clone)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsValue>),
    /// An object literal: its members in the order in which they were set.
    Object(Vec<(String, JsValue)>),
    RegExp {
        source: String,
        flags: String,
    },
    /// The source text of a function.
    Function(String),
    Locator(Box<PlaywrightLocator>),
    /// A `Uint8Array`: what a screenshot is.
    Bytes(Vec<u8>),
}

impl From<bool> for JsValue {
    fn from(value: bool) -> JsValue {
        JsValue::Bool(value)
    }
}

impl From<f64> for JsValue {
    fn from(value: f64) -> JsValue {
        JsValue::Number(value)
    }
}

impl From<&str> for JsValue {
    fn from(value: &str) -> JsValue {
        JsValue::String(value.to_string())
    }
}

impl From<Value> for JsValue {
    fn from(value: Value) -> JsValue {
        match value {
            Value::Null => JsValue::Null,
            Value::Bool(value) => JsValue::Bool(value),
            Value::Number(value) => JsValue::Number(value.as_f64().unwrap_or(f64::NAN)),
            Value::String(value) => JsValue::String(value),
            Value::Array(values) => JsValue::Array(values.into_iter().map(JsValue::from).collect()),
            Value::Object(members) => JsValue::Object(
                js_ordered(members)
                    .into_iter()
                    .map(|(name, value)| (name, JsValue::from(value)))
                    .collect(),
            ),
        }
    }
}

impl From<Maybe<Value>> for JsValue {
    fn from(value: Maybe<Value>) -> JsValue {
        match value {
            Maybe::Absent => JsValue::Undefined,
            Maybe::Null => JsValue::Null,
            Maybe::Value(value) => JsValue::from(value),
        }
    }
}

/// The value as `JSON.stringify` prints it inside an object; one that it leaves out is null.
impl Serialize for JsValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// `Array.from(bytes)`.
fn numbers_of(bytes: &[u8]) -> Vec<JsValue> {
    let numbers = bytes.iter().map(|byte| JsValue::Number(f64::from(*byte)));
    numbers.collect()
}

impl JsValue {
    /// An object literal.
    pub fn object<const N: usize>(members: [(&str, JsValue); N]) -> JsValue {
        let members = members.into_iter();
        JsValue::Object(
            members
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    /// `{ ...this, ...other }`: a member that is there already keeps its place.
    pub fn spread(self, other: &JsValue) -> JsValue {
        let mut members = self.own_members();
        for (key, value) in other.own_members() {
            match members.iter_mut().find(|(known, _)| *known == key) {
                Some((_, place)) => *place = value,
                None => members.push((key, value)),
            }
        }
        JsValue::Object(members)
    }

    /// What `{ ...value }` holds.
    fn own_members(&self) -> Vec<(String, JsValue)> {
        let indexed = |values: Vec<JsValue>| {
            let values = values.into_iter().enumerate();
            values
                .map(|(index, value)| (index.to_string(), value))
                .collect()
        };
        match self {
            JsValue::Object(members) => members.clone(),
            JsValue::Array(values) => indexed(values.clone()),
            JsValue::Bytes(bytes) => indexed(numbers_of(bytes)),
            JsValue::String(text) => indexed(
                zc_json::utf16::code_units(text)
                    .map(|unit| JsValue::String(String::from_utf16_lossy(&[unit])))
                    .collect(),
            ),
            _ => Vec::new(),
        }
    }

    /// `value[key]`; a value without that member gives undefined.
    pub fn get(&self, key: &str) -> JsValue {
        match self {
            JsValue::Object(members) => {
                let found = members.iter().find(|(name, _)| name == key);
                found.map_or(JsValue::Undefined, |(_, value)| value.clone())
            }
            _ => JsValue::Undefined,
        }
    }

    /// `value.key`, which fails on null and undefined.
    pub fn read(&self, key: &str) -> Result<JsValue, BrowserClientError> {
        let of = match self {
            JsValue::Undefined => "undefined",
            JsValue::Null => "null",
            _ => return Ok(self.get(key)),
        };
        Err(BrowserClientError::type_error(format!(
            "Cannot read properties of {of} (reading '{key}')"
        )))
    }

    /// `value === undefined`.
    pub fn is_undefined(&self) -> bool {
        matches!(self, JsValue::Undefined)
    }

    /// `value == null`.
    pub fn is_nullish(&self) -> bool {
        matches!(self, JsValue::Undefined | JsValue::Null)
    }

    /// `Boolean(value)`.
    pub fn is_truthy(&self) -> bool {
        match self {
            JsValue::Undefined | JsValue::Null => false,
            JsValue::Bool(value) => *value,
            JsValue::Number(value) => *value != 0.0 && !value.is_nan(),
            JsValue::String(value) => !value.is_empty(),
            _ => true,
        }
    }

    /// `String(value)`.
    pub fn to_text(&self) -> String {
        match self {
            JsValue::Undefined => "undefined".to_string(),
            JsValue::Null => "null".to_string(),
            JsValue::Bool(value) => value.to_string(),
            JsValue::Number(value) => to_js_string(*value),
            JsValue::String(value) => value.clone(),
            JsValue::Array(values) => {
                let texts = values.iter().map(|value| match value.is_nullish() {
                    true => String::new(),
                    false => value.to_text(),
                });
                texts.collect::<Vec<_>>().join(",")
            }
            JsValue::Object(_) | JsValue::Locator(_) => "[object Object]".to_string(),
            JsValue::RegExp { source, flags } => format!("/{source}/{flags}"),
            JsValue::Function(source) => source.clone(),
            JsValue::Bytes(bytes) => JsValue::Array(numbers_of(bytes)).to_text(),
        }
    }

    /// `Number(value)`.
    pub fn to_number(&self) -> f64 {
        match self {
            JsValue::Null => 0.0,
            JsValue::Bool(value) => f64::from(u8::from(*value)),
            JsValue::Number(value) => *value,
            JsValue::String(_) | JsValue::Array(_) | JsValue::Bytes(_) => {
                parse_js_number(&self.to_text())
            }
            _ => f64::NAN,
        }
    }

    /// The JSON of `JSON.stringify(value)`; what it prints as nothing (undefined, a function) is
    /// absent.
    pub fn to_json(&self) -> Maybe<Value> {
        Maybe::Value(match self {
            JsValue::Undefined | JsValue::Function(_) => return Maybe::Absent,
            JsValue::Null => return Maybe::Null,
            JsValue::Bool(value) => Value::Bool(*value),
            JsValue::Number(value) => match canonical(*value) {
                Some(number) => Value::Number(number),
                None => return Maybe::Null,
            },
            JsValue::String(value) => Value::String(value.clone()),
            JsValue::Array(values) => {
                let values = values.iter().map(JsValue::to_json);
                Value::Array(values.map(|one| one.unwrap_or(Value::Null)).collect())
            }
            JsValue::Object(members) => {
                let mut json = Map::new();
                for (key, value) in members {
                    match value.to_json() {
                        Maybe::Absent => {}
                        value => drop(json.insert(key.clone(), value.unwrap_or(Value::Null))),
                    }
                }
                Value::Object(js_ordered(json))
            }
            JsValue::RegExp { .. } | JsValue::Locator(_) => Value::Object(Map::new()),
            JsValue::Bytes(_) => return JsValue::Object(self.own_members()).to_json(),
        })
    }

    /// `` `${JSON.stringify(value)}` ``.
    fn quoted(&self) -> String {
        match self.to_json() {
            Maybe::Absent => "undefined".to_string(),
            value => to_string(&value.unwrap_or(Value::Null)),
        }
    }
}

/// A parameter with the default `{}`.
fn or_empty(options: &JsValue) -> JsValue {
    match options {
        JsValue::Undefined => JsValue::Object(Vec::new()),
        options => options.clone(),
    }
}

/// The parameter `{ timeoutMs }: { timeoutMs?: number } = {}`.
fn timeout_of(options: &JsValue) -> Result<JsValue, BrowserClientError> {
    match options {
        JsValue::Null => Err(BrowserClientError::type_error(
            "Cannot destructure property 'timeoutMs' of '(intermediate value)(intermediate \
             value)(intermediate value)' as it is null.",
        )),
        options => Ok(options.get("timeoutMs")),
    }
}

/// Sends one command and gives its result, also that of a command that failed. The command is an
/// object with the member `method`.
pub type Run =
    Arc<dyn Fn(&JsValue) -> Result<BrowserCommandResult, BrowserClientError> + Send + Sync>;

/// Whether an object of a class (the first argument) shows a name (the second).
pub type ObjectWrapper = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// The names that each class shows to the model.
pub fn public_members(object_name: &str) -> &'static [&'static str] {
    match object_name {
        "PlaywrightAPI" => &[
            "domSnapshot",
            "elementInfo",
            "elementScreenshot",
            "evaluate",
            "expectNavigation",
            "frameLocator",
            "getByLabel",
            "getByPlaceholder",
            "getByRole",
            "getByTestId",
            "getByText",
            "locator",
            "waitForEvent",
            "waitForLoadState",
            "waitForTimeout",
            "waitForURL",
        ],
        "PlaywrightFrameLocator" => &[
            "frameLocator",
            "getByLabel",
            "getByPlaceholder",
            "getByRole",
            "getByTestId",
            "getByText",
            "locator",
        ],
        "PlaywrightLocator" => &[
            "all",
            "allTextContents",
            "and",
            "check",
            "click",
            "count",
            "dblclick",
            "downloadMedia",
            "evaluate",
            "fill",
            "filter",
            "first",
            "getAttribute",
            "getByLabel",
            "getByPlaceholder",
            "getByRole",
            "getByTestId",
            "getByText",
            "innerText",
            "isEnabled",
            "isVisible",
            "last",
            "locator",
            "nth",
            "or",
            "press",
            "selectOption",
            "setChecked",
            "textContent",
            "type",
            "uncheck",
            "waitFor",
        ],
        "PlaywrightDownload" => &["path"],
        "PlaywrightFileChooser" => &["isMultiple", "setFiles"],
        _ => &[],
    }
}

/// The wrapper of the original: a class shows its public members alone.
pub fn default_object_wrapper() -> ObjectWrapper {
    Arc::new(|object_name, property| public_members(object_name).contains(&property))
}

fn run_action(run: &Run, action: JsValue) -> Result<BrowserCommandResult, BrowserClientError> {
    let command = JsValue::object([("method", "playwright".into()), ("action", action)]);
    expect_ok(&command, run(&command)?)
}

fn with_context(error: BrowserClientError, context: &str) -> BrowserClientError {
    BrowserClientError::Caused {
        message: format!("{}\n{context}", error.message()),
        cause: Box::new(error),
    }
}

fn serialize_matcher(
    value: &JsValue,
    exact: bool,
    method: &str,
) -> Result<String, BrowserClientError> {
    match value {
        JsValue::String(text) => Ok(format!("{}{}", quote(text), if exact { "s" } else { "i" })),
        JsValue::RegExp { .. } => Ok(value.to_text()),
        _ => Err(BrowserClientError::new(format!(
            "{method} requires a string or RegExp"
        ))),
    }
}

fn role_selector(role: &JsValue, options: &JsValue) -> Result<String, BrowserClientError> {
    if !role.is_truthy() {
        return Err(BrowserClientError::new("getByRole requires a role"));
    }
    let options = or_empty(options);
    let name = match options.read("name")? {
        JsValue::Undefined => String::new(),
        name => {
            let exact = options.get("exact").is_truthy();
            format!("[name={}]", serialize_matcher(&name, exact, "getByRole")?)
        }
    };
    Ok(format!("internal:role={}{name}", role.to_text()))
}

/// `Boolean(options.exact)`.
fn exact_of(options: &JsValue) -> Result<bool, BrowserClientError> {
    Ok(or_empty(options).read("exact")?.is_truthy())
}

fn text_selector(text: &JsValue, options: &JsValue) -> Result<String, BrowserClientError> {
    let matcher = serialize_matcher(text, exact_of(options)?, "getByText")?;
    Ok(format!("internal:text={matcher}"))
}

fn label_selector(text: &JsValue, options: &JsValue) -> Result<String, BrowserClientError> {
    let matcher = serialize_matcher(text, exact_of(options)?, "getByLabel")?;
    Ok(format!("internal:label={matcher}"))
}

fn placeholder_selector(text: &JsValue, options: &JsValue) -> Result<String, BrowserClientError> {
    let matcher = serialize_matcher(text, exact_of(options)?, "getByPlaceholder")?;
    Ok(format!("internal:attr=[placeholder={matcher}]"))
}

fn test_id_selector(test_id: &JsValue) -> Result<String, BrowserClientError> {
    if !test_id.is_truthy() {
        return Err(BrowserClientError::new("getByTestId requires a testId"));
    }
    let test_id = test_id.quoted();
    Ok(format!("internal:testid=[data-testid={test_id}s]"))
}

/// `{ expression, expressionKind }`.
fn evaluate_source(method: &str, page_function: &JsValue) -> Result<JsValue, BrowserClientError> {
    let (expression, kind) = match page_function {
        JsValue::String(source) if source.is_empty() => {
            return Err(BrowserClientError::new(format!(
                "{method} requires a pageFunction"
            )));
        }
        JsValue::String(source) => (source, "string"),
        JsValue::Function(source) => (source, "function"),
        _ => {
            return Err(BrowserClientError::new(format!(
                "{method} requires a string or function"
            )));
        }
    };
    Ok(JsValue::object([
        ("expression", expression.as_str().into()),
        ("expressionKind", kind.into()),
    ]))
}

fn normalize_selections(input: &JsValue) -> Result<JsValue, BrowserClientError> {
    let fail = |message: &str| {
        Err(BrowserClientError::new(format!(
            "locator.selectOption {message}"
        )))
    };
    let values = match input {
        JsValue::Array(values) => values.clone(),
        value => vec![value.clone()],
    };
    if values.is_empty() {
        return fail("requires at least one value");
    }
    let normalize = |selection: &JsValue| {
        let empty = JsValue::Object(Vec::new());
        match selection {
            JsValue::String(_) => {
                return Ok(JsValue::object([("value", selection.clone())]));
            }
            JsValue::Array(_)
            | JsValue::Object(_)
            | JsValue::RegExp { .. }
            | JsValue::Locator(_)
            | JsValue::Bytes(_) => {}
            _ => return fail("requires a string or { value?, label?, index? }"),
        }
        let text = |value: &JsValue| matches!(value, JsValue::Undefined | JsValue::String(_));
        let (value, label) = (selection.get("value"), selection.get("label"));
        if !text(&value) {
            return fail("value must be a string");
        }
        if !text(&label) {
            return fail("label must be a string");
        }
        let index = selection.get("index");
        match index {
            JsValue::Undefined => {}
            JsValue::Number(index) if is_integer(index) && index >= 0.0 => {}
            _ => return fail("index must be a non-negative integer"),
        }
        if value.is_undefined() && label.is_undefined() && index.is_undefined() {
            return fail("requires value, label, or index for each selection");
        }
        Ok(empty.spread(selection))
    };
    let selections = values.iter().map(normalize).collect::<Result<_, _>>()?;
    Ok(JsValue::Array(selections))
}

/// What a method without a value gives.
type Done = Result<(), BrowserClientError>;
/// What a method that asks the page gives.
type Answer = Result<JsValue, BrowserClientError>;

/// One element or several of the page, by a selector.
#[derive(Clone)]
pub struct PlaywrightLocator {
    run: Run,
    /// The page's API object: locators of two tabs do not go together.
    owner: Arc<()>,
    /// The selector; `locator(5)` keeps the 5.
    selector: JsValue,
    wrap: ObjectWrapper,
}

impl PlaywrightLocator {
    /// The name of the class for an [`ObjectWrapper`].
    pub const NAME: &'static str = "PlaywrightLocator";

    pub fn new(run: Run, owner: Arc<()>, selector: JsValue, wrap: ObjectWrapper) -> Self {
        PlaywrightLocator {
            run,
            owner,
            selector,
            wrap,
        }
    }

    /// Whether the model sees this name.
    pub fn shows(&self, property: &str) -> bool {
        (self.wrap)(Self::NAME, property)
    }

    pub fn selector(&self) -> &JsValue {
        &self.selector
    }

    fn create(&self, selector: String) -> PlaywrightLocator {
        PlaywrightLocator {
            selector: JsValue::String(selector),
            ..self.clone()
        }
    }

    fn action(
        &self,
        operation: &str,
        fields: &JsValue,
    ) -> Result<BrowserCommandResult, BrowserClientError> {
        let action = JsValue::object([
            ("name", "locator".into()),
            ("selector", self.selector.clone()),
            ("operation", operation.into()),
        ]);
        run_action(&self.run, action.spread(fields))
    }

    /// An action whose failure says what it was about.
    fn act(&self, operation: &str, fields: &JsValue, context: impl FnOnce(&str) -> String) -> Done {
        match self.action(operation, fields) {
            Ok(_) => Ok(()),
            Err(error) => Err(with_context(error, &context(&self.selector.to_text()))),
        }
    }

    fn value(&self, operation: &str, fields: &JsValue) -> Answer {
        Ok(self.action(operation, fields)?.value.into())
    }

    /// An action whose only field is `timeoutMs`.
    fn timed_value(&self, operation: &str, options: &JsValue) -> Answer {
        let fields = JsValue::object([("timeoutMs", timeout_of(options)?)]);
        self.value(operation, &fields)
    }

    pub fn click(&self, options: &JsValue) -> Done {
        self.act("click", options, |selector| {
            format!("waiting on click for selector {selector}")
        })
    }

    pub fn dblclick(&self, options: &JsValue) -> Done {
        self.act("dblclick", options, |selector| {
            format!("waiting on dblclick for selector {selector}")
        })
    }

    pub fn select_option(&self, input: &JsValue, options: &JsValue) -> Done {
        let timeout_ms = timeout_of(options)?;
        let context =
            |selector: &str| format!("locator.selectOption failed for selector {selector}");
        let selections = normalize_selections(input)
            .map_err(|error| with_context(error, &context(&self.selector.to_text())))?;
        let fields = JsValue::object([("selections", selections), ("timeoutMs", timeout_ms)]);
        self.act("selectOption", &fields, context)
    }

    fn write(&self, method: &str, value: &JsValue, replace: bool, options: &JsValue) -> Done {
        let timeout_ms = timeout_of(options)?;
        if value.is_nullish() {
            return Err(BrowserClientError::new(format!(
                "locator.{method} requires a value"
            )));
        }
        let fields = JsValue::object([
            ("value", value.clone()),
            ("replace", replace.into()),
            ("timeoutMs", timeout_ms),
        ]);
        self.act("fill", &fields, |selector| {
            format!("locator.{method} failed for selector {selector}")
        })
    }

    pub fn fill(&self, value: &JsValue, options: &JsValue) -> Done {
        self.write("fill", value, true, options)
    }

    pub fn type_(&self, value: &JsValue, options: &JsValue) -> Done {
        self.write("type", value, false, options)
    }

    pub fn press(&self, value: &JsValue, options: &JsValue) -> Done {
        let timeout_ms = timeout_of(options)?;
        if value.is_nullish() {
            return Err(BrowserClientError::new("locator.press requires a value"));
        }
        let fields = JsValue::object([("value", value.clone()), ("timeoutMs", timeout_ms)]);
        self.act("press", &fields, |selector| {
            format!("locator.press failed for selector {selector}")
        })
    }

    pub fn set_checked(&self, checked: &JsValue, options: &JsValue) -> Done {
        let JsValue::Bool(wanted) = checked else {
            return Err(BrowserClientError::new(
                "locator.setChecked requires a boolean",
            ));
        };
        let fields = JsValue::object([("checked", checked.clone())]).spread(options);
        self.act("setChecked", &fields, |selector| {
            format!("locator.setChecked({wanted}) failed for selector {selector}")
        })
    }

    pub fn check(&self, options: &JsValue) -> Done {
        self.set_checked(&true.into(), options)
    }

    pub fn uncheck(&self, options: &JsValue) -> Done {
        self.set_checked(&false.into(), options)
    }

    pub fn wait_for(&self, options: &JsValue) -> Done {
        let state = options.get("state");
        if !state.is_truthy() {
            return Err(BrowserClientError::new("locator.waitFor requires a state"));
        }
        self.act("waitFor", options, |selector| {
            let state = state.to_text();
            format!("locator.waitFor({state}) timed out for selector {selector}")
        })
    }

    pub fn count(&self) -> Answer {
        self.value("count", &JsValue::Undefined)
    }

    pub fn all(&self) -> Result<Vec<PlaywrightLocator>, BrowserClientError> {
        // The length of an array: `Array.from({ length: count })`.
        let length = self.count()?.to_number().trunc().max(0.0);
        if length > f64::from(u32::MAX) {
            return Err(BrowserClientError::Error {
                name: "RangeError".to_string(),
                message: "Invalid array length".to_string(),
            });
        }
        let indexes = 0..length as u32;
        indexes
            .map(|index| self.nth(&f64::from(index).into()))
            .collect()
    }

    pub fn text_content(&self, options: &JsValue) -> Answer {
        self.timed_value("textContent", options)
    }

    pub fn inner_text(&self, options: &JsValue) -> Answer {
        self.timed_value("innerText", options)
    }

    pub fn get_attribute(&self, name: &JsValue, options: &JsValue) -> Answer {
        let timeout_ms = timeout_of(options)?;
        if !name.is_truthy() {
            return Err(BrowserClientError::new(
                "locator.getAttribute requires a name",
            ));
        }
        let fields = JsValue::object([("attribute", name.clone()), ("timeoutMs", timeout_ms)]);
        self.value("getAttribute", &fields)
    }

    pub fn is_visible(&self) -> Answer {
        self.value("isVisible", &JsValue::Undefined)
    }

    pub fn is_enabled(&self) -> Answer {
        self.value("isEnabled", &JsValue::Undefined)
    }

    pub fn all_text_contents(&self, options: &JsValue) -> Answer {
        self.timed_value("allTextContents", options)
    }

    pub fn evaluate(&self, page_function: &JsValue, arg: &JsValue, options: &JsValue) -> Answer {
        let rest = JsValue::object([
            ("arg", arg.clone()),
            ("timeoutMs", options.get("timeoutMs")),
        ]);
        let fields = evaluate_source("locator.evaluate", page_function)?.spread(&rest);
        self.value("evaluate", &fields)
    }

    pub fn download_media(&self, options: &JsValue) -> Done {
        let fields = JsValue::object([("timeoutMs", timeout_of(options)?)]);
        self.act("downloadMedia", &fields, |selector| {
            format!("locator.downloadMedia failed for selector {selector}")
        })
    }

    pub fn locator(
        &self,
        selector: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        if !selector.is_truthy() {
            return Err(BrowserClientError::new(
                "locator.locator requires a selector",
            ));
        }
        self.child(&selector.to_text()).filter(options)
    }

    pub fn first(&self) -> PlaywrightLocator {
        self.child("nth=0")
    }

    pub fn last(&self) -> PlaywrightLocator {
        self.child("nth=-1")
    }

    pub fn nth(&self, index: &JsValue) -> Result<PlaywrightLocator, BrowserClientError> {
        let JsValue::Number(index) = index else {
            return Err(BrowserClientError::new(
                "locator.nth requires a numeric index",
            ));
        };
        Ok(self.child(&format!("nth={}", to_js_string(*index))))
    }

    pub fn and(&self, locator: &JsValue) -> Result<PlaywrightLocator, BrowserClientError> {
        let selector = self.compatible_selector(locator, "locator.and")?;
        Ok(self.child(&format!("internal:and={}", selector.quoted())))
    }

    pub fn or(&self, locator: &JsValue) -> Result<PlaywrightLocator, BrowserClientError> {
        let selector = self.compatible_selector(locator, "locator.or")?;
        Ok(self.child(&format!("internal:or={}", selector.quoted())))
    }

    pub fn filter(&self, options: &JsValue) -> Result<PlaywrightLocator, BrowserClientError> {
        let options = or_empty(options);
        let mut selectors = vec![self.selector.to_text()];
        let texts = [("hasText", "has-text"), ("hasNotText", "has-not-text")];
        for (key, engine) in texts {
            let text = options.read(key)?;
            if !text.is_undefined() {
                let matcher = serialize_matcher(&text, false, "locator.filter")?;
                selectors.push(format!("internal:{engine}={matcher}"));
            }
        }
        for (key, engine) in [("has", "has"), ("hasNot", "has-not")] {
            let locator = options.get(key);
            if !locator.is_undefined() {
                let method = format!("locator.filter {key}");
                let selector = self.compatible_selector(&locator, &method)?;
                selectors.push(format!("internal:{engine}={}", selector.quoted()));
            }
        }
        match options.get("visible") {
            JsValue::Undefined => {}
            JsValue::Bool(visible) => selectors.push(format!("visible={visible}")),
            _ => {
                return Err(BrowserClientError::new(
                    "locator.filter visible must be a boolean",
                ));
            }
        }
        Ok(self.create(selectors.join(" >> ")))
    }

    pub fn get_by_role(
        &self,
        role: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.child(&role_selector(role, options)?))
    }

    pub fn get_by_text(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.child(&text_selector(text, options)?))
    }

    pub fn get_by_label(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.child(&label_selector(text, options)?))
    }

    pub fn get_by_placeholder(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.child(&placeholder_selector(text, options)?))
    }

    pub fn get_by_test_id(
        &self,
        test_id: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.child(&test_id_selector(test_id)?))
    }

    fn child(&self, selector: &str) -> PlaywrightLocator {
        self.create(format!("{} >> {selector}", self.selector.to_text()))
    }

    fn compatible_selector(
        &self,
        locator: &JsValue,
        method: &str,
    ) -> Result<JsValue, BrowserClientError> {
        let JsValue::Locator(locator) = locator else {
            return Err(BrowserClientError::new(format!(
                "{method} requires a PlaywrightLocator"
            )));
        };
        if !Arc::ptr_eq(&locator.owner, &self.owner) {
            return Err(BrowserClientError::new(
                "Locators must belong to the same tab",
            ));
        }
        Ok(locator.selector.clone())
    }
}

/// A frame of the page, by a selector.
#[derive(Clone)]
pub struct PlaywrightFrameLocator {
    run: Run,
    owner: Arc<()>,
    frame_selector: JsValue,
    wrap: ObjectWrapper,
}

impl PlaywrightFrameLocator {
    /// The name of the class for an [`ObjectWrapper`].
    pub const NAME: &'static str = "PlaywrightFrameLocator";

    pub fn new(run: Run, owner: Arc<()>, frame_selector: JsValue, wrap: ObjectWrapper) -> Self {
        PlaywrightFrameLocator {
            run,
            owner,
            frame_selector,
            wrap,
        }
    }

    /// Whether the model sees this name.
    pub fn shows(&self, property: &str) -> bool {
        (self.wrap)(Self::NAME, property)
    }

    pub fn frame_selector(&self) -> &JsValue {
        &self.frame_selector
    }

    /// The selector of something inside the frame.
    fn inside(&self, selector: &str) -> JsValue {
        let frame = self.frame_selector.to_text();
        JsValue::String(format!(
            "{frame} >> internal:control=enter-frame >> {selector}"
        ))
    }

    fn located(&self, selector: &str) -> PlaywrightLocator {
        PlaywrightLocator::new(
            self.run.clone(),
            self.owner.clone(),
            self.inside(selector),
            self.wrap.clone(),
        )
    }

    pub fn locator(&self, selector: &JsValue) -> Result<PlaywrightLocator, BrowserClientError> {
        if !selector.is_truthy() {
            return Err(BrowserClientError::new(
                "frameLocator.locator requires a selector",
            ));
        }
        Ok(self.located(&selector.to_text()))
    }

    pub fn frame_locator(
        &self,
        selector: &JsValue,
    ) -> Result<PlaywrightFrameLocator, BrowserClientError> {
        if !selector.is_truthy() {
            return Err(BrowserClientError::new(
                "frameLocator.frameLocator requires a selector",
            ));
        }
        Ok(PlaywrightFrameLocator {
            frame_selector: self.inside(&selector.to_text()),
            ..self.clone()
        })
    }

    pub fn get_by_role(
        &self,
        role: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(&role_selector(role, options)?))
    }

    pub fn get_by_text(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(&text_selector(text, options)?))
    }

    pub fn get_by_label(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(&label_selector(text, options)?))
    }

    pub fn get_by_placeholder(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(&placeholder_selector(text, options)?))
    }

    pub fn get_by_test_id(
        &self,
        test_id: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(&test_id_selector(test_id)?))
    }
}

/// A download that the page has begun.
#[derive(Clone)]
pub struct PlaywrightDownload {
    run: Run,
    download_id: JsValue,
    wrap: ObjectWrapper,
}

impl PlaywrightDownload {
    /// The name of the class for an [`ObjectWrapper`].
    pub const NAME: &'static str = "PlaywrightDownload";

    pub fn new(run: Run, download_id: JsValue, wrap: ObjectWrapper) -> Self {
        PlaywrightDownload {
            run,
            download_id,
            wrap,
        }
    }

    /// Whether the model sees this name.
    pub fn shows(&self, property: &str) -> bool {
        (self.wrap)(Self::NAME, property)
    }

    pub fn download_id(&self) -> &JsValue {
        &self.download_id
    }

    pub fn path(&self, options: &JsValue) -> Answer {
        let action = JsValue::object([
            ("name", "downloadPath".into()),
            ("downloadId", self.download_id.clone()),
            ("timeoutMs", timeout_of(options)?),
        ]);
        Ok(run_action(&self.run, action)?.value.into())
    }
}

/// A file chooser that the page has opened.
#[derive(Clone)]
pub struct PlaywrightFileChooser {
    run: Run,
    file_chooser_id: JsValue,
    multiple: bool,
    wrap: ObjectWrapper,
}

impl PlaywrightFileChooser {
    /// The name of the class for an [`ObjectWrapper`].
    pub const NAME: &'static str = "PlaywrightFileChooser";

    pub fn new(run: Run, file_chooser_id: JsValue, multiple: bool, wrap: ObjectWrapper) -> Self {
        PlaywrightFileChooser {
            run,
            file_chooser_id,
            multiple,
            wrap,
        }
    }

    /// Whether the model sees this name.
    pub fn shows(&self, property: &str) -> bool {
        (self.wrap)(Self::NAME, property)
    }

    pub fn file_chooser_id(&self) -> &JsValue {
        &self.file_chooser_id
    }

    pub fn is_multiple(&self) -> bool {
        self.multiple
    }

    pub fn set_files(&self, files: &JsValue, options: &JsValue) -> Done {
        let timeout_ms = timeout_of(options)?;
        let files = match files {
            JsValue::Undefined | JsValue::Null => {
                return Err(BrowserClientError::new(
                    "fileChooser.setFiles requires files",
                ));
            }
            JsValue::Array(files) if files.is_empty() => {
                return Err(BrowserClientError::new(
                    "fileChooser.setFiles requires at least one file",
                ));
            }
            JsValue::Array(files) => files.clone(),
            file => vec![file.clone()],
        };
        let action = JsValue::object([
            ("name", "fileChooserSetFiles".into()),
            ("fileChooserId", self.file_chooser_id.clone()),
            ("files", JsValue::Array(files)),
            ("timeoutMs", timeout_ms),
        ]);
        match run_action(&self.run, action) {
            Ok(_) => Ok(()),
            Err(error) => Err(with_context(error, "fileChooser.setFiles failed")),
        }
    }
}

/// What `waitForEvent` gives.
#[derive(Clone)]
pub enum PlaywrightEvent {
    Download(PlaywrightDownload),
    FileChooser(PlaywrightFileChooser),
}

/// The action of `expectNavigation`: it calls the model's function.
pub type NavigationAction = Box<dyn FnOnce() -> Answer + Send>;

/// What the two threads of `expectNavigation` report.
enum Navigation {
    /// The wait is about to send its command.
    Waiting,
    Waited(Done),
    Acted(Answer),
}

/// The Playwright object of one tab.
#[derive(Clone)]
pub struct PlaywrightAPI {
    run: Run,
    owner: Arc<()>,
    /// The wrapper of the objects that this one makes.
    wrap: ObjectWrapper,
    /// The wrappers that this object itself has been put into.
    wrapped: Vec<ObjectWrapper>,
}

impl PlaywrightAPI {
    /// The name of the class for an [`ObjectWrapper`].
    pub const NAME: &'static str = "PlaywrightAPI";

    pub fn new(run: Run) -> Self {
        PlaywrightAPI {
            run,
            owner: Arc::new(()),
            wrap: default_object_wrapper(),
            wrapped: Vec::new(),
        }
    }

    /// Whether the model sees this name.
    pub fn shows(&self, property: &str) -> bool {
        self.wrapped.iter().all(|wrap| wrap(Self::NAME, property))
    }

    fn located(&self, selector: JsValue) -> PlaywrightLocator {
        PlaywrightLocator::new(
            self.run.clone(),
            self.owner.clone(),
            selector,
            self.wrap.clone(),
        )
    }

    pub fn evaluate(&self, page_function: &JsValue, arg: &JsValue, options: &JsValue) -> Answer {
        let action = JsValue::object([("name", "evaluate".into())])
            .spread(&evaluate_source("playwright.evaluate", page_function)?)
            .spread(&JsValue::object([
                ("arg", arg.clone()),
                ("timeoutMs", options.get("timeoutMs")),
            ]));
        Ok(run_action(&self.run, action)?.value.into())
    }

    pub fn locator(&self, selector: &JsValue) -> Result<PlaywrightLocator, BrowserClientError> {
        if !selector.is_truthy() {
            return Err(BrowserClientError::new(
                "playwright.locator requires a selector",
            ));
        }
        Ok(self.located(selector.clone()))
    }

    pub fn get_by_role(
        &self,
        role: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(JsValue::String(role_selector(role, options)?)))
    }

    pub fn get_by_text(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(JsValue::String(text_selector(text, options)?)))
    }

    pub fn get_by_label(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(JsValue::String(label_selector(text, options)?)))
    }

    pub fn get_by_placeholder(
        &self,
        text: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(JsValue::String(placeholder_selector(text, options)?)))
    }

    pub fn get_by_test_id(
        &self,
        test_id: &JsValue,
    ) -> Result<PlaywrightLocator, BrowserClientError> {
        Ok(self.located(JsValue::String(test_id_selector(test_id)?)))
    }

    pub fn frame_locator(
        &self,
        selector: &JsValue,
    ) -> Result<PlaywrightFrameLocator, BrowserClientError> {
        if !selector.is_truthy() {
            return Err(BrowserClientError::new(
                "playwright.frameLocator requires a selector",
            ));
        }
        Ok(PlaywrightFrameLocator::new(
            self.run.clone(),
            self.owner.clone(),
            selector.clone(),
            self.wrap.clone(),
        ))
    }

    pub fn wait_for_url(&self, url: &JsValue, options: &JsValue) -> Done {
        if !url.is_truthy() {
            return Err(BrowserClientError::new(
                "playwright.waitForURL requires a url",
            ));
        }
        let action = JsValue::object([("name", "waitForURL".into()), ("url", url.clone())]);
        run_action(&self.run, action.spread(options)).map(drop)
    }

    pub fn wait_for_load_state(&self, options: &JsValue) -> Done {
        let action = JsValue::object([("name", "waitForLoadState".into())]);
        run_action(&self.run, action.spread(options)).map(drop)
    }

    pub fn wait_for_timeout(&self, timeout_ms: &JsValue) -> Done {
        match timeout_ms {
            JsValue::Number(value) if is_integer(*value) && *value >= 0.0 => {}
            _ => {
                return Err(BrowserClientError::new(
                    "playwright.waitForTimeout requires a non-negative integer",
                ));
            }
        }
        let command = JsValue::object([
            ("method", "playwrightWaitForTimeout".into()),
            ("timeoutMs", timeout_ms.clone()),
        ]);
        expect_ok(&command, (self.run)(&command)?).map(drop)
    }

    pub fn wait_for_event(
        &self,
        event: &JsValue,
        options: &JsValue,
    ) -> Result<PlaywrightEvent, BrowserClientError> {
        let download = match event {
            JsValue::String(event) if event == "download" => true,
            JsValue::String(event) if event == "filechooser" => false,
            _ => {
                return Err(BrowserClientError::new(
                    "playwright.waitForEvent only supports 'download' and 'filechooser'",
                ));
            }
        };
        let action = JsValue::object([
            ("name", "waitForEvent".into()),
            ("event", event.clone()),
            ("timeoutMs", or_empty(options).read("timeoutMs")?),
        ]);
        let value = JsValue::from(run_action(&self.run, action)?.value);
        let id = value.read("id")?;
        let (run, wrap) = (self.run.clone(), self.wrap.clone());
        Ok(if download {
            PlaywrightEvent::Download(PlaywrightDownload::new(run, id, wrap))
        } else {
            let multiple = value.get("isMultiple").is_truthy();
            PlaywrightEvent::FileChooser(PlaywrightFileChooser::new(run, id, multiple, wrap))
        })
    }

    /// Waits for a navigation while `action` runs; the first of the two that fails decides. `None`
    /// is an action that is no function.
    pub fn expect_navigation(&self, action: Option<NavigationAction>, options: &JsValue) -> Answer {
        let options = or_empty(options);
        let url = options.read("url")?;
        let state = if url.is_truthy() {
            "waitUntil"
        } else {
            "state"
        };
        let wanted = [
            ("timeoutMs", options.get("timeoutMs")),
            (state, options.get("waitUntil")),
        ];
        let wanted = wanted
            .into_iter()
            .filter(|(_, value)| !value.is_undefined());
        let wanted = wanted
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let wanted = JsValue::Object(wanted);

        let (sender, events) = mailbox();
        let (api, waiting) = (self.clone(), sender.clone());
        spawn("browser navigation wait", move || {
            // A caller that has its answer no longer listens.
            let _ = waiting.send(Navigation::Waiting);
            let waited = if url.is_truthy() {
                api.wait_for_url(&url, &wanted)
            } else {
                api.wait_for_load_state(&wanted)
            };
            let _ = waiting.send(Navigation::Waited(waited));
        });
        let mut action = Some(action);
        let mut sender = Some(sender);
        let (mut waited, mut result) = (false, None);
        loop {
            // Ends when a thread has died without its report.
            let event = events
                .recv(&CancelToken::new())
                .map_err(|error| BrowserClientError::new(error.to_string()))?;
            match event {
                Navigation::Waiting => {
                    let action = action.take().flatten().ok_or_else(|| {
                        BrowserClientError::type_error("action is not a function")
                    })?;
                    if let Some(acting) = sender.take() {
                        spawn("browser navigation action", move || {
                            let _ = acting.send(Navigation::Acted(action()));
                        });
                    }
                }
                Navigation::Waited(outcome) => {
                    outcome?;
                    waited = true;
                }
                Navigation::Acted(outcome) => result = Some(outcome?),
            }
            if waited && let Some(result) = result.take() {
                return Ok(result);
            }
        }
    }

    /// The action of the two methods that ask for the elements at a point.
    fn at_point(&self, name: &str, options: &JsValue) -> Result<JsValue, BrowserClientError> {
        for key in ["x", "y"] {
            match options.read(key)? {
                JsValue::Number(value) if value.is_finite() => {}
                _ => {
                    return Err(BrowserClientError::new(format!(
                        "playwright.{name} requires numeric x and y coordinates"
                    )));
                }
            }
        }
        Ok(JsValue::object([("name", name.into())]).spread(options))
    }

    pub fn element_info(&self, options: &JsValue) -> Answer {
        let action = self.at_point("elementInfo", options)?;
        Ok(run_action(&self.run, action)?.value.into())
    }

    pub fn element_screenshot(&self, options: &JsValue) -> Result<Vec<u8>, BrowserClientError> {
        let action = self.at_point("elementScreenshot", options)?;
        match run_action(&self.run, action)?.image {
            Some(image) => Ok(base64_to_bytes(&image.base64)),
            None => Err(BrowserClientError::new("Browser result missing image")),
        }
    }

    pub fn dom_snapshot(&self) -> Answer {
        let action = JsValue::object([("name", "domSnapshot".into())]);
        Ok(run_action(&self.run, action)?.value.into())
    }
}

pub fn create_playwright_api(run: Run) -> PlaywrightAPI {
    PlaywrightAPI {
        wrapped: vec![default_object_wrapper()],
        ..PlaywrightAPI::new(run)
    }
}

/// Puts the object, and all that it makes from now on, into `wrap`.
pub fn configure_playwright_object_wrapper(
    mut api: PlaywrightAPI,
    wrap: ObjectWrapper,
) -> PlaywrightAPI {
    api.wrapped.push(wrap.clone());
    api.wrap = wrap;
    api
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::*;

    /// The rows of one kind of lanes/t18/browser_playwright_probe.out. Those of kind `seen` drove the
    /// original's adapter without the schema that stands before it, and say nothing of the client.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_playwright_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    const LIMIT: Duration = Duration::from_secs(10);

    /// A door that a thread waits at, for at most ten seconds.
    #[derive(Default)]
    struct Gate {
        open: Mutex<bool>,
        opened: Condvar,
    }

    impl Gate {
        fn open(&self) {
            *self.open.lock().unwrap() = true;
            self.opened.notify_all();
        }

        fn wait(&self) {
            let closed = self.open.lock().unwrap();
            let waited = self.opened.wait_timeout_while(closed, LIMIT, |open| !*open);
            drop(waited.unwrap());
        }
    }

    /// The scripted transport: it logs a command, may wait at a gate, and gives the next answer.
    struct Script {
        answers: Vec<BrowserCommandResult>,
        commands: Mutex<Vec<Value>>,
        count: Mutex<usize>,
        gate: Mutex<Option<Arc<Gate>>>,
    }

    impl Script {
        fn new(answers: Vec<Value>) -> (Arc<Script>, Run) {
            let answers = answers.into_iter().map(serde_json::from_value);
            let script = Arc::new(Script {
                answers: answers.collect::<Result<_, _>>().unwrap(),
                commands: Mutex::default(),
                count: Mutex::default(),
                gate: Mutex::default(),
            });
            let asked = script.clone();
            let run: Run = Arc::new(move |command| Ok(asked.answer(command)));
            (script, run)
        }

        fn answer(&self, command: &JsValue) -> BrowserCommandResult {
            let gate = self.gate.lock().unwrap().clone();
            let index = {
                let mut count = self.count.lock().unwrap();
                *count += 1;
                self.commands.lock().unwrap().push(encode(command));
                *count - 1
            };
            if let Some(gate) = gate {
                gate.wait();
            }
            let last = self.answers.len().saturating_sub(1);
            let good = || serde_json::from_value(json!({ "ok": true, "elapsedMs": 0 })).unwrap();
            let answer = self.answers.get(index.min(last)).cloned();
            answer.unwrap_or_else(good)
        }

        /// The commands since the last call, once there are `count` of them.
        fn take(&self, count: usize) -> Vec<Value> {
            let started = Instant::now();
            while self.commands.lock().unwrap().len() < count && started.elapsed() < LIMIT {
                std::thread::sleep(Duration::from_micros(50));
            }
            std::mem::take(&mut *self.commands.lock().unwrap())
        }
    }

    /// What a step has given.
    enum Given {
        Nothing,
        Value(JsValue),
        Bytes(Vec<u8>),
        Locator(PlaywrightLocator),
        Locators(Vec<PlaywrightLocator>),
        Frame(PlaywrightFrameLocator),
        Event(PlaywrightEvent),
    }

    /// A value as the probe writes it.
    fn encode(value: &JsValue) -> Value {
        match value {
            JsValue::Undefined => json!({ "$undefined": true }),
            JsValue::Number(number) if !number.is_finite() => {
                json!({ "$number": to_js_string(*number) })
            }
            JsValue::Function(source) => json!({ "$function": source }),
            JsValue::RegExp { source, flags } => json!({ "$regexp": [source, flags] }),
            JsValue::Array(values) => values.iter().map(encode).collect(),
            JsValue::Object(members) => {
                let members = members.iter();
                let members = members.map(|(key, value)| (key.clone(), encode(value)));
                Value::Object(js_ordered(members.collect()))
            }
            value => value.to_json().unwrap_or(Value::Null),
        }
    }

    fn encode_given(given: &Given) -> Value {
        let object = |class: &str, fields: &[(&str, JsValue)]| {
            let fields = fields.iter().filter(|(_, value)| !value.is_undefined());
            let fields = fields.map(|(key, value)| (key.to_string(), encode(value)));
            json!({ "$class": class, "fields": fields.collect::<Map<_, _>>() })
        };
        let locator = |locator: &PlaywrightLocator| {
            let fields = [("selector", locator.selector().clone())];
            object(PlaywrightLocator::NAME, &fields)
        };
        match given {
            Given::Nothing => encode(&JsValue::Undefined),
            Given::Value(value) => encode(value),
            Given::Bytes(bytes) => json!({ "$bytes": bytes }),
            Given::Locator(one) => locator(one),
            Given::Locators(all) => all.iter().map(locator).collect(),
            Given::Frame(frame) => object(
                PlaywrightFrameLocator::NAME,
                &[("frameSelector", frame.frame_selector().clone())],
            ),
            Given::Event(PlaywrightEvent::Download(download)) => object(
                PlaywrightDownload::NAME,
                &[("downloadId", download.download_id().clone())],
            ),
            Given::Event(PlaywrightEvent::FileChooser(chooser)) => object(
                PlaywrightFileChooser::NAME,
                &[
                    ("fileChooserId", chooser.file_chooser_id().clone()),
                    ("multiple", chooser.is_multiple().into()),
                ],
            ),
        }
    }

    fn decode(value: &Value, made: &[Given]) -> JsValue {
        match value {
            Value::Array(values) => {
                JsValue::Array(values.iter().map(|one| decode(one, made)).collect())
            }
            Value::Object(members) => {
                if members.contains_key("$undefined") {
                    return JsValue::Undefined;
                }
                if let Some(number) = members.get("$number").and_then(Value::as_str) {
                    return JsValue::Number(parse_js_number(number));
                }
                if let Some(source) = members.get("$function").and_then(Value::as_str) {
                    return JsValue::Function(source.to_string());
                }
                if let Some(regexp) = members.get("$regexp") {
                    let part = |index: usize| regexp[index].as_str().unwrap().to_string();
                    return JsValue::RegExp {
                        // The row holds what `new RegExp` was given; its `source` escapes a slash.
                        source: part(0).replace('/', "\\/"),
                        flags: part(1),
                    };
                }
                if let Some(index) = members.get("$object").and_then(Value::as_u64) {
                    let Given::Locator(locator) = &made[index as usize] else {
                        panic!("step {index} made no locator");
                    };
                    return JsValue::Locator(Box::new(locator.clone()));
                }
                let members = members.iter();
                JsValue::Object(
                    members
                        .map(|(key, value)| (key.clone(), decode(value, made)))
                        .collect(),
                )
            }
            value => JsValue::from(value.clone()),
        }
    }

    /// The functions that the rows hand to `expectNavigation`; `gate` holds them up.
    fn action_of(function: &JsValue, gate: Option<Arc<Gate>>) -> Option<NavigationAction> {
        let JsValue::Function(source) = function else {
            return None;
        };
        let answer: Answer = match source.as_str() {
            "async () => 7" => Ok(7.0.into()),
            "() => 'now'" => Ok("now".into()),
            "() => 1" => Ok(1.0.into()),
            source if source.contains("throw new TypeError('own')") => {
                Err(BrowserClientError::type_error("own"))
            }
            source => panic!("an unknown function: {source}"),
        };
        Some(Box::new(move || {
            if let Some(gate) = gate {
                gate.wait();
            }
            answer
        }))
    }

    type Outcome = Result<Given, BrowserClientError>;

    fn call_locator(on: &PlaywrightLocator, method: &str, args: &[JsValue]) -> Outcome {
        let arg = |index: usize| args.get(index).unwrap_or(&JsValue::Undefined);
        let done = |outcome: Done| outcome.map(|()| Given::Nothing);
        let answer = |outcome: Answer| outcome.map(Given::Value);
        match method {
            "all" => on.all().map(Given::Locators),
            "allTextContents" => answer(on.all_text_contents(arg(0))),
            "and" => on.and(arg(0)).map(Given::Locator),
            "check" => done(on.check(arg(0))),
            "click" => done(on.click(arg(0))),
            "count" => answer(on.count()),
            "dblclick" => done(on.dblclick(arg(0))),
            "downloadMedia" => done(on.download_media(arg(0))),
            "evaluate" => answer(on.evaluate(arg(0), arg(1), arg(2))),
            "fill" => done(on.fill(arg(0), arg(1))),
            "filter" => on.filter(arg(0)).map(Given::Locator),
            "first" => Ok(Given::Locator(on.first())),
            "getAttribute" => answer(on.get_attribute(arg(0), arg(1))),
            "getByLabel" => on.get_by_label(arg(0), arg(1)).map(Given::Locator),
            "getByPlaceholder" => on.get_by_placeholder(arg(0), arg(1)).map(Given::Locator),
            "getByRole" => on.get_by_role(arg(0), arg(1)).map(Given::Locator),
            "getByTestId" => on.get_by_test_id(arg(0)).map(Given::Locator),
            "getByText" => on.get_by_text(arg(0), arg(1)).map(Given::Locator),
            "innerText" => answer(on.inner_text(arg(0))),
            "isEnabled" => answer(on.is_enabled()),
            "isVisible" => answer(on.is_visible()),
            "last" => Ok(Given::Locator(on.last())),
            "locator" => on.locator(arg(0), arg(1)).map(Given::Locator),
            "nth" => on.nth(arg(0)).map(Given::Locator),
            "or" => on.or(arg(0)).map(Given::Locator),
            "press" => done(on.press(arg(0), arg(1))),
            "selectOption" => done(on.select_option(arg(0), arg(1))),
            "setChecked" => done(on.set_checked(arg(0), arg(1))),
            "textContent" => answer(on.text_content(arg(0))),
            "type" => done(on.type_(arg(0), arg(1))),
            "uncheck" => done(on.uncheck(arg(0))),
            "waitFor" => done(on.wait_for(arg(0))),
            method => panic!("no member {method}"),
        }
    }

    fn call_api(
        on: &PlaywrightAPI,
        method: &str,
        args: &[JsValue],
        gate: Option<Arc<Gate>>,
    ) -> Outcome {
        let arg = |index: usize| args.get(index).unwrap_or(&JsValue::Undefined);
        let done = |outcome: Done| outcome.map(|()| Given::Nothing);
        let answer = |outcome: Answer| outcome.map(Given::Value);
        match method {
            "domSnapshot" => answer(on.dom_snapshot()),
            "elementInfo" => answer(on.element_info(arg(0))),
            "elementScreenshot" => on.element_screenshot(arg(0)).map(Given::Bytes),
            "evaluate" => answer(on.evaluate(arg(0), arg(1), arg(2))),
            "expectNavigation" => answer(on.expect_navigation(action_of(arg(0), gate), arg(1))),
            "frameLocator" => on.frame_locator(arg(0)).map(Given::Frame),
            "getByLabel" => on.get_by_label(arg(0), arg(1)).map(Given::Locator),
            "getByPlaceholder" => on.get_by_placeholder(arg(0), arg(1)).map(Given::Locator),
            "getByRole" => on.get_by_role(arg(0), arg(1)).map(Given::Locator),
            "getByTestId" => on.get_by_test_id(arg(0)).map(Given::Locator),
            "getByText" => on.get_by_text(arg(0), arg(1)).map(Given::Locator),
            "locator" => on.locator(arg(0)).map(Given::Locator),
            "waitForEvent" => on.wait_for_event(arg(0), arg(1)).map(Given::Event),
            "waitForLoadState" => done(on.wait_for_load_state(arg(0))),
            "waitForTimeout" => done(on.wait_for_timeout(arg(0))),
            "waitForURL" => done(on.wait_for_url(arg(0), arg(1))),
            method => panic!("no member {method}"),
        }
    }

    fn call_made(on: &Given, method: &str, args: &[JsValue]) -> Outcome {
        let arg = |index: usize| args.get(index).unwrap_or(&JsValue::Undefined);
        match on {
            Given::Locator(on) => call_locator(on, method, args),
            Given::Frame(on) => match method {
                "frameLocator" => on.frame_locator(arg(0)).map(Given::Frame),
                "getByLabel" => on.get_by_label(arg(0), arg(1)).map(Given::Locator),
                "getByPlaceholder" => on.get_by_placeholder(arg(0), arg(1)).map(Given::Locator),
                "getByRole" => on.get_by_role(arg(0), arg(1)).map(Given::Locator),
                "getByTestId" => on.get_by_test_id(arg(0)).map(Given::Locator),
                "getByText" => on.get_by_text(arg(0), arg(1)).map(Given::Locator),
                "locator" => on.locator(arg(0)).map(Given::Locator),
                method => panic!("no member {method}"),
            },
            Given::Event(PlaywrightEvent::Download(on)) => {
                assert_eq!(method, "path");
                on.path(arg(0)).map(Given::Value)
            }
            Given::Event(PlaywrightEvent::FileChooser(on)) => match method {
                "isMultiple" => Ok(Given::Value(on.is_multiple().into())),
                "setFiles" => on.set_files(arg(0), arg(1)).map(|()| Given::Nothing),
                method => panic!("no member {method}"),
            },
            // The step before has failed and has made nothing.
            Given::Nothing => Err(JsValue::Undefined.read(method).err().unwrap()),
            _ => panic!("{method} of a value"),
        }
    }

    /// Plays one chain and gives its differences.
    fn play(row: &Value) -> Vec<String> {
        let (script, run) = Script::new(row["answers"].as_array().unwrap().clone());
        let api = create_playwright_api(run);
        let mut made: Vec<Given> = Vec::new();
        let mut wrong = Vec::new();
        for (index, step) in row["steps"].as_array().unwrap().iter().enumerate() {
            let method = step["method"].as_str().unwrap();
            let args = step["args"].as_array().unwrap();
            let args: Vec<JsValue> = args.iter().map(|arg| decode(arg, &made)).collect();
            let expected = &step["outcome"];
            // Which of the two of `expectNavigation` comes first is the row's: the other is held.
            let gate = Arc::new(Gate::default());
            let error = expected["error"]["name"].as_str();
            let navigation = method == "expectNavigation";
            let held = |by: bool| (navigation && by).then(|| gate.clone());
            *script.gate.lock().unwrap() = held(error == Some("TypeError"));
            let given = match step["on"].as_u64() {
                None => {
                    let gate = held(error == Some("BrowserCommandError"));
                    call_api(&api, method, &args, gate)
                }
                Some(on) => call_made(&made[on as usize], method, &args),
            };
            let outcome = match &given {
                Ok(given) => json!({ "value": encode_given(given) }),
                Err(error) => {
                    let mut shown = json!({ "name": error.name(), "message": error.message() });
                    if let Some(cause) = error.cause() {
                        shown["cause"] = json!(cause.name());
                    }
                    json!({ "error": shown })
                }
            };
            let wanted = step["commands"].as_array().unwrap();
            let commands = json!(script.take(wanted.len()));
            gate.open();
            made.push(given.unwrap_or(Given::Nothing));
            for (what, got, want) in [
                ("commands", &commands, &step["commands"]),
                ("outcome", &outcome, expected),
            ] {
                // The text shows the order of the keys as well.
                let (got, want) = (to_string(got), to_string(want));
                if got != want {
                    let short = |text: String| text.chars().take(160).collect::<String>();
                    wrong.push(format!(
                        "{} step {index} {method}, {what}: {} | {}",
                        row["name"],
                        short(got),
                        short(want)
                    ));
                }
            }
        }
        wrong
    }

    #[test]
    fn every_chain_goes_as_in_the_original() {
        let rows = rows("calls");
        let steps: usize = rows
            .iter()
            .map(|row| row["steps"].as_array().unwrap().len())
            .sum();
        assert_eq!((rows.len(), steps), (52, 377));
        let wrong: Vec<String> = rows.iter().flat_map(play).collect();
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} differences: {first:#?}", wrong.len());
    }

    #[test]
    fn every_visible_member_has_a_step() {
        let rows = rows("calls");
        let steps = rows.iter().flat_map(|row| row["steps"].as_array().unwrap());
        let called: HashSet<&str> = steps.map(|step| step["method"].as_str().unwrap()).collect();
        for class in [
            PlaywrightAPI::NAME,
            PlaywrightLocator::NAME,
            PlaywrightFrameLocator::NAME,
            PlaywrightDownload::NAME,
            PlaywrightFileChooser::NAME,
        ] {
            for member in public_members(class) {
                assert!(called.contains(member), "{class}.{member}");
            }
        }
    }

    #[test]
    fn the_classes_show_the_names_of_the_original() {
        let rows = rows("members");
        assert_eq!(rows.len(), 5);
        let id = json!({ "ok": true, "elapsedMs": 0, "value": { "id": "i" } });
        let (_, run) = Script::new(vec![id]);
        let api = create_playwright_api(run);
        let nothing = JsValue::Undefined;
        let locator = api.locator(&"a".into()).ok().unwrap();
        let frame = api.frame_locator(&"a".into()).ok().unwrap();
        let event = |name: &str| api.wait_for_event(&name.into(), &nothing).ok().unwrap();
        let (download, chooser) = (event("download"), event("filechooser"));
        for row in &rows {
            let shows = |name: &str| match row["class"].as_str().unwrap() {
                PlaywrightAPI::NAME => api.shows(name),
                PlaywrightLocator::NAME => locator.shows(name),
                PlaywrightFrameLocator::NAME => frame.shows(name),
                PlaywrightDownload::NAME => match &download {
                    PlaywrightEvent::Download(download) => download.shows(name),
                    PlaywrightEvent::FileChooser(_) => panic!("no download"),
                },
                _ => match &chooser {
                    PlaywrightEvent::FileChooser(chooser) => chooser.shows(name),
                    PlaywrightEvent::Download(_) => panic!("no file chooser"),
                },
            };
            for (list, wanted) in [("shown", true), ("hidden", false)] {
                for name in row[list].as_array().unwrap() {
                    let name = name.as_str().unwrap();
                    assert_eq!(shows(name), wanted, "{}.{name}", row["class"]);
                }
            }
        }
    }

    /// Read, not probed: the wrapper of the facade stands around the default one of the API object,
    /// and takes its place for the objects that the API makes.
    #[test]
    fn a_second_wrapper_holds_for_what_is_made_read_not_probed() {
        let (_, run) = Script::new(Vec::new());
        let wrap: ObjectWrapper = Arc::new(|_, name| name != "evaluate");
        let api = configure_playwright_object_wrapper(create_playwright_api(run), wrap);
        assert!(api.shows("locator") && !api.shows("evaluate") && !api.shows("owner"));
        let locator = api.locator(&"a".into()).ok().unwrap();
        assert!(locator.first().shows("owner") && !locator.first().shows("evaluate"));
    }

    /// lanes/t18/js_value_bytes_probe.out: what node 26.15.0 makes of a `Uint8Array`; 24.14.0 is not
    /// measured. That a selection of bytes passes for an object is read, not probed.
    #[test]
    fn bytes_answer_as_a_uint8_array_does() {
        let mut wrong = Vec::new();
        let mut count = 0;
        for line in include_str!("../../../../lanes/t18/js_value_bytes_probe.out").lines() {
            count += 1;
            let row: Value = serde_json::from_str(line).unwrap();
            let bytes = row["bytes"].as_array().unwrap().iter();
            let bytes = bytes.map(|one| u8::try_from(one.as_u64().unwrap()).unwrap());
            let value = JsValue::Bytes(bytes.collect());
            let inside = JsValue::object([
                ("a", value.clone()),
                ("b", JsValue::Array(vec![value.clone()])),
            ]);
            let one = |name: &str, number| (name.to_string(), JsValue::Number(number));
            let spread = JsValue::Object(vec![one("before", 1.0)]).spread(&value);
            let spread = spread.spread(&JsValue::Object(vec![one("after", 2.0)]));
            let entries = js_ordered(match spread.to_json() {
                Maybe::Value(Value::Object(members)) => members,
                _ => panic!("a spread is an object"),
            });
            let entries = entries.into_iter().map(|(key, value)| json!([key, value]));
            let number = match value.to_number() {
                number if number.is_nan() => json!("NaN"),
                number => Value::Number(canonical(number).unwrap()),
            };
            let seen = [
                ("text", json!(value.to_text())),
                ("number", number),
                ("truthy", json!(value.is_truthy())),
                ("json", json!(value.quoted())),
                ("json_inside", json!(inside.quoted())),
                ("spread", entries.collect()),
            ];
            for (field, seen) in seen {
                if row[field] != seen {
                    wrong.push(format!("{} {field}: {seen}", row["name"]));
                }
            }
        }
        let refused = normalize_selections(&JsValue::Bytes(vec![1]))
            .err()
            .unwrap();
        let wanted = "locator.selectOption requires value, label, or index for each selection";
        if refused.message() != wanted {
            wrong.push(format!("selection: {}", refused.message()));
        }
        assert_eq!((count, wrong), (4, Vec::<String>::new()));
    }

    /// Read, not probed: the owner is the API object of one tab.
    #[test]
    fn locators_of_two_tabs_do_not_go_together_read_not_probed() {
        let (_, run) = Script::new(Vec::new());
        let of_a_tab = || create_playwright_api(run.clone()).locator(&"a".into());
        let (one, other) = (of_a_tab().ok().unwrap(), of_a_tab().ok().unwrap());
        let error = one.and(&JsValue::Locator(Box::new(other))).err().unwrap();
        assert_eq!(error.message(), "Locators must belong to the same tab");
    }
}
