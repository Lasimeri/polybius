//! Port of `apps/zcode-cli/packages/adapters/src/browser/playwright-command.ts` (259 lines): the
//! actions of the agent's `tab.playwright` on a page of the managed browser.
//!
//! The three texts for the page stay the original's JavaScript; what they do there is read, not
//! probed.
//!
//! What differs: a result without its duration (`PartialResult`) is a [`BrowserCommandResult`]
//! whose `elapsed_ms` is 0 until the runtime sets it.

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::browser_control_port::{
    BrowserCommandResult, BrowserExpressionKind, BrowserImage, BrowserImageMimeType,
    BrowserLoadState, BrowserPlaywrightAction, BrowserPlaywrightLocatorOperation,
    BrowserPlaywrightModifier, BrowserSelectOption, BrowserWaitUntil,
};
use zc_json::Maybe;
use zc_libs::codec::base64_encode;

use super::executable::{LibraryValue, with_object};
use super::request::BrowserError;
use super::snapshot::ManagedPage;
use crate::network::subprocess_env::node_platform;
use crate::plugins::helpers::js_string;

const DEFAULT_TIMEOUT_MS: i64 = 3_000;

/// `{ ok: true }`.
pub(super) fn ok_result() -> BrowserCommandResult {
    BrowserCommandResult {
        ok: true,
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
        error: None,
        meta: None,
        elapsed_ms: 0,
    }
}

/// `{ ok: true, image }` with a picture that the library gave.
pub(super) fn image_result(picture: LibraryValue) -> Result<BrowserCommandResult, BrowserError> {
    let LibraryValue::Bytes(bytes) = picture else {
        return Err(BrowserError::new("The browser library gave no picture"));
    };
    Ok(BrowserCommandResult {
        image: Some(BrowserImage {
            base64: base64_encode(&bytes),
            mime_type: BrowserImageMimeType::ImagePng,
        }),
        ..ok_result()
    })
}

/// A value of the page; `undefined` is absent.
fn value_of(value: LibraryValue) -> Maybe<Value> {
    match value {
        LibraryValue::Json(Value::Null) => Maybe::Null,
        LibraryValue::Json(value) => Maybe::Value(value),
        _ => Maybe::Absent,
    }
}

fn timeout_ms(value: Option<i64>) -> i64 {
    value.map_or(DEFAULT_TIMEOUT_MS, |value| {
        value.clamp(1, DEFAULT_TIMEOUT_MS)
    })
}

fn modifiers(values: Option<&[BrowserPlaywrightModifier]>) -> Vec<BrowserPlaywrightModifier> {
    let platform = match node_platform() {
        "darwin" => BrowserPlaywrightModifier::Meta,
        _ => BrowserPlaywrightModifier::Control,
    };
    values
        .unwrap_or_default()
        .iter()
        .map(|value| match value {
            BrowserPlaywrightModifier::ControlOrMeta => platform,
            other => *other,
        })
        .collect()
}

/// Runs an expression of the model in the page, for at most `budget_ms`. A function is called with
/// `arg`; an absent `arg` is `undefined`.
pub fn evaluate_page(
    page: ManagedPage<'_>,
    expression: &str,
    expression_kind: BrowserExpressionKind,
    arg: &Maybe<Value>,
    budget_ms: i64,
) -> Result<Maybe<Value>, BrowserError> {
    let library = page.library;
    let LibraryValue::Object(context) = page.call("context", Vec::new())? else {
        return Err(BrowserError::new("The browser library gave no context"));
    };
    let session = vec![LibraryValue::Object(page.page)];
    let client = library.call(context, "newCDPSession", session)?;
    with_object(library, client, |client| {
        let source = match expression_kind {
            BrowserExpressionKind::Function => {
                let arg = match arg {
                    Maybe::Absent => "undefined".to_string(),
                    Maybe::Null => "null".to_string(),
                    Maybe::Value(arg) => zc_json::stringify::to_string(arg),
                };
                format!("({expression})({arg})")
            }
            BrowserExpressionKind::String => expression.to_string(),
        };
        let options = json!({
            "expression": source,
            "awaitPromise": true,
            "returnByValue": true,
            "timeout": budget_ms,
        });
        let arguments = vec![
            LibraryValue::Json(json!("Runtime.evaluate")),
            LibraryValue::Json(options),
        ];
        let raw = library.call(client, "send", arguments);
        // A session that cannot be left changes nothing of the answer.
        let _ = library.call(client, "detach", Vec::new());
        let LibraryValue::Json(mut raw) = raw? else {
            return Ok(Maybe::Absent);
        };
        let details = &raw["exceptionDetails"];
        if !details.is_null() {
            let message = details["exception"]["description"]
                .as_str()
                .or(details["text"].as_str())
                .unwrap_or("Playwright evaluate failed");
            return Err(BrowserError::new(format!(
                "playwright.evaluate failed: {message}"
            )));
        }
        let value = raw["result"].as_object_mut();
        Ok(match value.and_then(|result| result.remove("value")) {
            None => Maybe::Absent,
            Some(value) => value_of(LibraryValue::Json(value)),
        })
    })
}

