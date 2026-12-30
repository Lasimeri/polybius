//! The renderer of the interface on a real terminal: `run_tui` over `create_tui_renderer_on`. The
//! original has no such test.
//!
//! EVERY TERMINAL HERE IS A PAIR OF A PSEUDO TERMINAL THAT THIS FILE OPENS ITSELF: the test plays
//! the terminal at one end, the interface has the other. No program is started, and no standard
//! stream and no terminal of a user is touched. A pair that cannot be opened fails its test.
//!
//! A FILE AND A PROCESS OF ITS OWN, AND ONE TEST AFTER THE OTHER, under one lock: the panic hook of
//! `zc_term::raw` belongs to the whole process and puts back every terminal in it, so one test's
//! panic would end the screen of another.
//!
//! The clock of the renderer stands still until a test moves it. Every wait has a limit of 5
//! seconds and names what it waited for. What was written on a screen is never printed.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{mem, panic, thread};

use zc_rt::FakeClock;
use zc_rt::poll::{Interest, poll_fds};
use zc_term::cell::ColorDepth;
use zc_term::raw::seq;
use zc_tui::index::{TuiOptions, create_tui_renderer_on, run_tui};
use zc_tui::tui::{TuiRenderer, TuiRendererConfig};

/// The limit of every wait: so many rounds of so long, or the whole at once.
const LIMIT: Duration = Duration::from_secs(5);
const ROUND: Duration = Duration::from_millis(20);
const ROUNDS: usize = 250;
/// How far the renderer's clock goes on in a round: more than the time between two frames.
const FRAME: Duration = Duration::from_millis(40);

/// The settings of a terminal: the four words of flags and the characters.
type Settings = (u32, u32, u32, u32, Vec<u8>);

fn one_at_a_time() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The two ends of a pseudo terminal of 100 columns and 30 rows.
struct Pair {
    master: File,
    slave: File,
    /// Asks the slave for its settings now.
    settings: Box<dyn Fn() -> Settings>,
}

fn open_pair() -> Pair {
    let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
    // SAFETY: each descriptor is checked and owned by a `File` as soon as it exists, and every
    // call below gets one that is open: `asked` lives in the closure that uses it. `name` is
    // longer than any name of a slave and is ended by `ptsname_r`. `size` is a live value that
    // `ioctl` only reads. A `termios` is plain data, all zero is a value of it, and `tcgetattr`
    // fills it in before it is read.
    unsafe {
        let master = libc::posix_openpt(flags);
        assert!(master >= 0, "no pseudo terminal can be opened");
        let master = File::from(OwnedFd::from_raw_fd(master));
        let fd = master.as_raw_fd();
        assert_eq!(libc::grantpt(fd), 0, "the slave is not granted");
        assert_eq!(libc::unlockpt(fd), 0, "the slave stays locked");
        let mut name = [0 as libc::c_char; 128];
        let named = libc::ptsname_r(fd, name.as_mut_ptr(), name.len());
        assert_eq!(named, 0, "the slave has no name");
        let slave = libc::open(name.as_ptr(), flags);
        assert!(slave >= 0, "the slave cannot be opened");
        let slave = File::from(OwnedFd::from_raw_fd(slave));
        let size = libc::winsize {
            ws_row: 30,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let sized = libc::ioctl(fd, libc::TIOCSWINSZ, &size);
        assert_eq!(sized, 0, "the size cannot be set");
        let asked = slave.try_clone().expect("a second handle of the slave");
        let settings = Box::new(move || {
            let mut now: libc::termios = mem::zeroed();
            let told = libc::tcgetattr(asked.as_raw_fd(), &mut now);
            assert_eq!(told, 0, "the settings cannot be asked");
            let characters = now.c_cc.to_vec();
            (
                now.c_iflag,
                now.c_oflag,
                now.c_cflag,
                now.c_lflag,
                characters,
            )
        });
        Pair {
            master,
            slave,
            settings,
        }
    }
}

/// Options that hold nothing but the terminal.
fn options(terminal: &File) -> TuiOptions {
    let stream = Arc::new(terminal.try_clone().expect("a handle of the slave"));
    TuiOptions {
        load_startup_options: None,
        initial_mode: None,
        initial_model: None,
        initial_result: None,
        initial_thought_level: None,
        login_required: None,
        locale: None,
        theme: None,
        initial_theme_mode: None,
        developer_mode: None,
        version: None,
        workspace_directory: None,
        workspace_git_branch: None,
        no_color: false,
        stderr: Arc::clone(&stream),
        stdin: Arc::clone(&stream),
        stdout: stream,
        cancel_background_task: None,
        read_subagents: None,
        read_subagent_transcript: None,
        list_workspace_path_suggestions: None,
        list_mcp_servers: None,
        list_workflow_runs: None,
        replay_workflow_runs: None,
        get_main_session_id: None,
        read_clipboard_image: None,
        recall_previous_input: None,
        send_input: None,
        set_mode: None,
        effort_options: None,
        model_options: None,
        list_model_options: None,
        slash_commands: None,
        submit_prompt: Arc::new(|_, _| panic!("no prompt is expected")),
        subscribe_session_events: None,
        subscribe_theme_mode: None,
        set_terminal_background_color: None,
        write_clipboard_text: None,
    }
}

fn holds(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|window| window == part)
}

