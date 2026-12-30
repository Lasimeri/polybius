//! Port of `apps/zcode-cli/packages/tui/src/tui.tsx` (166 lines): the life of the interface in one
//! terminal. The startup screen is painted first, only then the startup options are loaded, then
//! the application takes its place; meanwhile the terminal is asked whether it is dark or light.
//!
//! Differences:
//! - The renderer of the terminal library is the trait [`TuiRenderer`]. It paints what it is given
//!   and sends what happens in the terminal ([`TuiRendererEvent`]) into one queue.
//! - One thread takes everything out of that queue: the renderer's events, a wanted redraw, the
//!   answer of the load and the answer to the theme question. What blocks runs on a thread of its
//!   own and does nothing but put its answer into the queue, so an answer is always handled after
//!   the calls that were made before it was given, as after an `await`.
//! - `useSyncExternalStore` and the listeners of the screen are gone: the root is the only place
//!   that knows which screen is shown, and draws it.
//! - [`TuiRendererEvent::NextFrame`] is the port's own: in the original the two hooks of the
//!   animated components have an interval timer each, and `app_motion.rs` gives that clock to the
//!   host, so the renderer says when the next frame is due.
//! - Once the end is asked for, whatever still stands in the queue is dropped (`destroyed`).
//! - A field of [`TuiStartupOptions`] that is `None` keeps the option it had; the original would
//!   put an explicit `undefined` in its place (its one caller does so only where nothing was).
//! - [`run_tui`] is given the maker of its renderer. What it asks of it is [`TuiRendererConfig`]
//!   (read, not probed).

use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zc_contracts::config::index::UiThemeMode;

use crate::app::{TuiApp, TuiAppHost, TuiAppJob};
use crate::app_copy::{
    SelectionCopyHandlerOptions, SelectionCopyResult, create_selection_copy_handler,
    has_copyable_selection_text,
};
use crate::app_keyboard::TuiKeyboardKey;
use crate::app_result::locale_tag;
use crate::app_startup::{TuiStartupScreenView, startup_screen_key, tui_startup_screen};
use crate::app_view::AppViewProps;
use crate::theme::{
    TerminalColors, TerminalThemeRenderer, active_tui_theme, resolve_initial_terminal_theme_mode,
    resolve_tui_theme_mode, set_active_tui_theme_mode,
};
use crate::types::{
    TuiLoadStartupOptions, TuiOptions, TuiStartupOptions, TuiStream, TuiThemeModeListener,
};

/// The exit code when the startup options could not be loaded, or there is no terminal.
const FAILED_EXIT_CODE: i32 = 1;
/// How often the application is told the time while nothing happens.
const TICK: Duration = Duration::from_millis(250);

/// What is on the screen.
pub enum TuiScreen<'a> {
    /// `TuiStartupScreen`.
    Startup(TuiStartupScreenView),
    /// `TuiApp`: the props of its `AppView`.
    App(&'a AppViewProps<'a>),
}

/// The terminal (`CliRenderer`). Every call may come from any thread.
pub trait TuiRenderer: Send + Sync {
    /// From now on what happens in the terminal is sent to `events`.
    fn start(&self, events: TuiEvents);
    /// Has `screen` painted, with [`TuiRendererEvent::Frame`] sent behind the paint, and returns
    /// before it. Must not call the application.
    fn render(&self, screen: TuiScreen<'_>);
    /// A key the application did not use up: it belongs to the editor of the input box.
    fn edit(&self, key: &TuiKeyboardKey, app: &TuiApp);
    /// The width in columns.
    fn terminal_width(&self) -> f64;
    /// `setBackgroundColor`.
    fn set_background_color(&self, color: &str);
    /// `getSelection()?.getSelectedText()`.
    fn selected_text(&self) -> Option<String>;
    /// `clearSelection`.
    fn clear_selection(&self);
    /// `destroy`: gives the terminal back. A second call does nothing.
    fn destroy(&self);
    /// `themeMode`: what the terminal has reported so far.
    fn theme_mode(&self) -> Option<String>;
    /// `waitForThemeMode(timeout)` (blocks).
    fn wait_for_theme_mode(&self, timeout: Duration) -> Result<Option<String>, String>;
    /// `getPalette({ size, timeout })` (blocks).
    fn get_palette(&self, size: usize, timeout: Duration) -> Result<TerminalColors, String>;
}

/// A call of the application that a renderer makes for its user: a text typed, a click.
pub type TuiAppCall = Box<dyn FnOnce(&mut TuiApp) + Send>;

/// What happens in the terminal.
pub enum TuiRendererEvent {
    /// `CliRenderEvents.FRAME`: a screen has been painted.
    Frame,
    /// `CliRenderEvents.THEME_MODE`: the terminal turned dark or light.
    ThemeMode(UiThemeMode),
    /// `CliRenderEvents.DESTROY`: the terminal is gone without a call of [`TuiRenderer::destroy`].
    Destroy,
    /// A key.
    Key(TuiKeyboardKey),
    /// Something else for the application; dropped while there is none.
    App(TuiAppCall),
    /// The terminal has another size.
    Resize,
    /// The screen is to be drawn anew: an animation on it is due for its next frame, the colours
    /// of a patch have arrived, or the background has changed and no newer screen has come.
    NextFrame,
}

enum Event {
    Renderer(TuiRendererEvent),
    Redraw,
    StartupLoaded(Result<TuiStartupOptions, String>),
    ThemeModeDetected(UiThemeMode),
    Left,
}

/// Where a renderer sends its events.
#[derive(Clone)]
pub struct TuiEvents(Sender<Event>);

impl TuiEvents {
    /// Sends `event`; after the end it is dropped.
    pub fn send(&self, event: TuiRendererEvent) {
        self.put(Event::Renderer(event));
    }

