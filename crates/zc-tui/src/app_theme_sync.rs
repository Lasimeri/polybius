//! Port of `apps/zcode-cli/packages/tui/src/app-theme-sync.ts`: the active theme mode follows the
//! preference and the terminal, and the terminal's background follows the mode.
//!
//! Differences: the hook `useTuiThemeSync` is [`TuiThemeSync`], called when the host draws. The
//! terminal's mode comes from whatever thread runs the subscription, so it is shared; `redraw`
//! stands for the redraw a state change causes. "The same options" is the same `Arc`.

use std::sync::{Arc, Mutex, PoisonError};

use crate::app_workflow_seed::same_function;
use crate::theme::{
    TuiThemeMode, active_tui_theme, resolve_tui_theme_mode, set_active_tui_theme_mode,
};
use crate::types::{TuiOptions, TuiThemeModeListener, TuiUnsubscribe};

/// `useTuiThemeSync`: the terminal's mode as last heard, and what the effects ran with.
pub struct TuiThemeSync {
    terminal_theme_mode: Arc<Mutex<Option<TuiThemeMode>>>,
    listener: TuiThemeModeListener,
    options: Option<Arc<TuiOptions>>,
    painted_mode: Option<TuiThemeMode>,
    unsubscribe: Option<TuiUnsubscribe>,
}

impl TuiThemeSync {
    /// The state when the screen appears: the terminal's mode is `initialThemeMode`.
    pub fn new(
        initial_theme_mode: Option<TuiThemeMode>,
        redraw: Arc<dyn Fn() + Send + Sync>,
    ) -> TuiThemeSync {
        let terminal_theme_mode = Arc::new(Mutex::new(initial_theme_mode));
        let heard = Arc::clone(&terminal_theme_mode);
        TuiThemeSync {
            terminal_theme_mode,
            listener: Arc::new(move |mode| {
                let before = heard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .replace(mode);
                if before != Some(mode) {
                    redraw();
                }
            }),
            options: None,
            painted_mode: None,
            unsubscribe: None,
        }
    }

    /// The screen draws with these options: sets the active mode, subscribes again when the
    /// options changed, and paints the terminal's background when they or the mode changed.
    pub fn update(&mut self, options: &Arc<TuiOptions>) -> TuiThemeMode {
        self.sync(options, set_active_tui_theme_mode)
    }

    /// [`TuiThemeSync::update`] with another place for the active mode.
    pub(crate) fn sync(
        &mut self,
        options: &Arc<TuiOptions>,
        set_active: impl FnOnce(TuiThemeMode),
    ) -> TuiThemeMode {
        let terminal = *self
            .terminal_theme_mode
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let resolved = resolve_tui_theme_mode(options.theme, terminal);
        set_active(resolved);
        let changed = !same_function(self.options.as_ref(), Some(options));
        if changed {
            self.stop();
            self.options = Some(Arc::clone(options));
            self.unsubscribe = options
                .subscribe_theme_mode
                .as_ref()
                .map(|subscribe| subscribe(Arc::clone(&self.listener)));
        }
        if changed || self.painted_mode != Some(resolved) {
            self.painted_mode = Some(resolved);
            if let Some(paint) = &options.set_terminal_background_color {
                paint(active_tui_theme(Some(resolved)).background);
            }
        }
        resolved
    }

    /// The screen goes, or its options changed: the subscription ends.
    pub fn stop(&mut self) {
        if let Some(unsubscribe) = self.unsubscribe.take() {
            unsubscribe();
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::theme::tui_theme_mode;
    use crate::types::tests::tui_options;

    /// The active mode belongs to the whole process, and the other tests read colours beside this
    /// one: the mode that would be set is compared, not set.
    #[test]
    fn the_theme_follows_the_recorded_scripts() {
        let rows = components_record("themeSync");
        assert_eq!(rows.len(), 6);
        for row in rows {
            let initial = row["initial"].as_str().and_then(tui_theme_mode);
            let trace: Arc<Mutex<Vec<Value>>> = Arc::default();
            let listener: Arc<Mutex<Option<TuiThemeModeListener>>> = Arc::default();
            let redraws = Arc::new(Mutex::new(0));
            let counted = Arc::clone(&redraws);
            let mut sync =
                TuiThemeSync::new(initial, Arc::new(move || *counted.lock().unwrap() += 1));
            let mut options = Arc::new(tui_options());
            let mut shown = None;
            let mut count = 0;
            for step in row["rows"].as_array().unwrap() {
                let from = trace.lock().unwrap().len();
                match step["step"].as_str() {
                    None => {
                        count += 1;
                        let id = count;
                        let look = &step["step"];
                        let mut made = tui_options();
                        made.theme = serde_json::from_value(look["theme"].clone()).ok();
                        if look["subscribes"] == json!(true) {
                            let (trace, listener) = (trace.clone(), listener.clone());
                            made.subscribe_theme_mode = Some(Arc::new(move |own| {
                                trace.lock().unwrap().push(json!(["subscribe", id]));
                                *listener.lock().unwrap() = Some(own);
                                let trace = trace.clone();
                                Box::new(move || {
                                    trace.lock().unwrap().push(json!(["unsubscribe", id]));
                                })
                            }));
                        }
                        if look["paints"] == json!(true) {
                            let trace = trace.clone();
                            made.set_terminal_background_color = Some(Arc::new(move |color| {
                                trace.lock().unwrap().push(json!(["background", color]));
                            }));
                        }
                        options = Arc::new(made);
                    }
                    Some("stop") => sync.stop(),
                    Some("same") => {}
                    Some(word) => {
                        let mode = tui_theme_mode(word.strip_prefix("terminal ").unwrap()).unwrap();
                        let tell = listener.lock().unwrap().clone().unwrap();
                        let before = *redraws.lock().unwrap();
                        tell(mode);
                        tell(mode);
                        assert!(*redraws.lock().unwrap() <= before + 1);
                    }
                }
                if step["step"] != json!("stop") {
                    sync.sync(&options, |mode| shown = Some(mode));
                }
                assert_eq!(json!(shown), step["mode"], "{step}");
                assert_eq!(
                    json!(trace.lock().unwrap()[from..]),
                    step["trace"],
                    "{step}"
                );
            }
        }
    }
}
