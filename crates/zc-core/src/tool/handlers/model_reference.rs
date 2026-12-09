//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/model-reference.ts` (295 lines): the
//! resolution of a `subagent_model` string into one model selection, against the host's
//! `ModelCatalogPort` entries. Pure functions, no I/O.
//!
//! The only caller is the `resolveInput` of CreateWorkflow and AmendWorkflow: the resolution
//! runs before the confirmation window, which shows the model that will take effect.
//!
//! Differences: the `{ ok, ... }` union is the enum `ModelReferenceResolution`; the thrown
//! `Error` of `parseWorkflowSubagentModel` is a `tool_execution_failed` `CoreError` with the same
//! message. String positions are byte offsets; every separator searched for is ASCII, so the
//! cuts are those of the original.

use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::interfaces::model_catalog_port::ModelCatalogEntry;
use zc_json::number::is_js_whitespace;
use zc_shared::model_selection::{
    ModelSelection, ModelSelectionOptions, ZCODE_MODEL_REASONING_SEPARATOR,
    format_model_picker_value, parse_model_picker_value,
};

/// Why a resolution failed (`reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelReferenceFailureReason {
    /// `not_found`.
    NotFound,
    /// `ambiguous`.
    Ambiguous,
    /// `other_provider`.
    OtherProvider,
    /// `disabled`.
    Disabled,
    /// `reasoning_level_unknown`.
    ReasoningLevelUnknown,
}

impl ModelReferenceFailureReason {
    /// The original's string.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelReferenceFailureReason::NotFound => "not_found",
            ModelReferenceFailureReason::Ambiguous => "ambiguous",
            ModelReferenceFailureReason::OtherProvider => "other_provider",
            ModelReferenceFailureReason::Disabled => "disabled",
            ModelReferenceFailureReason::ReasoningLevelUnknown => "reasoning_level_unknown",
        }
    }
}

/// `ModelReferenceResolution`. A failure always carries `candidates`: after a wrong guess the
/// most useful next fact is what is there.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelReferenceResolution {
    /// `{ ok: true, selection, entry, canonical }`.
    Ok {
        /// The selection.
        selection: ModelSelection,
        /// The catalog entry.
        entry: Box<ModelCatalogEntry>,
        /// The picker form in the registry's spelling.
        canonical: String,
    },
    /// `{ ok: false, reason, message, candidates }`.
    Failed {
        /// The reason.
        reason: ModelReferenceFailureReason,
        /// The model-facing message.
        message: String,
        /// The candidates.
        candidates: Vec<ModelCatalogEntry>,
    },
}

/// The bound of the `not_found` list; the rest is one line pointing at ListModels.
const MODEL_REFERENCE_CANDIDATE_LINES: usize = 40;

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `resolveModelReference(text, entries)`: three tiers by specificity (full id; bare id under
/// the session's provider; bare id only under another provider is `other_provider`); every
/// comparison ignores case; a disabled entry never matches silently; `$level` must be a level
/// of the model, its absence takes the registry default.
pub fn resolve_model_reference(
    text: &str,
    entries: &[ModelCatalogEntry],
) -> ModelReferenceResolution {
    let (reference, level) = split_reasoning_level(js_trim(text));
    let qualified = is_qualified_reference(reference);
    let matches = match_entries(reference, qualified, entries);
    if matches.is_empty() {
        return not_found_resolution(text, entries);
    }

    let enabled: Vec<ModelCatalogEntry> = matches
        .iter()
        .filter(|entry| entry.disabled_reason.is_none())
        .cloned()
        .collect();
    if enabled.is_empty() {
        return disabled_resolution(text, &matches);
    }

    // The provider boundary (tiers 2 and 3), over the usable matches only.
    let session_entry = entries.iter().find(|entry| entry.current);
    let guarded = !qualified && session_entry.is_some();
    let home: Vec<ModelCatalogEntry> = match session_entry {
        Some(session_entry) if guarded => enabled
            .iter()
            .filter(|entry| same_token(&entry.provider_id, &session_entry.provider_id))
            .cloned()
            .collect(),
        _ => enabled.clone(),
    };
    if let Some(session_entry) = session_entry
        && guarded
        && home.is_empty()
    {
        return other_provider_resolution(text, session_entry, &enabled);
    }

    // The same provider/model twice is the host's problem; without a `current` entry a bare
    // name over several providers lands here too.
    let entry = if home.len() == 1 {
        Some(&home[0])
    } else {
        home.iter().find(|candidate| candidate.current)
    };
    let Some(entry) = entry else {
        return ambiguous_resolution(text, &home);
    };

    let Some(options) = resolve_reasoning_options(entry, level) else {
        // `None` only when a level was given and did not match, so `level` is present.
        return reasoning_level_unknown_resolution(text, entry, level.unwrap_or(""));
    };

    let selection = ModelSelection {
        // The registry's spelling, not the user's: `canonical` must paste back verbatim.
        provider_id: entry.provider_id.clone(),
        model_id: entry.model_id.clone(),
        options,
    };
    let canonical = format_model_picker_value(Some(&selection));
    ModelReferenceResolution::Ok {
        selection,
        entry: Box::new(entry.clone()),
        canonical,
    }
}

/// `parseWorkflowSubagentModel(canonical)`: used only in the handlers, where the string has
/// already passed `resolveInput`; a failure is a wiring fault and is raised as one.
pub fn parse_workflow_subagent_model(
    canonical: Option<&str>,
) -> Result<Option<ModelSelection>, Box<CoreError>> {
    let Some(canonical) = canonical else {
        return Ok(None);
    };
    parse_model_picker_value(canonical)
        .map(Some)
        .map_err(|_cause| {
            Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                &format!(
                    "workflow subagent_model reached the handler un-canonicalised: {canonical}"
                ),
                None::<CreateCoreErrorOptions>,
            ))
        })
}