    fn put(&self, event: Event) {
        // The receiver goes with the root: nobody is left to hear the event.
        let _ = self.0.send(event);
    }
}

/// `onExit`, `exitCode` and `destroyed`.
struct Exit {
    code: Mutex<Option<i32>>,
    renderer: Arc<dyn TuiRenderer>,
    events: TuiEvents,
}

impl Exit {
    /// The first call decides the code: the terminal goes with it.
    fn leave(&self, code: i32) {
        if self.settle(code) {
            self.renderer.destroy();
            self.events.put(Event::Left);
        }
    }

    /// Whether `code` is the one the interface ends with.
    fn settle(&self, code: i32) -> bool {
        let mut settled = lock(&self.code);
        let first = settled.is_none();
        settled.get_or_insert(code);
        first
    }

    fn is_settled(&self) -> bool {
        lock(&self.code).is_some()
    }
}

/// `terminalThemeMode` and `themeModeListeners`.
#[derive(Default)]
struct ThemeModes {
    terminal: Option<UiThemeMode>,
    listeners: Vec<(u64, TuiThemeModeListener)>,
    last_id: u64,
}

/// The state of `runTuiWithRenderer`. One thread calls it.
struct TuiRoot {
    options: TuiOptions,
    renderer: Arc<dyn TuiRenderer>,
    events: TuiEvents,
    exit: Arc<Exit>,
    spawn: Arc<dyn Fn(TuiAppJob) + Send + Sync>,
    set_active_theme: fn(UiThemeMode),
    theme_modes: Arc<Mutex<ThemeModes>>,
    copy_selection: Arc<dyn Fn() -> SelectionCopyResult + Send + Sync>,
    has_copyable_selection: Arc<dyn Fn() -> bool + Send + Sync>,
    /// A redraw stands in the queue already.
    redraw_waits: Arc<AtomicBool>,
    /// `loadStartupOptions` until the first frame.
    load: Option<TuiLoadStartupOptions>,
    startup_error: Option<String>,
    /// `TuiApp` and its options, once `renderApp` has run.
    app: Option<(Arc<TuiOptions>, TuiApp)>,
    /// What the interface ended with.
    outcome: Option<Result<i32, String>>,
}

impl TuiRoot {
    fn new(
        options: TuiOptions,
        renderer: Arc<dyn TuiRenderer>,
        events: TuiEvents,
        spawn: Arc<dyn Fn(TuiAppJob) + Send + Sync>,
        set_active_theme: fn(UiThemeMode),
    ) -> TuiRoot {
        let (selected, cleared) = (Arc::clone(&renderer), Arc::clone(&renderer));
        let copy_selection = create_selection_copy_handler(SelectionCopyHandlerOptions {
            clear_selection: Box::new(move || cleared.clear_selection()),
            get_selection_text: Box::new(move || selected.selected_text()),
            write_clipboard_text: options.write_clipboard_text.clone(),
        });
        let selected = Arc::clone(&renderer);
        TuiRoot {
            exit: Arc::new(Exit {
                code: Mutex::new(None),
                renderer: Arc::clone(&renderer),
                events: events.clone(),
            }),
            load: options.load_startup_options.clone(),
            options,
            renderer,
            events,
            spawn,
            set_active_theme,
            theme_modes: Arc::default(),
            copy_selection: Arc::new(copy_selection),
            has_copyable_selection: Arc::new(move || {
                has_copyable_selection_text(selected.selected_text().as_deref())
            }),
            redraw_waits: Arc::default(),
            startup_error: None,
            app: None,
            outcome: None,
        }
    }

    /// The first screen. The terminal may take up to 600 ms to tell its theme: it is asked
    /// meanwhile, and the answer takes the way of a change of the theme.
    fn start(&mut self) {
        if self.load.is_none() {
            self.render_app(self.options.clone());
        }
        let (renderer, events) = (Arc::clone(&self.renderer), self.events.clone());
        (self.spawn)(Box::new(move || {
            if let Some(mode) = resolve_initial_terminal_theme_mode(&mut ThemeQuestions(renderer)) {
                events.put(Event::ThemeModeDetected(mode));
            }
        }));
        self.draw();
    }

    fn handle(&mut self, event: Event) {
        if self.outcome.is_some() {
            return;
        }
        if !self.exit.is_settled() {
            self.handle_while_open(event);
        }
        if self.exit.is_settled() {
            self.finish();
        }
    }

