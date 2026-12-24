//! Port of `apps/zcode-cli/packages/adapters/src/browser/page-command.ts` (301 lines): the commands
//! of the agent that act on one page of the managed browser.
//!
//! The four texts for the page stay the original's JavaScript; what they do there is read, not
//! probed.
//!
//! What differs: a wait takes a clock and ends with the signal of its command, where the original
//! leaves its timer behind; nobody reads the answer then. The `Response` of a navigation is an
//! object of the library that nobody needs, so it is disposed.

use std::time::Duration;

use serde_json::{Value, json};
use zc_contracts::interfaces::browser_control_port::{
    BrowserCommand, BrowserCommandError, BrowserCommandResult, BrowserErrorCode,
    BrowserExpressionKind, BrowserKeyModifier, BrowserPageState, BrowserPoint,
};
use zc_json::{Maybe, number};
use zc_net::url::Url;
use zc_rt::{CancelToken, Clock};

use super::executable::{LibraryObject, LibraryValue, with_object};
use super::playwright_command::{
    evaluate_page, execute_managed_playwright_action, image_result, ok_result,
};
use super::request::BrowserError;
use super::snapshot::{
    ManagedPage, capture_managed_cdp_snapshot, resolve_snapshot_element, resolve_snapshot_ref,
};
use crate::network::subprocess_env::node_platform;
use crate::plugins::helpers::js_string;

const NAVIGATION_TIMEOUT_MS: i64 = 30_000;

type Outcome<T> = Result<T, BrowserError>;

/// Whether the managed browser may go to this address: http, https and `about:blank`.
pub fn is_allowed_managed_browser_url(raw_url: &str) -> bool {
    Url::parse(raw_url)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") || url.href() == "about:blank")
}

/// The key that the library knows for a modifier or a key of the agent.
fn normalized_key(key: &str) -> &str {
    match key {
        "ControlOrMeta" if node_platform() == "darwin" => "Meta",
        "ControlOrMeta" => "Control",
        other => other,
    }
}

fn data(value: impl Into<Value>) -> LibraryValue {
    LibraryValue::Json(value.into())
}

fn num(value: f64) -> LibraryValue {
    data(json!(number::canonical(value)))
}

/// `finally`: what fails at the end stands in the place of the outcome.
fn finally<T>(outcome: Outcome<T>, end: Outcome<()>) -> Outcome<T> {
    end.and(outcome)
}

/// Calls a method of the page whose answer nobody needs.
fn act(page: ManagedPage<'_>, method: &str, arguments: Vec<LibraryValue>) -> Outcome<()> {
    page.call(method, arguments).map(drop)
}

/// Runs `action` while `keys` are held. A key that cannot be pressed leaves those before it down.
fn while_held(
    page: ManagedPage<'_>,
    keys: &[String],
    action: impl FnOnce() -> Outcome<()>,
) -> Outcome<()> {
    for key in keys {
        act(page, "keyboard.down", vec![data(key.as_str())])?;
    }
    let outcome = action();
    let release = |key: &String| act(page, "keyboard.up", vec![data(key.as_str())]);
    finally(outcome, keys.iter().rev().try_for_each(release))
}

fn with_modifiers(
    page: ManagedPage<'_>,
    modifiers: Option<&[BrowserKeyModifier]>,
    action: impl FnOnce() -> Outcome<()>,
) -> Outcome<()> {
    let modifiers = modifiers.unwrap_or_default().iter();
    let keys: Vec<String> = modifiers
        .map(|modifier| normalized_key(&js_string(&json!(modifier))).to_string())
        .collect();
    while_held(page, &keys, action)
}

fn element_for_ref(page: ManagedPage<'_>, ref_: &str) -> Outcome<LibraryObject> {
    resolve_snapshot_element(page, ref_).ok_or_else(|| {
        BrowserError::new(format!(
            "Browser ref '{ref_}' is stale or unavailable. Take a fresh snapshot before retrying."
        ))
    })
}

/// Calls a method of the element behind a ref.
fn call_on_ref(
    page: ManagedPage<'_>,
    ref_: &str,
    method: &str,
    arguments: Vec<LibraryValue>,
) -> Outcome<LibraryValue> {
    let element = element_for_ref(page, ref_)?;
    page.library.call(element, method, arguments)
}

/// A ref that was given; the empty text counts as none.
fn given(ref_: &Option<String>) -> Option<&str> {
    ref_.as_deref().filter(|ref_| !ref_.is_empty())
}

