//! Port of `packages/shared/src/zcode-source-headers.ts`: the source identification headers
//! ZCode sends with its HTTP requests.
//!
//! Difference from the TypeScript: the header record is a `Vec` of name and value pairs in the
//! key order of the TypeScript object (the spread of `ZCODE_SOURCE_HEADERS` first, overridden
//! keys keep their first position).

use crate::zcode_endpoint::DEFAULT_ZCODE_ENDPOINT_ORIGIN;

/// The default source headers.
pub const ZCODE_SOURCE_HEADERS: [(&str, &str); 3] = [
    ("User-Agent", "ZCode/unknown"),
    ("HTTP-Referer", DEFAULT_ZCODE_ENDPOINT_ORIGIN),
    ("X-Title", "Z Code@electron"),
];

/// The context the source headers are built from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BuildZCodeSourceHeadersFromContextOptions<'a> {
    /// The app version.
    pub app_version: Option<&'a str>,
    /// The CPU architecture.
    pub arch: Option<&'a str>,
    /// The client language.
    pub client_language: Option<&'a str>,
    /// The client time zone.
    pub client_timezone: Option<&'a str>,
    /// The device machine id.
    pub device_mid: Option<&'a str>,
    /// The endpoint origin.
    pub endpoint_origin: Option<&'a str>,
    /// The OS version.
    pub os_version: Option<&'a str>,
    /// The platform (`process.platform`).
    pub platform: Option<&'a str>,
    /// The release channel.
    pub release_channel: Option<&'a str>,
    /// The source title.
    pub source_title: Option<&'a str>,
}

/// `normalizeZCodeSourceHeaderValue`: the trimmed value when it is non-empty printable ASCII.
pub fn normalize_zcode_source_header_value(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim_matches(zc_json::number::is_js_whitespace);
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        return None;
    }
    Some(trimmed.to_string())
}

/// `buildZCodeSourceHeadersFromContext`.
pub fn build_zcode_source_headers_from_context(
    options: Option<BuildZCodeSourceHeadersFromContextOptions<'_>>,
) -> Vec<(String, String)> {
    let options = options.unwrap_or_default();
    let app_version = normalize_zcode_source_header_value(options.app_version);
    let arch = normalize_zcode_source_header_value(options.arch);
    let client_language = normalize_zcode_source_header_value(options.client_language)
        .unwrap_or_else(|| "unknown".to_string());
    let client_timezone = normalize_zcode_source_header_value(options.client_timezone)
        .unwrap_or_else(|| "unknown".to_string());
    let device_mid = normalize_zcode_source_header_value(options.device_mid);
    let endpoint_origin = normalize_zcode_source_header_value(options.endpoint_origin)
        .unwrap_or_else(|| DEFAULT_ZCODE_ENDPOINT_ORIGIN.to_string());
    let os_version = normalize_zcode_source_header_value(options.os_version);
    let platform = normalize_zcode_source_header_value(options.platform);
    let release_channel = normalize_zcode_source_header_value(options.release_channel);
    let source_title = normalize_zcode_source_header_value(options.source_title)
        .unwrap_or_else(|| "electron".to_string());

    let mut headers: Vec<(String, String)> = vec![
        (
            "User-Agent".to_string(),
            format!("ZCode/{}", app_version.as_deref().unwrap_or("unknown")),
        ),
        ("HTTP-Referer".to_string(), endpoint_origin),
        ("X-Title".to_string(), format!("Z Code@{source_title}")),
    ];
    let mut push = |name: &str, value: String| headers.push((name.to_string(), value));
    if let Some(app_version) = &app_version {
        push("X-ZCode-App-Version", app_version.clone());
    }
    if let (Some(platform), Some(arch)) = (&platform, &arch) {
        push("X-Platform", format!("{platform}-{arch}"));
    }
    if let Some(release_channel) = release_channel {
        push("X-Release-Channel", release_channel);
    }
    push("X-Client-Language", client_language);
    push("X-Client-Timezone", client_timezone);
    if let Some(platform) = &platform {
        push("X-Os-Category", normalize_os_category(platform).to_string());
    }
    if let Some(os_version) = os_version {
        push("X-Os-Version", os_version);
    }
    if let Some(device_mid) = device_mid {
        push("X-Device-Mid", device_mid);
    }
    headers
}

fn normalize_os_category(platform: &str) -> &'static str {
    match platform {
        "darwin" => "macos",
        "win32" => "windows",
        _ => "linux",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_in_object_order() {
        let headers = build_zcode_source_headers_from_context(Some(
            BuildZCodeSourceHeadersFromContextOptions {
                app_version: Some(" 3.4.0 "),
                arch: Some("arm64"),
                platform: Some("darwin"),
                device_mid: Some("\u{e9}"),
                ..Default::default()
            },
        ));
        let names: Vec<&str> = headers.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "User-Agent",
                "HTTP-Referer",
                "X-Title",
                "X-ZCode-App-Version",
                "X-Platform",
                "X-Client-Language",
                "X-Client-Timezone",
                "X-Os-Category"
            ]
        );
        assert_eq!(headers[0].1, "ZCode/3.4.0");
        assert_eq!(headers[4].1, "darwin-arm64");
        assert_eq!(headers[7].1, "macos");
        let defaults = build_zcode_source_headers_from_context(None);
        assert_eq!(
            defaults[..3],
            ZCODE_SOURCE_HEADERS.map(|(name, value)| (name.to_string(), value.to_string()))
        );
    }
}
