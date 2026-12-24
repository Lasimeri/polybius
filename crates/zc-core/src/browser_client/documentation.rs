//! Port of `apps/zcode-cli/packages/core/src/browser-client/documentation.ts` (239 lines): the
//! documentation of the browser's API that the model reads, from the files of a directory and cut
//! to what the selected browser supports.
//!
//! What differs: an object of `api.json` whose `members` are `null` gives the error of missing
//! `members`; the original's names `null` there. Parts of `documents.json` that have another
//! type than the original's interface count as absent.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use zc_contracts::interfaces::browser_control_port::{
    BrowserBackendDescriptor, BrowserCapabilityDescriptor,
};
use zc_json::number::is_js_whitespace;

use super::manifest::{
    BrowserApiBackend, BrowserApiManifest, BrowserApiManifestDeclaration, BrowserApiManifestObject,
    BrowserApiPolicy, JsRecord, load_browser_api_manifest,
};
use super::result::BrowserClientError;
use crate::tool::tool_input_validation_issues::js_string;

/// The texts of a list in `documents.json`; `None` when there is no list.
fn texts<'a>(parent: &'a Value, key: &str) -> Option<Vec<&'a str>> {
    let items = parent.get(key)?.as_array()?;
    Some(items.iter().filter_map(Value::as_str).collect())
}

/// Whether a document of `documents.json` applies to the selected browser.
fn document_applies(
    document: &Value,
    descriptor: Option<&BrowserBackendDescriptor>,
    api: &Arc<BrowserApiManifest>,
) -> bool {
    let Some(when) = document.get("when").filter(|when| when.is_object()) else {
        return true;
    };
    let Some(descriptor) = descriptor else {
        return false;
    };
    if let Some(types) = texts(when, "browserTypes")
        && !types.contains(&js_string(&json!(descriptor.type_)).as_str())
    {
        return false;
    }
    let lacks = |key: &str, capabilities: &Option<Vec<BrowserCapabilityDescriptor>>| {
        let has = |id: &str| capabilities.iter().flatten().any(|one| one.id == id);
        texts(when, key).is_some_and(|ids| ids.into_iter().any(|id| !has(id)))
    };
    if lacks(
        "requiredBrowserCapabilities",
        &descriptor.capabilities.browser,
    ) || lacks("requiredTabCapabilities", &descriptor.capabilities.tab)
    {
        return false;
    }
    let members = texts(when, "requiredApiMembers").unwrap_or_default();
    if members.is_empty() {
        return true;
    }
    let policy = BrowserApiPolicy::new(api.clone(), descriptor.clone());
    members.into_iter().all(|member| {
        member
            .split_once('.')
            .is_some_and(|(object, name)| !object.is_empty() && policy.supports(object, name))
    })
}