fn point_for(
    page: ManagedPage<'_>,
    ref_: Option<&str>,
    point: Option<BrowserPoint>,
) -> Outcome<BrowserPoint> {
    if let Some(ref_) = ref_ {
        return resolve_snapshot_ref(page, ref_)?.ok_or_else(|| {
            BrowserError::new(format!("Browser ref '{ref_}' is stale or unavailable"))
        });
    }
    point.ok_or_else(|| BrowserError::new("Browser action requires a ref or x/y coordinates"))
}

/// The point of two coordinates that were both given.
fn point_of(x: Option<f64>, y: Option<f64>) -> Option<BrowserPoint> {
    Some(BrowserPoint { x: x?, y: y? })
}

/// Runs in the web page: how far it is scrolled.
const SCROLL_STATE: &str = "() => ({
            scrollX: Math.round(window.scrollX),
            scrollY: Math.round(window.scrollY),
        })";

/// Runs in the web page: scrolls it by a distance.
const SCROLL_BY: &str = "({ x, y }) => window.scrollBy(x, y)";

/// Runs in the web page: scrolls it to an element.
const SCROLL_INTO_VIEW: &str = "(element) => element.scrollIntoView()";

/// Runs in the web page: its middle.
const MIDDLE: &str = "() => ({ x: window.innerWidth / 2, y: window.innerHeight / 2 })";

/// What the agent is told of a page: address, title, history, scroll position and viewport.
pub fn read_managed_page_state(page: ManagedPage<'_>) -> Outcome<BrowserPageState> {
    let library = page.library;
    let LibraryValue::Object(context) = page.call("context", Vec::new())? else {
        return Err(BrowserError::new("The browser library gave no context"));
    };
    let session = vec![LibraryValue::Object(page.page)];
    let client = library.call(context, "newCDPSession", session)?;
    with_object(library, client, |client| {
        let state = state_through(page, client);
        // A session that cannot be left changes nothing of the answer.
        let _ = library.call(client, "detach", Vec::new());
        state
    })
}

fn state_through(page: ManagedPage<'_>, client: LibraryObject) -> Outcome<BrowserPageState> {
    let json_of = |value: LibraryValue| match value {
        LibraryValue::Json(value) => value,
        _ => Value::Null,
    };
    let method = vec![data("Page.getNavigationHistory")];
    let history = json_of(page.library.call(client, "send", method)?);
    let current_index = history["currentIndex"].as_f64().unwrap_or(0.0);
    let entry_count = history["entries"].as_array().map_or(1, Vec::len) as f64;
    let viewport = json_of(page.call("viewportSize", Vec::new())?);
    let function = vec![LibraryValue::PageFunction(SCROLL_STATE)];
    let scroll = match page.call("evaluate", function) {
        Ok(scroll) => json_of(scroll),
        Err(_) => json!({ "scrollX": 0, "scrollY": 0 }),
    };
    let url = json_of(page.call("url", Vec::new())?);
    let title = page.call("title", Vec::new()).map(json_of);
    Ok(BrowserPageState {
        url: url.as_str().unwrap_or_default().to_string(),
        title: title
            .ok()
            .and_then(|title| title.as_str().map(String::from))
            .unwrap_or_default(),
        can_go_back: current_index > 0.0,
        can_go_forward: current_index + 1.0 < entry_count,
        scroll_x: scroll["scrollX"].as_f64(),
        scroll_y: scroll["scrollY"].as_f64(),
        viewport_width: viewport["width"].as_f64(),
        viewport_height: viewport["height"].as_f64(),
    })
}

/// Presses the last key while the keys before it are held.
fn press_keys(page: ManagedPage<'_>, keys: &[String]) -> Outcome<()> {
    let keys: Vec<String> = keys
        .iter()
        .map(|key| normalized_key(key).to_string())
        .collect();
    let Some((last, modifiers)) = keys.split_last() else {
        return Ok(());
    };
    while_held(page, modifiers, || {
        act(page, "keyboard.press", vec![data(last.as_str())])
    })
}

fn drag_path(page: ManagedPage<'_>, path: &[BrowserPoint]) -> Outcome<()> {
    let Some((first, rest)) = path.split_first() else {
        return Err(BrowserError::new("Browser drag requires a non-empty path"));
    };
    act(page, "mouse.move", vec![num(first.x), num(first.y)])?;
    act(page, "mouse.down", Vec::new())?;
    let outcome = rest.iter().try_for_each(|point| {
        let steps = data(json!({ "steps": 4 }));
        act(page, "mouse.move", vec![num(point.x), num(point.y), steps])
    });
    finally(outcome, act(page, "mouse.up", Vec::new()))
}