/// An interface that runs on a pair, its first screen painted.
struct Stage {
    /// None once the terminal has hung up.
    master: Option<File>,
    slave: File,
    settings: Box<dyn Fn() -> Settings>,
    /// The settings before the interface.
    before: Settings,
    /// All that was written to the terminal.
    seen: Vec<u8>,
    clock: Arc<FakeClock>,
    renderer: Arc<dyn TuiRenderer>,
    /// The answer of `run_tui`.
    ended: Receiver<Result<i32, String>>,
}

impl Stage {
    fn open() -> Stage {
        let pair = open_pair();
        let before = (pair.settings)();
        let clock = Arc::new(FakeClock::new(0));
        let (its_options, its_clock) = (options(&pair.slave), Arc::clone(&clock));
        let (made, renderer) = channel();
        let (end, ended) = channel();
        thread::spawn(move || {
            let answer = run_tui(its_options, move |config| {
                // The options hold both open for as long as the interface runs.
                let (input, output) = (config.stdin.as_raw_fd(), config.stdout.as_raw_fd());
                let depth = ColorDepth::TrueColor;
                let highlighting = Arc::default();
                // None: no test of this file installs a handler for a signal that ends it.
                let signals = None;
                let renderer = create_tui_renderer_on(
                    input,
                    output,
                    depth,
                    config,
                    its_clock,
                    highlighting,
                    signals,
                )?;
                let _ = made.send(Arc::clone(&renderer));
                Ok(renderer)
            });
            let _ = end.send(answer);
        });
        let renderer = renderer.recv_timeout(LIMIT);
        let mut stage = Stage {
            master: Some(pair.master),
            slave: pair.slave,
            settings: pair.settings,
            before,
            seen: Vec::new(),
            clock,
            renderer: renderer.expect("not within 5 s: the renderer"),
            ended,
        };
        stage.until("the first screen", |seen| holds(seen, seq::SYNC_END));
        stage
    }

    /// Takes in what the terminal was sent, waiting for one round at most.
    fn read(&mut self) {
        let master = self.master.as_mut().expect("the terminal has hung up");
        let ready = poll_fds(&[(master.as_raw_fd(), Interest::Read)], Some(ROUND));
        if !ready.expect("the terminal can be asked").is_empty() {
            let mut bytes = [0; 8192];
            let count = master.read(&mut bytes).expect("the terminal can be read");
            self.seen.extend_from_slice(&bytes[..count]);
        }
    }

    /// Reads and moves the clock until `done` holds for all that was written.
    fn until(&mut self, what: &str, done: impl Fn(&[u8]) -> bool) {
        for _ in 0..ROUNDS {
            if done(&self.seen) {
                return;
            }
            self.read();
            self.clock.advance(FRAME);
        }
        panic!("not within 5 s: {what}");
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        let master = self.master.as_mut().expect("the terminal has hung up");
        master
            .write_all(bytes)
            .expect("the terminal can be typed on");
    }

    /// The bytes behind the alternate screen's end, all of them: a mark is written behind them, and
    /// the terminal keeps the order.
    fn behind_the_screen(&mut self) -> Vec<u8> {
        const MARK: &[u8] = b"[the mark of the test]";
        self.slave.write_all(MARK).expect("the mark can be written");
        self.until("the mark", |seen| seen.ends_with(MARK));
        // Out again, so that a second look waits for a mark of its own.
        self.seen.truncate(self.seen.len() - MARK.len());
        let off = seq::ALT_SCREEN_OFF;
        let first = self.seen.windows(off.len()).position(|part| part == off);
        let first = first.expect("the alternate screen was never left");
        self.seen[first + off.len()..].to_vec()
    }

