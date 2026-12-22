//! Port of `apps/zcode-cli/packages/adapters/src/model/tool-search.ts` (30 lines).
//!
//! The capability table classifies a provider's access type; it is data (docs/PORTING.md
//! section 7) and is kept, the account types it names carry no behaviour here.

use zc_contracts::tools::tool_search::{TOOL_SEARCH_BETA, ToolSearchCapability};

/// The access type and mode of a provider (`{ type: string; mode?: string }`).
#[derive(Debug, Clone, Copy)]
pub struct ToolSearchAccess<'a> {
    /// `type`.
    pub type_: &'a str,
    /// `mode`.
    pub mode: Option<&'a str>,
}

/// Whether the provider protocol supports tool search and whether it is on by default
/// (`resolveToolSearchCapability`).
pub fn resolve_tool_search_capability(
    api_type: &str,
    access: ToolSearchAccess<'_>,
) -> ToolSearchCapability {
    let protocol_supported = api_type == "anthropic-messages";
    let coding_plan = access.type_ == "zhipu-coding-plan-api-key"
        || (access.type_ == "zhipu-account"
            && matches!(
                access.mode,
                Some("individual-coding-plan") | Some("team-coding-plan")
            ));
    ToolSearchCapability {
        protocol_supported,
        default_enabled: protocol_supported && coding_plan,
    }
}

/// Adds the tool-search beta to the `anthropic-beta` header when enabled (`toolSearchHeaders`).
/// The header map keeps insertion order in the TypeScript; the request headers of this port are
/// `Vec<(String, String)>` in insertion order.
pub fn tool_search_headers(
    headers: Option<Vec<(String, String)>>,
    enabled: Option<bool>,
) -> Option<Vec<(String, String)>> {
    if enabled != Some(true) {
        return headers;
    }
    let mut result = headers.unwrap_or_default();
    let index = result
        .iter()
        .position(|(name, _)| name.to_lowercase() == "anthropic-beta");
    let existing = index.map(|i| result[i].1.clone());
    let mut values: Vec<String> = Vec::new();
    for value in existing
        .as_deref()
        .map(|v| {
            v.split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .chain(std::iter::once(TOOL_SEARCH_BETA))
    {
        if !values.iter().any(|v| v == value) {
            values.push(value.to_string());
        }
    }
    let joined = values.join(",");
    match index {
        Some(i) => result[i].1 = joined,
        None => result.push(("anthropic-beta".to_string(), joined)),
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_and_header_merge() {
        let cap = resolve_tool_search_capability(
            "anthropic-messages",
            ToolSearchAccess {
                type_: "zhipu-coding-plan-api-key",
                mode: None,
            },
        );
        assert!(cap.protocol_supported && cap.default_enabled);
        let cap = resolve_tool_search_capability(
            "openai-compatible",
            ToolSearchAccess {
                type_: "api-key",
                mode: None,
            },
        );
        assert!(!cap.protocol_supported && !cap.default_enabled);

        assert_eq!(tool_search_headers(None, None), None);
        let merged = tool_search_headers(
            Some(vec![("Anthropic-Beta".into(), "a, ,b,a".into())]),
            Some(true),
        );
        assert_eq!(
            merged,
            Some(vec![(
                "Anthropic-Beta".into(),
                format!("a,b,{TOOL_SEARCH_BETA}")
            )])
        );
    }
}
