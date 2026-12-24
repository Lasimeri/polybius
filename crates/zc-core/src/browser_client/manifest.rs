//! Port of `apps/zcode-cli/packages/core/src/browser-client/manifest.ts` (595 lines): the
//! manifest of the browser's public API, and the policy that says which of its members a
//! connected browser supports. The public manifest, the rules of the dynamic cut and the contract
//! of the proxy are kept in one place, because splitting them raises the risk that the object
//! graph drifts.
//!
//! NOT WHOLE: `createBrowserApiProxy` is a JavaScript `Proxy` around the objects that the model's
//! code holds. It belongs to the `js` child (`repl/node_repl_session.rs`), which is not ported.
//! What it hides is here: [`BrowserApiPolicy::is_hidden`].
//!
//! What differs: the original checks `version` and `objects` of an `api.json` alone and takes the
//! rest as it is. Here a text of another type is read as the text that the documentation prints
//! for it (`undefined` where it is missing), a kind or a backend type of another name is kept,
//! and an array of objects has its indices as names. Only a list or a member that is none, a
//! record that is none and a required capability that is no text make the file no manifest, and
//! the fallback is used. The records whose order is visible are [`JsRecord`]s.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Number, Value};
use zc_contracts::interfaces::browser_control_port::{
    BrowserBackendDescriptor, BrowserBackendType, BrowserCapabilityDescriptor,
};

use crate::tool::tool_input_validation_issues::js_string;

/// A `Record<string, T>` in the order of JavaScript's `Object.entries`.
#[derive(Debug, Clone, PartialEq)]
pub struct JsRecord<T>(pub Vec<(String, T)>);

impl<T> JsRecord<T> {
    /// `record[key]`.
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }
}

impl<T: Serialize> Serialize for JsRecord<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(name, value)| (name, value)))
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for JsRecord<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<JsRecord<T>, D::Error> {
        let map = match Value::deserialize(deserializer)? {
            Value::Object(map) => zc_json::stringify::js_ordered(map),
            Value::Array(items) => {
                let entries = items.into_iter().enumerate();
                entries
                    .map(|(index, item)| (index.to_string(), item))
                    .collect::<Map<_, _>>()
            }
            _ => return Err(D::Error::custom("not an object")),
        };
        let entries = map.into_iter().map(|(name, value)| {
            let value = serde_json::from_value(value).map_err(D::Error::custom)?;
            Ok((name, value))
        });
        Ok(JsRecord(entries.collect::<Result<_, D::Error>>()?))
    }
}

/// Whether a member is called or read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Value", into = "String")]
pub enum BrowserApiMemberKind {
    /// `"method"`
    Method,
    /// `"property"`
    Property,
    /// What a file says instead, as a template prints it.
    Other(String),
}

impl Default for BrowserApiMemberKind {
    fn default() -> BrowserApiMemberKind {
        BrowserApiMemberKind::Other(undefined())
    }
}

impl From<Value> for BrowserApiMemberKind {
    fn from(value: Value) -> BrowserApiMemberKind {
        match js_string(&value).as_str() {
            "method" => BrowserApiMemberKind::Method,
            "property" => BrowserApiMemberKind::Property,
            other => BrowserApiMemberKind::Other(other.to_string()),
        }
    }
}

impl From<BrowserApiMemberKind> for String {
    fn from(kind: BrowserApiMemberKind) -> String {
        match kind {
            BrowserApiMemberKind::Method => "method".to_string(),
            BrowserApiMemberKind::Property => "property".to_string(),
            BrowserApiMemberKind::Other(text) => text,
        }
    }
}

/// A backend type as a manifest names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BrowserApiBackend {
    Known(BrowserBackendType),
    /// Anything else: it matches no browser, but the list that holds it is not empty.
    Other(Value),
}

impl From<BrowserBackendType> for BrowserApiBackend {
    fn from(type_: BrowserBackendType) -> BrowserApiBackend {
        BrowserApiBackend::Known(type_)
    }
}

impl PartialEq<BrowserBackendType> for BrowserApiBackend {
    fn eq(&self, other: &BrowserBackendType) -> bool {
        matches!(self, BrowserApiBackend::Known(type_) if type_ == other)
    }
}

/// What a template prints for a missing text.
fn undefined() -> String {
    "undefined".to_string()
}

