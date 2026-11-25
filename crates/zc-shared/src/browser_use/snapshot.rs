//! Port of `packages/shared/src/browser-use/snapshot.ts`: the page snapshot a browser command
//! returns: interactive elements (role, name, ref) and a bounded semantic DOM.
//!
//! Differences from the TypeScript:
//! - `Record<string, string>` (`attributes`) is a key-order-preserving
//!   `serde_json::Map<String, Value>`; the schema guarantees string values.
//! - The rectangle numbers are `f64` written the JavaScript way (`14`, never `14.0`).
//! - The field `ref` is `ref_` in Rust (`#[serde(rename = "ref")]`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{Schema, array, boolean, number, object, record, string};

use crate::zcode_task_types_core::js_number;

/// The bounding rectangle of an element.
pub fn browser_element_rect_schema() -> Schema {
    object([
        ("x", number()),
        ("y", number()),
        ("width", number()),
        ("height", number()),
    ])
    .strict()
}

/// The type inferred from [`browser_element_rect_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrowserElementRect {
    /// The left edge.
    #[serde(with = "js_number")]
    pub x: f64,
    /// The top edge.
    #[serde(with = "js_number")]
    pub y: f64,
    /// The width.
    #[serde(with = "js_number")]
    pub width: f64,
    /// The height.
    #[serde(with = "js_number")]
    pub height: f64,
}

/// The snapshot entry of one interactive element. It locates by role, name and ref, so the whole
/// DOM is never dumped. `ref` is a stable reference assigned in DOM order (`e1`, `e2`, ...);
/// later actions address the element by it.
pub fn browser_snapshot_element_schema() -> Schema {
    object([
        ("ref", string().min(1)),
        ("tag", string()),
        ("role", string().optional()),
        // The accessible name.
        ("name", string().optional()),
        ("text", string().optional()),
        ("value", string().optional()),
        ("disabled", boolean().optional()),
        ("checked", boolean().optional()),
        ("selector", string()),
        ("xpath", string()),
        ("rect", browser_element_rect_schema()),
        ("inViewport", boolean()),
        // The ref of the parent interactive element (a hierarchy hint; omitted for a top-level
        // element or one without an interactive parent).
        ("parentRef", string().optional()),
        // The frame path the element comes from (marked when a same-origin iframe is crossed,
        // such as "0>2"; omitted for the main document).
        ("framePath", string().optional()),
        // Bounded stable attributes, used to build a locator from DOM facts; noisy fields such
        // as class, style and src are not returned.
        ("attributes", record(string(), string()).optional()),
    ])
    .strict()
}

/// The type inferred from [`browser_snapshot_element_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshotElement {
    /// The stable reference (`e1`, `e2`, ...).
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The tag name.
    pub tag: String,
    /// The ARIA role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The accessible name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The visible text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The current value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Whether the element is disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    /// Whether the element is checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    /// A CSS selector.
    pub selector: String,
    /// An XPath.
    pub xpath: String,
    /// The bounding rectangle.
    pub rect: BrowserElementRect,
    /// Whether the element is in the viewport.
    pub in_viewport: bool,
    /// The ref of the parent interactive element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_ref: Option<String>,
    /// The frame path of the element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_path: Option<String>,
    /// The bounded stable attributes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Map<String, Value>>,
}

/// A visible semantic DOM node. It only serves to "read" the page; actionable handles stay in
/// elements / ref, so body nodes cannot fill the action ref budget. `ref` is present only when
/// the semantic node also belongs to elements.
pub fn browser_snapshot_dom_node_schema() -> Schema {
    object([
        ("tag", string()),
        ("depth", number().int().nonnegative()),
        ("inViewport", boolean()),
        ("ref", string().min(1).optional()),
        ("role", string().optional()),
        ("name", string().optional()),
        ("text", string().optional()),
        ("attributes", record(string(), string()).optional()),
    ])
    .strict()
}

/// The type inferred from [`browser_snapshot_dom_node_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshotDomNode {
    /// The tag name.
    pub tag: String,
    /// The nesting depth.
    pub depth: u64,
    /// Whether the node is in the viewport.
    pub in_viewport: bool,
    /// The ref of the element this node is also listed as.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub ref_: Option<String>,
    /// The ARIA role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The accessible name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The visible text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The bounded stable attributes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Map<String, Value>>,
}

/// The snapshot of a page.
pub fn browser_snapshot_schema() -> Schema {
    object([
        ("url", string()),
        ("title", string()),
        // The bounded visible semantic DOM; optional keeps the protocol compatible with old
        // backends and results. It must be defined before elements: Zod rebuilds objects in
        // schema order, and when a large page's tool result is truncated the model should see
        // the page semantics first, not the action details such as selector, xpath and rect.
        ("dom", array(browser_snapshot_dom_node_schema()).optional()),
        // Set to true when the semantic DOM nodes exceed the internal budget.
        ("domTruncated", boolean().optional()),
        ("elements", array(browser_snapshot_element_schema())),
        // Truncated when the element count exceeds maxElements.
        ("truncated", boolean()),
    ])
    .strict()
}

/// The type inferred from [`browser_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshot {
    /// The page URL.
    pub url: String,
    /// The page title.
    pub title: String,
    /// The bounded visible semantic DOM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dom: Option<Vec<BrowserSnapshotDomNode>>,
    /// Whether the semantic DOM was cut at the budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dom_truncated: Option<bool>,
    /// The interactive elements.
    pub elements: Vec<BrowserSnapshotElement>,
    /// Whether the elements were cut at `maxElements`.
    pub truncated: bool,
}
