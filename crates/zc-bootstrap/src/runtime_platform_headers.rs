//! Port of `apps/zcode-cli/packages/bootstrap/src/runtime-platform-headers.ts` (33 lines): the
//! platform headers of model requests.
//!
//! Differences from the TypeScript: the platform facts (`process.platform`, `os.arch()`,
//! `os.release()`) are the input [`RuntimePlatformFacts`]; only
//! [`RuntimePlatformFacts::current`] reads the host. The header record is a `Vec` of name and
//! value pairs in the key order of the TypeScript object.

/// The platform facts the headers are built from, in Node.js spelling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimePlatformFacts {
    /// `process.platform` (`linux`, `darwin`, `win32`, ...).
    pub platform: String,
    /// `os.arch()` (`x64`, `arm64`, ...).
    pub arch: String,
    /// `os.release()`.
    pub os_release: Option<String>,
}

impl RuntimePlatformFacts {
    /// The facts of this process's host, in Node.js spelling.
    pub fn current() -> Self {
        let platform = match std::env::consts::OS {
            "macos" => "darwin",
            "windows" => "win32",
            other => other,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            "x86" => "ia32",
            other => other,
        };
        let os_release = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .ok()
            .map(|text| text.trim_end().to_string());
        RuntimePlatformFacts {
            platform: platform.to_string(),
            arch: arch.to_string(),
            os_release,
        }
    }
}

/// `createRuntimePlatformHeaders()`.
pub fn create_runtime_platform_headers(facts: &RuntimePlatformFacts) -> Vec<(String, String)> {
    let platform = normalize_printable_header_value(Some(&facts.platform));
    let architecture = normalize_printable_header_value(Some(&facts.arch));
    let os_version = normalize_printable_header_value(facts.os_release.as_deref());
    let mut headers = Vec::new();
    if let (Some(platform), Some(architecture)) = (&platform, &architecture) {
        headers.push((
            "X-Platform".to_string(),
            format!("{platform}-{architecture}"),
        ));
    }
    headers.push((
        "X-Os-Category".to_string(),
        normalize_os_category(&facts.platform).to_string(),
    ));
    if let Some(os_version) = os_version {
        headers.push(("X-Os-Version".to_string(), os_version));
    }
    headers
}

/// `normalizePrintableHeaderValue`: the trimmed value when it is non-empty printable ASCII.
pub fn normalize_printable_header_value(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim_matches(zc_json::number::is_js_whitespace);
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        return None;
    }
    Some(trimmed.to_string())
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
    fn headers_follow_the_original_order() {
        let facts = RuntimePlatformFacts {
            platform: "darwin".into(),
            arch: "arm64".into(),
            os_release: Some(" 24.1.0 ".into()),
        };
        let headers = create_runtime_platform_headers(&facts);
        let expected = [
            ("X-Platform", "darwin-arm64"),
            ("X-Os-Category", "macos"),
            ("X-Os-Version", "24.1.0"),
        ];
        let headers: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_eq!(headers, expected);
        assert_eq!(normalize_printable_header_value(Some("\u{e9}")), None);
        assert_eq!(normalize_printable_header_value(Some("  ")), None);
    }
}
