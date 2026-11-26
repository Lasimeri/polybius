//! Port of `packages/shared/src/mcp-apps/toolMeta.ts`: the normalization of tool and resource
//! `_meta` into MCP Apps UI descriptors.
//!
//! `unknown` metadata is a JSON value; `new URL` is `zc_net::url::Url`.

use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

use super::contract::{
    MCP_APPS_CSP_RELAXATION_FLAGS, MCP_APPS_CSP_RELAXATION_META_KEY,
    MCP_APPS_DEFAULT_TOOL_VISIBILITY, MCP_APPS_LEGACY_RESOURCE_URI_META_KEY,
    MCP_APPS_RESOURCE_PERMISSIONS, MCP_APPS_RESOURCE_URI_MAX_CHARS, MCP_APPS_SURFACE_ID_MAX_CHARS,
    MCP_APPS_SURFACE_ID_PATTERN, MCP_APPS_UI_RESOURCE_SCHEME, McpAppCspRelaxationFlag,
    McpAppCspRelaxations, McpAppResourceMeta, McpAppsDisplayMode, McpAppsResourcePermission,
    McpAppsToolVisibility, McpToolUiCsp, McpToolUiDescriptor,
};

/// Tool visibility is decoupled from UI presentation. Only `_meta.ui.visibility` is read, with
/// `["model", "app"]` by default; data-only tools without a `ui://` resource use it as well to
/// decide whether they enter the model's tool list, instead of being dropped for a missing
/// resourceUri.
pub fn read_mcp_tool_visibility(meta: &Value) -> Vec<McpAppsToolVisibility> {
    read_visibility(
        as_record(Some(meta))
            .and_then(|meta| as_record(meta.get("ui")))
            .and_then(|ui| ui.get("visibility")),
    )
}

/// Normalizes a tool's `_meta` into a UI descriptor. Pure. The resourceUri comes, in order of
/// priority, from `_meta.ui.resourceUri`, the deprecated flat key `_meta["ui/resourceUri"]` (the
/// specification says MUST stay compatible), then the compatibility interface's
/// `openai/outputTemplate`. `openai/*` aliases are accepted; an invalid item only drops that
/// item, except an invalid resourceUri, which gives `None` as a whole (visibility then comes
/// from [`read_mcp_tool_visibility`] alone).
pub fn normalize_mcp_tool_ui_meta(meta: &Value) -> Option<McpToolUiDescriptor> {
    let root = as_record(Some(meta))?;
    let ui = as_record(root.get("ui"));
    let resource_uri = read_resource_uri(ui.and_then(|ui| ui.get("resourceUri")))
        .or_else(|| read_resource_uri(root.get(MCP_APPS_LEGACY_RESOURCE_URI_META_KEY)))
        .or_else(|| read_resource_uri(root.get("openai/outputTemplate")))?;
    let mut descriptor = McpToolUiDescriptor {
        resource_uri,
        visibility: Some(read_visibility(ui.and_then(|ui| ui.get("visibility")))),
        preferred_display_mode: None,
        csp: None,
        prefers_border: None,
        surface: None,
        show_inline: None,
    };
    descriptor.preferred_display_mode = read_display_mode(
        as_record(root.get("openai/ui")).and_then(|ui| ui.get("preferredModelDisplayMode")),
    );
    descriptor.csp = read_csp(
        as_record(ui.and_then(|ui| ui.get("csp"))),
        as_record(root.get("openai/widgetCSP")),
    );
    descriptor.prefers_border = read_boolean(ui.and_then(|ui| ui.get("prefersBorder")))
        .or_else(|| read_boolean(root.get("openai/widgetPrefersBorder")));
    descriptor.surface = read_surface_id(ui.and_then(|ui| ui.get("surface")));
    descriptor.show_inline = read_boolean(ui.and_then(|ui| ui.get("showInline")))
        .or_else(|| read_boolean(root.get("openai/widgetShowCodexWidgetInline")));
    Some(descriptor)
}