/// Goes somewhere by `method` and answers where the page is then.
fn navigate(
    page: ManagedPage<'_>,
    method: &str,
    url: Option<&str>,
) -> Outcome<BrowserCommandResult> {
    let options = json!({ "timeout": NAVIGATION_TIMEOUT_MS, "waitUntil": "load" });
    let arguments = url.map(data).into_iter().chain([data(options)]).collect();
    if let LibraryValue::Object(response) = page.call(method, arguments)? {
        page.library.dispose(response);
    }
    state_result(page)
}

fn state_result(page: ManagedPage<'_>) -> Outcome<BrowserCommandResult> {
    Ok(BrowserCommandResult {
        state: Some(read_managed_page_state(page)?),
        ..ok_result()
    })
}

fn failure(code: BrowserErrorCode, message: String) -> BrowserCommandResult {
    BrowserCommandResult {
        ok: false,
        error: Some(BrowserCommandError {
            code,
            message,
            side_effect: None,
        }),
        ..ok_result()
    }
}

/// The delay that node gives a timer: one that it cannot hold becomes 1 ms.
fn timer_delay(timeout_ms: i64) -> Duration {
    match timeout_ms {
        1..=2_147_483_647 => Duration::from_millis(timeout_ms.unsigned_abs()),
        _ => Duration::from_millis(1),
    }
}