/// `describeWorkflowSubagentModel(canonical)`: the result text's sentence on the subagent
/// model, present only when one is set.
pub fn describe_workflow_subagent_model(canonical: Option<&str>) -> String {
    let Some(canonical) = canonical else {
        return String::new();
    };
    format!(" Subagents run on {canonical} (the main agent stays on the session model).")
}

/// `formatModelCatalogId(entry)`: `providerId/modelId`.
pub fn format_model_catalog_id(entry: &ModelCatalogEntry) -> String {
    format!("{}/{}", entry.provider_id, entry.model_id)
}

/// `splitReasoningLevel(text)`: the search starts after the provider separator.
fn split_reasoning_level(text: &str) -> (&str, Option<&str>) {
    let search_from = text.find('/').map_or(0, |index| index + 1);
    let index = text[search_from..]
        .find(ZCODE_MODEL_REASONING_SEPARATOR)
        .map(|offset| offset + search_from);
    // An empty side (`$high`, `glm$`) is no level: a typo, left to `not_found`.
    match index {
        Some(index) if index > search_from && index + 1 < text.len() => {
            (&text[..index], Some(&text[index + 1..]))
        }
        _ => (text, None),
    }
}

/// `isQualifiedReference`: a `/` after a non-empty provider part.
fn is_qualified_reference(reference: &str) -> bool {
    reference.find('/').is_some_and(|index| index > 0)
}

/// `matchEntries`: a full id compares both parts, a bare name the `modelId`.
fn match_entries(
    reference: &str,
    qualified: bool,
    entries: &[ModelCatalogEntry],
) -> Vec<ModelCatalogEntry> {
    if qualified {
        let provider_separator_index = reference.find('/').unwrap_or(0);
        let provider_id = &reference[..provider_separator_index];
        let model_id = &reference[provider_separator_index + 1..];
        return entries
            .iter()
            .filter(|entry| {
                same_token(&entry.provider_id, provider_id) && same_token(&entry.model_id, model_id)
            })
            .cloned()
            .collect();
    }
    entries
        .iter()
        .filter(|entry| same_token(&entry.model_id, reference))
        .cloned()
        .collect()
}

/// `resolveReasoningOptions`: `None` is an unknown level; `Some(None)` is a model without
/// levels (`{}`).
fn resolve_reasoning_options(
    entry: &ModelCatalogEntry,
    level: Option<&str>,
) -> Option<Option<ModelSelectionOptions>> {
    if let Some(level) = level {
        // The registry's spelling wins.
        let matched = entry
            .reasoning_levels
            .iter()
            .find(|candidate| same_token(candidate, level))?;
        return Some(Some(ModelSelectionOptions {
            reasoning_level: Some(matched.clone()),
        }));
    }
    if entry.reasoning_levels.is_empty() || entry.default_reasoning_level.is_none() {
        return Some(None);
    }
    Some(Some(ModelSelectionOptions {
        reasoning_level: entry.default_reasoning_level.clone(),
    }))
}