/// The `_meta` of a `ui://` HTML resource item (the `_meta.ui` of the selected content item
/// wins). csp and prefersBorder accept the `openai/widgetCSP` / `openai/widgetPrefersBorder`
/// aliases; size hints only come from `openai/widgetHeightHint` / `openai/widgetMinFrameHeight`;
/// `openai/widgetShowCodexWidgetInline` becomes showInline; `None` when nothing is declared.
pub fn normalize_mcp_app_resource_meta(meta: &Value) -> Option<McpAppResourceMeta> {
    let root = as_record(Some(meta))?;
    let ui = as_record(root.get("ui"));
    let result = McpAppResourceMeta {
        csp: read_csp(
            as_record(ui.and_then(|ui| ui.get("csp"))),
            as_record(root.get("openai/widgetCSP")),
        ),
        csp_relaxations: normalize_mcp_app_csp_relaxations(meta),
        permissions: Some(normalize_mcp_app_resource_permissions(
            ui.and_then(|ui| ui.get("permissions"))
                .unwrap_or(&Value::Null),
        ))
        .filter(|permissions| !permissions.is_empty()),
        prefers_border: read_boolean(ui.and_then(|ui| ui.get("prefersBorder")))
            .or_else(|| read_boolean(root.get("openai/widgetPrefersBorder"))),
        height_hint: read_positive_int(root.get("openai/widgetHeightHint")),
        min_frame_height: read_positive_int(root.get("openai/widgetMinFrameHeight")),
        show_inline: read_boolean(ui.and_then(|ui| ui.get("showInline")))
            .or_else(|| read_boolean(root.get("openai/widgetShowCodexWidgetInline"))),
    };
    let declared = result.csp.is_some()
        || result.csp_relaxations.is_some()
        || result.permissions.is_some()
        || result.prefers_border.is_some()
        || result.height_hint.is_some()
        || result.min_frame_height.is_some()
        || result.show_inline.is_some();
    declared.then_some(result)
}

fn permission_key(permission: McpAppsResourcePermission) -> &'static str {
    match permission {
        McpAppsResourcePermission::Camera => "camera",
        McpAppsResourcePermission::Microphone => "microphone",
        McpAppsResourcePermission::Geolocation => "geolocation",
        McpAppsResourcePermission::ClipboardWrite => "clipboardWrite",
    }
}

/// `_meta.ui.permissions`: only the four specification keys with an object value (`{}`) count,
/// unknown keys are dropped; returned in the fixed order.
pub fn normalize_mcp_app_resource_permissions(value: &Value) -> Vec<McpAppsResourcePermission> {
    let Some(root) = as_record(Some(value)) else {
        return Vec::new();
    };
    MCP_APPS_RESOURCE_PERMISSIONS
        .into_iter()
        .filter(|permission| as_record(root.get(permission_key(*permission))).is_some())
        .collect()
}

/// The resource-level `_meta["zcode/csp"]`: only the boolean keys of
/// `MCP_APPS_CSP_RELAXATION_FLAGS` count, unknown keys and non-boolean values are dropped; `None`
/// when no key is true (false equals not declared).
pub fn normalize_mcp_app_csp_relaxations(meta: &Value) -> Option<McpAppCspRelaxations> {
    let root = as_record(Some(meta))
        .and_then(|meta| as_record(meta.get(MCP_APPS_CSP_RELAXATION_META_KEY)))?;
    let mut result = McpAppCspRelaxations::default();
    for flag in MCP_APPS_CSP_RELAXATION_FLAGS {
        let (key, slot) = match flag {
            McpAppCspRelaxationFlag::UnsafeEval => ("unsafeEval", &mut result.unsafe_eval),
            McpAppCspRelaxationFlag::WasmUnsafeEval => {
                ("wasmUnsafeEval", &mut result.wasm_unsafe_eval)
            }
        };
        if root.get(key) == Some(&Value::Bool(true)) {
            *slot = Some(true);
        }
    }
    (result.unsafe_eval.is_some() || result.wasm_unsafe_eval.is_some()).then_some(result)
}

