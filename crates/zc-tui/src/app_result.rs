//! Port of `apps/zcode-cli/packages/tui/src/app-result.ts`: what the answer of a prompt or command
//! changes on the screen ([`apply_tui_result`]).
//!
//! Differences: the setters are the trait [`TuiApplyResultHandlers`], which extends the event
//! reducer's [`SessionEventHandlers`] (the screen gives both the same setters).

use zc_contracts::config::index::SupportedLocale;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_i18n::get_zcode_copy;

use crate::app_event_data::valid_context_usage;
use crate::app_events::{SessionEventHandlers, SetStateAction};
use crate::app_model::{ContextUsage, SelectionState};
use crate::app_selection_state::create_selection_state;
use crate::app_submit::append_agent_result;
use crate::types::{TuiEffortOption, TuiModelOption, TuiSubmitPromptResult};

/// What holds where the answer says nothing (`fallback`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiResultFallback {
    /// The locale of the texts.
    pub locale: SupportedLocale,
    /// No model can be used before a login.
    pub login_required: bool,
    /// The mode.
    pub mode: CollaborationMode,
    /// The model.
    pub model: String,
}

/// The setters only an answer uses; the others are the event reducer's.
pub trait TuiApplyResultHandlers: SessionEventHandlers {
    /// `setEffortOptions`.
    fn set_effort_options(&mut self, options: Vec<TuiEffortOption>);
    /// `setLastEvent`.
    fn set_last_event(&mut self, event: String);
    /// `setLocale`.
    fn set_locale(&mut self, locale: SupportedLocale);
    /// `setLoginRequired`.
    fn set_login_required(&mut self, login_required: bool);
    /// `setMode`.
    fn set_mode(&mut self, mode: CollaborationMode);
    /// `setModelOptions`.
    fn set_model_options(&mut self, options: Vec<TuiModelOption>);
    /// `setSelection`.
    fn set_selection(&mut self, selection: Option<SelectionState>);
    /// `setTraceId`.
    fn set_trace_id(&mut self, trace_id: Option<String>);
}

/// How an answer is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TuiApplyResultOptions {
    /// `preserveTurnState`: the answer came while a turn runs (a command that acts at once). Only
    /// the session's facts, the transcript and the status change.
    pub preserve_turn_state: bool,
}

/// The callback of `useTuiApplyResult`.
pub fn apply_tui_result(
    result: &TuiSubmitPromptResult,
    options: TuiApplyResultOptions,
    fallback: &TuiResultFallback,
    handlers: &mut dyn TuiApplyResultHandlers,
) {
    let locale = result.locale.unwrap_or(fallback.locale);
    let copy = &get_zcode_copy(Some(locale_tag(locale)), None).tui;
    handlers.set_mode(result.mode.unwrap_or(fallback.mode));
    handlers.set_model(result.model.as_ref().unwrap_or(&fallback.model).clone());
    if let Some(locale) = result.locale {
        handlers.set_locale(locale);
    }
    if let Some(login_required) = result.login_required {
        handlers.set_login_required(login_required);
    }
    if let Some(effort_options) = &result.effort_options {
        handlers.set_effort_options(effort_options.clone());
    }
    if let Some(model_options) = &result.model_options {
        handlers.set_model_options(model_options.clone());
    }
    // `"thoughtLevel" in result`.
    if result.thought_level.is_specified() {
        handlers.set_thought_level(result.thought_level.clone().unwrap_or(String::new()));
    }
    let (answer, workspace_directory) = (result.clone(), handlers.workspace_directory());
    handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
        append_agent_result(current, &answer, workspace_directory.as_deref())
    })));
    if options.preserve_turn_state {
        handlers.set_status("Agent is still responding.".to_string());
        return;
    }
    handlers.set_trace_id(result.trace_id.clone());
    handlers.set_live_model_text(SetStateAction::Value(String::new()));

    let turn_id = result.turn_id.as_ref().filter(|id| !id.is_empty());
    if let Some(turn_id) = turn_id {
        handlers.set_active_turn_id(Some(turn_id.clone()));
    }
    if let Some(usage) = result.usage {
        handlers.set_usage(SetStateAction::Value(Some(usage)));
    }
    if let Some(projection) = result.projection {
        handlers.set_context_usage(SetStateAction::Update(Box::new(move |current| {
            let valid = valid_context_usage(projection);
            ContextUsage {
                context_used: valid.context_used.or(current.context_used),
                context_window: valid.context_window.or(current.context_window),
            }
        })));
    }
    if result.reset_session_projection == Some(true) {
        handlers.set_usage(SetStateAction::Value(None));
        handlers.set_context_usage(SetStateAction::Value(ContextUsage::default()));
        handlers.set_cache_stats(SetStateAction::Value(None));
        handlers.set_todos(SetStateAction::Value(Vec::new()));
        handlers.set_network_requests(SetStateAction::Value(Vec::new()));
        handlers.set_modified_files(SetStateAction::Value(Vec::new()));
        if let Some(ids) = handlers.modified_file_tool_call_ids() {
            ids.clear();
        }
    }

    handlers.set_selection(create_selection_state(result.selection.clone()));
    handlers.set_queued_inputs(SetStateAction::Value(Vec::new()));
    let login_required = result.login_required.unwrap_or(fallback.login_required);
    handlers.set_status(match &result.selection {
        Some(selection) => selection.prompt.clone(),
        None if login_required => copy.login_required.status.to_string(),
        None => copy.status.ready.to_string(),
    });
    handlers.set_last_event(turn_id.map_or_else(
        || "complete".to_string(),
        |turn_id| format!("turn {turn_id}"),
    ));
}

