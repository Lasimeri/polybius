//! Port of `packages/shared/src/process-names.ts`: the names ZCode gives its processes.

use zc_json::number::is_js_whitespace;

const ZCODE_PROCESS_PREFIX: &str = "zcode";
const MAX_PROCESS_NAME_SEGMENT_LENGTH: usize = 24;

fn sanitize_process_name_segment(value: Option<&str>) -> Option<String> {
    let value = value.filter(|value| !value.is_empty())?;
    let lowered = value.trim_matches(is_js_whitespace).to_lowercase();
    // `.replace(/[^a-z0-9]+/g, "-")`
    let mut replaced = String::with_capacity(lowered.len());
    let mut in_run = false;
    for c in lowered.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            replaced.push(c);
            in_run = false;
        } else if !in_run {
            replaced.push('-');
            in_run = true;
        }
    }
    let normalized = replaced.trim_matches('-');
    if normalized.is_empty() {
        return None;
    }
    // Only ASCII is left, so a byte slice is the UTF-16 slice.
    Some(normalized[..normalized.len().min(MAX_PROCESS_NAME_SEGMENT_LENGTH)].to_owned())
}

fn join_zcode_process_name(segments: &[Option<&str>]) -> String {
    let mut parts = vec![ZCODE_PROCESS_PREFIX.to_owned()];
    parts.extend(
        segments
            .iter()
            .filter_map(|segment| sanitize_process_name_segment(*segment)),
    );
    parts.join("-")
}

fn pick_workspace_tag(workspace_path: Option<&str>) -> Option<&str> {
    let trimmed_path = workspace_path.map(|path| path.trim_matches(is_js_whitespace))?;
    if trimmed_path.is_empty() {
        return None;
    }
    Some(
        trimmed_path
            .split(['\\', '/'])
            .rfind(|part| !part.is_empty())
            .unwrap_or(trimmed_path),
    )
}

/// `zcode-main`.
pub fn format_zcode_main_process_name() -> String {
    join_zcode_process_name(&[Some("main")])
}

/// `zcode-gpu`.
pub fn format_zcode_gpu_process_name() -> String {
    join_zcode_process_name(&[Some("gpu")])
}

/// `zcode-host[-label]`.
pub fn format_zcode_host_process_name(label: Option<&str>) -> String {
    join_zcode_process_name(&[Some("host"), label])
}

/// The renderer name for a window title.
pub fn format_zcode_renderer_process_name(window_title: Option<&str>) -> String {
    let normalized_title = window_title
        .map(|title| title.trim_matches(is_js_whitespace))
        .unwrap_or("");
    if normalized_title.is_empty() || normalized_title == "ZCodium" {
        return join_zcode_process_name(&[Some("renderer"), Some("main")]);
    }
    if normalized_title == "Resource Manager" {
        return join_zcode_process_name(&[Some("renderer"), Some("resource-manager")]);
    }
    const REMOTE_WINDOW_PREFIX: &str = "ZCodium - ";
    if let Some(remote) = normalized_title.strip_prefix(REMOTE_WINDOW_PREFIX) {
        return join_zcode_process_name(&[Some("renderer"), Some("remote"), Some(remote)]);
    }
    join_zcode_process_name(&[Some("renderer"), Some(normalized_title)])
}

/// `zcode-agent-<provider>[-<workspace folder>]`.
pub fn format_zcode_agent_process_name(provider: &str, workspace_path: Option<&str>) -> String {
    join_zcode_process_name(&[
        Some("agent"),
        Some(provider),
        pick_workspace_tag(workspace_path),
    ])
}

/// `zcode-<type>[-<name>]`; `type` defaults to `"utility"`.
pub fn format_zcode_utility_process_name(name: Option<&str>, type_: Option<&str>) -> String {
    join_zcode_process_name(&[Some(type_.unwrap_or("utility")), name])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sanitized_and_bounded() {
        assert_eq!(format_zcode_main_process_name(), "zcode-main");
        assert_eq!(format_zcode_gpu_process_name(), "zcode-gpu");
        assert_eq!(
            format_zcode_host_process_name(Some(" My Host! ")),
            "zcode-host-my-host"
        );
        assert_eq!(format_zcode_host_process_name(Some("!!!")), "zcode-host");
        assert_eq!(
            format_zcode_renderer_process_name(None),
            "zcode-renderer-main"
        );
        assert_eq!(
            format_zcode_renderer_process_name(Some("Resource Manager")),
            "zcode-renderer-resource-manager"
        );
        assert_eq!(
            format_zcode_renderer_process_name(Some("ZCodium - dev@box")),
            "zcode-renderer-remote-dev-box"
        );
        assert_eq!(
            format_zcode_agent_process_name("glm", Some("C:\\work\\My Repo\\")),
            "zcode-agent-glm-my-repo"
        );
        assert_eq!(
            format_zcode_utility_process_name(Some("a".repeat(30).as_str()), None),
            format!("zcode-utility-{}", "a".repeat(24))
        );
        assert_eq!(
            format_zcode_utility_process_name(None, Some("worker")),
            "zcode-worker"
        );
    }
}