/// A surface id: length and character set are limited; an invalid one is dropped (the tool
/// result falls back to an inline card, without an error).
pub fn read_surface_id(value: Option<&Value>) -> Option<String> {
    let trimmed = value?.as_str()?.trim_matches(is_js_whitespace);
    let length = zc_json::utf16::len(trimmed);
    if length == 0 || length > MCP_APPS_SURFACE_ID_MAX_CHARS {
        return None;
    }
    MCP_APPS_SURFACE_ID_PATTERN
        .is_match(trimmed)
        .then(|| trimmed.to_owned())
}

/// Checks one origin of a CSP allow list and returns the normalized origin (port kept), `None`
/// when invalid.
/// - `https:` / `wss:`: any host.
/// - `http:` / `ws:`: only when the hostname is exactly `127.0.0.1` (the openpencil H-B
///   loopback allowance), so a plugin's own local service (for example a WebSocket bridge in
///   the plugin's MCP server process) can be reached from the sandboxed page. Not `localhost`
///   (the hosts file can rewrite it), not `[::1]` (unlike the 127.0.0.1 our MCP bridge binds),
///   no other IP.
/// - Credentials, query, hash and path are never accepted.
pub fn normalize_csp_origin(value: &Value) -> Option<String> {
    let url = Url::parse(value.as_str()?.trim_matches(is_js_whitespace)).ok()?;
    let scheme = url.scheme();
    let loopback = url.hostname() == "127.0.0.1" && (scheme == "http" || scheme == "ws");
    if scheme != "https" && scheme != "wss" && !loopback {
        return None;
    }
    if !url.username().is_empty()
        || !url.password().is_empty()
        || !url.search().is_empty()
        || !url.hash().is_empty()
    {
        return None;
    }
    if url.pathname() != "/" && !url.pathname().is_empty() {
        return None;
    }
    Some(url.origin())
}

fn read_resource_uri(value: Option<&Value>) -> Option<String> {
    let trimmed = value?.as_str()?.trim_matches(is_js_whitespace);
    if !trimmed.starts_with(MCP_APPS_UI_RESOURCE_SCHEME) {
        return None;
    }
    if zc_json::utf16::len(trimmed) > MCP_APPS_RESOURCE_URI_MAX_CHARS {
        return None;
    }
    Some(trimmed.to_owned())
}

fn read_visibility(value: Option<&Value>) -> Vec<McpAppsToolVisibility> {
    let Some(items) = value.and_then(Value::as_array) else {
        return MCP_APPS_DEFAULT_TOOL_VISIBILITY.to_vec();
    };
    let mut filtered: Vec<McpAppsToolVisibility> = Vec::new();
    for item in items {
        let visibility = match item.as_str() {
            Some("model") => McpAppsToolVisibility::Model,
            Some("app") => McpAppsToolVisibility::App,
            _ => continue,
        };
        if !filtered.contains(&visibility) {
            filtered.push(visibility);
        }
    }
    if filtered.is_empty() {
        MCP_APPS_DEFAULT_TOOL_VISIBILITY.to_vec()
    } else {
        filtered
    }
}

fn read_display_mode(value: Option<&Value>) -> Option<McpAppsDisplayMode> {
    match value?.as_str()? {
        "inline" => Some(McpAppsDisplayMode::Inline),
        "fullscreen" => Some(McpAppsDisplayMode::Fullscreen),
        "pip" => Some(McpAppsDisplayMode::Pip),
        _ => None,
    }
}

/// The four domain kinds are read independently; `openai/widgetCSP` accepts camelCase and
/// snake_case.
fn read_csp(
    modern: Option<&Map<String, Value>>,
    legacy: Option<&Map<String, Value>>,
) -> Option<McpToolUiCsp> {
    let pick = |camel: &str, snake: &str| {
        read_origin_list(modern.and_then(|m| m.get(camel)))
            .or_else(|| read_origin_list(legacy.and_then(|l| l.get(camel))))
            .or_else(|| read_origin_list(legacy.and_then(|l| l.get(snake))))
    };
    let csp = McpToolUiCsp {
        connect_domains: pick("connectDomains", "connect_domains"),
        resource_domains: pick("resourceDomains", "resource_domains"),
        frame_domains: pick("frameDomains", "frame_domains"),
        base_uri_domains: pick("baseUriDomains", "base_uri_domains"),
    };
    let any = csp.connect_domains.is_some()
        || csp.resource_domains.is_some()
        || csp.frame_domains.is_some()
        || csp.base_uri_domains.is_some();
    any.then_some(csp)
}

