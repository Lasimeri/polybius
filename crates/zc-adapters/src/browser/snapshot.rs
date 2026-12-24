//! Port of `apps/zcode-cli/packages/adapters/src/browser/snapshot.ts` (262 lines): the snapshot of a
//! page for the agent, and the elements behind its refs.
//!
//! [`COLLECT_SNAPSHOT`] runs in the web page and stays the original's JavaScript; what it does there
//! is read, not probed.
//!
//! What differs: a page is a [`ManagedPage`], which brings its library and the refs of all pages of
//! that library along; the original keeps the refs in a `WeakMap` of the module.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use serde_json::{Value, json};
use zc_contracts::interfaces::browser_control_port::{BrowserPoint, BrowserRect, BrowserSnapshot};
use zc_json::number;

use super::executable::{LibraryObject, LibraryValue, PlaywrightLibrary, with_object};
use super::request::BrowserError;

const DEFAULT_MAX_ELEMENTS: f64 = 200.0;
const DEFAULT_MAX_DOM_NODES: u32 = 300;

/// The elements behind the refs of the last snapshot of each page, in the order of the snapshot.
#[derive(Default)]
pub struct PageRefs(Mutex<HashMap<LibraryObject, Vec<(String, LibraryObject)>>>);

impl PageRefs {
    fn lock(&self) -> MutexGuard<'_, HashMap<LibraryObject, Vec<(String, LibraryObject)>>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// A page with what a command on it needs.
#[derive(Clone, Copy)]
pub struct ManagedPage<'a> {
    pub library: &'a dyn PlaywrightLibrary,
    pub page: LibraryObject,
    pub refs: &'a PageRefs,
}

impl ManagedPage<'_> {
    /// Calls a method of the page.
    pub fn call(
        &self,
        method: &str,
        arguments: Vec<LibraryValue>,
    ) -> Result<LibraryValue, BrowserError> {
        self.library.call(self.page, method, arguments)
    }
}