/// Runs one command on a page. Tabs, dialogs and capabilities are not commands of a page.
pub fn execute_managed_page_command(
    page: ManagedPage<'_>,
    command: &BrowserCommand,
    clock: &dyn Clock,
    signal: &CancelToken,
) -> Outcome<BrowserCommandResult> {
    use BrowserCommand as Command;
    let png = || data(json!({ "type": "png" }));
    match command {
        Command::Navigate { url, .. } => {
            if !is_allowed_managed_browser_url(url) {
                return Ok(failure(
                    BrowserErrorCode::NavigationBlocked,
                    format!("Navigation URL is not allowed: {url}"),
                ));
            }
            return navigate(page, "goto", Some(url));
        }
        Command::Back { .. } => return navigate(page, "goBack", None),
        Command::Forward { .. } => return navigate(page, "goForward", None),
        Command::Reload { .. } => return navigate(page, "reload", None),
        Command::GetState { .. } => return state_result(page),
        Command::Snapshot {
            max_elements,
            include_hidden,
            ..
        } => {
            let max_elements = max_elements.map(|max| max as f64);
            let snapshot = capture_managed_cdp_snapshot(page, max_elements, *include_hidden)?;
            return Ok(BrowserCommandResult {
                snapshot: Some(snapshot),
                ..ok_result()
            });
        }
        Command::Screenshot {
            ref_,
            full_page,
            clip,
            ..
        } => {
            if let Some(ref_) = given(ref_) {
                return image_result(call_on_ref(page, ref_, "screenshot", vec![png()])?);
            }
            let mut options = json!({ "type": "png" });
            if let Some(full_page) = full_page {
                options["fullPage"] = json!(full_page);
            }
            if let Some(clip) = clip {
                options["clip"] = json!(clip);
            }
            return image_result(page.call("screenshot", vec![data(options)])?);
        }
        Command::Click {
            ref_,
            x,
            y,
            button,
            double_click,
            modifiers,
            ..
        } => {
            let point = point_for(page, given(ref_), point_of(*x, *y))?;
            let clicks = if *double_click == Some(true) { 2 } else { 1 };
            let mut options = json!({ "clickCount": clicks });
            if let Some(button) = button {
                options["button"] = json!(button);
            }
            with_modifiers(page, modifiers.as_deref(), || {
                let arguments = vec![num(point.x), num(point.y), data(options)];
                act(page, "mouse.click", arguments)
            })?;
        }
        Command::Fill { ref_, value, .. } => {
            call_on_ref(page, ref_, "fill", vec![data(value.as_str())])?;
        }
        Command::Type { ref_, text, .. } => {
            if let Some(ref_) = given(ref_) {
                call_on_ref(page, ref_, "focus", Vec::new())?;
            }
            act(page, "keyboard.type", vec![data(text.as_str())])?;
        }
        Command::Press {
            key,
            ref_,
            modifiers,
            ..
        } => {
            let key = vec![data(key.as_str())];
            match given(ref_) {
                Some(ref_) => call_on_ref(page, ref_, "press", key).map(drop)?,
                None => with_modifiers(page, modifiers.as_deref(), || {
                    act(page, "keyboard.press", key)
                })?,
            }
        }
        Command::CuaKeypress { keys, .. } => press_keys(page, keys)?,
        Command::Scroll { ref_, x, y, .. } => {
            if let Some(ref_) = given(ref_) {
                let function = LibraryValue::PageFunction(SCROLL_INTO_VIEW);
                call_on_ref(page, ref_, "evaluate", vec![function])?;
            }
            let distance = BrowserPoint {
                x: x.unwrap_or(0.0),
                y: y.unwrap_or(0.0),
            };
            let function = LibraryValue::PageFunction(SCROLL_BY);
            act(page, "evaluate", vec![function, data(json!(distance))])?;
        }
        Command::CuaScroll {
            x,
            y,
            scroll_x,
            scroll_y,
            modifiers,
            ..
        } => with_modifiers(page, modifiers.as_deref(), || {
            act(page, "mouse.move", vec![num(*x), num(*y)])?;
            act(page, "mouse.wheel", vec![num(*scroll_x), num(*scroll_y)])
        })?,
        Command::DomCuaScroll {
            node_id,
            scroll_x,
            scroll_y,
            ..
        } => {
            let anchor = match given(node_id) {
                Some(node_id) => point_for(page, Some(node_id), None)?,
                None => {
                    let function = LibraryValue::PageFunction(MIDDLE);
                    let middle = page.call("evaluate", vec![function])?;
                    let LibraryValue::Json(middle) = middle else {
                        return Err(BrowserError::new("The page gave no point"));
                    };
                    serde_json::from_value(middle)
                        .map_err(|_| BrowserError::new("The page gave no point"))?
                }
            };
            act(page, "mouse.move", vec![num(anchor.x), num(anchor.y)])?;
            act(page, "mouse.wheel", vec![num(*scroll_x), num(*scroll_y)])?;
        }
        Command::Hover {
            ref_,
            x,
            y,
            modifiers,
            ..
        } => {
            let point = point_for(page, given(ref_), point_of(*x, *y))?;
            with_modifiers(page, modifiers.as_deref(), || {
                act(page, "mouse.move", vec![num(point.x), num(point.y)])
            })?;
        }
        Command::Select { ref_, values, .. } => {
            call_on_ref(page, ref_, "selectOption", vec![data(json!(values))])?;
        }
        Command::Check { ref_, checked, .. } => {
            let checked = data(checked.unwrap_or(true));
            call_on_ref(page, ref_, "setChecked", vec![checked])?;
        }
        Command::Drag {
            from_ref,
            to_ref,
            from,
            to,
            modifiers,
            ..
        } => {
            let from = point_for(page, given(from_ref), *from)?;
            let to = point_for(page, given(to_ref), *to)?;
            with_modifiers(page, modifiers.as_deref(), || drag_path(page, &[from, to]))?;
        }
        Command::CuaDrag {
            path, modifiers, ..
        } => with_modifiers(page, modifiers.as_deref(), || drag_path(page, path))?,
        Command::ElementInfo { x, y, .. } => {
            let snapshot = capture_managed_cdp_snapshot(page, None, None)?;
            let element = snapshot.elements.into_iter().find(|element| {
                let rect = &element.rect;
                (rect.x..=rect.x + rect.width).contains(x)
                    && (rect.y..=rect.y + rect.height).contains(y)
            });
            return Ok(BrowserCommandResult {
                element,
                ..ok_result()
            });
        }
        Command::Evaluate { expression, .. } => {
            let kind = BrowserExpressionKind::String;
            return Ok(BrowserCommandResult {
                value: evaluate_page(page, expression, kind, &Maybe::Absent, 3_000)?,
                ..ok_result()
            });
        }
        Command::WaitFor {
            selector,
            text,
            text_gone,
            timeout_ms,
            ..
        } => {
            let timeout = timeout_ms.unwrap_or(3_000).clamp(1, 3_000);
            let (method, wanted, state) = match (given(selector), given(text), given(text_gone)) {
                (Some(selector), _, _) => ("locator", selector, "visible"),
                (None, Some(text), _) => ("getByText", text, "visible"),
                (None, None, Some(text)) => ("getByText", text, "hidden"),
                (None, None, None) => {
                    return Err(BrowserError::new(
                        "waitFor requires selector, text, or textGone",
                    ));
                }
            };
            let locator = page.call(method, vec![data(wanted)])?;
            with_object(page.library, locator, |locator| {
                let options = data(json!({ "timeout": timeout, "state": state }));
                page.library.call(locator, "waitFor", vec![options])
            })?;
        }
        Command::Playwright { action, .. } => {
            return execute_managed_playwright_action(page, action);
        }
        Command::PlaywrightWaitForTimeout { timeout_ms, .. } => {
            // A wait that the signal ends has nobody left who reads the answer.
            let _ = clock.sleep(timer_delay(*timeout_ms), signal);
        }
        other => {
            return Ok(failure(
                BrowserErrorCode::CapabilityUnsupported,
                format!(
                    "Browser command '{}' is unavailable in the managed CDP page runtime",
                    js_string(&json!(other)["method"])
                ),
            ));
        }
    }
    Ok(ok_result())
}

