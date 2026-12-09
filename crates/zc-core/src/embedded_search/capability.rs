//! Port of `apps/zcode-cli/packages/core/src/embedded-search/capability.ts` (54 lines).

use serde::{Deserialize, Serialize};

/// The provider-visible embedded search branch is entered by default. The injection of the
/// Bash find/grep prelude is controlled separately by the execution layer; the tool and prompt
/// surface the model sees must not change because the current shell cannot take function
/// injection.
const ENABLE_EMBEDDED_SEARCH_BRANCH: bool = true;

/// What the capability decision reads (`EmbeddedSearchBranchCapabilityContext`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmbeddedSearchBranchCapabilityContext {
    /// Whether the Bash tool is available.
    pub bash_available: bool,
    /// The flag override (`embeddedSearchBranchEnabled?`).
    pub embedded_search_branch_enabled: Option<bool>,
}

/// Why the branch is on or off (`EmbeddedSearchBranchCapabilityReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmbeddedSearchBranchCapabilityReason {
    /// `"supported"`.
    #[serde(rename = "supported")]
    Supported,
    /// `"disabled_by_global_flag"`.
    #[serde(rename = "disabled_by_global_flag")]
    DisabledByGlobalFlag,
    /// `"bash_unavailable"`.
    #[serde(rename = "bash_unavailable")]
    BashUnavailable,
}

/// The decision (`EmbeddedSearchBranchCapabilityDecision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedSearchBranchCapabilityDecision {
    /// Why.
    pub reason: EmbeddedSearchBranchCapabilityReason,
    /// Whether the embedded search branch is used.
    pub use_embedded_search_branch: bool,
}

/// Decides whether the embedded search branch is used.
pub fn evaluate_embedded_search_branch_capability(
    context: EmbeddedSearchBranchCapabilityContext,
) -> EmbeddedSearchBranchCapabilityDecision {
    let branch_enabled = context
        .embedded_search_branch_enabled
        .unwrap_or(ENABLE_EMBEDDED_SEARCH_BRANCH);

    if !branch_enabled {
        return EmbeddedSearchBranchCapabilityDecision {
            reason: EmbeddedSearchBranchCapabilityReason::DisabledByGlobalFlag,
            use_embedded_search_branch: false,
        };
    }

    if !context.bash_available {
        return EmbeddedSearchBranchCapabilityDecision {
            reason: EmbeddedSearchBranchCapabilityReason::BashUnavailable,
            use_embedded_search_branch: false,
        };
    }

    EmbeddedSearchBranchCapabilityDecision {
        reason: EmbeddedSearchBranchCapabilityReason::Supported,
        use_embedded_search_branch: true,
    }
}

/// The input object of [`resolve_embedded_search_branch_capability`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResolveEmbeddedSearchBranchCapabilityInput {
    /// Whether the Bash tool is available.
    pub bash_available: bool,
    /// The flag override.
    pub embedded_search_branch_enabled: Option<bool>,
}

/// Resolves the capability from the input object.
pub fn resolve_embedded_search_branch_capability(
    input: ResolveEmbeddedSearchBranchCapabilityInput,
) -> EmbeddedSearchBranchCapabilityDecision {
    evaluate_embedded_search_branch_capability(EmbeddedSearchBranchCapabilityContext {
        bash_available: input.bash_available,
        embedded_search_branch_enabled: input.embedded_search_branch_enabled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pinned by lanes/t7/small_callees_probe.ts (`cap-*`).
    #[test]
    fn the_six_decisions_match_the_original() {
        let cases = [
            (
                true,
                None,
                r#"{"reason":"supported","useEmbeddedSearchBranch":true}"#,
            ),
            (
                true,
                Some(true),
                r#"{"reason":"supported","useEmbeddedSearchBranch":true}"#,
            ),
            (
                true,
                Some(false),
                r#"{"reason":"disabled_by_global_flag","useEmbeddedSearchBranch":false}"#,
            ),
            (
                false,
                None,
                r#"{"reason":"bash_unavailable","useEmbeddedSearchBranch":false}"#,
            ),
            (
                false,
                Some(true),
                r#"{"reason":"bash_unavailable","useEmbeddedSearchBranch":false}"#,
            ),
            (
                false,
                Some(false),
                r#"{"reason":"disabled_by_global_flag","useEmbeddedSearchBranch":false}"#,
            ),
        ];
        for (bash, enabled, expected) in cases {
            let decision = resolve_embedded_search_branch_capability(
                ResolveEmbeddedSearchBranchCapabilityInput {
                    bash_available: bash,
                    embedded_search_branch_enabled: enabled,
                },
            );
            assert_eq!(serde_json::to_string(&decision).unwrap(), expected);
        }
    }
}