/// `selections` as the library takes them: one of index, label and value, in this order.
fn selections(selections: Option<&[BrowserSelectOption]>) -> Value {
    let selections = selections.unwrap_or_default().iter();
    selections
        .map(|selection| match (&selection.index, &selection.label) {
            (Some(index), _) => json!({ "index": index }),
            (None, Some(label)) => json!({ "label": label }),
            (None, None) => json!({ "value": selection.value.as_deref().unwrap_or("") }),
        })
        .collect()
}

/// An object literal whose absent members are `undefined`.
fn options<const N: usize>(members: [(&str, Option<Value>); N]) -> LibraryValue {
    let members = members.into_iter();
    let members = members.filter_map(|(name, value)| Some((name.to_string(), value?)));
    LibraryValue::Json(Value::Object(members.collect::<Map<_, _>>()))
}

/// The answer of a locator; an operation without one is absent.
fn run_locator_action(
    page: ManagedPage<'_>,
    action: &BrowserPlaywrightAction,
) -> Result<Maybe<Value>, BrowserError> {
    use BrowserPlaywrightLocatorOperation as Operation;
    let BrowserPlaywrightAction::Locator {
        selector,
        operation,
        value,
        attribute,
        checked,
        replace,
        force,
        button,
        modifiers: keys,
        state,
        selections: chosen,
        timeout_ms: wanted,
        ..
    } = action
    else {
        return Ok(Maybe::Absent);
    };
    let library = page.library;
    let locator = page.call("locator", vec![LibraryValue::Json(json!(selector))])?;
    with_object(library, locator, |locator| {
        let timeout = Some(json!(timeout_ms(*wanted)));
        let within = || options([("timeout", timeout.clone())]);
        let ask = |method: &str, arguments: Vec<LibraryValue>| {
            library.call(locator, method, arguments).map(value_of)
        };
        let act = |method: &str, arguments: Vec<LibraryValue>| {
            ask(method, arguments).map(|_| Maybe::Absent)
        };
        let text = || {
            let text = value.value_ref().map(js_string).unwrap_or_default();
            LibraryValue::Json(json!(text))
        };
        let click = |method: &str| {
            let click = options([
                ("button", button.map(|button| json!(button))),
                ("force", force.map(|force| json!(force))),
                ("modifiers", Some(json!(modifiers(keys.as_deref())))),
                ("timeout", timeout.clone()),
            ]);
            act(method, vec![click])
        };
        match operation {
            Operation::AllTextContents => ask("allTextContents", Vec::new()),
            Operation::Count => ask("count", Vec::new()),
            Operation::GetAttribute => {
                let attribute = json!(attribute.as_deref().unwrap_or(""));
                ask(
                    "getAttribute",
                    vec![LibraryValue::Json(attribute), within()],
                )
            }
            Operation::InnerText => ask("innerText", vec![within()]),
            Operation::IsEnabled => ask("isEnabled", vec![within()]),
            Operation::IsVisible => ask("isVisible", Vec::new()),
            Operation::TextContent => ask("textContent", vec![within()]),
            Operation::Click => click("click"),
            Operation::Dblclick => click("dblclick"),
            Operation::Fill if *replace == Some(false) => {
                act("pressSequentially", vec![text(), within()])
            }
            Operation::Fill => act("fill", vec![text(), within()]),
            Operation::Press => act("press", vec![text(), within()]),
            Operation::SelectOption => {
                let chosen = LibraryValue::Json(selections(chosen.as_deref()));
                act("selectOption", vec![chosen, within()])
            }
            Operation::SetChecked => {
                let checked = LibraryValue::Json(json!(checked.unwrap_or(true)));
                let options = options([
                    ("force", force.map(|force| json!(force))),
                    ("timeout", timeout.clone()),
                ]);
                act("setChecked", vec![checked, options])
            }
            Operation::WaitFor => {
                let state = state.map_or(json!("visible"), |state| json!(state));
                let options = options([("state", Some(state)), ("timeout", timeout.clone())]);
                act("waitFor", vec![options])
            }
            Operation::DownloadMedia | Operation::Evaluate => Err(BrowserError::new(format!(
                "Playwright locator operation '{}' is unavailable",
                js_string(&json!(operation))
            ))),
        }
    })
}