/// `notFoundResolution`: lists the usable ids, the session's one marked `[current]`.
fn not_found_resolution(text: &str, entries: &[ModelCatalogEntry]) -> ModelReferenceResolution {
    let candidates: Vec<ModelCatalogEntry> = entries
        .iter()
        .filter(|entry| entry.disabled_reason.is_none())
        .cloned()
        .collect();
    let shown = &candidates[..candidates.len().min(MODEL_REFERENCE_CANDIDATE_LINES)];
    let overflow = candidates.len() - shown.len();
    let mut lines: Vec<String> = shown
        .iter()
        .map(|entry| {
            format!(
                "{}{}",
                format_model_catalog_id(entry),
                if entry.current { " [current]" } else { "" }
            )
        })
        .collect();
    if overflow > 0 {
        lines.push(format!("\u{2026} and {overflow} more."));
    }
    let body = if candidates.is_empty() {
        "No models are configured on this host.".to_string()
    } else {
        let mut all = vec!["Available models:".to_string()];
        all.extend(lines);
        all.join("\n")
    };
    ModelReferenceResolution::Failed {
        reason: ModelReferenceFailureReason::NotFound,
        message: format!(
            "No configured model matches `{text}`. {body}\n\nPass one of these ids, or call ListModels."
        ),
        candidates,
    }
}

/// `otherProviderResolution`: a bare name only under other providers.
fn other_provider_resolution(
    text: &str,
    session_entry: &ModelCatalogEntry,
    candidates: &[ModelCatalogEntry],
) -> ModelReferenceResolution {
    let lines: Vec<String> = candidates.iter().map(format_model_catalog_id).collect();
    // The session's provider by its readable name.
    let session_provider = session_entry
        .provider_label
        .as_deref()
        .unwrap_or(&session_entry.provider_id);
    ModelReferenceResolution::Failed {
        reason: ModelReferenceFailureReason::OtherProvider,
        message: format!(
            "`{text}` is not configured under the session's provider ({session_provider}), only under:\n{}\n\nA bare model name never moves the subagents to another provider. Do not pick one on your own: if you think it would help, ask the user first; once they asked for that model, pass its full `providerId/modelId`.",
            lines.join("\n")
        ),
        candidates: candidates.to_vec(),
    }
}

/// `ambiguousResolution`.
fn ambiguous_resolution(text: &str, candidates: &[ModelCatalogEntry]) -> ModelReferenceResolution {
    let lines: Vec<String> = candidates.iter().map(format_model_catalog_id).collect();
    ModelReferenceResolution::Failed {
        reason: ModelReferenceFailureReason::Ambiguous,
        message: format!(
            "`{text}` is configured under more than one provider:\n{}\n\nPass the full `providerId/modelId` of the one you want.",
            lines.join("\n")
        ),
        candidates: candidates.to_vec(),
    }
}

/// `disabledResolution`: the reasons are said.
fn disabled_resolution(text: &str, candidates: &[ModelCatalogEntry]) -> ModelReferenceResolution {
    let lines: Vec<String> = candidates
        .iter()
        .map(|entry| {
            format!(
                "{} \u{2014} {}",
                format_model_catalog_id(entry),
                entry.disabled_reason.as_deref().unwrap_or("undefined")
            )
        })
        .collect();
    ModelReferenceResolution::Failed {
        reason: ModelReferenceFailureReason::Disabled,
        message: format!(
            "`{text}` matches a model that cannot be used on this host:\n{}\n\nResolve that with the user, or call ListModels and pick another id.",
            lines.join("\n")
        ),
        candidates: candidates.to_vec(),
    }
}

/// `reasoningLevelUnknownResolution`: lists this model's levels.
fn reasoning_level_unknown_resolution(
    _text: &str,
    entry: &ModelCatalogEntry,
    level: &str,
) -> ModelReferenceResolution {
    let id = format_model_catalog_id(entry);
    let levels = if entry.reasoning_levels.is_empty() {
        format!("{id} has no reasoning levels \u{2014} drop the `$` suffix.")
    } else {
        format!(
            "Its levels are: {}.{}",
            entry.reasoning_levels.join(", "),
            match &entry.default_reasoning_level {
                None => String::new(),
                Some(default) => format!(" Omit the suffix to use {default}."),
            }
        )
    };
    ModelReferenceResolution::Failed {
        reason: ModelReferenceFailureReason::ReasoningLevelUnknown,
        message: format!("`{level}` is not a reasoning level of {id}. {levels}"),
        candidates: vec![entry.clone()],
    }
}

/// `sameToken`: trimmed, case-insensitive.
fn same_token(left: &str, right: &str) -> bool {
    js_trim(left).to_lowercase() == js_trim(right).to_lowercase()
}
