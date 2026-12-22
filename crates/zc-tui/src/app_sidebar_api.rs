//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-api.tsx` (166 lines): the API section of
//! the sidebar (developer mode): the counts of the session's requests and the five latest ones.
//!
//! The React component becomes a [`SidebarSectionView`]. The row helpers the original repeats in
//! this file (`rowLine`, `textLine`, `padEndDisplay`) are those of [`crate::app_sidebar`].

use zc_contracts::model::index::ModelUsageSummary;
use zc_i18n::types::TuiCopy;

use crate::app_model::{NetworkRequest, NetworkRequestStatus};
use crate::app_sidebar::{SidebarRow, SidebarSectionView, sidebar_row, text_row};
use crate::app_sidebar_layout::{SIDEBAR_CONTENT_WIDTH, SidebarSectionId};
use crate::app_sidebar_section_header::sidebar_section_header;
use crate::app_terminal_width::truncate_display;
use crate::state::format_duration;
use crate::theme::PaletteColor;

const API_REQUEST_ROW_LIMIT: usize = 5;
const COMPACT_IDENTIFIER_PREFIX_LENGTH: usize = 8;
const COMPACT_IDENTIFIER_SUFFIX_LENGTH: usize = 4;
/// The group lengths of `UUID_IDENTIFIER_PATTERN`.
const UUID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// `ApiSection`.
pub fn api_section(
    copy: &TuiCopy,
    expanded: bool,
    network_requests: &[NetworkRequest],
    usage: Option<&ModelUsageSummary>,
) -> SidebarSectionView {
    SidebarSectionView {
        section: Some(SidebarSectionId::Apis),
        header: sidebar_section_header(copy.sidebar.sections.apis, expanded),
        rows: if expanded {
            api_lines(copy, network_requests, usage)
        } else {
            Vec::new()
        },
    }
}

fn api_lines(
    copy: &TuiCopy,
    network_requests: &[NetworkRequest],
    usage: Option<&ModelUsageSummary>,
) -> Vec<SidebarRow> {
    let labels = &copy.sidebar.api;
    let count = |status: NetworkRequestStatus| {
        let of_status = network_requests.iter().filter(|r| r.status == status);
        of_status.count()
    };
    let none = || "-".to_string();
    let model = usage.map_or_else(none, |usage| usage.model_request_count.to_string());
    let server = usage.map_or_else(none, |usage| {
        format!(
            "fetch {} / search {}",
            usage.web_fetch_requests, usage.web_search_requests
        )
    });
    let requests = if network_requests.is_empty() {
        none()
    } else {
        format!(
            "{} pending / {} error / {} recent",
            count(NetworkRequestStatus::Pending),
            count(NetworkRequestStatus::Error),
            network_requests.len()
        )
    };
    let mut lines = vec![
        sidebar_row(labels.model, &model, "api-model"),
        sidebar_row(labels.server, &server, "api-server"),
        sidebar_row(labels.requests, &requests, "api-requests"),
    ];
    if network_requests.is_empty() {
        lines.push(text_row(labels.empty, PaletteColor::Muted, "api-empty"));
        return lines;
    }
    for request in network_requests.iter().take(API_REQUEST_ROW_LIMIT) {
        lines.push(text_row(
            &format_request_line(request, copy),
            request_color(request),
            &format!("api-{}", request.id),
        ));
    }
    if network_requests.len() > API_REQUEST_ROW_LIMIT {
        lines.push(text_row(
            &(labels.more)((network_requests.len() - API_REQUEST_ROW_LIMIT) as i64),
            PaletteColor::Muted,
            "api-more",
        ));
    }
    lines
}

fn format_request_line(request: &NetworkRequest, copy: &TuiCopy) -> String {
    let status = request_status_label(request, copy);
    let target = request_target_label(request);
    let prefix = format!("{status} {} ", request.method.to_uppercase());
    let Some(duration_ms) = request.duration_ms else {
        return truncate_display(&format!("{prefix}{target}"), SIDEBAR_CONTENT_WIDTH);
    };
    let duration = format!(" {}", format_duration(Some(duration_ms)));
    let length = |text: &str| text.encode_utf16().count();
    let url_width = SIDEBAR_CONTENT_WIDTH.saturating_sub(length(&prefix) + length(&duration));
    if url_width == 0 {
        return truncate_display(
            &format!("{prefix}{target}{duration}"),
            SIDEBAR_CONTENT_WIDTH,
        );
    }
    format!("{prefix}{}{duration}", truncate_display(&target, url_width))
}

/// `requestTargetLabel`: the URL, with the provider's label in place of its id in front.
fn request_target_label(request: &NetworkRequest) -> String {
    let Some(provider) = request.provider.as_deref().filter(|p| !p.is_empty()) else {
        return request.url.clone();
    };
    let label = request_provider_label(provider);
    let model = request.model.as_deref().unwrap_or("undefined");
    match request.url.strip_prefix(provider) {
        Some(rest) if rest.starts_with(' ') => format!("{label}{rest}"),
        Some("") => label,
        Some(rest) if rest.strip_prefix('/') == Some(model) => format!("{label}/{model}"),
        _ => format!("{label} {}", request.url),
    }
}

/// `requestProviderLabel`: a UUID as its first eight and last four digits.
fn request_provider_label(provider: &str) -> String {
    if !is_uuid(provider) {
        return provider.to_string();
    }
    format!(
        "{}...{}",
        &provider[..COMPACT_IDENTIFIER_PREFIX_LENGTH],
        &provider[provider.len() - COMPACT_IDENTIFIER_SUFFIX_LENGTH..]
    )
}

fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == UUID_GROUPS.len()
        && groups.iter().zip(UUID_GROUPS).all(|(group, length)| {
            group.len() == length && group.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

fn request_color(request: &NetworkRequest) -> PaletteColor {
    match request.status {
        NetworkRequestStatus::Error => PaletteColor::Danger,
        NetworkRequestStatus::Pending => PaletteColor::Accent,
        NetworkRequestStatus::Complete => PaletteColor::Muted,
    }
}

fn request_status_label(request: &NetworkRequest, copy: &TuiCopy) -> String {
    let labels = &copy.sidebar.request;
    match (request.status, request.status_code) {
        (NetworkRequestStatus::Pending, _) => labels.pending.to_string(),
        (NetworkRequestStatus::Error, Some(code)) => (labels.error_with_status)(code as i64),
        (NetworkRequestStatus::Error, None) => labels.error.to_string(),
        (NetworkRequestStatus::Complete, _) => labels.complete.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_sidebar::tests::{record, section_texts};
    use serde_json::json;

    #[test]
    fn the_section_is_the_originals() {
        let cases = record("apiSection");
        assert_eq!(cases.len(), 4);
        for case in cases {
            let requests: Vec<NetworkRequest> =
                serde_json::from_value(case["requests"].clone()).unwrap();
            let mut usage = case["usage"].clone();
            if let Some(usage) = usage.as_object_mut() {
                usage.insert("source".to_string(), json!("provider"));
            }
            let usage: Option<ModelUsageSummary> = serde_json::from_value(usage).unwrap();
            let expanded = case["expanded"] == json!(true);
            let view = api_section(default_tui_copy(), expanded, &requests, usage.as_ref());
            assert_eq!(json!(section_texts(&view)), case["rows"], "{case}");
        }
    }
}