/// Runs in the web page: what stands at a point.
const ELEMENTS_AT_POINT: &str = r#"({ x, y, includeNonInteractable }) => document
                    .elementsFromPoint(x, y)
                    .filter((element) => includeNonInteractable ||
                    element.matches("a,button,input,select,textarea,[role],[tabindex]"))
                    .map((element) => {
                    const rect = element.getBoundingClientRect();
                    const text = (element.innerText ||
                        element.textContent ||
                        "").trim();
                    return {
                        tagName: element.tagName.toLowerCase(),
                        role: element.getAttribute("role"),
                        visibleText: text || null,
                        ariaName: element.getAttribute("aria-label") || text || null,
                        testId: element.getAttribute("data-testid"),
                        boundingBox: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
                        preview: element.outerHTML.slice(0, 300),
                        selector: {
                            primary: element.id ? `#${element.id}` : element.tagName.toLowerCase(),
                            candidates: [],
                        },
                    };
                })"#;

const MARKER_ATTRIBUTE: &str = "data-zcode-element-screenshot";

/// Runs in the web page: frames the elements at a point and answers how many they are.
const MARK_ELEMENTS: &str = r#"({ x, y, includeNonInteractable, markerAttribute }) => {
                const elements = document
                    .elementsFromPoint(x, y)
                    .filter((element) => includeNonInteractable ||
                    element.matches("a,button,input,select,textarea,[role],[tabindex]"));
                let marked = 0;
                for (const element of elements) {
                    const rect = element.getBoundingClientRect();
                    if (rect.width <= 0 || rect.height <= 0)
                        continue;
                    const marker = document.createElement("div");
                    marker.setAttribute(markerAttribute, "");
                    Object.assign(marker.style, {
                        border: "2px solid #ff2d55",
                        boxSizing: "border-box",
                        height: `${rect.height}px`,
                        left: `${rect.left}px`,
                        pointerEvents: "none",
                        position: "fixed",
                        top: `${rect.top}px`,
                        width: `${rect.width}px`,
                        zIndex: "2147483647",
                    });
                    document.documentElement.append(marker);
                    marked += 1;
                }
                return marked;
            }"#;

/// Runs in the web page: takes the frames away.
const UNMARK_ELEMENTS: &str = "(attribute) => document.querySelectorAll(`[${attribute}]`).forEach((element) => element.remove())";

/// `page.evaluate(text, argument)`.
fn evaluate_text(
    page: ManagedPage<'_>,
    text: &'static str,
    argument: Value,
) -> Result<LibraryValue, BrowserError> {
    let function = LibraryValue::PageFunction(text);
    page.call("evaluate", vec![function, LibraryValue::Json(argument)])
}

/// Runs one Playwright action of the agent.
pub fn execute_managed_playwright_action(
    page: ManagedPage<'_>,
    action: &BrowserPlaywrightAction,
) -> Result<BrowserCommandResult, BrowserError> {
    use BrowserPlaywrightAction as Action;
    let library = page.library;
    let unavailable = |name: &str| {
        Err(BrowserError::new(format!(
            "Playwright action '{name}' is unavailable"
        )))
    };
    let value = match action {
        Action::DomSnapshot => {
            let html = page.call("locator", vec![LibraryValue::Json(json!("html"))])?;
            value_of(with_object(library, html, |html| {
                let options = json!({ "timeout": DEFAULT_TIMEOUT_MS });
                library.call(html, "ariaSnapshot", vec![LibraryValue::Json(options)])
            })?)
        }
        Action::ElementInfo { .. } => {
            value_of(evaluate_text(page, ELEMENTS_AT_POINT, json!(action))?)
        }
        Action::ElementScreenshot { .. } => {
            let mut argument = json!(action);
            argument["markerAttribute"] = json!(MARKER_ATTRIBUTE);
            let count = evaluate_text(page, MARK_ELEMENTS, argument)?;
            if value_of(count).value_ref().and_then(Value::as_f64) == Some(0.0) {
                return Err(BrowserError::new(
                    "No matching element was found at the requested point",
                ));
            }
            let options = LibraryValue::Json(json!({ "type": "png" }));
            let picture = page.call("screenshot", vec![options]);
            // Frames that stay behind are no failure of the picture.
            let _ = evaluate_text(page, UNMARK_ELEMENTS, json!(MARKER_ATTRIBUTE));
            return image_result(picture?);
        }
        Action::Evaluate {
            expression,
            expression_kind,
            arg,
            timeout_ms: wanted,
        } => evaluate_page(page, expression, *expression_kind, arg, timeout_ms(*wanted))?,
        Action::WaitForLoadState {
            state,
            timeout_ms: wanted,
        } => {
            let state = state.unwrap_or(BrowserLoadState::Load);
            if state == BrowserLoadState::Networkidle {
                return Err(BrowserError::new(
                    "playwright_wait_for_load_state does not support networkidle",
                ));
            }
            let options = json!({ "timeout": timeout_ms(*wanted) });
            page.call(
                "waitForLoadState",
                vec![
                    LibraryValue::Json(json!(state)),
                    LibraryValue::Json(options),
                ],
            )?;
            Maybe::Absent
        }
        Action::WaitForUrl {
            url,
            wait_until,
            timeout_ms: wanted,
        } => {
            let wait_until = wait_until.unwrap_or(BrowserWaitUntil::Load);
            if wait_until == BrowserWaitUntil::Networkidle {
                return Err(BrowserError::new(
                    "playwright_wait_for_url does not support networkidle",
                ));
            }
            let options = json!({ "timeout": timeout_ms(*wanted), "waitUntil": wait_until });
            page.call(
                "waitForURL",
                vec![LibraryValue::Json(json!(url)), LibraryValue::Json(options)],
            )?;
            Maybe::Absent
        }
        Action::Locator { .. } => run_locator_action(page, action)?,
        Action::WaitForEvent { .. } => return unavailable("waitForEvent"),
        Action::DownloadPath { .. } => return unavailable("downloadPath"),
        Action::FileChooserSetFiles { .. } => return unavailable("fileChooserSetFiles"),
    };
    Ok(BrowserCommandResult {
        value,
        ..ok_result()
    })
}