const FALLBACK_DOCUMENTATION: &[&str] = &[
    "# Built-in Browser Automation API",
    "",
    // Every call of the browser-use server already has a fresh kernel; the fallback must not lead
    // the model on to reuse global bindings.
    "The official browser-use plugin docs are unavailable, and every Browser Use call starts in a fresh kernel. Start with `await agent.browsers.list()`, then select a reported runtime browser with `const browser = await agent.browsers.getDefault()` or the matching `get()` / `getForUrl(url)` selection. Repeat the same verified selection in each call without switching backend.",
    "Backend types are `iab | extension | cdp`; Playwright is a tab API surface, not a backend. Never assume an unlisted backend is available.",
    "High-level methods return payloads directly and throw `BrowserCommandError` on failure.",
    "Before each logical tab-operation batch, return the complete `browser.tabs.list()` result in a dedicated observation cell. Each `TabInfo` includes `viewport: BrowserViewportSize`. After the model inspects the list, match by stable id or verified URL/title and call `tabs.get(id)` in the next cell; if no controlled tab matches, inspect and claim `browser.user.openTabs()` before creating a new tab.",
    // The model called `tabs.new()` for every URL of the same site, and the built-in browser was
    // full of tabs at the end of a task. `open()` reuses a tab of the same site now (activates it
    // and navigates in place), so the documentation must teach it as the default way to navigate.
    "`agent.browsers.open(url)` is the default navigation entry: it reuses an existing same-site controlled tab (same hostname), activates it so the user sees it, and navigates in place instead of stacking new tabs. Only pass `{ reuseTab: false }` (or use `browser.tabs.new()`) when the task genuinely needs a parallel independent tab.",
    "For a genuinely new URL with no intended existing page, use `const tab = await browser.tabs.new()`, run `await tab.goto(url)`, then run `await tab.playwright.waitForLoadState({ state: \"domcontentloaded\" })` before returning the first title, URL, or DOM observation.",
    "After every successful `tab.goto(url)`, explicitly call `await tab.playwright.waitForLoadState({ state: \"domcontentloaded\" })` before the first title, URL, or DOM observation. Keep this confirmation in the model-visible trajectory even when goto() has already settled the backend navigation. Do not replace it with networkidle or a fixed sleep; routine URL/load-state waits remain capped at 3000ms.",
    "If the latest domSnapshot already contains the target, use its facts directly. Do not use evaluate() to rediscover related elements, enumerate inputs, dump HTML, walk the DOM, or probe guessed selectors.",
    "Never guess locator labels, accessible names, placeholders, selectors, or URL patterns. If count() is 0, do not action-wait: take a fresh domSnapshot() and rebuild. After timeout/strict/parse failure, never retry the same locator.",
    // A heading or text of the snapshot may be clicked through a card around it: the missing link
    // role is no reason to give up or to guess another role.
    "A snapshot-proven heading or visible text does not need a `link` or `button` role to be clicked. Do not replace a snapshot-proven `heading` with a guessed `link` role. When user intent authorizes navigation and the actual target is unique, click it directly.",
    // With the two queries for tabs answered apart, the model decided again after the first list
    // and passed over where the popup came from.
    "Use at most one state-changing action per observation cycle. An unchanged source-tab URL does not prove the click failed. Judge an action by whether its expected effect appeared, not by whether `browser.tabs.list()` is non-empty. An existing source tab or unrelated controlled tab is not an action effect. When an action may open a popup/new tab and the source tab does not show the expected effect, read `browser.tabs.list()` and `browser.user.openTabs()` unconditionally in the same observation cell. Prefer `const [controlledTabs, userTabs] = await Promise.all([browser.tabs.list(), browser.user.openTabs()]);`. Return `{ controlledTabs, userTabs }` as that cell's final result so the model makes one decision from both lists. Do not return the controlled list first or decide whether to query user tabs from its contents.",
    "playwright.evaluate() and locator.evaluate() execute JavaScript in the page context and may change page state. Use them for page-side logic that cannot be expressed through the high-level locator API; use normal action methods when they communicate the intended interaction more clearly.",
    "Routine locator, URL/load-state wait, and evaluate operations default to and are capped at 3000ms; fixed tab.playwright.waitForTimeout(ms) is separate.",
];