/// The tag of a locale, as the catalog reads it.
pub(crate) fn locale_tag(locale: SupportedLocale) -> &'static str {
    match locale {
        SupportedLocale::EnUs => "en-US",
        SupportedLocale::ZhCn => "zh-CN",
        SupportedLocale::FaIr => "fa-IR",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use serde_json::{Value, json};
    use zc_contracts::tools::todo::TodoItem;
    use zc_json::Maybe;

    use super::*;
    use crate::app_keyboard_helpers::tests::{efforts, models};
    use crate::app_model::{CacheStats, Message, ModifiedFileStat, NetworkRequest, QueuedInput};
    use crate::app_sidebar::tests::record;
    use crate::types::{TuiSelection, TuiSelectionItem};

    /// The setters write the record's trace; lists of options, the transcript and the usage are
    /// written as their size, a selection as `[title, filter, selectedIndex]`.
    struct Screen {
        trace: Vec<Value>,
        messages: Vec<Message>,
        context: ContextUsage,
        ids: HashSet<String>,
        unused: HashMap<String, String>,
    }

    impl Screen {
        fn log(&mut self, name: &str, value: Value) {
            self.trace.push(json!([name, value]));
        }
    }

    /// The value of an action that needs no previous one.
    fn value<T: Default>(action: SetStateAction<T>) -> T {
        action.apply(T::default())
    }

    impl SessionEventHandlers for Screen {
        fn set_active_turn_id(&mut self, turn_id: Option<String>) {
            self.log("activeTurnId", json!(turn_id));
        }
        fn set_cache_stats(&mut self, action: SetStateAction<Option<CacheStats>>) {
            assert!(value(action).is_none());
            self.log("cacheStats", Value::Null);
        }
        fn set_context_usage(&mut self, action: SetStateAction<ContextUsage>) {
            self.context = action.apply(self.context);
            self.log("contextUsage", json!(self.context));
        }
        fn set_last_error(&mut self, _message: Option<String>) {
            panic!("an answer sets no error");
        }
        fn set_live_model_text(&mut self, action: SetStateAction<String>) {
            self.log("liveModelText", json!(value(action)));
        }
        fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
            self.messages = action.apply(std::mem::take(&mut self.messages));
            self.log("messages", json!(self.messages.len()));
        }
        fn set_model(&mut self, model: String) {
            self.log("model", json!(model));
        }
        fn set_thought_level(&mut self, level: String) {
            self.log("thoughtLevel", json!(level));
        }
        fn set_modified_files(&mut self, action: SetStateAction<Vec<ModifiedFileStat>>) {
            assert!(value(action).is_empty());
            self.log("modifiedFiles", json!([]));
        }
        fn set_network_requests(&mut self, action: SetStateAction<Vec<NetworkRequest>>) {
            assert!(value(action).is_empty());
            self.log("networkRequests", json!([]));
        }
        fn set_queued_inputs(&mut self, action: SetStateAction<Vec<QueuedInput>>) {
            self.log("queuedInputs", json!(value(action)));
        }
        fn set_status(&mut self, status: String) {
            self.log("status", json!(status));
        }
        fn set_todos(&mut self, action: SetStateAction<Vec<TodoItem>>) {
            assert!(value(action).is_empty());
            self.log("todos", json!([]));
        }
        fn set_usage(
            &mut self,
            action: SetStateAction<Option<zc_contracts::model::index::ModelUsageSummary>>,
        ) {
            let total = value(action).map(|usage| usage.total_tokens);
            self.log("usage", json!(total));
        }
        fn assistant_message_ids_by_tool_call_id(&mut self) -> &mut HashMap<String, String> {
            &mut self.unused
        }
        fn modified_file_tool_call_ids(&mut self) -> Option<&mut HashSet<String>> {
            Some(&mut self.ids)
        }
        fn tool_names_by_id(&mut self) -> &mut HashMap<String, String> {
            &mut self.unused
        }
    }

    impl TuiApplyResultHandlers for Screen {
        fn set_effort_options(&mut self, options: Vec<TuiEffortOption>) {
            self.log("effortOptions", json!(options.len()));
        }
        fn set_last_event(&mut self, event: String) {
            self.log("lastEvent", json!(event));
        }
        fn set_locale(&mut self, locale: SupportedLocale) {
            self.log("locale", json!(locale));
        }
        fn set_login_required(&mut self, login_required: bool) {
            self.log("loginRequired", json!(login_required));
        }
        fn set_mode(&mut self, mode: CollaborationMode) {
            self.log("mode", json!(mode.as_str()));
        }
        fn set_model_options(&mut self, options: Vec<TuiModelOption>) {
            self.log("modelOptions", json!(options.len()));
        }
        fn set_selection(&mut self, selection: Option<SelectionState>) {
            let shown = selection
                .map(|open| json!([open.selection.title, open.filter, open.selected_index]));
            self.log("selection", json!(shown));
        }
        fn set_trace_id(&mut self, trace_id: Option<String>) {
            self.log("traceId", json!(trace_id));
        }
    }

    fn selection(row: &Value) -> TuiSelection {
        let text = |value: &Value| value.as_str().unwrap().to_string();
        TuiSelection {
            empty_message: text(&row["emptyMessage"]),
            filterable: None,
            help: None,
            items: row["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| TuiSelectionItem {
                    command: text(&item["command"]),
                    disabled_reason: None,
                    id: text(&item["id"]),
                    input: None,
                    keywords: Vec::new(),
                    meta: None,
                    pending: None,
                    primary: text(&item["primary"]),
                    secondary: None,
                })
                .collect(),
            placement: None,
            prompt: text(&row["prompt"]),
            selected_index: row["selectedIndex"].as_i64(),
            title: text(&row["title"]),
        }
    }

    /// The recorded answer. A token count below 0 cannot be held: it is as good as absent, which
    /// is what the original makes of it. JSON leaves out a key without a value: the record says
    /// beside the answer whether `thoughtLevel` was there.
    fn answer(row: &Value, has_thought_level: bool) -> TuiSubmitPromptResult {
        let text = |name: &str| row[name].as_str().map(str::to_string);
        TuiSubmitPromptResult {
            effort_options: row["effortOptions"].is_array().then(efforts),
            model_options: row["modelOptions"].is_array().then(models),
            locale: serde_json::from_value(row["locale"].clone()).ok(),
            login_required: row["loginRequired"].as_bool(),
            mode: serde_json::from_value(row["mode"].clone()).ok(),
            model: text("model"),
            projection: row["projection"].is_object().then(|| ContextUsage {
                context_used: row["projection"]["contextUsed"].as_u64(),
                context_window: row["projection"]["contextWindow"].as_u64(),
            }),
            response: text("response").unwrap(),
            reset_session_projection: row["resetSessionProjection"].as_bool(),
            selection: row["selection"]
                .is_object()
                .then(|| selection(&row["selection"])),
            thought_level: if has_thought_level {
                Maybe::from_nullable(text("thoughtLevel"))
            } else {
                Maybe::Absent
            },
            trace_id: text("traceId"),
            turn_id: text("turnId"),
            usage: row["usage"].is_object().then(|| {
                // The type always says who reported the usage; the record leaves it out.
                let mut usage = row["usage"].clone();
                usage["source"] = json!("provider");
                serde_json::from_value(usage).unwrap()
            }),
            ..TuiSubmitPromptResult::default()
        }
    }

    /// Eight answers, each without and with a login still missing: every setter in its order.
    #[test]
    fn an_answer_sets_the_screen_as_recorded() {
        let rows = record("applyResult");
        assert_eq!(rows.len(), 16);
        for row in rows {
            let mut screen = Screen {
                trace: Vec::new(),
                messages: Vec::new(),
                context: ContextUsage {
                    context_used: Some(1),
                    context_window: Some(2),
                },
                ids: HashSet::from(["c1".to_string()]),
                unused: HashMap::new(),
            };
            apply_tui_result(
                &answer(&row["result"], row["hasThoughtLevel"].as_bool().unwrap()),
                TuiApplyResultOptions {
                    preserve_turn_state: row["preserve"].as_bool().unwrap(),
                },
                &TuiResultFallback {
                    locale: SupportedLocale::EnUs,
                    login_required: row["loginRequired"].as_bool().unwrap(),
                    mode: CollaborationMode::Build,
                    model: "m1".to_string(),
                },
                &mut screen,
            );
            assert_eq!(json!(screen.trace), row["trace"], "{row}");
            assert_eq!(json!(screen.ids.len()), row["ids"], "{row}");
        }
    }
}
