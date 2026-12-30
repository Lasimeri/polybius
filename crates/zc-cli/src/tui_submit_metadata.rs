//! Port of `apps/zcode-cli/packages/cli/src/tui-submit-metadata.ts` (20 lines): what the interface
//! shows beside an answer, laid over the answer of a prompt.
//!
//! The original writes all five keys always, also with no value. For four of them the port's type
//! does not tell a key without a value from an absent one; for the thought level it does, so a
//! level that neither side has is `Null` here, which clears the shown one, and never `Absent`.
//!
//! Nothing in the program calls this file until `tui_prompt_handler.rs` is ported.

use zc_json::Maybe;
use zc_tui::types::{TuiSendInputResult, TuiSubmitPromptResult};

use crate::command_center::types::{CommandCenterApp, CommandCenterMode};

/// `withTuiMetadata`: `result` as a started turn. What it lacks of locale, model, theme and thought
/// level comes from `active_app`; the mode is always `mode`.
pub fn with_tui_metadata(
    result: TuiSubmitPromptResult,
    active_app: &CommandCenterApp,
    mode: CommandCenterMode,
) -> TuiSendInputResult {
    let thought_level = result.thought_level.value();
    TuiSendInputResult::StartedTurn(TuiSubmitPromptResult {
        locale: result.locale.or_else(|| active_app.locale()),
        mode: Some(mode),
        model: result.model.or_else(|| active_app.model()),
        theme: result.theme.or_else(|| active_app.theme()),
        thought_level: Maybe::from_nullable(thought_level.or_else(|| active_app.thought_level())),
        ..result
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use zc_contracts::config::index::{SupportedLocale, UiThemePreference};

    use super::*;

    /// An app whose four questions answer what is given; `None` is an app without the question.
    fn app(answers: Option<TuiSubmitPromptResult>) -> CommandCenterApp {
        let mut app = CommandCenterApp::new(
            "session".to_owned(),
            "trace".to_owned(),
            Arc::new(|_, _| Err("not asked".to_owned())),
            Arc::new(|_| Err("not asked".to_owned())),
        );
        if let Some(answers) = answers {
            let (locale, theme) = (answers.locale, answers.theme);
            let (model, level) = (answers.model, answers.thought_level.value());
            app.get_locale = Some(Arc::new(move || locale));
            app.get_theme = Some(Arc::new(move || theme));
            app.get_model = Some(Arc::new(move || model.clone()));
            app.get_thought_level = Some(Arc::new(move || level.clone()));
        }
        app
    }

    /// Each member from the result, from the app where the result lacks it, and from nobody; the
    /// mode from the argument alone; everything else as it was.
    #[test]
    fn what_a_result_lacks_comes_from_the_app() {
        let of_result = TuiSubmitPromptResult {
            locale: Some(SupportedLocale::EnUs),
            mode: Some(CommandCenterMode::Yolo),
            model: Some("model of the result".to_owned()),
            theme: Some(UiThemePreference::Dark),
            thought_level: Maybe::Value("level of the result".to_owned()),
            response: "answer".to_owned(),
            turn_id: Some("turn".to_owned()),
            ..TuiSubmitPromptResult::default()
        };
        let of_app = TuiSubmitPromptResult {
            locale: Some(SupportedLocale::ZhCn),
            model: Some("model of the app".to_owned()),
            theme: Some(UiThemePreference::Light),
            thought_level: Maybe::Value("level of the app".to_owned()),
            ..TuiSubmitPromptResult::default()
        };
        let bare = TuiSubmitPromptResult {
            response: "answer".to_owned(),
            turn_id: Some("turn".to_owned()),
            ..TuiSubmitPromptResult::default()
        };
        let cleared = TuiSubmitPromptResult {
            thought_level: Maybe::Null,
            ..bare.clone()
        };
        let nothing = TuiSubmitPromptResult::default();
        // The case, the result, the app's answers, whose four members are owed.
        let cases = [
            ("both have them", &of_result, Some(&of_app), &of_result),
            ("the result alone", &of_result, None, &of_result),
            ("the app alone", &bare, Some(&of_app), &of_app),
            ("a cleared level", &cleared, Some(&of_app), &of_app),
            ("the app answers none", &bare, Some(&nothing), &nothing),
            ("the app is not to be asked", &bare, None, &nothing),
        ];
        let mut wrong = Vec::new();
        for (case, result, answers, owed) in cases {
            let app = app(answers.cloned());
            let TuiSendInputResult::StartedTurn(shown) =
                with_tui_metadata(result.clone(), &app, CommandCenterMode::Plan)
            else {
                wrong.push(format!("{case}: no started turn"));
                continue;
            };
            let level = Maybe::from_nullable(owed.thought_level.clone().value());
            let checks = [
                ("locale", shown.locale == owed.locale),
                ("mode", shown.mode == Some(CommandCenterMode::Plan)),
                ("model", shown.model == owed.model),
                ("theme", shown.theme == owed.theme),
                ("thought level", shown.thought_level == level),
                ("response", shown.response == "answer"),
                ("turn", shown.turn_id.as_deref() == Some("turn")),
            ];
            for (member, holds) in checks {
                if !holds {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
    }
}