/// A text, or what a template prints for a value of another type.
fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(js_string(&Value::deserialize(deserializer)?))
}

fn optional_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value.as_ref().map(js_string))
}

/// A flag that is compared with `false` alone: a value of another type counts as absent.
fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_bool())
}

fn texts<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    let items = Option::<Vec<Value>>::deserialize(deserializer)?;
    Ok(items.map(|items| items.iter().map(js_string).collect()))
}

fn text_record<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<JsRecord<String>>, D::Error> {
    let record = Option::<JsRecord<Value>>::deserialize(deserializer)?;
    Ok(record.map(|record| {
        let entries = record.0.into_iter();
        JsRecord(
            entries
                .map(|(name, value)| (name, js_string(&value)))
                .collect(),
        )
    }))
}

/// One of several signatures of a member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserApiManifestDeclaration {
    #[serde(default = "undefined", deserialize_with = "text")]
    pub signature: String,
    #[serde(
        default,
        deserialize_with = "flag",
        skip_serializing_if = "Option::is_none"
    )]
    pub documented: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_by_default_in: Option<Vec<BrowserApiBackend>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_capabilities: Option<Vec<String>>,
}

/// One member of an object of the API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserApiManifestMember {
    #[serde(default = "undefined", deserialize_with = "text")]
    pub name: String,
    #[serde(default)]
    pub kind: BrowserApiMemberKind,
    #[serde(default = "undefined", deserialize_with = "text")]
    pub signature: String,
    #[serde(
        default,
        deserialize_with = "optional_text",
        skip_serializing_if = "Option::is_none"
    )]
    pub command: Option<String>,
    #[serde(
        default,
        deserialize_with = "flag",
        skip_serializing_if = "Option::is_none"
    )]
    pub documented: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_by_default_in: Option<Vec<BrowserApiBackend>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_capabilities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declarations: Option<Vec<BrowserApiManifestDeclaration>>,
}

/// One object of the API. The original reads `members` as optional in the policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserApiManifestObject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<BrowserApiManifestMember>>,
}

/// The manifest of the API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserApiManifest {
    pub version: Number,
    #[serde(
        default,
        deserialize_with = "texts",
        skip_serializing_if = "Option::is_none"
    )]
    pub entrypoints: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "text_record",
        skip_serializing_if = "Option::is_none"
    )]
    pub semantics: Option<JsRecord<String>>,
    #[serde(
        default,
        deserialize_with = "text_record",
        skip_serializing_if = "Option::is_none"
    )]
    pub types: Option<JsRecord<String>>,
    pub objects: JsRecord<BrowserApiManifestObject>,
}

fn member(kind: BrowserApiMemberKind, signature: &str) -> BrowserApiManifestMember {
    // The name is what stands before the parameters or the type.
    let name = signature.split(['(', ':']).next().unwrap_or(signature);
    BrowserApiManifestMember {
        name: name.to_string(),
        kind,
        signature: signature.to_string(),
        command: None,
        documented: None,
        unsupported_by_default_in: None,
        requires_capabilities: None,
        declarations: None,
    }
}

fn method(signature: &str) -> BrowserApiManifestMember {
    member(BrowserApiMemberKind::Method, signature)
}

fn property(signature: &str) -> BrowserApiManifestMember {
    member(BrowserApiMemberKind::Property, signature)
}

/// A method for each name, with `rest` behind the name as its signature.
fn methods<'a>(
    names: &'a [&'a str],
    rest: &'a str,
) -> impl Iterator<Item = BrowserApiManifestMember> + 'a {
    names
        .iter()
        .map(move |name| method(&format!("{name}{rest}")))
}

impl BrowserApiManifestMember {
    fn command(mut self, command: &str) -> BrowserApiManifestMember {
        self.command = Some(command.to_string());
        self
    }

    fn undocumented(mut self) -> BrowserApiManifestMember {
        self.documented = Some(false);
        self
    }

    fn not_in(mut self, backends: &[BrowserBackendType]) -> BrowserApiManifestMember {
        self.unsupported_by_default_in =
            Some(backends.iter().map(|backend| (*backend).into()).collect());
        self
    }
}