/// `collectSnapshot` as the original's page receives it. Playwright runs it in the page, so it
/// refers to nothing of its module. The refs of the elements are not written into the page's
/// `globalThis`: the adapter takes them from the handles that come back, so that a script of an
/// untrusted page cannot replace them.
const COLLECT_SNAPSHOT: &str = r#"function collectSnapshot(options) {
    const actionSelector = "a[href],button,input,textarea,select,[role],[onclick],[tabindex],summary,label,[contenteditable]";
    const domSelector = "body,main,nav,header,footer,aside,section,article,h1,h2,h3,h4,h5,h6,p,ul,ol,li,dl,dt,dd,blockquote,pre,code,table,caption,thead,tbody,tfoot,tr,th,td,form,fieldset,legend,figure,figcaption,img,canvas,svg,a[href],button,input,textarea,select,option,summary,label,[role],[aria-label],[contenteditable]";
    const refElements = [];
    const reverseRefs = new WeakMap();
    const viewportWidth = window.innerWidth || document.documentElement.clientWidth || 0;
    const viewportHeight = window.innerHeight || document.documentElement.clientHeight || 0;
    const hidden = (element) => {
        const style = window.getComputedStyle(element);
        const rect = element.getBoundingClientRect();
        return (style.display === "none" ||
            style.visibility === "hidden" ||
            style.opacity === "0" ||
            (rect.width <= 0 && rect.height <= 0));
    };
    const text = (value, max) => String(value ?? "")
        .trim()
        .replace(/\s+/g, " ")
        .slice(0, max);
    const implicitRole = (element, tag) => {
        if (tag === "a" && element.hasAttribute("href"))
            return "link";
        if (tag === "button")
            return "button";
        if (tag === "select")
            return "combobox";
        if (tag === "textarea")
            return "textbox";
        if (tag !== "input")
            return "";
        const type = (element.getAttribute("type") || "text").toLowerCase();
        if (type === "checkbox")
            return "checkbox";
        if (type === "radio")
            return "radio";
        if (["button", "submit", "reset"].includes(type))
            return "button";
        if (type === "search")
            return "searchbox";
        return "textbox";
    };
    const accessibleName = (element) => text(element.getAttribute("aria-label") ||
        element.getAttribute("alt") ||
        element.getAttribute("title") ||
        element.getAttribute("placeholder") ||
        element.innerText ||
        element.textContent, 120);
    const attributes = (element) => {
        const result = {};
        for (const key of [
            "id",
            "href",
            "name",
            "type",
            "placeholder",
            "title",
            "alt",
            "role",
            "aria-label",
            "data-testid",
            "data-test",
            "data-qa",
        ]) {
            const value = text(element.getAttribute(key), 240);
            if (value)
                result[key] = value;
        }
        return result;
    };
    const selector = (element) => {
        if (element.id && /^[A-Za-z][A-Za-z0-9_-]*$/.test(element.id))
            return `#${element.id}`;
        const parts = [];
        let current = element;
        for (let depth = 0; current && depth < 6; depth += 1) {
            const tag = current.tagName.toLowerCase();
            const siblings = current.parentElement
                ? [...current.parentElement.children].filter((candidate) => candidate.tagName === current?.tagName)
                : [];
            parts.unshift(`${tag}:nth-of-type(${siblings.indexOf(current) + 1})`);
            current = current.parentElement;
        }
        return parts.join(" > ");
    };
    const xpath = (element) => {
        const parts = [];
        let current = element;
        while (current) {
            const tag = current.tagName.toLowerCase();
            const siblings = current.parentElement
                ? [...current.parentElement.children].filter((candidate) => candidate.tagName === current?.tagName)
                : [];
            parts.unshift(`${tag}[${siblings.indexOf(current) + 1}]`);
            current = current.parentElement;
        }
        return `/${parts.join("/")}`;
    };
    const inViewport = (rect) => rect.top < viewportHeight && rect.bottom > 0 && rect.left < viewportWidth && rect.right > 0;
    const actionNodes = [...document.querySelectorAll(actionSelector)].filter((element) => options.includeHidden || !hidden(element));
    const elements = actionNodes.slice(0, options.maxElements).map((element, index) => {
        const ref = `e${index + 1}`;
        refElements.push(element);
        reverseRefs.set(element, ref);
        const rect = element.getBoundingClientRect();
        const tag = element.tagName.toLowerCase();
        const role = element.getAttribute("role") || implicitRole(element, tag);
        const name = accessibleName(element);
        const elementText = text(element.innerText, 100);
        const attrs = attributes(element);
        const value = "value" in element ? text(String(element.value), 240) : "";
        let parent = element.parentElement;
        let parentRef;
        while (parent && !parentRef) {
            parentRef = reverseRefs.get(parent);
            parent = parent.parentElement;
        }
        return {
            ref,
            tag,
            ...(role ? { role } : {}),
            ...(name ? { name } : {}),
            ...(elementText ? { text: elementText } : {}),
            ...(value ? { value } : {}),
            ...("disabled" in element && element.disabled
                ? { disabled: true }
                : {}),
            ...("checked" in element ? { checked: Boolean(element.checked) } : {}),
            selector: selector(element),
            xpath: xpath(element),
            rect: {
                x: Math.round(rect.x),
                y: Math.round(rect.y),
                width: Math.round(rect.width),
                height: Math.round(rect.height),
            },
            inViewport: inViewport(rect),
            ...(parentRef ? { parentRef } : {}),
            ...(Object.keys(attrs).length > 0 ? { attributes: attrs } : {}),
        };
    });
    const domNodes = [...document.querySelectorAll(domSelector)].filter((element) => options.includeHidden || !hidden(element));
    const dom = domNodes.slice(0, options.maxDomNodes).map((element) => {
        const rect = element.getBoundingClientRect();
        const tag = element.tagName.toLowerCase();
        const role = element.getAttribute("role") || implicitRole(element, tag);
        const name = accessibleName(element);
        const semanticText = /^(h[1-6]|p|li|dt|dd|blockquote|pre|code|caption|th|td|label|summary|button|a|option|legend|figcaption)$/.test(tag)
            ? text(element.innerText || element.textContent, 300)
            : "";
        let depth = 0;
        for (let parent = element.parentElement; parent && parent !== document.body; parent = parent.parentElement)
            depth += 1;
        const ref = reverseRefs.get(element);
        const attrs = attributes(element);
        return {
            tag,
            depth,
            inViewport: inViewport(rect),
            ...(ref ? { ref } : {}),
            ...(role ? { role } : {}),
            ...(name ? { name } : {}),
            ...(semanticText ? { text: semanticText } : {}),
            ...(Object.keys(attrs).length > 0 ? { attributes: attrs } : {}),
        };
    });
    return {
        refElements,
        snapshot: {
            url: location.href,
            title: document.title,
            elements,
            truncated: actionNodes.length > options.maxElements,
            dom,
            domTruncated: domNodes.length > options.maxDomNodes,
        },
    };
}"#;