    fn handle_while_open(&mut self, event: Event) {
        match event {
            Event::Renderer(TuiRendererEvent::Frame) => self.initialize(),
            Event::Renderer(TuiRendererEvent::ThemeMode(mode)) | Event::ThemeModeDetected(mode) => {
                self.handle_theme_mode(mode);
            }
            Event::Renderer(TuiRendererEvent::Key(key)) => self.key(&key),
            Event::Renderer(TuiRendererEvent::App(call)) => {
                if let Some((_, app)) = &mut self.app {
                    call(app);
                }
            }
            Event::Renderer(TuiRendererEvent::Resize | TuiRendererEvent::NextFrame) => self.draw(),
            Event::Redraw => {
                self.redraw_waits.store(false, Ordering::SeqCst);
                self.draw();
            }
            Event::StartupLoaded(Ok(startup)) => {
                self.render_app(with_startup_options(&self.options, startup));
                self.draw();
            }
            Event::StartupLoaded(Err(error)) => {
                self.startup_error = Some(error);
                self.exit.leave(FAILED_EXIT_CODE);
            }
            Event::Renderer(TuiRendererEvent::Destroy) | Event::Left => {
                self.exit.settle(0);
            }
        }
    }

    /// `initialize`: a screen has been painted; the first time the startup options are loaded. No
    /// work of the runtime can hold up the first paint.
    fn initialize(&mut self) {
        if let Some(load) = self.load.take() {
            let events = self.events.clone();
            (self.spawn)(Box::new(move || events.put(Event::StartupLoaded(load()))));
        }
    }

    /// `handleThemeMode`. The application, once it is there, sets the theme and the background
    /// itself: it is one of the listeners.
    fn handle_theme_mode(&mut self, mode: UiThemeMode) {
        let listeners: Vec<TuiThemeModeListener> = {
            let mut modes = lock(&self.theme_modes);
            modes.terminal = Some(mode);
            let listeners = modes.listeners.iter();
            listeners
                .map(|(_, listener)| Arc::clone(listener))
                .collect()
        };
        if self.app.is_none() {
            self.show_theme(resolve_tui_theme_mode(self.options.theme, Some(mode)));
        }
        for listener in listeners {
            listener(mode);
        }
    }

    fn show_theme(&self, mode: UiThemeMode) {
        (self.set_active_theme)(mode);
        let background = active_tui_theme(Some(mode)).background;
        self.renderer.set_background_color(background);
    }

    /// `renderApp`: from now on the application is the screen.
    fn render_app(&mut self, ready: TuiOptions) {
        let mode = resolve_tui_theme_mode(ready.theme, lock(&self.theme_modes).terminal);
        self.show_theme(mode);
        let painter = Arc::clone(&self.renderer);
        let theme_modes = Arc::clone(&self.theme_modes);
        let options = Arc::new(TuiOptions {
            initial_theme_mode: Some(mode),
            set_terminal_background_color: Some(Arc::new(move |color| {
                painter.set_background_color(color);
            })),
            subscribe_theme_mode: Some(Arc::new(move |listener| {
                let (id, terminal) = {
                    let mut modes = lock(&theme_modes);
                    modes.last_id += 1;
                    let id = modes.last_id;
                    modes.listeners.push((id, Arc::clone(&listener)));
                    (id, modes.terminal)
                };
                if let Some(terminal) = terminal {
                    listener(terminal);
                }
                let theme_modes = Arc::clone(&theme_modes);
                Box::new(move || {
                    lock(&theme_modes)
                        .listeners
                        .retain(|(other, _)| *other != id)
                })
            })),
            ..ready
        });
        let (exit, events) = (Arc::clone(&self.exit), self.events.clone());
        let redraw_waits = Arc::clone(&self.redraw_waits);
        let host = TuiAppHost {
            copy_selection: Arc::clone(&self.copy_selection),
            has_copyable_selection: Arc::clone(&self.has_copyable_selection),
            on_exit: Arc::new(move |code| exit.leave(code)),
            spawn: Arc::clone(&self.spawn),
            redraw: Arc::new(move || {
                if !redraw_waits.swap(true, Ordering::SeqCst) {
                    events.put(Event::Redraw);
                }
            }),
            now_ms: Arc::new(now_ms),
        };
        let mut app = TuiApp::new(&options, host, self.renderer.terminal_width());
        app.set_active_theme = self.set_active_theme;
        self.app = Some((options, app));
    }

    fn key(&self, key: &TuiKeyboardKey) {
        match &self.app {
            Some((_, app)) => {
                if !app.handle_key(key, now_ms()) {
                    self.renderer.edit(key, app);
                }
            }
            None => {
                if let Some(code) = startup_screen_key(&key.key) {
                    self.exit.leave(code);
                }
            }
        }
    }

    fn draw(&mut self) {
        match &mut self.app {
            Some((options, app)) => {
                app.draw(options, self.renderer.terminal_width());
                app.view(|props| self.renderer.render(TuiScreen::App(props)));
            }
            None => {
                let screen = tui_startup_screen(&self.options);
                self.renderer.render(TuiScreen::Startup(screen));
            }
        }
    }

    fn tick(&self) {
        if let Some((_, app)) = &self.app {
            app.tick(now_ms() as f64);
        }
    }

    /// The listener of `CliRenderEvents.DESTROY`: the application goes, then the subscriptions.
    fn finish(&mut self) {
        if let Some((_, app)) = &mut self.app {
            app.stop();
        }
        lock(&self.theme_modes).listeners.clear();
        let code = lock(&self.exit.code).unwrap_or_default();
        self.outcome = Some(self.startup_error.take().map_or(Ok(code), Err));
    }