#[cfg(test)]
mod tests {
    use super::super::executable::PlaywrightLibrary;
    use super::super::executable::scripted::ScriptedLibrary;
    use super::super::snapshot::PageRefs;
    use super::*;

    fn rows() -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_playwright_command_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn texts(rows: &[Value]) -> Vec<String> {
        serde_json::from_value(rows[0]["texts"].clone()).unwrap()
    }

    #[test]
    fn the_texts_for_the_page_are_the_originals() {
        assert!(texts(&rows()) == [ELEMENTS_AT_POINT, MARK_ELEMENTS, UNMARK_ELEMENTS]);
    }

    /// Every action of lanes/t18/browser_playwright_command_probe.out: its result, the calls of
    /// the library in their order, and that no locator and no session stays behind.
    #[test]
    fn actions_run_as_the_originals() {
        let rows = rows();
        let texts = texts(&rows);
        let mut wrong = Vec::new();
        for row in &rows[1..] {
            let library = ScriptedLibrary::new(&row["script"], &texts);
            let page = ManagedPage {
                library: &*library as &dyn PlaywrightLibrary,
                page: library.object("page"),
                refs: &PageRefs::default(),
            };
            let answer = if row["kind"] == "evaluate" {
                evaluate_page(
                    page,
                    row["expression"].as_str().unwrap(),
                    serde_json::from_value(row["expressionKind"].clone()).unwrap(),
                    &Maybe::Value(row["arg"].clone()),
                    row["budgetMs"].as_i64().unwrap(),
                )
                .map(|value| json!(value.value()))
            } else {
                let action = serde_json::from_value(row["action"].clone()).unwrap();
                execute_managed_playwright_action(page, &action).map(|result| {
                    let mut result = json!(result);
                    result.as_object_mut().unwrap().remove("elapsedMs");
                    result
                })
            };
            let is_right = match &answer {
                Ok(value) => row.get("value") == Some(value),
                Err(error) => {
                    row["error"] == json!({ "name": error.name, "message": error.message })
                }
            };
            let log = library.log();
            let made = ["locator", "client"].map(|name| {
                let is_named = |one: &&Value| {
                    let call = one["call"].as_str().unwrap();
                    call.split_once('.').unwrap().0 == name
                };
                log.as_array().unwrap().iter().any(|one| is_named(&one))
            });
            let disposed = library.disposed();
            let is_tidy = ["locator", "client"]
                .iter()
                .zip(made)
                .all(|(name, made)| !made || disposed.iter().any(|one| one == name));
            if !is_right || !is_tidy || log != row["log"] {
                wrong.push(format!("{}{}: {answer:?}", row["action"], row["kind"]));
            }
        }
        let first: Vec<&str> = wrong.iter().take(5).map(String::as_str).collect();
        assert_eq!(
            (rows.len() - 1, wrong.len()),
            (138, 0),
            "{}",
            first.join("\n")
        );
    }
}