    /// The other end closes. The clock stands still, so no paint is due that could find it out.
    fn hang_up(&mut self) {
        drop(self.master.take());
        let answer = self.ended.recv_timeout(LIMIT);
        let answer = answer.expect("not within 5 s: the end of the interface");
        assert!(answer.is_ok(), "the interface ends with an error");
    }
}

#[test]
fn destroy_gives_the_terminal_back() {
    let _one = one_at_a_time();
    let mut stage = Stage::open();
    assert!((stage.settings)() != stage.before, "the raw mode is not on");
    for (name, on) in [
        ("the alternate screen", seq::ALT_SCREEN_ON),
        ("the hidden cursor", seq::CURSOR_HIDE),
        ("the paste", seq::PASTE_ON),
        ("the clicks", seq::MOUSE_CLICK_ON),
    ] {
        assert!(holds(&stage.seen, on), "not switched on: {name}");
    }
    for (name, on) in [("focus", seq::FOCUS_ON), ("kitty", seq::KITTY_PUSH)] {
        assert!(!holds(&stage.seen, on), "switched on: {name}");
    }

    // `Destroy` is not told to who calls `destroy`: the interface's thread stays behind, idle.
    stage.renderer.destroy();
    assert!((stage.settings)() == stage.before, "other settings");
    let behind = stage.behind_the_screen();
    assert_eq!(behind.len(), 0, "bytes behind the screen");

    stage.renderer.destroy();
    let behind = stage.behind_the_screen();
    assert_eq!(behind.len(), 0, "a second giving back");
}

#[test]
fn a_typed_letter_reaches_the_next_screen() {
    let _one = one_at_a_time();
    let mut stage = Stage::open();
    // A letter that no screen has shown yet; none of them ends a sequence that is written here.
    let unseen = b"QWVZY".iter().find(|letter| !stage.seen.contains(letter));
    let letter = *unseen.expect("every letter stands on the screen already");
    stage.type_bytes(&[letter]);
    stage.until("the typed letter", |seen| seen.contains(&letter));
    stage.hang_up();
}

#[test]
fn the_interface_ends_where_the_terminal_hangs_up() {
    let _one = one_at_a_time();
    let mut stage = Stage::open();
    assert!(stage.ended.try_recv().is_err(), "it has ended before");
    stage.hang_up();
}

#[test]
fn a_caught_panic_ends_the_screen_and_nothing_is_written_behind_it() {
    let _one = one_at_a_time();
    let mut stage = Stage::open();
    let caught = thread::spawn(|| panic::catch_unwind(|| panic!("a panic of the test")).is_err());
    assert!(caught.join().expect("the panic is caught"), "no panic");

    // Another background asks for another screen, whose write finds the alternate screen gone.
    let mut answer = None;
    for round in 0..ROUNDS {
        let color = ["#101010", "#202020"][round % 2];
        stage.renderer.set_background_color(color);
        stage.clock.advance(FRAME);
        stage.read();
        answer = stage.ended.try_recv().ok();
        if answer.is_some() {
            break;
        }
    }
    let answer = answer.expect("not within 5 s: the end of the interface");
    assert!(answer.is_ok(), "the interface ends with an error");
    assert!((stage.settings)() == stage.before, "other settings");
    let behind = stage.behind_the_screen();
    assert_eq!(behind.len(), 0, "bytes behind the screen");
}

#[test]
fn a_maker_that_fails_half_way_gives_the_settings_back() {
    let _one = one_at_a_time();
    let pair = open_pair();
    let before = (pair.settings)();
    // The raw mode is taken on the pair; the first mode is refused by a file open for reading.
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let refuses = File::open(manifest).expect("the manifest of the crate");
    let streams = options(&pair.slave);
    let config = TuiRendererConfig {
        background_color: "#000000",
        auto_focus: false,
        console_enabled: false,
        enable_mouse_movement: true,
        use_mouse: true,
        exit_on_ctrl_c: false,
        exit_signals: &[],
        target_fps: 30,
        stdin: Arc::clone(&streams.stdin),
        stdout: Arc::clone(&streams.stdout),
    };
    let made = create_tui_renderer_on(
        pair.slave.as_raw_fd(),
        refuses.as_raw_fd(),
        ColorDepth::TrueColor,
        config,
        Arc::new(FakeClock::new(0)),
        Arc::default(),
        None,
    );
    let error = made.err().expect("the maker succeeds");
    assert_eq!(
        error,
        "The terminal could not be prepared for the interface."
    );
    assert!((pair.settings)() == before, "other settings");
}