#[cfg(test)]
mod tests {
    use zc_rt::{CancelReason, SystemClock};

    use super::super::executable::scripted::ScriptedLibrary;
    use super::super::snapshot::PageRefs;
    use super::*;

    fn rows() -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_page_command_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn texts(rows: &[Value]) -> Vec<String> {
        serde_json::from_value(rows[0]["texts"].clone()).unwrap()
    }

    #[test]
    fn the_texts_for_the_page_are_the_originals() {
        let texts = texts(&rows());
        assert_eq!(texts.len(), 6);
        assert_eq!(texts[0], SCROLL_STATE);
        assert_eq!(texts[3..], [SCROLL_BY, SCROLL_INTO_VIEW, MIDDLE]);
    }

    #[test]
    fn addresses_are_allowed_as_by_the_original() {
        let rows = rows();
        let urls: Vec<&Value> = rows.iter().filter(|row| row["kind"] == "url").collect();
        let wrong: Vec<&&Value> = urls
            .iter()
            .filter(|row| {
                let url = row["url"].as_str().unwrap();
                json!(is_allowed_managed_browser_url(url)) != row["value"]
            })
            .collect();
        let first = &wrong[..wrong.len().min(5)];
        assert_eq!((urls.len(), wrong.len()), (41, 0), "{first:?}");
    }

    /// Every command of lanes/t18/browser_page_command_probe.out: its result, the calls of the
    /// library in their order, and that no object of one step stays behind. The signal has fired
    /// already, so a wait ends at once; its delay is compared by itself.
    #[test]
    fn commands_run_as_the_originals() {
        let rows = rows();
        let texts = texts(&rows);
        let signal = CancelToken::new();
        signal.cancel(CancelReason::User);
        let clock = SystemClock::new();
        let mut wrong = Vec::new();
        let mut counts = (0, 0);
        for row in &rows[1..] {
            if row["kind"] == "url" {
                continue;
            }
            let library = ScriptedLibrary::new(&row["script"], &texts);
            let page = ManagedPage {
                library: &*library,
                page: library.object("page"),
                refs: &PageRefs::default(),
            };
            if row["prepare"] == true {
                capture_managed_cdp_snapshot(page, None, None).unwrap();
            }
            let answer = if row["kind"] == "state" {
                counts.0 += 1;
                read_managed_page_state(page).map(|state| json!(state))
            } else {
                counts.1 += 1;
                let command = serde_json::from_value(row["command"].clone()).unwrap();
                execute_managed_page_command(page, &command, &clock, &signal).map(|result| {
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
            let delay = row["delay"].as_u64().map(Duration::from_millis);
            let is_delay = delay.is_none_or(|delay| {
                delay == timer_delay(row["command"]["timeoutMs"].as_i64().unwrap())
            });
            let log = library.log();
            let disposed = library.disposed();
            let is_tidy = ["client", "locator"].iter().all(|name| {
                let prefix = format!("{name}.");
                let mut calls = log.as_array().unwrap().iter();
                let used = calls.any(|one| one["call"].as_str().unwrap().starts_with(&prefix));
                !used || disposed.iter().any(|one| one == name)
            });
            if !is_right || !is_delay || !is_tidy || log != row["log"] {
                wrong.push(format!("{}{}: {answer:?}", row["kind"], row["command"]));
            }
        }
        let first: Vec<&str> = wrong.iter().take(5).map(String::as_str).collect();
        assert_eq!(
            (counts, wrong.len()),
            ((12, 128), 0),
            "{}",
            first.join("\n")
        );
    }
}