fn read_positive_int(value: Option<&Value>) -> Option<f64> {
    let number = value?.as_f64()?;
    if !number.is_finite() || number <= 0.0 {
        return None;
    }
    // `Math.round`: halves toward positive infinity.
    let floor = number.floor();
    Some(if number - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    })
}

fn read_origin_list(value: Option<&Value>) -> Option<Vec<String>> {
    let items = value?.as_array()?;
    let mut origins: Vec<String> = Vec::new();
    for origin in items.iter().filter_map(normalize_csp_origin) {
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    Some(origins)
}

fn read_boolean(value: Option<&Value>) -> Option<bool> {
    value?.as_bool()
}

fn as_record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value?.as_object()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn tool_meta_normalizes_with_aliases() {
        let descriptor = normalize_mcp_tool_ui_meta(&json!({
            "ui": {"visibility": ["app", "app", "x"], "surface": " side ",
                "csp": {"connectDomains": ["https://a.example/", "http://localhost:1", "https://a.example"]}},
            "openai/outputTemplate": " ui://widget ",
            "openai/ui": {"preferredModelDisplayMode": "pip"},
            "openai/widgetPrefersBorder": true,
            "openai/widgetCSP": {"frame_domains": ["wss://f.example"]}
        }))
        .expect("a descriptor");
        assert_eq!(descriptor.resource_uri, "ui://widget");
        assert_eq!(
            descriptor.visibility,
            Some(vec![McpAppsToolVisibility::App])
        );
        assert_eq!(
            descriptor.preferred_display_mode,
            Some(McpAppsDisplayMode::Pip)
        );
        assert_eq!(descriptor.prefers_border, Some(true));
        assert_eq!(descriptor.surface.as_deref(), Some("side"));
        let csp = descriptor.csp.expect("csp");
        assert_eq!(
            csp.connect_domains,
            Some(vec!["https://a.example".to_owned()])
        );
        assert_eq!(csp.frame_domains, Some(vec!["wss://f.example".to_owned()]));
        assert_eq!(
            normalize_mcp_tool_ui_meta(&json!({"ui": {"resourceUri": "https://x"}})),
            None
        );
        assert_eq!(
            read_mcp_tool_visibility(&json!({})),
            MCP_APPS_DEFAULT_TOOL_VISIBILITY.to_vec()
        );
    }

    #[test]
    fn resource_meta_and_origins() {
        let meta = normalize_mcp_app_resource_meta(&json!({
            "ui": {"permissions": {"camera": {}, "bogus": {}, "clipboardWrite": {}}},
            "openai/widgetHeightHint": 300.5,
            "zcode/csp": {"unsafeEval": true, "wasmUnsafeEval": false}
        }))
        .expect("declared");
        assert_eq!(
            meta.permissions,
            Some(vec![
                McpAppsResourcePermission::Camera,
                McpAppsResourcePermission::ClipboardWrite
            ])
        );
        assert_eq!(meta.height_hint, Some(301.0));
        assert_eq!(meta.csp_relaxations.and_then(|r| r.unsafe_eval), Some(true));
        assert_eq!(normalize_mcp_app_resource_meta(&json!({"ui": {}})), None);
        assert_eq!(
            normalize_csp_origin(&json!("http://127.0.0.1:8080")).as_deref(),
            Some("http://127.0.0.1:8080")
        );
        for bad in [
            "http://localhost",
            "https://a.example/path",
            "https://u:p@a.example",
            "https://a.example/?q",
        ] {
            assert_eq!(normalize_csp_origin(&json!(bad)), None, "{bad}");
        }
    }
}
