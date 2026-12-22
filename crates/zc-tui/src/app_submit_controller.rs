//! Port of `apps/zcode-cli/packages/tui/src/app-submit-controller.ts` (94 lines): the decision
//! of `useSubmitValue`, the input box's submit callback. The submitted value is resolved and
//! trimmed; an empty text sets the empty-prompt status, a busy screen sends the text into the
//! running turn (`submitDuringActiveTurn`), an idle one starts a turn (`submitIdleTurn`).
//!
//! Left out: the React `useCallback` wrapper and the calls of the two async drivers, which are
//! not ported (see the header of `app_submit.rs`); [`route_submitted_value`] is the decision the
//! caller acts on.

use zc_shared::model_selection::ModelSelection;

/// Where a submitted value goes.
#[derive(Debug, Clone, PartialEq)]
pub enum SubmitRoute {
    /// Nothing to send: the status becomes the empty-prompt status.
    Empty,
    /// The screen is busy: `submitDuringActiveTurn` with this text and model.
    DuringActiveTurn {
        /// The trimmed text.
        text: String,
        /// The model the picker resolved.
        model_selection: Option<ModelSelection>,
    },
    /// The screen is idle: `submitIdleTurn` with this text and model.
    IdleTurn {
        /// The trimmed text.
        text: String,
        /// The model the picker resolved.
        model_selection: Option<ModelSelection>,
    },
}

/// `resolveSubmittedModel`: the model a picker command names.
pub type ResolveSubmittedModel<'a> = &'a dyn Fn(&str) -> Option<ModelSelection>;

/// The body of `useSubmitValue`'s callback up to the driver call.
pub fn route_submitted_value(
    submitted_value: &str,
    busy: bool,
    resolve_submitted_text: &dyn Fn(&str) -> String,
    resolve_submitted_model: Option<ResolveSubmittedModel<'_>>,
) -> SubmitRoute {
    let text = resolve_submitted_text(submitted_value).trim().to_string();
    let model_selection = resolve_submitted_model.and_then(|resolve| resolve(submitted_value));
    if text.is_empty() {
        return SubmitRoute::Empty;
    }
    if busy {
        SubmitRoute::DuringActiveTurn {
            text,
            model_selection,
        }
    } else {
        SubmitRoute::IdleTurn {
            text,
            model_selection,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_route_follows_text_and_busy() {
        let same = |value: &str| value.to_string();
        assert_eq!(
            route_submitted_value("   ", false, &same, None),
            SubmitRoute::Empty
        );
        assert_eq!(
            route_submitted_value(" hi ", true, &same, None),
            SubmitRoute::DuringActiveTurn {
                text: "hi".to_string(),
                model_selection: None
            }
        );
        assert_eq!(
            route_submitted_value("hi", false, &same, None),
            SubmitRoute::IdleTurn {
                text: "hi".to_string(),
                model_selection: None
            }
        );
    }
}