/// Runs in the web page: whether an element is still in its document.
const IS_CONNECTED: &str = "(node) => node.isConnected";

/// Takes a snapshot and makes its elements the refs of the page; those of the snapshot before are
/// disposed.
pub fn capture_managed_cdp_snapshot(
    page: ManagedPage<'_>,
    max_elements: Option<f64>,
    include_hidden: Option<bool>,
) -> Result<BrowserSnapshot, BrowserError> {
    let library = page.library;
    let max_elements = max_elements.unwrap_or(DEFAULT_MAX_ELEMENTS);
    let options = json!({
        "includeHidden": include_hidden.unwrap_or(false),
        "maxDomNodes": DEFAULT_MAX_DOM_NODES,
        "maxElements": number::canonical(max_elements.floor().max(1.0)),
    });
    let function = LibraryValue::PageFunction(COLLECT_SNAPSHOT);
    let collection = page.call(
        "evaluateHandle",
        vec![function, LibraryValue::Json(options)],
    )?;
    with_object(library, collection, |collection| {
        let property = |name: &str| {
            library.call(
                collection,
                "getProperty",
                vec![LibraryValue::Json(json!(name))],
            )
        };
        let snapshot_handle = property("snapshot")?;
        with_object(library, snapshot_handle, |snapshot_handle| {
            let ref_elements_handle = property("refElements")?;
            with_object(library, ref_elements_handle, |ref_elements_handle| {
                let snapshot = library.call(snapshot_handle, "jsonValue", Vec::new())?;
                let handles = library.call(ref_elements_handle, "getProperties", Vec::new())?;
                let next_refs = refs_of(library, handles)?;
                let previous_refs = page.refs.lock().insert(page.page, next_refs);
                let previous: Vec<LibraryObject> = previous_refs
                    .into_iter()
                    .flatten()
                    .map(|(_, handle)| handle)
                    .collect();
                let disposed = dispose_all(library, &previous);
                for handle in previous {
                    library.dispose(handle);
                }
                disposed?;
                dispose_all(library, &[snapshot_handle, ref_elements_handle, collection])?;
                let LibraryValue::Json(snapshot) = snapshot else {
                    return Err(BrowserError::new("The page gave no snapshot"));
                };
                serde_json::from_value(snapshot).map_err(|error| {
                    BrowserError::new(format!("The page gave no snapshot: {error}"))
                })
            })
        })
    })
}

/// The elements among the handles, by their ref; every other handle is disposed.
fn refs_of(
    library: &dyn PlaywrightLibrary,
    handles: LibraryValue,
) -> Result<Vec<(String, LibraryObject)>, BrowserError> {
    let mut refs: Vec<(String, LibraryObject)> = Vec::new();
    let LibraryValue::Entries(handles) = handles else {
        return Ok(refs);
    };
    for (index, handle) in handles {
        let LibraryValue::Object(handle) = handle else {
            continue;
        };
        let element = library.call(handle, "asElement", Vec::new())?;
        let is_index = !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit());
        let place = index.parse::<f64>().ok().filter(|_| is_index);
        let (LibraryValue::Object(element), Some(place)) = (element, place) else {
            library.call(handle, "dispose", Vec::new())?;
            library.dispose(handle);
            continue;
        };
        let name = format!("e{}", number::to_js_string(place + 1.0));
        match refs.iter_mut().find(|(known, _)| *known == name) {
            Some(known) => known.1 = element,
            None => refs.push((name, element)),
        }
    }
    Ok(refs)
}

/// `Promise.all` over `handle.dispose()`: every handle is asked, the first failure is the outcome.
fn dispose_all(
    library: &dyn PlaywrightLibrary,
    handles: &[LibraryObject],
) -> Result<(), BrowserError> {
    let outcomes: Vec<_> = handles
        .iter()
        .map(|handle| library.call(*handle, "dispose", Vec::new()))
        .collect();
    outcomes
        .into_iter()
        .try_for_each(|outcome| outcome.map(drop))
}