/// A file of the directory as text; `None` when it cannot be read.
fn read_text(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_markdown(root: &Path, relative_path: &str) -> Option<String> {
    // `join` of node:path puts an absolute path below the root too.
    let text = read_text(&root.join(relative_path.trim_start_matches('/')))?;
    Some(text.trim_matches(is_js_whitespace).to_string())
}

fn format_api(api: &BrowserApiManifest) -> String {
    let mut lines = vec!["## API manifest".to_string()];
    let entrypoints = api.entrypoints.as_deref().unwrap_or_default();
    if !entrypoints.is_empty() {
        lines.push("- entrypoints:".to_string());
        lines.extend(entrypoints.iter().map(|one| format!("  - `{one}`")));
    }
    if let Some(semantics) = &api.semantics {
        lines.push("- semantics:".to_string());
        let entries = semantics.0.iter();
        lines.extend(entries.map(|(key, value)| format!("  - {key}: {value}")));
    }
    if let Some(types) = &api.types {
        lines.push("- types:".to_string());
        let entries = types.0.iter();
        lines.extend(entries.map(|(name, text)| format!("  - `{name}`: `{text}`")));
    }
    lines.push("- objects:".to_string());
    for (name, object) in &api.objects.0 {
        lines.push(format!("  - {name}"));
        for member in object.members.iter().flatten() {
            if member.documented == Some(false) {
                continue;
            }
            let kind = String::from(member.kind.clone());
            let declarations = member.declarations.as_deref().unwrap_or_default();
            let signatures: Vec<&String> = if declarations.is_empty() {
                vec![&member.signature]
            } else {
                let documented = declarations
                    .iter()
                    .filter(|declaration| declaration.documented != Some(false));
                documented
                    .map(|declaration| &declaration.signature)
                    .collect()
            };
            lines.extend(
                signatures
                    .into_iter()
                    .map(|signature| format!("    - {kind} `{signature}`")),
            );
        }
    }
    lines.join("\n")
}

/// The API as the selected browser has it. Without a browser it is the common surface, what holds
/// on every connection: the global `documentation()` is answered at once and cannot make up a
/// backend here; the members of one connection, and its overrides, are shown by
/// `browser.documentation()`.
fn effective_api(
    api: &Arc<BrowserApiManifest>,
    descriptor: Option<&BrowserBackendDescriptor>,
) -> Result<BrowserApiManifest, BrowserClientError> {
    let object = |members| BrowserApiManifestObject {
        members: Some(members),
    };
    let mut objects = Vec::new();
    if let Some(descriptor) = descriptor {
        let policy = BrowserApiPolicy::new(api.clone(), descriptor.clone());
        for (name, _) in &api.objects.0 {
            objects.push((name.clone(), object(policy.supported_members(name))));
        }
    } else {
        let common = |backends: &Option<Vec<BrowserApiBackend>>, required: &Option<Vec<String>>| {
            backends.as_ref().is_none_or(Vec::is_empty)
                && required.as_ref().is_none_or(Vec::is_empty)
        };
        let common_declaration = |declaration: &BrowserApiManifestDeclaration| {
            common(
                &declaration.unsupported_by_default_in,
                &declaration.requires_capabilities,
            )
        };
        for (name, one) in &api.objects.0 {
            let members = one
                .members
                .as_ref()
                .ok_or_else(|| BrowserClientError::Error {
                    name: "TypeError".to_string(),
                    message: "Cannot read properties of undefined (reading 'filter')".to_string(),
                })?;
            let mut kept = members.clone();
            kept.retain(|member| {
                common(
                    &member.unsupported_by_default_in,
                    &member.requires_capabilities,
                )
            });
            for member in &mut kept {
                if let Some(declarations) = &mut member.declarations {
                    declarations.retain(common_declaration);
                }
            }
            objects.push((name.clone(), object(kept)));
        }
    }
    Ok(BrowserApiManifest {
        objects: JsRecord(objects),
        ..BrowserApiManifest::clone(api)
    })
}

/// The whole documentation, or with `name` one document of it.
pub fn load_browser_documentation(
    documentation_root: Option<&Path>,
    name: Option<&str>,
    descriptor: Option<&BrowserBackendDescriptor>,
) -> Result<String, BrowserClientError> {
    let name = name.filter(|name| !name.is_empty());
    let not_found =
        |name: &str| BrowserClientError::new(format!("Browser documentation not found: {name}"));
    let without_files = || match name {
        Some(name) => Err(not_found(name)),
        None => Ok(FALLBACK_DOCUMENTATION.join("\n")),
    };
    let Some(root) = documentation_root.filter(|root| !root.as_os_str().is_empty()) else {
        return without_files();
    };
    let has_api = root.join("api.json").exists();
    let api = load_browser_api_manifest(Some(root));
    let manifest = read_text(&root.join("documents.json"))
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(|manifest| !manifest.is_null());
    if !has_api && manifest.is_none() {
        return without_files();
    }
    let documents = manifest
        .as_ref()
        .and_then(|manifest| manifest.get("documents")?.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let path_of = |document: &Value| {
        let path = document.get("path").and_then(Value::as_str);
        path.filter(|path| !path.is_empty()).map(str::to_string)
    };

    if let Some(name) = name {
        let document = documents.iter().find(|candidate| {
            let own_name = candidate.get("name").and_then(Value::as_str);
            let path = candidate.get("path").and_then(Value::as_str);
            let path_name = path.map(|path| path.strip_suffix(".md").unwrap_or(path));
            (own_name == Some(name) || path_name == Some(name))
                && document_applies(candidate, descriptor, &api)
        });
        return document
            .and_then(path_of)
            .and_then(|path| read_markdown(root, &path))
            .filter(|markdown| !markdown.is_empty())
            .ok_or_else(|| not_found(name));
    }

    let mut sections = Vec::new();
    if let Some(descriptor) = descriptor {
        sections.push(
            [
                "# Selected Browser",
                &format!("- Name: {}", descriptor.name),
                &format!("- Type: {}", js_string(&json!(descriptor.type_))),
                &format!("- ID: {}", descriptor.id),
                // The descriptor lasts, but the JavaScript object around it is gone after each
                // call.
                "Recreate this browser wrapper in every fresh Browser Use call using the same verified selection. A new user turn, fresh kernel, or tab error does not invalidate the browser backend; select another browser only when the browser-selection policy requires it.",
                "If a tab is stale or missing later, recover or create a tab after inspecting current tab facts; never switch browser backend merely to recover a tab. Empty controlled-tab lists are normal after explicit close or session release and do not invalidate the selected browser backend.",
            ]
            .join("\n"),
        );
    }
    let title = manifest
        .as_ref()
        .and_then(|manifest| manifest.get("title"))
        .filter(|title| !title.is_null())
        .map_or_else(|| "Built-in Browser Automation API".to_string(), js_string);
    sections.push(format!("# {title}"));
    sections.push(format_api(&effective_api(&api, descriptor)?));
    for document in documents {
        let Some(path) = path_of(document) else {
            continue;
        };
        let lookup = document.get("mode").and_then(Value::as_str) == Some("lookup");
        if lookup || !document_applies(document, descriptor, &api) {
            continue;
        }
        sections.extend(read_markdown(root, &path).filter(|markdown| !markdown.is_empty()));
    }
    // Never empty: the title and the API stand in it.
    let text = sections.join("\n\n");
    Ok(text.trim_matches(is_js_whitespace).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// The rows of one kind of lanes/t18/browser_documentation_probe.out.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_documentation_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// Writes the recorded directories below a directory of `test` and gives it.
    fn sites(test: &str) -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        let name = format!("browser_documentation_{test}_{}", std::process::id());
        let scratch = exe.parent().unwrap().join(name);
        for site in rows("site") {
            let root = scratch.join(site["site"].as_str().unwrap());
            fs::create_dir_all(&root).unwrap();
            for (path, text) in site["files"].as_object().unwrap() {
                let path = root.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text.as_str().unwrap()).unwrap();
            }
        }
        scratch
    }

    fn descriptors() -> HashMap<String, Option<BrowserBackendDescriptor>> {
        serde_json::from_value(rows("descriptors")[0]["descriptors"].clone()).unwrap()
    }

    fn assert_answer(row: &Value, answer: Result<String, BrowserClientError>) {
        let at = format!("{} {} {}", row["site"], row["name"], row["descriptor"]);
        match answer {
            Ok(text) => assert_eq!(Some(text.as_str()), row["value"].as_str(), "{at}"),
            Err(error) => {
                let shown = json!({ "name": error.name(), "message": error.message() });
                assert_eq!(Some(&shown), row.get("error"), "{at}");
            }
        }
    }

    #[test]
    fn without_a_directory_there_is_the_fallback() {
        let rows = rows("noRoot");
        assert_eq!(rows.len(), 4);
        for row in rows {
            for root in [None, Some(Path::new(""))] {
                let answer = load_browser_documentation(root, row["name"].as_str(), None);
                assert_answer(&row, answer);
            }
        }
    }

    #[test]
    fn a_directory_is_read_as_in_the_original() {
        let scratch = sites("read");
        let descriptors = descriptors();
        let rows = rows("ask");
        assert_eq!(rows.len(), 201);
        for row in rows {
            let root = scratch.join(row["site"].as_str().unwrap());
            let descriptor = descriptors[row["descriptor"].as_str().unwrap()].as_ref();
            let answer = load_browser_documentation(Some(&root), row["name"].as_str(), descriptor);
            assert_answer(&row, answer);
        }
    }

    #[test]
    fn a_document_of_the_plugin_is_found_by_its_name() {
        let root = sites("named").join("shipped");
        let descriptors = descriptors();
        let rows = rows("shippedName");
        assert_eq!(rows.len(), 64);
        for row in rows {
            let descriptor = descriptors[row["descriptor"].as_str().unwrap()].as_ref();
            let answer = load_browser_documentation(Some(&root), row["name"].as_str(), descriptor);
            if let (Ok(text), None) = (&answer, row.get("error")) {
                let units: Vec<u16> = text.encode_utf16().collect();
                assert_eq!(json!(units.len()), row["length"], "{row}");
                let start = String::from_utf16_lossy(&units[..60]);
                assert_eq!(json!(start), row["start"], "{row}");
            } else {
                assert_answer(&row, answer);
            }
        }
    }
}