    /// Takes the events out of the queue until the interface has ended.
    fn run(mut self, queue: &Receiver<Event>) -> Result<i32, String> {
        self.start();
        loop {
            if let Some(outcome) = self.outcome.take() {
                return outcome;
            }
            match queue.recv_timeout(TICK) {
                Ok(event) => self.handle(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => unreachable!("the root holds a sender"),
            }
            if self.outcome.is_none() {
                self.tick();
            }
        }
    }
}

/// The renderer as the theme question sees it.
struct ThemeQuestions(Arc<dyn TuiRenderer>);

impl TerminalThemeRenderer for ThemeQuestions {
    fn theme_mode(&self) -> Option<String> {
        self.0.theme_mode()
    }
    fn wait_for_theme_mode(&mut self, timeout: Duration) -> Result<Option<String>, String> {
        self.0.wait_for_theme_mode(timeout)
    }
    fn get_palette(&mut self, size: usize, timeout: Duration) -> Result<TerminalColors, String> {
        self.0.get_palette(size, timeout)
    }
}

/// `{ ...options, ...startup }`.
fn with_startup_options(options: &TuiOptions, startup: TuiStartupOptions) -> TuiOptions {
    let given = options.clone();
    TuiOptions {
        initial_mode: startup.initial_mode.or(given.initial_mode),
        initial_model: startup.initial_model.or(given.initial_model),
        initial_thought_level: startup
            .initial_thought_level
            .or(given.initial_thought_level),
        login_required: startup.login_required.or(given.login_required),
        locale: startup.locale.or(given.locale),
        theme: startup.theme.or(given.theme),
        model_options: startup.model_options.or(given.model_options),
        effort_options: startup.effort_options.or(given.effort_options),
        slash_commands: startup.slash_commands.or(given.slash_commands),
        workspace_git_branch: startup.workspace_git_branch.or(given.workspace_git_branch),
        ..given
    }
}

/// What [`run_tui`] asks of the renderer it has made (the options of `createCliRenderer`; read,
/// not probed). A selection in the renderer's own console is copied with Ctrl+Y, by
/// [`copy_console_selection`].
#[derive(Clone)]
pub struct TuiRendererConfig {
    /// `backgroundColor`: that of the theme the options choose, the terminal's being unknown.
    pub background_color: &'static str,
    /// `autoFocus`: a click does not move the focus.
    pub auto_focus: bool,
    /// `consoleMode`: whether the renderer's own console may be shown.
    pub console_enabled: bool,
    /// `enableMouseMovement`.
    pub enable_mouse_movement: bool,
    /// `useMouse`.
    pub use_mouse: bool,
    /// `exitOnCtrlC`: Ctrl+C is a key like any other.
    pub exit_on_ctrl_c: bool,
    /// `exitSignals`: the signals that end the interface. SIGPIPE is not among them: a change of
    /// the session closes the pipes of its MCP servers and may raise it.
    pub exit_signals: &'static [&'static str],
    /// `targetFps`.
    pub target_fps: u32,
    /// `stdin`.
    pub stdin: TuiStream,
    /// `stdout`.
    pub stdout: TuiStream,
}

const EXIT_SIGNALS: [&str; 7] = [
    "SIGINT", "SIGTERM", "SIGQUIT", "SIGABRT", "SIGHUP", "SIGBREAK", "SIGBUS",
];

/// `consoleOptions.onCopySelection` (read, not probed): copies `text`, then ends the selection.
/// Without a clipboard, or with nothing but blanks, nothing happens. Blocks.
pub fn copy_console_selection(options: &TuiOptions, renderer: &dyn TuiRenderer, text: &str) {
    if let Some(write) = &options.write_clipboard_text
        && has_copyable_selection_text(Some(text))
    {
        // Nobody is told of a failure in the original either.
        let _ = write(text);
        renderer.clear_selection();
    }
}

/// `runTui`: the interface in the terminal of `options`; its exit code. Without a terminal a line
/// on stderr says so. An error is that of the load of the startup options, or of the renderer's
/// maker.
pub fn run_tui(
    options: TuiOptions,
    create_renderer: impl FnOnce(TuiRendererConfig) -> Result<Arc<dyn TuiRenderer>, String>,
) -> Result<i32, String> {
    let (stdin, stdout) = (options.stdin.is_terminal(), options.stdout.is_terminal());
    if let Some(code) = refuse_without_terminal(&options, stdin, stdout) {
        return Ok(code);
    }
    let mode = resolve_tui_theme_mode(options.theme, None);
    set_active_tui_theme_mode(mode);
    let renderer = create_renderer(TuiRendererConfig {
        background_color: active_tui_theme(Some(mode)).background,
        auto_focus: false,
        console_enabled: false,
        enable_mouse_movement: true,
        use_mouse: true,
        exit_on_ctrl_c: false,
        exit_signals: &EXIT_SIGNALS,
        target_fps: 30,
        stdin: Arc::clone(&options.stdin),
        stdout: Arc::clone(&options.stdout),
    })?;
    run_tui_with_renderer(options, renderer)
}

/// The line on stderr and the exit code when stdin or stdout is not a terminal.
fn refuse_without_terminal(options: &TuiOptions, stdin: bool, stdout: bool) -> Option<i32> {
    if stdin && stdout {
        return None;
    }
    let copy = zc_i18n::get_zcode_copy(options.locale.map(locale_tag), None);
    let line = format!("{}\n", copy.tui.terminal.requires_interactive);
    // Without a reader of stderr the exit code still tells.
    let _ = (&*options.stderr).write_all(line.as_bytes());
    Some(FAILED_EXIT_CODE)
}

/// `runTuiWithRenderer`: the interface on `renderer`, from the first screen to the end of the
/// terminal. Blocks; gives the exit code, or the error of the load of the startup options.
pub fn run_tui_with_renderer(
    options: TuiOptions,
    renderer: Arc<dyn TuiRenderer>,
) -> Result<i32, String> {
    let (sender, queue) = channel();
    let events = TuiEvents(sender);
    renderer.start(events.clone());
    let spawn = |job: TuiAppJob| {
        // The registry joins it at the end of the program.
        let _worker = zc_rt::registry::spawn("zc-tui-job", job);
    };
    TuiRoot::new(
        options,
        renderer,
        events,
        Arc::new(spawn),
        set_active_tui_theme_mode,
    )
    .run(&queue)
}

/// `Date.now()`.
fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::sync::Condvar;
    use std::thread;

    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    use super::*;
    use crate::app_selection_keyboard::TuiKeyEvent;
    use crate::types::tests::tui_options;

