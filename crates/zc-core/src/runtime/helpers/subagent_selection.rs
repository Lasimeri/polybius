//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/subagent-selection.ts`: the model a
//! subagent runs on (`resolveSubagentSelection`). An explicit profile selection is an intent to
//! resolve (through the resolver when there is one); an override or the parent's selection
//! already has its owner and is not resolved again. A selection that cannot be resolved fails
//! the start and never falls back to the parent's model, which would silently change a model the
//! user named for the task.
//!
//! Differences from the TypeScript: the error is the message text (the original's `CoreError`
//! of type `ConfigurationError` carries the same message, `recoverable: true` and a context the
//! public projection does not read); the resolver is a borrowed closure.

use zc_shared::model_selection::{EffectiveModelSelectionResult, ModelSelection, SelectionIssue};

/// `SUBAGENT_SELECTION_MESSAGES`: the readable reason of each selection issue.
pub fn subagent_selection_message(issue: SelectionIssue) -> &'static str {
    match issue {
        SelectionIssue::SelectionMissing => {
            "No model selected / \u{672a}\u{9009}\u{62e9}\u{6a21}\u{578b}"
        }
        SelectionIssue::AccountConnectionUnavailable => {
            "Account connection unavailable / \u{5f53}\u{524d}\u{8d26}\u{53f7}\u{8fde}\u{63a5}\u{4e0d}\u{53ef}\u{7528}"
        }
        SelectionIssue::ProviderNotFound => {
            "Provider unavailable / \u{4f9b}\u{5e94}\u{5546}\u{4e0d}\u{5b58}\u{5728}\u{6216}\u{4e0d}\u{53ef}\u{7528}"
        }
        SelectionIssue::ModelNotFound => {
            "Model unavailable / \u{6a21}\u{578b}\u{4e0d}\u{5b58}\u{5728}\u{6216}\u{4e0d}\u{53ef}\u{7528}"
        }
        SelectionIssue::ReasoningLevelMissing => {
            "No reasoning level selected / \u{672a}\u{9009}\u{62e9}\u{601d}\u{8003}\u{6863}\u{4f4d}"
        }
        SelectionIssue::ReasoningLevelNotSupported => {
            "Reasoning level unsupported / \u{4e0d}\u{652f}\u{6301}\u{6240}\u{9009}\u{601d}\u{8003}\u{6863}\u{4f4d}"
        }
    }
}

/// The kebab-case name of an issue (the `reason=` of the message).
fn issue_name(issue: SelectionIssue) -> &'static str {
    match issue {
        SelectionIssue::SelectionMissing => "selection-missing",
        SelectionIssue::AccountConnectionUnavailable => "account-connection-unavailable",
        SelectionIssue::ProviderNotFound => "provider-not-found",
        SelectionIssue::ModelNotFound => "model-not-found",
        SelectionIssue::ReasoningLevelMissing => "reasoning-level-missing",
        SelectionIssue::ReasoningLevelNotSupported => "reasoning-level-not-supported",
    }
}

/// The input of [`resolve_subagent_selection`].
#[derive(Default)]
pub struct SubagentSelectionInput<'a> {
    /// The profile's selection (an intent to resolve).
    pub profile_selection: Option<&'a ModelSelection>,
    /// The parent session's selection (inherited when the profile names none).
    pub parent_selection: Option<&'a ModelSelection>,
    /// An internal override (wins over both).
    pub override_selection: Option<&'a ModelSelection>,
    /// The resolver of an explicit selection (`resolveEffectiveModelSelection`).
    pub resolve_selection: Option<&'a dyn Fn(ModelSelection) -> EffectiveModelSelectionResult>,
}

/// What [`resolve_subagent_selection`] decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentSelection {
    /// Whether the profile named the model (an inherited one is not concrete).
    pub has_concrete_model: bool,
    /// The selection the child runs on.
    pub selection: ModelSelection,
}