/// The manifest that is used when no `api.json` can be read.
fn fallback_manifest() -> Arc<BrowserApiManifest> {
    static FALLBACK_MANIFEST: OnceLock<Arc<BrowserApiManifest>> = OnceLock::new();
    FALLBACK_MANIFEST
        .get_or_init(|| Arc::new(create_fallback_manifest()))
        .clone()
}

fn create_fallback_manifest() -> BrowserApiManifest {
    use BrowserBackendType::{Cdp, Extension, Iab};
    const PLAYWRIGHT: &str = "playwright";

    let mut browsers: Vec<_> =
        methods(&["list", "get", "getDefault", "getForUrl"], "(...)").collect();
    // `open()` is the default way to navigate (it reuses a tab of the same site, activates it and
    // navigates in place). Undeclared it would be hidden by the proxy with `hideUnknown`, and
    // `agent.browsers.open` would be undefined for the model (kept in step with the plugin's
    // docs/api.json).
    browsers.push(method(
        "open(url?: string, options?: { reuseTab?: boolean }): Promise<Tab>",
    ));

    let mut tabs: Vec<_> = methods(&["get", "new", "selected"], "(...)").collect();
    tabs.push(method("list(): Promise<TabInfo[]>"));
    tabs.push(method("finalize(options): Promise<void>").not_in(&[Iab, Cdp]));

    let mut tab = vec![
        property("id: string"),
        property("capabilities: TabCapabilityCollection"),
    ];
    tab.extend(methods(
        &[
            "back",
            "close",
            "forward",
            "getJsDialog",
            "goto",
            "reload",
            "screenshot",
            "title",
            "url",
        ],
        "(...)",
    ));
    tab.push(method("finalize(options?): Promise<void>").not_in(&[Iab, Cdp]));
    tab.extend(
        methods(&["markDeliverable", "markHandoff"], "(): Promise<void>")
            .map(|member| member.not_in(&[Iab, Cdp])),
    );
    tab.extend([
        property("cua: CUAAPI"),
        property("dom_cua: DomCUAAPI"),
        property("playwright: PlaywrightAPI"),
        property("recording: BrowserRecordingAPI"),
        method("setViewportSize(viewportSize: { width: number; height: number }): Promise<void>")
            .command("browserViewportSet"),
        method("viewportSize(): { width: number; height: number } | null"),
    ]);

    let wait_for_event = BrowserApiManifestMember {
        declarations: Some(vec![
            BrowserApiManifestDeclaration {
                signature: "waitForEvent(event: \"download\", options?): \
                            Promise<PlaywrightDownload>"
                    .to_string(),
                documented: None,
                unsupported_by_default_in: None,
                requires_capabilities: None,
            },
            BrowserApiManifestDeclaration {
                signature: "waitForEvent(event: \"filechooser\", options?): \
                            Promise<PlaywrightFileChooser>"
                    .to_string(),
                documented: None,
                unsupported_by_default_in: Some(vec![Iab.into()]),
                requires_capabilities: None,
            },
        ]),
        ..method("waitForEvent(event, options?): Promise<PlaywrightDownload>").command(PLAYWRIGHT)
    };

    let builders = [
        "all",
        "and",
        "filter",
        "first",
        "getByLabel",
        "getByPlaceholder",
        "getByRole",
        "getByTestId",
        "getByText",
        "last",
        "locator",
        "nth",
        "or",
    ];
    let locator = methods(
        &[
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
        "(...)",
    )
    .map(|member| {
        if builders.contains(&member.name.as_str()) {
            member
        } else {
            member.command(PLAYWRIGHT)
        }
    })
    .collect();

    let download_media = method("downloadMedia(options): Promise<void>")
        .not_in(&[Iab])
        .undocumented();
    let mut cua: Vec<_> = methods(
        &[
            "click",
            "double_click",
            "drag",
            "keypress",
            "move",
            "scroll",
            "type",
        ],
        "(...)",
    )
    .collect();
    cua.push(download_media.clone());
    let mut dom_cua: Vec<_> = methods(
        &[
            "click",
            "double_click",
            "get_visible_dom",
            "keypress",
            "scroll",
            "type",
        ],
        "(...)",
    )
    .collect();
    dom_cua.push(download_media);

    let objects = [
        (
            "Agent",
            vec![
                property("browsers: Browsers"),
                property("documentation: Documentation"),
            ],
        ),
        (
            "Documentation",
            vec![method("get(name: string): Promise<string>")],
        ),
        ("Browsers", browsers),
        (
            "Browser",
            vec![
                property("browserId: string"),
                property("capabilities: BrowserCapabilityCollection"),
                method("documentation(): Promise<string>"),
                property("tabs: Tabs"),
                property("user: BrowserUser"),
            ],
        ),
        (
            "BrowserUser",
            vec![
                method("claimTab(tab): Promise<Tab>").not_in(&[Iab, Cdp]),
                method("history(options): Promise<BrowserHistoryEntry[]>").not_in(&[Iab]),
                method("openTabs(): Promise<BrowserUserTabInfo[]>"),
            ],
        ),
        ("Tabs", tabs),
        ("Tab", tab),
        (
            "BrowserRecordingAPI",
            vec![
                method("start(options?): Promise<BrowserRecordingJob>")
                    .command("recordingStart")
                    .not_in(&[Extension, Cdp]),
                method("status(recordingId, options?): Promise<BrowserRecordingJob>")
                    .command("recordingStatus")
                    .not_in(&[Extension, Cdp]),
                method("cancel(recordingId): Promise<BrowserRecordingJob>")
                    .command("recordingCancel")
                    .not_in(&[Extension, Cdp]),
            ],
        ),
        (
            "BrowserCapabilityCollection",
            methods(&["get", "list"], "(...)").collect(),
        ),
        (
            "TabCapabilityCollection",
            methods(&["get", "list"], "(...)").collect(),
        ),
        (
            "PlaywrightAPI",
            vec![
                method("domSnapshot(): Promise<string>").command(PLAYWRIGHT),
                method("elementInfo(options: ElementInfoOptions): Promise<ElementInfo[]>")
                    .command(PLAYWRIGHT)
                    .undocumented(),
                method("elementScreenshot(options: ElementScreenshotOptions): Promise<Uint8Array>")
                    .command(PLAYWRIGHT)
                    .undocumented(),
                method("evaluate(pageFunction, arg?, options?): Promise<TResult>")
                    .command(PLAYWRIGHT),
                method("expectNavigation(action, options?): Promise<T>").command(PLAYWRIGHT),
                method("frameLocator(selector: string): PlaywrightFrameLocator"),
                method("getByLabel(text, options?): PlaywrightLocator"),
                method("getByPlaceholder(text, options?): PlaywrightLocator"),
                method("getByRole(role, options?): PlaywrightLocator"),
                method("getByTestId(testId: string): PlaywrightLocator"),
                method("getByText(text, options?): PlaywrightLocator"),
                method("locator(selector: string): PlaywrightLocator"),
                wait_for_event,
                method("waitForLoadState(options?): Promise<void>").command(PLAYWRIGHT),
                method("waitForTimeout(timeoutMs: number): Promise<void>")
                    .command("playwrightWaitForTimeout"),
                method("waitForURL(url: string, options?): Promise<void>").command(PLAYWRIGHT),
            ],
        ),
        (
            "PlaywrightFrameLocator",
            methods(
                &[
                    "frameLocator",
                    "getByLabel",
                    "getByPlaceholder",
                    "getByRole",
                    "getByTestId",
                    "getByText",
                    "locator",
                ],
                "(...): PlaywrightLocator",
            )
            .collect(),
        ),
        ("PlaywrightLocator", locator),
        (
            "PlaywrightDownload",
            vec![
                method("path(options?): Promise<string | null>")
                    .command(PLAYWRIGHT)
                    .undocumented(),
            ],
        ),
        (
            "PlaywrightFileChooser",
            vec![
                method("isMultiple(): boolean"),
                method("setFiles(files, options?): Promise<void>")
                    .command(PLAYWRIGHT)
                    .not_in(&[Iab]),
            ],
        ),
        ("CUAAPI", cua),
        ("DomCUAAPI", dom_cua),
    ];
    let types = [
        ("BrowserViewportSize", "{ width: number; height: number }"),
        (
            "TabInfo",
            "{ id: string; active?: boolean; title?: string; url?: string; \
             viewport: BrowserViewportSize }",
        ),
    ];
    BrowserApiManifest {
        version: Number::from(10),
        entrypoints: None,
        semantics: None,
        types: Some(JsRecord(
            types
                .map(|(name, text)| (name.to_string(), text.to_string()))
                .into(),
        )),
        objects: JsRecord(
            objects
                .map(|(name, members)| {
                    let members = Some(members);
                    (name.to_string(), BrowserApiManifestObject { members })
                })
                .into(),
        ),
    }
}

/// The manifest of `<documentation_root>/api.json`, or the fallback.
pub fn load_browser_api_manifest(documentation_root: Option<&Path>) -> Arc<BrowserApiManifest> {
    let read = |root: &Path| {
        let bytes = std::fs::read(root.join("api.json")).ok()?;
        // Through a `Value`: of a key that stands twice the last one counts, as in `JSON.parse`.
        let parsed: Value = serde_json::from_str(&String::from_utf8_lossy(&bytes)).ok()?;
        serde_json::from_value(parsed).ok()
    };
    documentation_root
        .filter(|root| !root.as_os_str().is_empty())
        .and_then(read)
        .map_or_else(fallback_manifest, Arc::new)
}

fn capability_ids(capabilities: Option<&Vec<BrowserCapabilityDescriptor>>) -> HashSet<String> {
    capabilities
        .into_iter()
        .flatten()
        .map(|capability| capability.id.clone())
        .collect()
}

/// Which members of the API a connected browser supports.
#[derive(Debug, Clone)]
pub struct BrowserApiPolicy {
    pub manifest: Arc<BrowserApiManifest>,
    descriptor: BrowserBackendDescriptor,
    /// `Object.member` -> the member.
    members: HashMap<String, BrowserApiManifestMember>,
    browser_capabilities: HashSet<String>,
    tab_capabilities: HashSet<String>,
}

impl BrowserApiPolicy {
    pub fn new(
        manifest: Arc<BrowserApiManifest>,
        descriptor: BrowserBackendDescriptor,
    ) -> BrowserApiPolicy {
        let mut members = HashMap::new();
        for (object_name, object) in &manifest.objects.0 {
            for member in object.members.iter().flatten() {
                members.insert(format!("{object_name}.{}", member.name), member.clone());
            }
        }
        BrowserApiPolicy {
            browser_capabilities: capability_ids(descriptor.capabilities.browser.as_ref()),
            tab_capabilities: capability_ids(descriptor.capabilities.tab.as_ref()),
            members,
            manifest,
            descriptor,
        }
    }

    /// Whether the manifest has the member.
    pub fn is_known(&self, object_name: &str, member_name: &str) -> bool {
        self.members
            .contains_key(&format!("{object_name}.{member_name}"))
    }

    /// Whether the browser supports the member; an unknown member counts as supported.
    pub fn supports(&self, object_name: &str, member_name: &str) -> bool {
        let key = format!("{object_name}.{member_name}");
        let Some(member) = self.members.get(&key) else {
            return true;
        };
        let mut supported = self.supports_requirement(
            member.unsupported_by_default_in.as_deref(),
            member.requires_capabilities.as_deref(),
        );
        let declarations = member.declarations.as_deref().unwrap_or_default();
        if supported && !declarations.is_empty() {
            supported = declarations
                .iter()
                .any(|declaration| self.supports_declaration(declaration));
        }
        // The override of the connection has the last word: for a gradual rollout, or for an
        // adapter that corrects one capability exactly.
        let overrides = self.descriptor.api_support_overrides.as_ref();
        overrides
            .and_then(|overrides| overrides.get(&key)?.as_bool())
            .unwrap_or(supported)
    }

    /// The members of an object that the browser supports, each with its supported declarations.
    pub fn supported_members(&self, object_name: &str) -> Vec<BrowserApiManifestMember> {
        let object = self.manifest.objects.get(object_name);
        object
            .and_then(|object| object.members.as_ref())
            .into_iter()
            .flatten()
            .filter(|member| self.supports(object_name, &member.name))
            .cloned()
            .map(|mut member| {
                if let Some(declarations) = &mut member.declarations {
                    declarations.retain(|declaration| self.supports_declaration(declaration));
                }
                member
            })
            .collect()
    }

    /// Takes a new state of the same connection.
    pub fn update_descriptor(&mut self, descriptor: BrowserBackendDescriptor) {
        self.browser_capabilities = capability_ids(descriptor.capabilities.browser.as_ref());
        self.tab_capabilities = capability_ids(descriptor.capabilities.tab.as_ref());
        self.descriptor = descriptor;
    }

    /// Whether the proxy around an object of the API hides a property from the model's code, on
    /// reading and in an `in` check alike: a member that is not supported, and with
    /// `hide_unknown` a name that the manifest does not have.
    pub fn is_hidden(&self, object_name: &str, property: &str, hide_unknown: bool) -> bool {
        if self.is_known(object_name, property) {
            !self.supports(object_name, property)
        } else {
            hide_unknown
        }
    }

    fn supports_declaration(&self, declaration: &BrowserApiManifestDeclaration) -> bool {
        self.supports_requirement(
            declaration.unsupported_by_default_in.as_deref(),
            declaration.requires_capabilities.as_deref(),
        )
    }

    fn supports_requirement(
        &self,
        unsupported_by_default_in: Option<&[impl PartialEq<BrowserBackendType>]>,
        requires_capabilities: Option<&[String]>,
    ) -> bool {
        let unsupported = unsupported_by_default_in.unwrap_or_default();
        if unsupported.iter().any(|one| *one == self.descriptor.type_) {
            return false;
        }
        let required = requires_capabilities.unwrap_or_default();
        required
            .iter()
            .all(|capability| match capability.split_once(':') {
                Some(("browser", id)) => self.browser_capabilities.contains(id),
                Some(("tab", id)) => self.tab_capabilities.contains(id),
                // An id without a scope, as older manifests have it; newer ones are to say
                // `browser:` or `tab:`.
                _ => {
                    self.browser_capabilities.contains(capability)
                        || self.tab_capabilities.contains(capability)
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;

    /// The rows of one kind of lanes/t18/browser_manifest_probe.out.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_manifest_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn row(kind: &str) -> Value {
        rows(kind).swap_remove(0)
    }

    /// `value` without its members that are `null`: the port does not keep them.
    fn without_nulls(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let kept = map.iter().filter(|(_, value)| !value.is_null());
                kept.map(|(key, value)| (key.clone(), without_nulls(value)))
                    .collect()
            }
            Value::Array(items) => items.iter().map(without_nulls).collect(),
            other => other.clone(),
        }
    }

    fn manifest(name: &str) -> Arc<BrowserApiManifest> {
        match name {
            "fallback" => load_browser_api_manifest(None),
            name => Arc::new(serde_json::from_value(row("manifests")[name].clone()).unwrap()),
        }
    }

    fn descriptor(index: &Value) -> BrowserBackendDescriptor {
        let index = index.as_u64().unwrap() as usize;
        serde_json::from_value(row("descriptors")["descriptors"][index].clone()).unwrap()
    }

    fn bits(values: impl Iterator<Item = bool>) -> String {
        values.map(|value| if value { '1' } else { '0' }).collect()
    }

    /// What a policy answers, in the form of the record.
    fn answers(policy: &BrowserApiPolicy, name: &str) -> [Value; 3] {
        let pairs = rows("pairs")
            .into_iter()
            .find(|row| row["manifest"] == name)
            .unwrap();
        let pairs: Vec<(String, String)> = serde_json::from_value(pairs["pairs"].clone()).unwrap();
        let objects = policy
            .manifest
            .objects
            .0
            .iter()
            .map(|(name, _)| name.as_str());
        let members: Vec<Vec<Value>> = objects
            .chain(["Nothing", "constructor"])
            .map(|object| {
                let members = policy.supported_members(object).into_iter();
                let shown = members.map(|member| match member.declarations {
                    None => json!(member.name),
                    Some(declarations) => {
                        let mut line = vec![member.name];
                        line.extend(declarations.into_iter().map(|one| one.signature));
                        json!(line)
                    }
                });
                shown.collect()
            })
            .collect();
        [
            json!(bits(
                pairs
                    .iter()
                    .map(|(object, name)| policy.is_known(object, name))
            )),
            json!(bits(
                pairs
                    .iter()
                    .map(|(object, name)| policy.supports(object, name))
            )),
            json!(members),
        ]
    }

    fn assert_answers(row: &Value, policy: &BrowserApiPolicy, name: &str) {
        let shown = answers(policy, name);
        let at = format!("{name}, descriptor {}", row["descriptor"]);
        assert_eq!(shown[0], row["known"], "known, {at}");
        assert_eq!(shown[1], row["supports"], "supports, {at}");
        assert_eq!(shown[2], row["members"], "members, {at}");
    }

    #[test]
    fn the_fallback_manifest_is_the_originals() {
        let expected = &row("fallback")["value"];
        let shown = json!(*load_browser_api_manifest(None));
        let objects = |value: &Value| value["objects"].as_object().unwrap().clone();
        for ((name, shown), (expected_name, expected)) in
            objects(&shown).iter().zip(&objects(expected))
        {
            assert_eq!(name, expected_name);
            assert_eq!(shown, expected, "{name}");
        }
        assert_eq!(objects(&shown).len(), objects(expected).len());
        assert_eq!(shown["version"], expected["version"]);
        assert_eq!(shown["types"], expected["types"]);
        assert_eq!(
            shown.as_object().unwrap().len(),
            expected.as_object().unwrap().len()
        );
    }

    #[test]
    fn api_json_is_read_as_in_the_original() {
        let exe = std::env::current_exe().unwrap();
        let scratch: PathBuf = exe
            .parent()
            .unwrap()
            .join(format!("browser_manifest_{}", std::process::id()));
        let rows = rows("load");
        assert_eq!(rows.len(), 27);
        for row in rows {
            let name = row["name"].as_str().unwrap();
            let root = scratch.join(name);
            match (name, row["text"].as_str()) {
                ("missingRoot" | "emptyRoot", _) => {}
                ("directory", _) => fs::create_dir_all(root.join("api.json")).unwrap(),
                (_, None) => fs::create_dir_all(&root).unwrap(),
                (_, Some(text)) => {
                    fs::create_dir_all(&root).unwrap();
                    fs::write(root.join("api.json"), text).unwrap();
                }
            }
            let root = if name == "emptyRoot" {
                Path::new("")
            } else {
                &root
            };
            let loaded = load_browser_api_manifest(Some(root));
            let is_fallback = Arc::ptr_eq(&loaded, &fallback_manifest());
            assert_eq!(json!(is_fallback), row["fallback"], "{name}");
            if !is_fallback {
                let mut expected = without_nulls(&row["value"]);
                match name {
                    // The names of an array are its indices, a missing text is what is printed.
                    "arrayObjects" => {
                        expected["objects"] = json!({ "0": expected["objects"][0] });
                    }
                    "noSignature" => {
                        expected["objects"]["A"]["members"][0]["signature"] = json!("undefined");
                    }
                    _ => {}
                }
                assert_eq!(json!(*loaded), expected, "{name}");
                let order: Vec<_> = loaded.objects.0.iter().map(|(name, _)| name).collect();
                assert_eq!(json!(order), row["order"], "{name}");
            }
        }
    }

    #[test]
    fn a_policy_answers_as_the_originals() {
        let rows = rows("policy");
        assert_eq!(rows.len(), 90);
        for row in rows {
            let name = row["manifest"].as_str().unwrap();
            let policy = BrowserApiPolicy::new(manifest(name), descriptor(&row["descriptor"]));
            assert_answers(&row, &policy, name);
        }
        let whole = row("supportedWhole");
        let policy = BrowserApiPolicy::new(manifest("synthetic"), descriptor(&whole["descriptor"]));
        assert_eq!(json!(policy.supported_members("Tab")), whole["value"]);
    }

    #[test]
    fn a_new_descriptor_replaces_the_old_one() {
        let row = row("updated");
        let mut policy = BrowserApiPolicy::new(manifest("synthetic"), descriptor(&row["from"]));
        policy.update_descriptor(descriptor(&row["to"]));
        assert_answers(&row, &policy, "synthetic");
    }

    #[test]
    fn the_names_the_proxy_hides_are_the_originals() {
        let rows = rows("visible");
        assert_eq!(rows.len(), 9);
        for row in rows {
            let policy =
                BrowserApiPolicy::new(manifest("synthetic"), descriptor(&row["descriptor"]));
            let hide_unknown = row["hideUnknown"].as_bool().unwrap();
            let names: Vec<String> = serde_json::from_value(row["names"].clone()).unwrap();
            let visible = names
                .iter()
                .map(|name| !policy.is_hidden("Tab", name, hide_unknown));
            let visible = json!(bits(visible));
            for way in ["has", "get", "own", "keys"] {
                assert_eq!(visible, row[way], "{way}, {row}");
            }
        }
    }
}