    fn record(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        include_str!("../../../lanes/t18/tui_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn typed<T: DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).unwrap()
    }

    thread_local! {
        /// The active mode belongs to the whole process, and the other tests read colours beside
        /// this one: here it belongs to the thread of the test, which is the root's.
        static ACTIVE: Cell<UiThemeMode> = const { Cell::new(UiThemeMode::Dark) };
    }

    /// The questions a job waits on, and how many jobs are at work.
    #[derive(Default)]
    struct Jobs {
        at_work: usize,
        answers: [Option<Value>; 3],
        waits: [bool; 3],
    }

    const LOAD: usize = 0;
    const THEME_MODE: usize = 1;
    const PALETTE: usize = 2;

    /// A terminal that writes down what is asked of it, and the promises of the script.
    #[derive(Default)]
    struct Stage {
        trace: Mutex<Vec<Value>>,
        jobs: Mutex<Jobs>,
        changed: Condvar,
        known_mode: Option<String>,
        selected: Mutex<Option<String>>,
        screen: Mutex<&'static str>,
        destroyed: AtomicBool,
    }

    impl Stage {
        fn say(&self, row: Value) {
            self.trace.lock().unwrap().push(row);
        }

        /// Waits on a job's thread for the script's answer to `question`.
        fn answer(&self, question: usize) -> Result<Value, String> {
            let mut jobs = self.jobs.lock().unwrap();
            if jobs.answers[question].is_none() {
                jobs.waits[question] = true;
                jobs.at_work -= 1;
                self.changed.notify_all();
                while jobs.answers[question].is_none() {
                    jobs = self.changed.wait(jobs).unwrap();
                }
            }
            let answer = jobs.answers[question].take().unwrap();
            match answer["error"].as_str() {
                Some(error) => Err(error.to_string()),
                None => Ok(answer["value"].clone()),
            }
        }

        /// The script answers `question`: who waits on it is at work again.
        fn give(&self, question: usize, answer: Value) {
            let mut jobs = self.jobs.lock().unwrap();
            jobs.answers[question] = Some(answer);
            if std::mem::take(&mut jobs.waits[question]) {
                jobs.at_work += 1;
            }
            self.changed.notify_all();
        }

        /// Returns when every job has ended or waits for the script.
        fn settle(&self) {
            let limit = Duration::from_secs(20);
            let jobs = self.jobs.lock().unwrap();
            let (_jobs, late) = self
                .changed
                .wait_timeout_while(jobs, limit, |jobs| jobs.at_work > 0)
                .unwrap();
            assert!(!late.timed_out(), "a job does not end");
        }

        /// Runs a job as far as it goes without the script, at the place where it was asked for.
        fn run(self: &Arc<Self>, job: TuiAppJob) {
            self.jobs.lock().unwrap().at_work += 1;
            let stage = Arc::clone(self);
            thread::spawn(move || {
                job();
                stage.jobs.lock().unwrap().at_work -= 1;
                stage.changed.notify_all();
            });
            self.settle();
        }
    }

    impl TuiRenderer for Stage {
        fn start(&self, _events: TuiEvents) {}
        fn render(&self, screen: TuiScreen<'_>) {
            *self.screen.lock().unwrap() = match screen {
                TuiScreen::Startup(_) => "startup",
                TuiScreen::App(_) => "app",
            };
        }
        fn edit(&self, key: &TuiKeyboardKey, _app: &TuiApp) {
            panic!("no key is the editor's: {key:?}");
        }
        fn terminal_width(&self) -> f64 {
            110.0
        }
        fn set_background_color(&self, color: &str) {
            self.say(json!(["background", color]));
        }
        fn selected_text(&self) -> Option<String> {
            self.selected.lock().unwrap().clone()
        }
        fn clear_selection(&self) {
            self.say(json!(["clearSelection"]));
            *self.selected.lock().unwrap() = None;
        }
        fn destroy(&self) {
            self.say(json!(["destroy"]));
            self.destroyed.store(true, Ordering::SeqCst);
        }
        fn theme_mode(&self) -> Option<String> {
            self.known_mode.clone()
        }
        fn wait_for_theme_mode(&self, timeout: Duration) -> Result<Option<String>, String> {
            self.say(json!(["ask", "themeMode", timeout.as_millis() as u64]));
            let answer = self.answer(THEME_MODE)?;
            Ok(answer.as_str().map(str::to_string))
        }
        fn get_palette(&self, size: usize, timeout: Duration) -> Result<TerminalColors, String> {
            self.say(json!(["ask", "palette", size, timeout.as_millis() as u64]));
            let answer = self.answer(PALETTE)?;
            Ok(TerminalColors {
                palette: typed(&answer["palette"]),
                default_background: typed(&answer["defaultBackground"]),
            })
        }
    }

    fn startup_options(value: &Value) -> TuiStartupOptions {
        TuiStartupOptions {
            initial_mode: typed(&value["initialMode"]),
            initial_model: typed(&value["initialModel"]),
            initial_thought_level: typed(&value["initialThoughtLevel"]),
            login_required: typed(&value["loginRequired"]),
            locale: typed(&value["locale"]),
            theme: typed(&value["theme"]),
            model_options: typed(&value["modelOptions"]),
            effort_options: typed(&value["effortOptions"]),
            slash_commands: typed(&value["slashCommands"]),
            workspace_git_branch: typed(&value["workspaceGitBranch"]),
        }
    }

    fn options(stage: &Arc<Stage>, given: &Value) -> TuiOptions {
        let mut options = tui_options();
        options.no_color = true;
        options.locale = typed(&json!("en-US"));
        options.workspace_directory = typed(&given["options"]["workspaceDirectory"]);
        options.initial_model = typed(&given["options"]["initialModel"]);
        options.theme = typed(&given["options"]["theme"]);
        let events = Arc::clone(stage);
        options.subscribe_session_events = Some(Arc::new(move |_| {
            events.say(json!(["subscribed"]));
            let events = Arc::clone(&events);
            Box::new(move || events.say(json!(["unsubscribed"])))
        }));
        if !given["load"].is_null() {
            let (stage, throws) = (Arc::clone(stage), given["load"] == "throws");
            options.load_startup_options = Some(Arc::new(move || {
                stage.say(json!(["load"]));
                if throws {
                    return Err("thrown at once".to_string());
                }
                stage.answer(LOAD).map(|startup| startup_options(&startup))
            }));
        }
        if let Some(clipboard) = given["clipboard"].as_str() {
            let (stage, fails) = (Arc::clone(stage), clipboard == "fails");
            options.write_clipboard_text = Some(Arc::new(move |text| {
                stage.say(json!(["write", text]));
                if fails {
                    return Err("no clipboard".to_string());
                }
                Ok(())
            }));
        }
        options
    }

    /// The options as the record writes those of a component.
    fn shown(options: &TuiOptions) -> Value {
        let function = |there: bool| there.then_some("function");
        let mut shown = json!({
            "noColor": options.no_color,
            "locale": options.locale,
            "theme": options.theme,
            "initialThemeMode": options.initial_theme_mode,
            "workspaceDirectory": options.workspace_directory,
            "workspaceGitBranch": options.workspace_git_branch,
            "initialMode": options.initial_mode,
            "initialModel": options.initial_model,
            "initialThoughtLevel": options.initial_thought_level,
            "loginRequired": options.login_required,
            "modelOptions": options.model_options,
            "effortOptions": options.effort_options,
            "slashCommands": options.slash_commands,
            "submitPrompt": "function",
            "loadStartupOptions": function(options.load_startup_options.is_some()),
            "subscribeSessionEvents": function(options.subscribe_session_events.is_some()),
            "subscribeThemeMode": function(options.subscribe_theme_mode.is_some()),
            "setTerminalBackgroundColor":
                function(options.set_terminal_background_color.is_some()),
            "writeClipboardText": function(options.write_clipboard_text.is_some()),
        });
        shown
            .as_object_mut()
            .unwrap()
            .retain(|_, one| !one.is_null());
        shown
    }

    fn copied(result: &SelectionCopyResult) -> Value {
        match result {
            SelectionCopyResult::Copied { character_count } => {
                json!({"characterCount": character_count, "kind": "copied"})
            }
            SelectionCopyResult::Empty => json!({"kind": "empty"}),
            SelectionCopyResult::Unavailable => json!({"kind": "unavailable"}),
            SelectionCopyResult::Failed { message } => {
                json!({"kind": "failed", "message": message})
            }
        }
    }

    fn ctrl_c() -> TuiRendererEvent {
        let mut key = TuiKeyEvent::named("c");
        key.ctrl = true;
        TuiRendererEvent::Key(TuiKeyboardKey {
            key,
            raw: "\u{3}".to_string(),
            ..TuiKeyboardKey::default()
        })
    }

    /// `result` as a promise settles.
    fn settled(step: &Value, value: &str, error: &str) -> Option<Value> {
        if let Some(message) = step.get(error) {
            return Some(json!({"error": message.as_str().unwrap_or("no answer")}));
        }
        step.get(value).map(|value| json!({"value": value}))
    }

    /// One step of a script, on the thread of the root.
    fn follow(step: &Value, stage: &Arc<Stage>, root: &mut TuiRoot, queue: &Receiver<Event>) {
        if step["start"] == true {
            root.start();
        }
        if step["frame"] == true {
            stage.say(json!(["frame"]));
            root.events.send(TuiRendererEvent::Frame);
        }
        if step["theme"].is_string() {
            root.events
                .send(TuiRendererEvent::ThemeMode(typed(&step["theme"])));
        }
        for (question, answer) in [
            (LOAD, settled(step, "load", "loadFails")),
            (THEME_MODE, settled(step, "detect", "detectFails")),
            (PALETTE, settled(step, "palette", "paletteFails")),
        ] {
            if let Some(answer) = answer {
                stage.give(question, answer);
                stage.settle();
            }
        }
        if step["key"] == "ctrl+c" {
            root.events.send(ctrl_c());
        }
        if let Some(text) = step.get("select") {
            *stage.selected.lock().unwrap() = typed(text);
        }
        if step["copyable"] == true {
            stage.say(json!(["gave", (root.has_copyable_selection)()]));
        }
        if step["copy"] == true {
            let result = (root.copy_selection)();
            stage.say(json!(["gave", copied(&result)]));
        }
        if step["destroy"] == true {
            stage.destroyed.store(true, Ordering::SeqCst);
            root.events.send(TuiRendererEvent::Destroy);
        }
        while let Ok(event) = queue.try_recv() {
            root.handle(event);
        }
    }

    /// Every script of the record. Left out of a trace: the listeners of the terminal library
    /// ("on", "once", "off": here one queue, and the rows after a destroy show that nothing is
    /// heard any more); the components are compared by their options and by the screen shown.
    #[test]
    fn the_root_follows_the_recorded_scripts() {
        let scripts = record("script");
        assert_eq!(scripts.len(), 28);
        let mut count = 0;
        for script in scripts {
            let (label, given) = (&script["label"], &script["given"]);
            ACTIVE.set(UiThemeMode::Dark);
            let stage = Arc::new(Stage {
                known_mode: typed(&given["themeMode"]),
                ..Stage::default()
            });
            let (sender, queue) = channel();
            let runner = Arc::clone(&stage);
            let mut root = TuiRoot::new(
                options(&stage, given),
                Arc::<Stage>::clone(&stage),
                TuiEvents(sender),
                Arc::new(move |job| runner.run(job)),
                |mode| ACTIVE.set(mode),
            );
            for row in script["rows"].as_array().unwrap() {
                count += 1;
                let step = &row["step"];
                follow(step, &stage, &mut root, &queue);
                let ran = std::mem::take(&mut *stage.trace.lock().unwrap());
                let mut recorded = row["trace"].as_array().unwrap().clone();
                recorded.retain(|one| {
                    if one[0] == "element" && one[1] == "TuiApp" {
                        let (options, _) = root.app.as_ref().unwrap();
                        assert_eq!(shown(options), one[2], "{label}: {step}");
                    }
                    !["on", "once", "off", "element"]
                        .iter()
                        .any(|name| one[0] == *name)
                });
                assert_eq!(ran, recorded, "{label}: {step}");

                let state = &row["state"];
                assert_eq!(json!(ACTIVE.get()), state["active"], "{label}: {step}");
                let destroyed = stage.destroyed.load(Ordering::SeqCst);
                assert_eq!(destroyed, state["destroyed"], "{label}: {step}");
                let outcome = root.outcome.as_ref().map(|outcome| match outcome {
                    Ok(code) => json!({"code": code}),
                    Err(error) => json!({"error": error}),
                });
                assert_eq!(json!(outcome), state["outcome"], "{label}: {step}");
                if state["screen"].is_string() {
                    assert_eq!(*stage.screen.lock().unwrap(), state["screen"], "{label}");
                }
            }
            assert!(lock(&root.theme_modes).listeners.is_empty() || root.outcome.is_none());
            // The jobs that still wait end.
            for question in [LOAD, THEME_MODE, PALETTE] {
                stage.give(question, json!({"error": "the script is over"}));
            }
            stage.settle();
        }
        assert_eq!(count, 137);
    }

    /// The line on stderr and code 1 when one of the two is no terminal; no renderer is made.
    #[test]
    fn without_a_terminal_a_line_says_so() {
        let rows = record("terminal");
        assert_eq!(rows.len(), 6);
        for row in rows {
            let (mut reader, writer) = std::io::pipe().unwrap();
            let mut options = tui_options();
            options.locale = typed(&row["given"]["locale"]);
            options.stderr = Arc::new(File::from(OwnedFd::from(writer)));
            let (stdin, stdout) = (&row["given"]["stdin"], &row["given"]["stdout"]);
            let code = refuse_without_terminal(&options, *stdin == true, *stdout == true);
            assert_eq!(json!(code), row["code"]);
            drop(options);
            let mut stderr = String::new();
            reader.read_to_string(&mut stderr).unwrap();
            assert_eq!(stderr, row["stderr"]);
        }
        assert_eq!(refuse_without_terminal(&tui_options(), true, true), None);
        let code = run_tui(tui_options(), |_| panic!("no renderer is made"));
        assert_eq!(code, Ok(FAILED_EXIT_CODE));
    }

    /// A terminal that acts on what it is shown, for the root on its real threads.
    struct Player {
        trace: Arc<Mutex<Vec<String>>>,
        events: Mutex<Option<TuiEvents>>,
        /// Leaves (Ctrl+C twice) when this background is painted behind the application.
        leaves_at: &'static str,
        background: Mutex<String>,
        left: AtomicBool,
    }

    impl Player {
        fn say(&self, row: &str) {
            self.trace.lock().unwrap().push(row.to_string());
        }
    }

    impl TuiRenderer for Player {
        fn start(&self, events: TuiEvents) {
            *self.events.lock().unwrap() = Some(events);
        }
        fn render(&self, screen: TuiScreen<'_>) {
            let events = self.events.lock().unwrap();
            let events = events.as_ref().unwrap();
            if matches!(screen, TuiScreen::Startup(_)) {
                self.say("startup");
            } else if *self.background.lock().unwrap() == self.leaves_at
                && !self.left.swap(true, Ordering::SeqCst)
            {
                self.say("app");
                events.send(ctrl_c());
                events.send(ctrl_c());
            }
            events.send(TuiRendererEvent::Frame);
        }
        fn edit(&self, _key: &TuiKeyboardKey, _app: &TuiApp) {}
        fn terminal_width(&self) -> f64 {
            110.0
        }
        fn set_background_color(&self, color: &str) {
            *self.background.lock().unwrap() = color.to_string();
        }
        fn selected_text(&self) -> Option<String> {
            None
        }
        fn clear_selection(&self) {}
        fn destroy(&self) {
            self.say("destroy");
        }
        fn theme_mode(&self) -> Option<String> {
            None
        }
        fn wait_for_theme_mode(&self, _timeout: Duration) -> Result<Option<String>, String> {
            Ok(None)
        }
        fn get_palette(&self, _size: usize, _timeout: Duration) -> Result<TerminalColors, String> {
            let light = active_tui_theme(Some(UiThemeMode::Light)).background;
            Ok(TerminalColors {
                palette: Vec::new(),
                default_background: Some(light.to_string()),
            })
        }
    }

    /// The whole call with its real threads. The active mode of the process stays out of it.
    fn play(load: Result<TuiStartupOptions, String>) -> (Result<i32, String>, Vec<String>) {
        let trace = Arc::new(Mutex::new(Vec::new()));
        let mut options = tui_options();
        let loads = Arc::clone(&trace);
        options.load_startup_options = Some(Arc::new(move || {
            loads.lock().unwrap().push("load".to_string());
            load.clone()
        }));
        let gone = Arc::clone(&trace);
        options.subscribe_session_events = Some(Arc::new(move |_| {
            gone.lock().unwrap().push("subscribed".to_string());
            let gone = Arc::clone(&gone);
            Box::new(move || gone.lock().unwrap().push("unsubscribed".to_string()))
        }));
        let renderer = Arc::new(Player {
            trace: Arc::clone(&trace),
            events: Mutex::new(None),
            leaves_at: active_tui_theme(Some(UiThemeMode::Light)).background,
            background: Mutex::default(),
            left: AtomicBool::new(false),
        });
        let outcome = on_threads(options, renderer);
        let trace = trace.lock().unwrap().clone();
        (outcome, trace)
    }

    /// [`run_tui_with_renderer`] with another place for the active mode.
    fn on_threads(options: TuiOptions, renderer: Arc<dyn TuiRenderer>) -> Result<i32, String> {
        let (sender, queue) = channel();
        let events = TuiEvents(sender);
        renderer.start(events.clone());
        let spawn = |job: TuiAppJob| drop(thread::spawn(job));
        TuiRoot::new(options, renderer, events, Arc::new(spawn), |_| {}).run(&queue)
    }

    /// The root in this thread alone, handed one event.
    #[test]
    fn a_next_frame_draws_the_screen_once() {
        let trace = Arc::new(Mutex::new(Vec::new()));
        let (sender, _queue) = channel();
        let events = TuiEvents(sender);
        let renderer = Arc::new(Player {
            trace: Arc::clone(&trace),
            events: Mutex::new(Some(events.clone())),
            leaves_at: "",
            background: Mutex::default(),
            left: AtomicBool::new(false),
        });
        let spawn = |_: TuiAppJob| panic!("nothing is started");
        let mut root = TuiRoot::new(tui_options(), renderer, events, Arc::new(spawn), |_| {});
        assert!(trace.lock().unwrap().is_empty(), "drawn before the event");
        root.handle(Event::Renderer(TuiRendererEvent::NextFrame));
        assert_eq!(*trace.lock().unwrap(), ["startup"]);
    }

    /// The load and the theme's answer race each other here; whichever comes first, the
    /// application ends up light, and the end comes in one order.
    #[test]
    fn the_answers_of_the_threads_reach_the_screen() {
        let (outcome, mut trace) = play(Ok(TuiStartupOptions::default()));
        assert_eq!(outcome, Ok(0));
        // The startup screen is drawn again only when something asks for it.
        trace.dedup();
        assert_eq!(
            trace,
            [
                "startup",
                "load",
                "subscribed",
                "app",
                "destroy",
                "unsubscribed"
            ]
        );
    }

    #[test]
    fn a_failed_load_on_its_thread_is_the_error_of_the_call() {
        let (outcome, mut trace) = play(Err("no storage".to_string()));
        assert_eq!(outcome, Err("no storage".to_string()));
        trace.dedup();
        assert_eq!(trace, ["startup", "load", "destroy"]);
    }
}