/// `resolveSubagentSelection`. `Err` is the start failure's message: `Cannot start subagent:
/// <reason text> [reason=<issue>; selection=<provider>/<model>]` (the identity part only when a
/// selection was requested).
pub fn resolve_subagent_selection(
    input: SubagentSelectionInput<'_>,
) -> Result<SubagentSelection, String> {
    let explicit = input.profile_selection;
    let result = match (input.override_selection, explicit) {
        (Some(selection), _) => EffectiveModelSelectionResult {
            effective_selection: Some(selection.clone()),
            selection_issue: None,
        },
        (None, Some(selection)) => match input.resolve_selection {
            Some(resolve) => resolve(selection.clone()),
            None => EffectiveModelSelectionResult {
                effective_selection: Some(selection.clone()),
                selection_issue: None,
            },
        },
        (None, None) => EffectiveModelSelectionResult {
            effective_selection: input.parent_selection.cloned(),
            selection_issue: None,
        },
    };
    match (result.effective_selection, result.selection_issue) {
        (Some(selection), None) => Ok(SubagentSelection {
            has_concrete_model: explicit.is_some(),
            selection,
        }),
        (_, issue) => {
            let reason = issue.unwrap_or(SelectionIssue::SelectionMissing);
            let requested = input
                .override_selection
                .or(explicit)
                .or(input.parent_selection);
            let identity = requested
                .map(|selection| {
                    format!(
                        "; selection={}/{}",
                        selection.provider_id, selection.model_id
                    )
                })
                .unwrap_or_default();
            Err(format!(
                "Cannot start subagent: {} [reason={}{identity}]",
                subagent_selection_message(reason),
                issue_name(reason)
            ))
        }
    }
}

/// Expected values: lanes/t3/profile_texts_probe.ts (`sel.*`).
#[cfg(test)]
mod tests {
    use super::*;

    fn selection(provider: &str, model: &str) -> ModelSelection {
        ModelSelection {
            provider_id: provider.to_string(),
            model_id: model.to_string(),
            options: None,
        }
    }

    #[test]
    fn the_profile_wins_over_the_parent_and_an_override_over_both() {
        let parent = selection("zai", "glm-4.6");
        let profile = selection("zai", "glm-alt");
        let inherited = resolve_subagent_selection(SubagentSelectionInput {
            parent_selection: Some(&parent),
            ..SubagentSelectionInput::default()
        });
        assert_eq!(
            inherited,
            Ok(SubagentSelection {
                has_concrete_model: false,
                selection: parent.clone()
            })
        );
        let named = resolve_subagent_selection(SubagentSelectionInput {
            profile_selection: Some(&profile),
            parent_selection: Some(&parent),
            ..SubagentSelectionInput::default()
        });
        assert_eq!(
            named,
            Ok(SubagentSelection {
                has_concrete_model: true,
                selection: profile.clone()
            })
        );
        let overridden = resolve_subagent_selection(SubagentSelectionInput {
            profile_selection: Some(&profile),
            parent_selection: Some(&parent),
            override_selection: Some(&parent),
            resolve_selection: None,
        });
        assert_eq!(
            overridden,
            Ok(SubagentSelection {
                has_concrete_model: true,
                selection: parent
            })
        );
    }

    #[test]
    fn an_unresolvable_selection_fails_with_its_reason_and_never_falls_back() {
        let parent = selection("zai", "glm-4.6");
        let profile = selection("nowhere", "none");
        let resolve = |_: ModelSelection| EffectiveModelSelectionResult {
            effective_selection: None,
            selection_issue: Some(SelectionIssue::ProviderNotFound),
        };
        let failed = resolve_subagent_selection(SubagentSelectionInput {
            profile_selection: Some(&profile),
            parent_selection: Some(&parent),
            override_selection: None,
            resolve_selection: Some(&resolve),
        });
        assert_eq!(
            failed,
            Err("Cannot start subagent: Provider unavailable / \u{4f9b}\u{5e94}\u{5546}\u{4e0d}\u{5b58}\u{5728}\u{6216}\u{4e0d}\u{53ef}\u{7528} [reason=provider-not-found; selection=nowhere/none]".to_string())
        );
        let nothing = resolve_subagent_selection(SubagentSelectionInput::default());
        assert_eq!(
            nothing,
            Err("Cannot start subagent: No model selected / \u{672a}\u{9009}\u{62e9}\u{6a21}\u{578b} [reason=selection-missing]".to_string())
        );
    }
}