/// The element behind a ref, if it is still in the page.
pub fn resolve_snapshot_element(page: ManagedPage<'_>, ref_: &str) -> Option<LibraryObject> {
    let element = {
        let refs = page.refs.lock();
        let of_page = refs.get(&page.page)?;
        of_page.iter().find(|(known, _)| known == ref_)?.1
    };
    let function = LibraryValue::PageFunction(IS_CONNECTED);
    let connected = page.library.call(element, "evaluate", vec![function]);
    (connected == Ok(LibraryValue::Json(Value::Bool(true)))).then_some(element)
}

/// The middle of the element behind a ref, after it was scrolled into view.
pub fn resolve_snapshot_ref(
    page: ManagedPage<'_>,
    ref_: &str,
) -> Result<Option<BrowserPoint>, BrowserError> {
    let Some(element) = resolve_snapshot_element(page, ref_) else {
        return Ok(None);
    };
    let library = page.library;
    library.call(element, "scrollIntoViewIfNeeded", Vec::new())?;
    let LibraryValue::Json(rect) = library.call(element, "boundingBox", Vec::new())? else {
        return Ok(None);
    };
    let rect: Option<BrowserRect> = serde_json::from_value(rect).unwrap_or(None);
    Ok(rect.map(|rect| BrowserPoint {
        x: js_round(rect.x + rect.width / 2.0),
        y: js_round(rect.y + rect.height / 2.0),
    }))
}

/// `Math.round`: a half goes up. Adding 0.5 first would lift 0.49999999999999994 to 1.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

#[cfg(test)]
mod tests {
    use super::super::executable::scripted::ScriptedLibrary;
    use super::*;

    fn rows() -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_snapshot_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn texts(rows: &[Value]) -> Vec<String> {
        serde_json::from_value(rows[0]["texts"].clone()).unwrap()
    }

    #[test]
    fn the_texts_for_the_page_are_the_originals() {
        assert!(texts(&rows()) == [COLLECT_SNAPSHOT, IS_CONNECTED]);
    }

    /// Every step of every case of lanes/t18/browser_snapshot_probe.out, and at the end of a case
    /// the calls of the library in their order.
    #[test]
    fn a_page_gives_snapshots_and_refs_as_the_original_does() {
        let rows = rows();
        let texts = texts(&rows);
        let mut wrong = Vec::new();
        let mut steps = 0;
        for row in &rows[1..] {
            let library = ScriptedLibrary::new(&row["script"], &texts);
            let refs = PageRefs::default();
            for (index, one) in row["steps"].as_array().unwrap().iter().enumerate() {
                steps += 1;
                let page = ManagedPage {
                    library: &*library,
                    page: library.object(one["page"].as_str().unwrap()),
                    refs: &refs,
                };
                let ref_ = one["ref"].as_str().unwrap_or_default();
                let answer = match one["do"].as_str().unwrap() {
                    "capture" => capture_managed_cdp_snapshot(
                        page,
                        one["maxElements"].as_f64(),
                        one["includeHidden"].as_bool(),
                    )
                    .map(|snapshot| json!(snapshot)),
                    "element" => {
                        let element = resolve_snapshot_element(page, ref_);
                        Ok(json!(element.map(|element| library.name(element))))
                    }
                    _ => resolve_snapshot_ref(page, ref_).map(|point| json!(point)),
                };
                let is_right = match &answer {
                    Ok(value) => one.get("value") == Some(value),
                    Err(error) => {
                        one["error"] == json!({ "name": error.name, "message": error.message })
                    }
                };
                if !is_right {
                    wrong.push(format!("{}: step {index}: {answer:?}", row["name"]));
                }
            }
            if library.log() != row["log"] {
                wrong.push(format!("{}: the calls", row["name"]));
            }
        }
        let first: Vec<&str> = wrong.iter().take(5).map(String::as_str).collect();
        assert_eq!(
            (rows.len() - 1, steps, wrong.len()),
            (19, 88, 0),
            "{}",
            first.join("\n")
        );
    }
}
