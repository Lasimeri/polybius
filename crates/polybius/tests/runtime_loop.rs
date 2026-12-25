//! `runtime_loop`: the same scripted model server answers a turn of the chat screen's own loop
//! (`chat_agent::run_turn`, the default) and a turn on the ported runtime (`chat_runtime`, the
//! `--runtime` switch); the test prints both request bodies (sizes and the first difference)
//! and both final screens, and lists the screen rows that differ.
//!
//! The server is a plain `TcpListener` on 127.0.0.1 port 0 in a thread of the test, joined at
//! the end of each scenario under a deadline. Scratch directories (the project and HOME) live
//! under the build's temporary directory; nothing reads the user's configuration.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use polybius::chat_agent::{TurnSpec, run_turn};
use polybius::chat_approval::{ApprovalEvent, ScreenPrompter};
use polybius::chat_client::{Endpoint, ModelInfo, NetEvent, Sampling, TurnEnd};
use polybius::chat_runtime::{
    ChatRuntime, ChatRuntimeExtras, ChatRuntimeInput, build_chat_runtime_with,
};
use polybius::chat_runtime_events::RuntimeView;
use polybius::chat_session::ChatSession;
use polybius::chat_state::Conversation;
use polybius::chat_store::{RestoredItem, RestoredPart, ScreenStore};
use polybius::chat_tools::ChatTools;
use polybius::chat_view::{Frame, Ui, build};
use serde_json::{Value, json};
use zc_contracts::interfaces::session_store_port::UsageStorePort;
use zc_rt::{CancelReason, CancelToken, mailbox};
use zc_shared::runtime_env::EnvRecord;
use zc_term::grid::Grid;
use zc_term::layout::layout;
use zc_term::node::Rect;
use zc_term::paint::paint;
use zc_term::theme::Theme;
use zc_term::widgets::scroll::ScrollState;
use zc_term::widgets::textarea::TextArea;
use zc_tui::app_approval::handle_approval_key;
use zc_tui::app_model::ApprovalPrompt;
use zc_tui::app_permission::apply_approval_queue_update;
use zc_tui::app_selection_keyboard::TuiKeyEvent;

/// How long any one wait of a scenario may take.
const DEADLINE: Duration = Duration::from_secs(60);

/// The home data root's directory name (R-ROOT-1: it becomes `.polybius` in a later sweep;
/// lines added from run 10 on take it from here).
const DATA_ROOT: &str = ".polybius";

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("runtime-loop-{}", std::process::id()))
        .join(name);
    fs::create_dir_all(dir.join("home")).unwrap();
    fs::create_dir_all(dir.join("project")).unwrap();
    dir
}

/// Run 8 item 1: the roots a scenario's session writes under, every one below
/// `CARGO_TARGET_TMPDIR` (asserted). The shell snapshots live under the command output root
/// (`shell_init_snapshots_dir(output_root)`), so the output root decides them too. The session
/// database and the memory store are off unless a scenario passes its own scratch ones
/// (`with_store`, `scratch_memory`).
struct SafeRoots {
    output: String,
    temp: String,
    agents: String,
    storage: String,
    home: String,
}

fn safe_roots(base: &std::path::Path) -> SafeRoots {
    let tmp = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let made = |leaf: &str| {
        let path = base.join(leaf);
        assert!(
            path.starts_with(tmp),
            "{leaf} lies under CARGO_TARGET_TMPDIR"
        );
        fs::create_dir_all(&path).unwrap();
        path.display().to_string()
    };
    SafeRoots {
        output: made("storage/cli/exec"),
        temp: made("storage/cli/tmp"),
        agents: made("storage/cli/agents"),
        storage: made("storage"),
        home: made("home"),
    }
}

/// A screen session of `project` whose command output, shell snapshots, subagent output, storage
/// and the HOME its commands see all lie under the scenario's scratch directory (the project's
/// parent, or a scratch directory of its own when the project is not under the build's
/// temporary directory).
fn safe_session(project: &str) -> ChatSession {
    let tmp = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let base = std::path::Path::new(project)
        .parent()
        .filter(|parent| parent.starts_with(tmp))
        .map(|parent| parent.join("roots"))
        .unwrap_or_else(|| scratch("session-roots").join("roots"));
    let roots = safe_roots(&base);
    let mut env: EnvRecord = std::env::vars().collect();
    env.insert("HOME".to_string(), roots.home.clone());
    env.insert("ZCODE_STORAGE_DIR".to_string(), roots.storage.clone());
    env.insert("TMPDIR".to_string(), roots.temp.clone());
    let options = zc_adapters::exec::NodeExecutionAdapterOptions {
        output_root_dir: Some(roots.output.clone()),
        bash_output_temp_dir: Some(roots.temp.clone()),
        cwd_capture_dir: Some(roots.temp.clone()),
        process_env: Some(env),
        ..zc_adapters::exec::NodeExecutionAdapterOptions::default()
    };
    // Run 9 (R-T18-16): the ports come from the options only; no default port is built from
    // the process environment first.
    let session = ChatSession::new_with_exec_options(project, move || options.clone());
    assert_eq!(
        session.agent_output_root, roots.agents,
        "the subagent output root lies beside the scratch output root"
    );
    session
}

/// Every entry below `$HOME/.polybius` of the test process (empty when it does not exist).
fn home_entries() -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            out.push(entry.path().display().to_string());
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                walk(&entry.path(), out);
            }
        }
    }
    let mut out = Vec::new();
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        walk(&std::path::Path::new(&home).join(".polybius"), &mut out);
    }
    out.sort();
    out
}

/// Asserts at the end of a scenario that the process's HOME received nothing from it.
struct HomeGuard(Vec<String>);

impl HomeGuard {
    fn new() -> HomeGuard {
        HomeGuard(home_entries())
    }
}

impl Drop for HomeGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let after = home_entries();
        let new: Vec<&String> = after
            .iter()
            .filter(|entry| !self.0.contains(entry))
            .collect();
        assert!(new.is_empty(), "the scenario wrote into HOME: {new:?}");
    }
}

fn chunk(choice: Value) -> String {
    let body = json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion.chunk",
        "created": 1,
        "model": "m",
        "choices": [choice],
    });
    format!("data: {body}\n\n")
}

fn delta(delta: Value) -> String {
    chunk(json!({"index": 0, "delta": delta, "finish_reason": null}))
}

fn finish(reason: &str, prompt: u64, completion: u64) -> String {
    let mut out = chunk(json!({"index": 0, "delta": {}, "finish_reason": reason}));
    out.push_str(&format!(
        "data: {}\n\n",
        json!({
            "id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 1, "model": "m",
            "choices": [],
            "usage": {"prompt_tokens": prompt, "completion_tokens": completion, "total_tokens": prompt + completion},
        })
    ));
    out.push_str("data: [DONE]\n\n");
    out
}

/// One scripted answer.
#[derive(Clone)]
enum Answer {
    /// The whole body, then the connection closes.
    Full(String),
    /// The body, then the connection stays open until the client goes or the deadline.
    Hang(String),
    /// The first body, then (once the server's `release` flag is set) the second; then the
    /// connection closes.
    Paused(String, String),
}

/// The scripted server: answers the requests in order, records their bodies.
struct Server {
    base_url: String,
    bodies: Arc<Mutex<Vec<String>>>,
    handle: Option<JoinHandle<()>>,
    /// Lets a `Paused` answer go on.
    release: Arc<std::sync::atomic::AtomicBool>,
    /// The `authorization` header of each request (empty when absent).
    authorizations: Arc<Mutex<Vec<String>>>,
    /// With `release`: the server ends although answers are left.
    unused: Arc<std::sync::atomic::AtomicBool>,
}

thread_local! {
    /// The `authorization` header of the request this server thread read last.
    static LAST_AUTHORIZATION: std::cell::RefCell<String> =
        const { std::cell::RefCell::new(String::new()) };
}

fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    let header_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        data.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&data[..header_end]).to_lowercase();
    let authorization = String::from_utf8_lossy(&data[..header_end])
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("authorization")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default();
    LAST_AUTHORIZATION.with(|last| *last.borrow_mut() = authorization);
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse::<usize>().ok());
    let chunked = head.contains("transfer-encoding: chunked");
    let mut body = data[header_end..].to_vec();
    if let Some(length) = length {
        while body.len() < length {
            let n = stream.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        return Some(String::from_utf8_lossy(&body).into_owned());
    }
    if chunked {
        while !body.ends_with(b"0\r\n\r\n") {
            let n = stream.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        let mut out = Vec::new();
        let mut rest = body.as_slice();
        while let Some(line_end) = rest.windows(2).position(|w| w == b"\r\n") {
            let size = usize::from_str_radix(String::from_utf8_lossy(&rest[..line_end]).trim(), 16)
                .unwrap_or(0);
            if size == 0 {
                break;
            }
            let start = line_end + 2;
            out.extend_from_slice(&rest[start..start + size]);
            rest = &rest[start + size + 2..];
        }
        return Some(String::from_utf8_lossy(&out).into_owned());
    }
    Some(String::new())
}

fn serve(answers: Vec<Answer>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let recorded = bodies.clone();
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let released = release.clone();
    let authorizations = Arc::new(Mutex::new(Vec::new()));
    let headers = authorizations.clone();
    let unused = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_unused = unused.clone();
    let handle = std::thread::spawn(move || {
        let started = Instant::now();
        let mut answers = answers.into_iter();
        let mut open: Vec<TcpStream> = Vec::new();
        while started.elapsed() < DEADLINE {
            let (mut stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(_) => {
                    // Done once every answer went out and every hanging client left.
                    open.retain(|stream| {
                        let mut probe = [0u8; 1];
                        let _ = stream.set_nonblocking(true);
                        !matches!(stream.peek(&mut probe), Ok(0))
                    });
                    let stopped = released.load(std::sync::atomic::Ordering::SeqCst)
                        && stop_unused.load(std::sync::atomic::Ordering::SeqCst);
                    if (answers.len() == 0 || stopped) && open.is_empty() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(DEADLINE)).unwrap();
            let Some(body) = read_request(&mut stream) else {
                continue;
            };
            recorded.lock().unwrap().push(body);
            headers
                .lock()
                .unwrap()
                .push(LAST_AUTHORIZATION.with(|last| last.borrow().clone()));
            let (text, hang) = match answers.next() {
                Some(Answer::Full(text)) => (text, false),
                Some(Answer::Hang(text)) => (text, true),
                Some(Answer::Paused(first, rest)) => {
                    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(first.as_bytes());
                    let _ = stream.flush();
                    let paused = Instant::now();
                    while !released.load(std::sync::atomic::Ordering::SeqCst)
                        && paused.elapsed() < DEADLINE
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let _ = stream.write_all(rest.as_bytes());
                    let _ = stream.flush();
                    continue;
                }
                None => {
                    let _ = stream.write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                    );
                    continue;
                }
            };
            if hang {
                let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(text.as_bytes());
                let _ = stream.flush();
                open.push(stream);
            } else {
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    text.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(text.as_bytes());
                let _ = stream.flush();
            }
        }
    });
    Server {
        base_url: format!("http://127.0.0.1:{port}/v1"),
        bodies,
        handle: Some(handle),
        release,
        authorizations,
        unused,
    }
}

impl Server {
    /// Ends the server although answers are left (a path that sends fewer requests).
    fn finish_unused(self) -> Vec<String> {
        self.release
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.unused.store(true, std::sync::atomic::Ordering::SeqCst);
        self.finish()
    }

    fn finish(mut self) -> Vec<String> {
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
        self.bodies.lock().unwrap().clone()
    }
}

fn screen(chat: &Conversation, cols: u16, rows: u16) -> Vec<String> {
    screen_with(chat, cols, rows, false)
}

/// The screen with F3 (`show_reasoning`) set or not.
fn screen_with(chat: &Conversation, cols: u16, rows: u16, unfolded: bool) -> Vec<String> {
    let theme = Theme::dark();
    let composer = TextArea::new();
    let scroll = ScrollState::following();
    let ui = Ui {
        show_reasoning: unfolded,
        ..Ui::default()
    };
    let frame = Frame {
        chat,
        composer: &composer,
        scroll: &scroll,
        theme: &theme,
        ui: &ui,
        host: "127.0.0.1",
        cols,
        rows,
    };
    let tree = layout(&build(&frame), Rect::from_size(cols, rows));
    let mut grid = Grid::new(cols, rows);
    paint(&tree, &mut grid);
    grid.text_lines()
}

fn conversation() -> Conversation {
    let mut chat = Conversation::new(Some("m".to_string()), None);
    chat.apply(NetEvent::Models(Ok(vec![ModelInfo {
        id: "m".to_string(),
        llama_cpp: false,
        context_window: Some(128000),
    }])));
    chat
}

/// What the user does during the turn.
#[derive(Clone, Default)]
struct Script {
    /// Press Escape once the reply shows answer text.
    escape: bool,
    /// The keys pressed on the approval panel when it shows (one prompt).
    keys: Vec<&'static str>,
    /// Set once the reply shows answer text (a `Paused` answer goes on).
    release: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Path (A)'s request settings.
    sampling: Sampling,
    /// Path (A)'s API key.
    api_key: Option<String>,
    /// (run 3) With `escape`: Escape only once the reply shows this whole text. The scripted
    /// body arrives in pieces whose split depends on the load of the machine; pressing at the
    /// first piece let one path stop after `Counting: one, ` and the other after `two, `.
    escape_at: Option<&'static str>,
}

/// Whether Escape is due now (asked once per event; true at most once).
fn escape_due(script: &Script, chat: &Conversation, cancel: &CancelToken) -> bool {
    script.escape
        && !cancel.is_cancelled()
        && chat.active_reply().is_some_and(|reply| {
            let text = reply.text();
            !text.is_empty() && script.escape_at.is_none_or(|whole| text.contains(whole))
        })
}

/// The approval panel as the screen keeps it.
#[derive(Default)]
struct Panel {
    queue: Vec<ApprovalPrompt>,
    status: Option<String>,
    keys: Vec<&'static str>,
    /// The status texts the panel's decisions gave.
    statuses: Vec<String>,
}

impl Panel {
    fn event(&mut self, event: ApprovalEvent) {
        match event {
            ApprovalEvent::Queue(update) => apply_approval_queue_update(&mut self.queue, update),
            ApprovalEvent::Status(text) => self.status = Some(text),
        }
    }

    /// Presses the keys once a prompt and its status are shown.
    fn answer(&mut self) {
        if self.keys.is_empty() || self.queue.is_empty() || self.status.take().is_none() {
            return;
        }
        let statuses = &mut self.statuses;
        // (run 5) The keys up to the first `return` or `escape` answer this prompt; the rest
        // wait for the next one (every earlier script ends with its only `return`).
        let end = self
            .keys
            .iter()
            .position(|key| *key == "return" || *key == "escape")
            .map_or(self.keys.len(), |at| at + 1);
        for key in self.keys.drain(..end) {
            handle_approval_key(
                &TuiKeyEvent::named(key),
                &mut self.queue,
                &mut |text| statuses.push(text),
                0,
            );
        }
    }
}

/// Path (A): the screen's own loop.
fn run_screen_loop(
    dir: &std::path::Path,
    base_url: &str,
    prompt: &str,
    script: &Script,
) -> (Conversation, TurnEnd, Vec<String>) {
    let session = safe_session(dir.join("project").to_str().unwrap());
    run_screen_loop_in(session, base_url, prompt, script, conversation())
}

/// Path (A) in `session` (which may save into a scratch store), continuing `chat`.
fn run_screen_loop_in(
    session: ChatSession,
    base_url: &str,
    prompt: &str,
    script: &Script,
    mut chat: Conversation,
) -> (Conversation, TurnEnd, Vec<String>) {
    let (tx, rx) = mailbox();
    let cancel = CancelToken::new();
    let (turn, messages) = chat.begin_turn(prompt, &[]);
    let mut tools = ChatTools::new(session.clone());
    tools.set_prompter(Arc::new(ScreenPrompter::new(tx.clone(), turn, session)));
    let mut panel = Panel {
        keys: script.keys.clone(),
        ..Panel::default()
    };
    let spec = TurnSpec {
        turn,
        endpoint: Endpoint::new(base_url, script.api_key.clone()),
        model: "m".to_string(),
        sampling: script.sampling.clone(),
        live_stats: false,
        messages,
        tools,
        fetch: None,
        cancel: cancel.clone(),
        tx,
    };
    let worker = std::thread::spawn(move || run_turn(spec));
    let started = Instant::now();
    let mut end = None;
    while end.is_none() {
        assert!(started.elapsed() < DEADLINE, "path A ends in time");
        let Some(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        match event {
            NetEvent::Approval { event, .. } => panel.event(event),
            other => {
                if let NetEvent::Ended { end: ended, .. } = &other {
                    end = Some(ended.clone());
                }
                chat.apply(other);
            }
        }
        panel.answer();
        if escape_due(script, &chat, &cancel) {
            cancel.cancel(CancelReason::User);
        }
        if let Some(release) = &script.release
            && chat
                .active_reply()
                .is_some_and(|reply| !reply.text().is_empty())
        {
            release.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    worker.join().unwrap();
    while let Some(event) = rx.try_recv() {
        chat.apply(event);
    }
    (chat, end.unwrap(), panel.statuses)
}

/// Path (B): the runtime.
fn run_runtime_loop(
    dir: &std::path::Path,
    base_url: &str,
    prompt: &str,
    script: &Script,
) -> Result<(Conversation, TurnEnd, Vec<String>), String> {
    let session_id = format!("ses_runtime_loop_{}", std::process::id());
    let built = build_runtime(dir, base_url, &session_id, &ChatRuntimeExtras::default())?;
    let mut view = RuntimeView::new(&session_id, &built.1);
    let out = run_runtime_turn(&built.0, &mut view, prompt, script, conversation());
    built.0.dispose();
    Ok(out)
}

/// The runtime of a scenario's scratch project; also its project directory.
fn build_runtime(
    dir: &std::path::Path,
    base_url: &str,
    session_id: &str,
    extras: &ChatRuntimeExtras,
) -> Result<(ChatRuntime, String), String> {
    build_runtime_keyed(dir, base_url, session_id, extras, None)
}

/// [`build_runtime`] with another model.
fn build_runtime_model(
    dir: &std::path::Path,
    base_url: &str,
    session_id: &str,
    extras: &ChatRuntimeExtras,
    model: &str,
) -> Result<(ChatRuntime, String), String> {
    build_runtime_with(dir, base_url, session_id, extras, None, model)
}

/// [`build_runtime`] with an API key.
fn build_runtime_keyed(
    dir: &std::path::Path,
    base_url: &str,
    session_id: &str,
    extras: &ChatRuntimeExtras,
    api_key: Option<String>,
) -> Result<(ChatRuntime, String), String> {
    build_runtime_with(dir, base_url, session_id, extras, api_key, "m")
}

fn build_runtime_with(
    dir: &std::path::Path,
    base_url: &str,
    session_id: &str,
    extras: &ChatRuntimeExtras,
    api_key: Option<String>,
    model: &str,
) -> Result<(ChatRuntime, String), String> {
    let project = dir.join("project").display().to_string();
    let home = dir.join("home").display().to_string();
    let mut env = EnvRecord::new();
    env.insert("HOME".to_string(), home.clone());
    let session = safe_session(&project);
    // Run 6: as the screen builds it, the broker holds a screen session's grants (a fresh one
    // unless the scenario passes its own).
    let mut held;
    let extras = if extras.grants.is_some() {
        extras
    } else {
        held = extras.clone();
        held.grants = Some(session.clone());
        &held
    };
    let runtime = build_chat_runtime_with(
        &ChatRuntimeInput {
            session_id: session_id.to_string(),
            working_directory: project.clone(),
            home,
            storage_root: dir.join("storage").display().to_string(),
            base_url: base_url.to_string(),
            api_key,
            model: model.to_string(),
            env,
            // The session's own execution port, as the screen passes it (`chat.rs`).
            execution_port: session.exec.execution.clone(),
            file_system_port: Some(session.file_system.clone()),
            http_client_port: Some(session.http_client.clone()),
            bash_background_lifecycle: session.exec.bash_background.clone(),
        },
        extras,
    )?;
    Ok((runtime, project))
}

/// One prompt turn of path (B) on `runtime`, continuing `chat`.
fn run_runtime_turn(
    runtime: &ChatRuntime,
    view: &mut RuntimeView,
    prompt: &str,
    script: &Script,
    mut chat: Conversation,
) -> (Conversation, TurnEnd, Vec<String>) {
    let mut panel = Panel {
        keys: script.keys.clone(),
        ..Panel::default()
    };
    let (tx, rx) = mailbox();
    let cancel = CancelToken::new();
    let (turn, _messages) = chat.begin_turn(prompt, &[]);
    view.begin_turn();
    runtime.spawn_prompt(turn, prompt, cancel.clone(), tx);
    let started = Instant::now();
    let mut end = None;
    while end.is_none() {
        assert!(started.elapsed() < DEADLINE, "path B ends in time");
        let Some(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        match event {
            NetEvent::Session { turn, event } => {
                if std::env::var_os("RUNTIME_LOOP_EVENTS").is_some() {
                    let payload = event.payload.to_string();
                    eprintln!(
                        "event {:?} {}",
                        event.type_,
                        payload.chars().take(4000).collect::<String>()
                    );
                }
                view.apply(&mut chat, turn, &event);
            }
            NetEvent::Approval { event, .. } => panel.event(event),
            other => {
                if let NetEvent::Ended { end: ended, .. } = &other {
                    end = Some(ended.clone());
                }
                chat.apply(other);
            }
        }
        panel.answer();
        if escape_due(script, &chat, &cancel) {
            cancel.cancel(CancelReason::User);
        }
    }
    eprintln!(
        "path B status {:?}, last error {:?}",
        view.state.status, view.state.last_error
    );
    // The turn thread sends `Ended` last; anything after it is drained.
    while let Some(event) = rx.try_recv() {
        if let NetEvent::Session { turn, event } = event {
            view.apply(&mut chat, turn, &event);
        }
    }
    (chat, end.unwrap(), panel.statuses)
}

fn first_difference(a: &str, b: &str) -> String {
    let at = a
        .chars()
        .zip(b.chars())
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let from = at.saturating_sub(40);
    let cut = |s: &str| s.chars().skip(from).take(120).collect::<String>();
    format!("at char {at}:\n  A: {}\n  B: {}", cut(a), cut(b))
}

/// What one path gave.
struct Outcome {
    end: TurnEnd,
    rows: Vec<String>,
    bodies: Vec<String>,
    statuses: Vec<String>,
}

/// Runs one scenario on both paths (each in its own scratch project; `answers` builds the
/// scripted bodies for a project directory) and prints the comparison.
fn compare(
    name: &str,
    answers: impl Fn(&std::path::Path) -> Vec<Answer>,
    prompt: &str,
    script: &Script,
) -> (Outcome, Outcome) {
    let dir_a = scratch(&format!("{name}-a"));
    let server = serve(answers(&dir_a.join("project")));
    let (chat_a, end_a, statuses_a) = run_screen_loop(&dir_a, &server.base_url, prompt, script);
    let bodies_a = server.finish();

    let dir_b = scratch(&format!("{name}-b"));
    let server = serve(answers(&dir_b.join("project")));
    let outcome_b = run_runtime_loop(&dir_b, &server.base_url, prompt, script);
    let bodies_b = server.finish();
    let (chat_b, end_b, statuses_b) = match outcome_b {
        Ok(triple) => triple,
        Err(error) => panic!("scenario {name}: path B did not build: {error}"),
    };

    eprintln!("==== scenario {name}");
    eprintln!("end A {end_a:?}, end B {end_b:?}");
    eprintln!("panel statuses A {statuses_a:?}, B {statuses_b:?}");
    eprintln!(
        "requests A {}, B {}; sizes A {:?}, B {:?}",
        bodies_a.len(),
        bodies_b.len(),
        bodies_a.iter().map(String::len).collect::<Vec<_>>(),
        bodies_b.iter().map(String::len).collect::<Vec<_>>()
    );
    let keys = |body: &String| {
        serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|value| {
                value.as_object().map(|object| {
                    object
                        .iter()
                        .filter(|(key, _)| *key != "messages" && *key != "tools")
                        .map(|(key, value)| format!("{key}={value}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
            })
            .unwrap_or_default()
    };
    // Nothing of the machine's own home reaches a request (no real instruction file is read).
    if let Ok(real_home) = std::env::var("HOME")
        && !real_home.is_empty()
    {
        for body in bodies_a.iter().chain(&bodies_b) {
            assert!(
                !body.contains(&format!("{real_home}/")),
                "scenario {name}: a request names the real home directory"
            );
        }
    }
    if let (Some(a), Some(b)) = (bodies_a.first(), bodies_b.first()) {
        eprintln!("fields A: {}\nfields B: {}", keys(a), keys(b));
        eprintln!("first request, first difference {}", first_difference(a, b));
    }
    // The scratch directories differ in their last component only; the rows name them as
    // `<project>` so that a path does not count as a difference.
    let rows = |chat: &Conversation, dir: &std::path::Path| {
        let project = dir.join("project").display().to_string();
        let leaf = dir
            .file_name()
            .map(|leaf| leaf.to_string_lossy().into_owned())
            .unwrap_or_default();
        screen(chat, 100, 30)
            .into_iter()
            .map(|row| {
                row.replace(&project, "<project>")
                    .replace(&leaf, "<dir>")
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
    };
    let rows_a = rows(&chat_a, &dir_a);
    let rows_b = rows(&chat_b, &dir_b);
    let mut differing = Vec::new();
    for (index, (a, b)) in rows_a.iter().zip(&rows_b).enumerate() {
        if a != b {
            differing.push(format!("row {index}:\n  A: {a}\n  B: {b}"));
        }
    }
    eprintln!("screen A:\n{}", rows_a.join("\n"));
    eprintln!("screen B:\n{}", rows_b.join("\n"));
    eprintln!(
        "{} differing rows:\n{}",
        differing.len(),
        differing.join("\n")
    );
    (
        Outcome {
            end: end_a,
            rows: rows_a,
            bodies: bodies_a,
            statuses: statuses_a,
        },
        Outcome {
            end: end_b,
            rows: rows_b,
            bodies: bodies_b,
            statuses: statuses_b,
        },
    )
}

/// The rows a user reads in the transcript: everything above the input box.
fn transcript(outcome: &Outcome) -> String {
    outcome.rows[..20].join("\n")
}

#[test]
fn a_plain_answer_on_both_paths() {
    let _home = HomeGuard::new();
    let body = [
        delta(json!({"role": "assistant", "content": "Hello "})),
        delta(json!({"content": "there."})),
        finish("stop", 40, 3),
    ]
    .concat();
    let (a, b) = compare(
        "plain",
        |_| vec![Answer::Full(body.clone())],
        "Say hello.",
        &Script::default(),
    );
    assert_eq!([&a.end, &b.end], [&TurnEnd::Complete; 2]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (1, 1));
    assert_eq!(transcript(&a), transcript(&b));
}

#[test]
fn escape_while_the_model_answers_on_both_paths() {
    let _home = HomeGuard::new();
    let body = [
        delta(json!({"role": "assistant", "content": "Counting: one, "})),
        delta(json!({"content": "two, "})),
    ]
    .concat();
    let (a, b) = compare(
        "escape",
        |_| vec![Answer::Hang(body.clone())],
        "Count slowly.",
        &Script {
            escape: true,
            // Run 3, the flake: Escape waits for the whole body on both paths.
            escape_at: Some("Counting: one, two, "),
            ..Script::default()
        },
    );
    assert_eq!([&a.end, &b.end], [&TurnEnd::Stopped; 2]);
    assert_eq!(transcript(&a), transcript(&b));
}

fn tool_call(id: &str, name: &str, arguments: Value) -> String {
    [
        delta(json!({"role": "assistant", "tool_calls": [{"index": 0, "id": id, "type": "function", "function": {"name": name, "arguments": arguments.to_string()}}]})),
        finish("tool_calls", 50, 12),
    ]
    .concat()
}

fn answer(text: &str) -> String {
    [
        delta(json!({"role": "assistant", "content": text})),
        finish("stop", 80, 4),
    ]
    .concat()
}

#[test]
fn one_read_then_the_answer_on_both_paths() {
    let _home = HomeGuard::new();
    let (a, b) = compare(
        "read",
        |project| {
            fs::write(project.join("notes.txt"), "hello\n").unwrap();
            let file = project.join("notes.txt").display().to_string();
            vec![
                Answer::Full(tool_call("call_1", "Read", json!({"file_path": file}))),
                Answer::Full(answer("The notes say hello.")),
            ]
        },
        "What do the notes say?",
        &Script::default(),
    );
    assert_eq!([&a.end, &b.end], [&TurnEnd::Complete; 2]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (2, 2));
    assert!(b.bodies[1].contains("hello"), "the Read result goes back");
}

#[test]
fn a_write_that_asks_for_approval_granted_on_both_paths() {
    let _home = HomeGuard::new();
    let (a, b) = compare(
        "approval",
        |project| {
            let file = project.join("a.txt").display().to_string();
            vec![
                Answer::Full(tool_call(
                    "call_w",
                    "Write",
                    json!({"file_path": file, "content": "hello\n"}),
                )),
                Answer::Full(answer("Written.")),
            ]
        },
        "Write the file.",
        &Script {
            keys: vec!["up", "up", "return"],
            ..Script::default()
        },
    );
    assert_eq!([&a.end, &b.end], [&TurnEnd::Complete; 2]);
    assert_eq!(a.statuses, b.statuses);
    assert_eq!((a.bodies.len(), b.bodies.len()), (2, 2));
}

// ---- run 2: saving, tool rows, input during a turn, request settings -------------------

/// The top-level fields of a request body other than `messages` and `tools`.
fn top_fields(body: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    value
        .as_object()
        .map(|object| {
            object
                .iter()
                .filter(|(key, _)| *key != "messages" && *key != "tools")
                .map(|(key, value)| format!("{key}={value}"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_request_settings_on_both_paths() {
    let _home = HomeGuard::new();
    let cases: Vec<(&str, Sampling, Option<&str>)> = vec![
        ("none", Sampling::default(), None),
        ("key", Sampling::default(), Some("k-test")),
        (
            "temperature",
            Sampling {
                temperature: Some(0.5),
                ..Sampling::default()
            },
            None,
        ),
        (
            "top_p",
            Sampling {
                top_p: Some(0.9),
                ..Sampling::default()
            },
            None,
        ),
        (
            "max_tokens",
            Sampling {
                max_tokens: Some(1000),
                ..Sampling::default()
            },
            None,
        ),
    ];
    let mut differences = Vec::new();
    for (name, sampling, key) in cases {
        let body = || vec![Answer::Full(answer("Hi."))];
        let dir_a = scratch(&format!("settings-{name}-a"));
        let server = serve(body());
        let session = safe_session(dir_a.join("project").to_str().unwrap());
        let script = Script {
            sampling: sampling.clone(),
            api_key: key.map(str::to_string),
            ..Script::default()
        };
        let (_, end_a, _) =
            run_screen_loop_in(session, &server.base_url, "Hello.", &script, conversation());
        let auth_a = server.authorizations.lock().unwrap().clone();
        let bodies_a = server.finish();
        let dir_b = scratch(&format!("settings-{name}-b"));
        let server = serve(body());
        let extras = ChatRuntimeExtras {
            sampling: sampling.clone(),
            ..ChatRuntimeExtras::default()
        };
        let id = format!("ses_settings_{name}_{}", std::process::id());
        let (runtime, project) = build_runtime_keyed(
            &dir_b,
            &server.base_url,
            &id,
            &extras,
            key.map(str::to_string),
        )
        .unwrap();
        let mut view = RuntimeView::new(&id, &project);
        let (_, end_b, _) = run_runtime_turn(
            &runtime,
            &mut view,
            "Hello.",
            &Script::default(),
            conversation(),
        );
        runtime.dispose();
        let auth_b = server.authorizations.lock().unwrap().clone();
        let bodies_b = server.finish();
        // The same fields with the same values; their order differs (B's option map appends
        // its fields after the body's own), which JSON does not count.
        let mut fields_a = top_fields(&bodies_a[0]);
        let mut fields_b = top_fields(&bodies_b[0]);
        fields_a.sort();
        fields_b.sort();
        eprintln!(
            "{name}: A {end_a:?} {fields_a:?} auth {auth_a:?}\n{name}: B {end_b:?} {fields_b:?} auth {auth_b:?}"
        );
        // Run 9 item 4: path B sends the original's output limit always
        // (`max_completion_tokens=32000` without `--max-tokens`,
        // lanes/t18/main_request_limit_probe.ts); path A sends a limit only when the user set
        // one. So without `--max-tokens` B's fields are A's plus that one; with it both equal.
        let mut expected_b = fields_a.clone();
        if sampling.max_tokens.is_none() {
            expected_b.push("max_completion_tokens=32000".to_string());
            expected_b.sort();
        }
        if expected_b != fields_b {
            differences.push(name);
        }
        // The one difference that stays (R-T18-3): without a key A sends no header, B sends
        // the placeholder.
        let expected_b: Vec<String> = match key {
            Some(key) => vec![format!("Bearer {key}")],
            None => vec!["Bearer none".to_string()],
        };
        assert_eq!(
            auth_a,
            vec![key.map_or(String::new(), |key| format!("Bearer {key}"))]
        );
        assert_eq!(auth_b, expected_b);
    }
    // The model after `/model`: the screen builds a new runtime for it (`chat.rs`
    // `start_runtime_turn`); its requests name the new model.
    let dir_b = scratch("settings-model-b");
    let server = serve(vec![
        Answer::Full(answer("One.")),
        Answer::Full(answer("Two.")),
    ]);
    let id = format!("ses_settings_model_{}", std::process::id());
    let extras = ChatRuntimeExtras::default();
    let (runtime, project) = build_runtime(&dir_b, &server.base_url, &id, &extras).unwrap();
    assert_eq!(runtime.model(), "m");
    let mut view = RuntimeView::new(&id, &project);
    let (chat, _, _) = run_runtime_turn(
        &runtime,
        &mut view,
        "One.",
        &Script::default(),
        conversation(),
    );
    runtime.dispose();
    let (runtime, _) = build_runtime_model(&dir_b, &server.base_url, &id, &extras, "m2").unwrap();
    assert_eq!(runtime.model(), "m2");
    let mut view = RuntimeView::new(&id, &project);
    let (_, end, _) = run_runtime_turn(&runtime, &mut view, "Two.", &Script::default(), chat);
    runtime.dispose();
    let bodies = server.finish();
    let models: Vec<String> = bodies
        .iter()
        .map(|body| serde_json::from_str::<Value>(body).unwrap()["model"].to_string())
        .collect();
    eprintln!("model switch: {end:?} {models:?}");
    eprintln!("differences: {differences:?}");
    assert_eq!(models, vec!["\"m\"", "\"m2\""]);
    assert!(
        differences.is_empty(),
        "the settings differ: {differences:?}"
    );
}

#[test]
fn a_prompt_sent_while_the_model_answers_on_both_paths() {
    let _home = HomeGuard::new();
    // The first request answers with text, pauses (the second prompt is sent then), and calls
    // Read; the second answers; the third answers the second prompt.
    let answers = |project: &std::path::Path| {
        fs::write(project.join("notes.txt"), "hello\n").unwrap();
        let file = project.join("notes.txt").display().to_string();
        vec![
            Answer::Paused(
                delta(json!({"role": "assistant", "content": "Reading. "})),
                tool_call("call_q", "Read", json!({"file_path": file})),
            ),
            Answer::Full(answer("First answer.")),
            Answer::Full(answer("Second answer.")),
        ]
    };
    let marker = "Second prompt.";
    // (A) the screen's own rule: the prompt waits in the screen's queue and starts the next
    // turn after a completed one (`queue_after_turn`).
    let dir_a = scratch("queue-a");
    let server = serve(answers(&dir_a.join("project")));
    let session = safe_session(dir_a.join("project").to_str().unwrap());
    let script = Script {
        release: Some(server.release.clone()),
        ..Script::default()
    };
    let (chat_a, end_a, _) = run_screen_loop_in(
        session.clone(),
        &server.base_url,
        "First prompt.",
        &script,
        conversation(),
    );
    let mut queued = vec![marker.to_string()];
    let step = polybius::chat::queue_after_turn(&mut queued, &end_a, "");
    let polybius::chat::QueueStep::Start(next) = step else {
        panic!("path A starts the queued prompt after a completed turn");
    };
    let (chat_a, end_a2, _) =
        run_screen_loop_in(session, &server.base_url, &next, &Script::default(), chat_a);
    let auth_a = server.authorizations.lock().unwrap().clone();
    let bodies_a = server.finish();

    // (B) the runtime: `send_input` during the turn.
    let dir_b = scratch("queue-b");
    let server = serve(answers(&dir_b.join("project")));
    let session_id = format!("ses_queue_{}", std::process::id());
    let (runtime, project) = build_runtime(
        &dir_b,
        &server.base_url,
        &session_id,
        &ChatRuntimeExtras::default(),
    )
    .unwrap();
    let mut view = RuntimeView::new(&session_id, &project);
    let (tx, rx) = mailbox();
    let mut chat = conversation();
    let (turn, _) = chat.begin_turn("First prompt.", &[]);
    view.begin_turn();
    runtime.spawn_prompt(turn, "First prompt.", CancelToken::new(), tx.clone());
    let started = Instant::now();
    let mut input = None;
    let mut outcome = None;
    let mut panel_during = Vec::new();
    let mut end_b = None;
    while end_b.is_none() {
        assert!(started.elapsed() < DEADLINE, "path B ends in time");
        let Some(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        match event {
            NetEvent::Session { turn, event } => {
                view.apply(&mut chat, turn, &event);
                if !view.queued_texts().is_empty() {
                    panel_during = view.queued_texts();
                }
            }
            NetEvent::RuntimeInput {
                outcome: answer, ..
            } => {
                outcome = Some(answer);
                server
                    .release
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
            other => {
                if let NetEvent::Ended { end, .. } = &other {
                    end_b = Some(end.clone());
                }
                chat.apply(other);
            }
        }
        if input.is_none() && chat.active_reply().is_some_and(|r| !r.text().is_empty()) {
            input = Some(runtime.send_input(
                turn,
                marker,
                view.state.active_turn_id.clone(),
                CancelToken::new(),
                tx.clone(),
            ));
        }
    }
    let thread = input.expect("the prompt was sent");
    let name = thread.name().to_string();
    thread.join().unwrap();
    // Whatever the runtime does after the turn: nothing more arrives within a second.
    let quiet = Instant::now();
    let mut late = Vec::new();
    while quiet.elapsed() < Duration::from_secs(1) {
        if let Some(event) = rx.try_recv() {
            late.push(format!("{event:?}").chars().take(120).collect::<String>());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    runtime.dispose();
    let auth_b = server.authorizations.lock().unwrap().clone();
    eprintln!("authorization A {auth_a:?}, B {auth_b:?}");
    let bodies_b = server.finish_unused();

    let position = |bodies: &[String]| {
        bodies
            .iter()
            .position(|body| body.contains(marker))
            .map(|at| at + 1)
    };
    eprintln!(
        "A: ends {end_a:?} {end_a2:?}, requests {}, the second prompt first in request {:?}",
        bodies_a.len(),
        position(&bodies_a)
    );
    eprintln!(
        "B: end {end_b:?}, admission {outcome:?} (thread {name}), panel during the turn {panel_during:?}, panel after {:?}, requests {}, the second prompt first in request {:?}, late events {}",
        view.queued_texts(),
        bodies_b.len(),
        position(&bodies_b),
        late.len()
    );
    let rows_a = rows_of(&chat_a, &dir_a);
    let rows_b = rows_of(&chat, &dir_b);
    eprintln!(
        "screen A:\n{}\nscreen B:\n{}",
        rows_a.join("\n"),
        rows_b.join("\n")
    );
    assert!(name.starts_with("polybius-runtime-input-"));
    assert_eq!(end_b, Some(TurnEnd::Complete));
    assert!(matches!(
        outcome,
        Some(polybius::chat_runtime::RuntimeInputOutcome::Queued {
            queue_length: 1,
            ..
        })
    ));
    assert_eq!(
        panel_during,
        vec![marker.to_string()],
        "the queue panel during the turn"
    );
    assert_eq!((bodies_a.len(), position(&bodies_a)), (3, Some(3)));
    // The difference that stays (lanes/t18/STATUS.md): the runtime clears its queue at the
    // turn's end (`turn_complete`: `setQueuedInputs([])`) and sends the queued prompt in no
    // request; path A starts it as the next turn.
    assert_eq!((bodies_b.len(), position(&bodies_b)), (2, None));
    assert!(view.queued_texts().is_empty() && late.is_empty());
}

/// The tool calls of the newest reply: name, input and the result the model read.
fn tool_calls(chat: &Conversation, project: &str) -> Vec<String> {
    let Some(polybius::chat_state::Item::Reply(reply)) = chat
        .items
        .iter()
        .rev()
        .find(|item| matches!(item, polybius::chat_state::Item::Reply(_)))
    else {
        return Vec::new();
    };
    reply
        .parts
        .parts
        .iter()
        .filter_map(|part| match &part.kind {
            polybius::chat_parts::PartKind::Tool(call) => Some(
                format!(
                    "{} input={} result={:?}",
                    call.view.tool_name, call.input, call.result
                )
                .replace(project, "<project>"),
            ),
            _ => None,
        })
        .collect()
}

#[test]
fn tool_rows_carry_input_and_result_on_both_paths() {
    let _home = HomeGuard::new();
    let answers = |project: &std::path::Path| {
        fs::write(project.join("notes.txt"), "hello\n").unwrap();
        let file = project.join("notes.txt").display().to_string();
        vec![
            Answer::Full(tool_call("call_r", "Read", json!({"file_path": file}))),
            Answer::Full(tool_call(
                "call_b",
                "Bash",
                json!({"command": "echo hi", "description": "Say hi"}),
            )),
            Answer::Full(answer("Done.")),
        ]
    };
    let prompt = "Read the notes and say hi.";
    // Path B asks for the Bash call (the original: "High risk tools require explicit
    // approval"); path A runs `echo hi` without asking. The keys grant it where it asks.
    let script = Script {
        keys: vec!["up", "up", "return"],
        ..Script::default()
    };
    let dir_a = scratch("toolrows-a");
    let server = serve(answers(&dir_a.join("project")));
    let (chat_a, end_a, _) = run_screen_loop(&dir_a, &server.base_url, prompt, &script);
    let bodies_a = server.finish();
    let dir_b = scratch("toolrows-b");
    let server = serve(answers(&dir_b.join("project")));
    let (chat_b, end_b, _) = run_runtime_loop(&dir_b, &server.base_url, prompt, &script).unwrap();
    let bodies_b = server.finish();
    eprintln!(
        "ends {end_a:?} {end_b:?}; requests {} {}",
        bodies_a.len(),
        bodies_b.len()
    );
    let project_a = dir_a.join("project").display().to_string();
    let project_b = dir_b.join("project").display().to_string();
    let calls_a = tool_calls(&chat_a, &project_a);
    let calls_b = tool_calls(&chat_b, &project_b);
    eprintln!(
        "calls A:\n{}\ncalls B:\n{}",
        calls_a.join("\n"),
        calls_b.join("\n")
    );
    // F3 on: every row unfolded.
    let unfolded = |chat: &Conversation, dir: &std::path::Path| {
        let project = dir.join("project").display().to_string();
        screen_with(chat, 100, 40, true)
            .into_iter()
            .map(|row| row.replace(&project, "<project>").trim_end().to_string())
            .collect::<Vec<_>>()
    };
    let rows_a = unfolded(&chat_a, &dir_a);
    let rows_b = unfolded(&chat_b, &dir_b);
    for (index, (a, b)) in rows_a.iter().zip(&rows_b).enumerate() {
        if a != b {
            eprintln!("TOOLROWS row {index}:\n  A: {a}\n  B: {b}");
        }
    }
    eprintln!("rows A:\n{}", rows_a.join("\n"));
    assert_eq!([&end_a, &end_b], [&TurnEnd::Complete; 2]);
    assert_eq!(calls_a, calls_b, "the tool calls' input and result");
    assert_eq!(rows_a[..30], rows_b[..30], "the unfolded transcript");
}

/// The scenario's screen rows (100 x 30) with the scratch paths named `<project>`.
fn rows_of(chat: &Conversation, dir: &std::path::Path) -> Vec<String> {
    let project = dir.join("project").display().to_string();
    screen(chat, 100, 30)
        .into_iter()
        .map(|row| row.replace(&project, "<project>").trim_end().to_string())
        .collect()
}

/// A JSON value with the run's own identifiers, times and scratch paths replaced, for a
/// comparison of what the two paths saved.
fn neutral(value: &Value, project: &str) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let lower = key.to_lowercase();
                    let volatile = lower.ends_with("id")
                        || lower.contains("time")
                        || lower.ends_with("at")
                        || lower.ends_with("ms")
                        || lower == "created"
                        || lower == "updated"
                        || lower == "start"
                        || lower == "end";
                    let value = if volatile && !value.is_object() && !value.is_array() {
                        Value::String("<v>".to_string())
                    } else {
                        neutral(value, project)
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|v| neutral(v, project)).collect()),
        Value::String(text) => Value::String(text.replace(project, "<project>")),
        other => other.clone(),
    }
}

/// What a session saved, read back through the screen's own store: the reopened items, and per
/// message its role and part types; the task usage totals.
struct Saved {
    items: String,
    messages: Vec<String>,
    usage: Value,
}

fn saved(store: &ScreenStore, session_id: &str, project: &str) -> Saved {
    let loaded = store.load(session_id).expect("the session was saved");
    let mut items = loaded.items.clone();
    for item in &mut items {
        if let RestoredItem::Reply(reply) = item {
            for part in &mut reply.parts {
                if let RestoredPart::Tool(tool) = part {
                    tool.read_file_state = tool
                        .read_file_state
                        .as_ref()
                        .map(|state| neutral(state, project));
                }
            }
        }
    }
    let items = items
        .iter()
        .map(|item| format!("{item:?}").replace(project, "<project>"))
        .collect::<Vec<_>>()
        .join("\n");
    let port = store.sqlite();
    let id = serde_json::from_value(json!(session_id)).unwrap();
    let messages = port
        .messages(&id)
        .unwrap()
        .iter()
        .map(|message| {
            let info = serde_json::to_value(&message.info).unwrap();
            let parts = message
                .parts
                .iter()
                .map(|part| {
                    let value = serde_json::to_value(part).unwrap();
                    value["type"].as_str().unwrap_or("?").to_string()
                })
                .collect::<Vec<_>>();
            format!(
                "{} {} tokens={} [{}]",
                info["role"].as_str().unwrap_or("?"),
                info["finish"].as_str().unwrap_or("-"),
                neutral(&info["tokens"], project),
                parts.join(" ")
            )
        })
        .collect();
    let usage = port
        .query_task_usage(&serde_json::from_value(json!({"sessionID": session_id})).unwrap())
        .map(|usage| neutral(&serde_json::to_value(usage).unwrap(), project))
        .unwrap_or_else(|error| json!({"error": error.to_string()}));
    Saved {
        items,
        messages,
        usage,
    }
}

/// The Read turn of the saving scenario.
fn read_turn(project: &std::path::Path) -> Vec<Answer> {
    fs::write(project.join("notes.txt"), "hello\n").unwrap();
    let file = project.join("notes.txt").display().to_string();
    vec![
        Answer::Full(tool_call("call_1", "Read", json!({"file_path": file}))),
        Answer::Full(answer("The notes say hello.")),
    ]
}

#[test]
fn a_runtime_turn_is_saved_in_the_screens_database_as_path_a_saves_it() {
    let _home = HomeGuard::new();
    let prompt = "What do the notes say?";
    // (A) the screen's loop saving into its scratch store.
    let dir_a = scratch("saving-a");
    let project_a = dir_a.join("project").display().to_string();
    let store_a = ScreenStore::open(dir_a.join("sessions.sqlite").to_str().unwrap()).unwrap();
    let session_a = safe_session(&project_a).with_store(store_a.clone());
    let id_a = session_a.session_id.clone();
    let server = serve(read_turn(&dir_a.join("project")));
    let (_, end_a, _) = run_screen_loop_in(
        session_a,
        &server.base_url,
        prompt,
        &Script::default(),
        conversation(),
    );
    server.finish();

    // (B) the runtime saving through the same kind of store (its own connection).
    let dir_b = scratch("saving-b");
    let store_b = ScreenStore::open(dir_b.join("sessions.sqlite").to_str().unwrap()).unwrap();
    let id_b = safe_session("/").session_id;
    let server = serve(read_turn(&dir_b.join("project")));
    let extras = ChatRuntimeExtras {
        session_store: Some(store_b.sqlite()),
        ..ChatRuntimeExtras::default()
    };
    let (runtime, project_b) = build_runtime(&dir_b, &server.base_url, &id_b, &extras).unwrap();
    let mut view = RuntimeView::new(&id_b, &project_b);
    let (chat_b, end_b, _) = run_runtime_turn(
        &runtime,
        &mut view,
        prompt,
        &Script::default(),
        conversation(),
    );
    runtime.dispose();
    server.finish();
    assert_eq!([&end_a, &end_b], [&TurnEnd::Complete; 2]);

    let a = saved(&store_a, &id_a, &project_a);
    let b = saved(&store_b, &id_b, &project_b);
    eprintln!("items A: {}\nitems B: {}", a.items, b.items);
    eprintln!(
        "messages A:\n{}\nmessages B:\n{}",
        a.messages.join("\n"),
        b.messages.join("\n")
    );
    eprintln!("usage A: {}\nusage B: {}", a.usage, b.usage);
    // Run 5 (item 8b): with the embedded-search branch off on path B the listing the runtime
    // saves names Glob and Grep as path A's does; the former difference is gone.
    let listing = "(Tools: Glob, Grep, Read, Bash";
    assert!(a.items.contains(listing) && b.items.contains(listing));
    assert_eq!(a.items, b.items, "the reopened conversation");
    assert_eq!(a.messages, b.messages, "the saved messages and their parts");
    assert_eq!(a.usage, b.usage, "the usage rows");

    // The reverse proof: the runtime's session reopened by the screen (`--continue`) shows the
    // rows the runtime turn showed.
    let before = rows_of(&chat_b, &dir_b);
    let latest = store_b
        .latest_session(&project_b)
        .unwrap()
        .expect("a saved session");
    assert_eq!(latest.id.to_string(), id_b);
    let loaded = store_b.load(&latest.id.to_string()).unwrap();
    let mut chat = conversation();
    let mut session = safe_session(&project_b).with_store(store_b.clone());
    let answer = polybius::chat::reopen_session(&mut chat, &mut session, &loaded);
    eprintln!("reopen answer: {answer}");
    let after = rows_of(&chat, &dir_b);
    for (index, (x, y)) in before.iter().zip(&after).enumerate() {
        if x != y {
            eprintln!("REOPEN row {index}:\n  before: {x}\n  after:  {y}");
        }
    }
    assert_eq!(
        before[..20],
        after[..20],
        "the transcript rows after the reopen"
    );
}

// ---- run 3: queued prompt, Bash approval, search tools, reopen, model switch -----------

/// The conversation of a request: per message (other than the system ones) its role and its
/// text, the scratch project named `<project>`; tool calls by name.
fn conversation_of(body: &str, project: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    value["messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .filter(|message| message["role"] != "system")
                .map(|message| {
                    let text = match &message["content"] {
                        Value::String(text) => text.clone(),
                        Value::Array(parts) => parts
                            .iter()
                            .map(|part| part["text"].as_str().unwrap_or("[part]").to_string())
                            .collect::<Vec<_>>()
                            .join(" | "),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    let calls = message["tool_calls"]
                        .as_array()
                        .map(|calls| {
                            calls
                                .iter()
                                .map(|call| call["function"]["name"].as_str().unwrap_or("?"))
                                .collect::<Vec<_>>()
                                .join(",")
                        })
                        .unwrap_or_default();
                    format!(
                        "{}{}: {}",
                        message["role"].as_str().unwrap_or("?"),
                        if calls.is_empty() {
                            String::new()
                        } else {
                            format!("[{calls}]")
                        },
                        text.replace(project, "<project>")
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tool names a request offers.
fn tool_names(body: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    value["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_queued_prompt_runs_as_the_next_turn_on_both_paths() {
    let _home = HomeGuard::new();
    // Item 2. The original (lanes/t18/queue_probe.ts) queues the prompt and drops it at the
    // turn's end; the screen keeps it on both paths and submits it as the next turn
    // (`chat::queue_after_turn` on path A, `chat_runtime::held_after_turn` on path B).
    let answers = |project: &std::path::Path| {
        fs::write(project.join("notes.txt"), "hello\n").unwrap();
        let file = project.join("notes.txt").display().to_string();
        vec![
            Answer::Paused(
                delta(json!({"role": "assistant", "content": "Reading. "})),
                tool_call("call_q", "Read", json!({"file_path": file})),
            ),
            Answer::Full(answer("First answer.")),
            Answer::Full(answer("Second answer.")),
        ]
    };
    let marker = "Second prompt.";
    let dir_a = scratch("held-a");
    let server = serve(answers(&dir_a.join("project")));
    let session = safe_session(dir_a.join("project").to_str().unwrap());
    let script = Script {
        release: Some(server.release.clone()),
        ..Script::default()
    };
    let (chat_a, end_a, _) = run_screen_loop_in(
        session.clone(),
        &server.base_url,
        "First prompt.",
        &script,
        conversation(),
    );
    let mut queued = vec![marker.to_string()];
    let polybius::chat::QueueStep::Start(next) =
        polybius::chat::queue_after_turn(&mut queued, &end_a, "")
    else {
        panic!("path A starts the queued prompt");
    };
    let (chat_a, end_a2, _) =
        run_screen_loop_in(session, &server.base_url, &next, &Script::default(), chat_a);
    let bodies_a = server.finish();

    let dir_b = scratch("held-b");
    let server = serve(answers(&dir_b.join("project")));
    let session_id = format!("ses_held_{}", std::process::id());
    let (runtime, project) = build_runtime(
        &dir_b,
        &server.base_url,
        &session_id,
        &ChatRuntimeExtras::default(),
    )
    .unwrap();
    let mut view = RuntimeView::new(&session_id, &project);
    let (tx, rx) = mailbox();
    let mut chat = conversation();
    let (turn, _) = chat.begin_turn("First prompt.", &[]);
    view.begin_turn();
    runtime.spawn_prompt(turn, "First prompt.", CancelToken::new(), tx.clone());
    let started = Instant::now();
    let mut input = None;
    let mut held: Vec<String> = Vec::new();
    let mut end_b = None;
    while end_b.is_none() {
        assert!(started.elapsed() < DEADLINE, "path B ends in time");
        let Some(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        match event {
            NetEvent::Session { turn, event } => {
                view.apply(&mut chat, turn, &event);
            }
            NetEvent::RuntimeInput { text, outcome, .. } => {
                // chat.rs `runtime_input`: a queued prompt is held by the screen.
                if matches!(
                    outcome,
                    polybius::chat_runtime::RuntimeInputOutcome::Queued { .. }
                ) {
                    held.push(text);
                }
                server
                    .release
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
            other => {
                if let NetEvent::Ended { end, .. } = &other {
                    end_b = Some(end.clone());
                }
                chat.apply(other);
            }
        }
        if input.is_none() && chat.active_reply().is_some_and(|r| !r.text().is_empty()) {
            input = Some(runtime.send_input(
                turn,
                marker,
                view.state.active_turn_id.clone(),
                CancelToken::new(),
                tx.clone(),
            ));
        }
    }
    input.expect("the prompt was sent").join().unwrap();
    let end_b = end_b.unwrap();
    // chat.rs `after_turn`: the held prompt starts the next turn on the runtime.
    let step = polybius::chat_runtime::held_after_turn(&mut held, &end_b, "");
    let polybius::chat::QueueStep::Start(next) = step else {
        panic!("path B starts the held prompt: {step:?}");
    };
    let (chat, end_b2, _) = run_runtime_turn(&runtime, &mut view, &next, &Script::default(), chat);
    runtime.dispose();
    let bodies_b = server.finish();
    let position = |bodies: &[String]| {
        bodies
            .iter()
            .position(|body| body.contains(marker))
            .map(|at| at + 1)
    };
    let project_a = dir_a.join("project").display().to_string();
    let conv_a = conversation_of(bodies_a.last().unwrap(), &project_a);
    let conv_b = conversation_of(bodies_b.last().unwrap(), &project);
    eprintln!(
        "A: {end_a:?} {end_a2:?} requests {} marker first in {:?}\nB: {end_b:?} {end_b2:?} requests {} marker first in {:?}",
        bodies_a.len(),
        position(&bodies_a),
        bodies_b.len(),
        position(&bodies_b)
    );
    eprintln!(
        "last request A:\n{}\nlast request B:\n{}",
        conv_a.join("\n"),
        conv_b.join("\n")
    );
    let rows_a = rows_of(&chat_a, &dir_a);
    let rows_b = rows_of(&chat, &dir_b);
    for (index, (a, b)) in rows_a.iter().zip(&rows_b).enumerate() {
        if a != b {
            eprintln!("HELD row {index}:\n  A: {a}\n  B: {b}");
        }
    }
    assert_eq!([&end_a2, &end_b2], [&TurnEnd::Complete; 2]);
    assert_eq!((bodies_a.len(), position(&bodies_a)), (3, Some(3)));
    assert_eq!((bodies_b.len(), position(&bodies_b)), (3, Some(3)));
    assert!(held.is_empty());
    assert!(rows_b.iter().any(|row| row.contains("Second answer.")));
}

#[test]
fn a_read_only_command_runs_and_a_removal_asks_on_both_paths() {
    let _home = HomeGuard::new();
    // Item 3. The original in build mode (lanes/t18/bash_permission_probe.ts): `echo hi` runs
    // without a question, `rm -f x.txt` asks ("High risk tools require explicit approval",
    // `mode.build.highRisk`).
    let mut seen = Vec::new();
    for (name, command, asks) in [("echo", "echo hi", false), ("rm", "rm -f x.txt", true)] {
        let (a, b) = compare(
            &format!("bash-{name}"),
            |_| {
                vec![
                    Answer::Full(tool_call(
                        "call_b",
                        "Bash",
                        json!({"command": command, "description": "Run it"}),
                    )),
                    Answer::Full(answer("Done.")),
                ]
            },
            "Run it.",
            &Script {
                keys: vec!["up", "up", "return"],
                ..Script::default()
            },
        );
        eprintln!("{command}: statuses A {:?}, B {:?}", a.statuses, b.statuses);
        assert_eq!([&a.end, &b.end], [&TurnEnd::Complete; 2]);
        assert_eq!(a.statuses, b.statuses, "{command}: the approval panel");
        assert_eq!(!a.statuses.is_empty(), asks, "{command}: asked");
        seen.push((command, a.statuses.len()));
    }
    eprintln!("asked: {seen:?}");
}

#[test]
fn the_offered_tools_on_both_paths() {
    let _home = HomeGuard::new();
    // Item 4, run 5 (item 8b): the original selects Glob and Grep only with its embedded-search
    // branch off (core/src/embedded-search/capability.ts `ENABLE_EMBEDDED_SEARCH_BRANCH`). Path
    // A runs the branch off by the project's decision; path B sets the runtime configuration's
    // `embedded_search_branch_enabled = Some(false)` (commit 1131463). Both offer the same tools.
    let (a, b) = compare(
        "tools",
        |_| vec![Answer::Full(answer("Hi."))],
        "Hello.",
        &Script::default(),
    );
    let tools_a = tool_names(&a.bodies[0]);
    let tools_b = tool_names(&b.bodies[0]);
    eprintln!("tools A {tools_a:?}\ntools B {tools_b:?}");
    assert!(tools_a.iter().any(|name| name == "Glob") && tools_a.iter().any(|name| name == "Grep"));
    assert!(tools_b.iter().any(|name| name == "Glob") && tools_b.iter().any(|name| name == "Grep"));
    // Run 5 pinned eleven more tools on B (the workflow tools and ListModels). Run 6 closed it:
    // path B sets the original's own gate `dynamic_workflow_enabled = Some(false)` (the CLI's
    // default; `lanes/t18/workflow_gate_probe.ts`: false drops exactly these eleven).
    assert_eq!(tools_b, tools_a, "the same tools in the same order");
    eprintln!("{} tools: {}", tools_a.len(), tools_a.join(","));
}

#[test]
fn a_reopened_session_continues_on_the_runtime_as_on_path_a() {
    let _home = HomeGuard::new();
    // Item 5: turn 1, the screen closed, the session reopened (`--continue`), turn 2: the
    // request of turn 2 carries turn 1's conversation; both paths compared.
    let turn_1 = || vec![Answer::Full(answer("First answer."))];
    let turn_2 = || vec![Answer::Full(answer("Second answer."))];

    // (A) the screen's loop saving into its store, reopened by the screen.
    let dir_a = scratch("reopen-a");
    let project_a = dir_a.join("project").display().to_string();
    let store_a = ScreenStore::open(dir_a.join("sessions.sqlite").to_str().unwrap()).unwrap();
    let session_a = safe_session(&project_a).with_store(store_a.clone());
    let id_a = session_a.session_id.clone();
    let server = serve(turn_1());
    run_screen_loop_in(
        session_a,
        &server.base_url,
        "First prompt.",
        &Script::default(),
        conversation(),
    );
    server.finish();
    let loaded = store_a.load(&id_a).unwrap();
    let mut chat = conversation();
    let mut session = safe_session(&project_a).with_store(store_a.clone());
    polybius::chat::reopen_session(&mut chat, &mut session, &loaded);
    let server = serve(turn_2());
    let (_, end_a, _) = run_screen_loop_in(
        session,
        &server.base_url,
        "Second prompt.",
        &Script::default(),
        chat,
    );
    let bodies_a = server.finish();

    // (B) the runtime saving into its store; a second runtime for the same session with
    // `resume` (chat.rs: a session with saved messages).
    let dir_b = scratch("reopen-b");
    let store_b = ScreenStore::open(dir_b.join("sessions.sqlite").to_str().unwrap()).unwrap();
    let id_b = safe_session("/").session_id;
    let extras = ChatRuntimeExtras {
        session_store: Some(store_b.sqlite()),
        ..ChatRuntimeExtras::default()
    };
    let server = serve(turn_1());
    let (runtime, project_b) = build_runtime(&dir_b, &server.base_url, &id_b, &extras).unwrap();
    let mut view = RuntimeView::new(&id_b, &project_b);
    run_runtime_turn(
        &runtime,
        &mut view,
        "First prompt.",
        &Script::default(),
        conversation(),
    );
    runtime.dispose();
    drop(runtime);
    server.finish();
    let loaded = store_b.load(&id_b).unwrap();
    let mut chat = conversation();
    let mut session = safe_session(&project_b).with_store(store_b.clone());
    polybius::chat::reopen_session(&mut chat, &mut session, &loaded);
    let server = serve(turn_2());
    let extras = ChatRuntimeExtras {
        session_store: Some(store_b.sqlite()),
        resume: true,
        ..ChatRuntimeExtras::default()
    };
    let (runtime, _) = build_runtime(&dir_b, &server.base_url, &id_b, &extras).unwrap();
    let mut view = RuntimeView::new(&id_b, &project_b);
    let (_, end_b, _) = run_runtime_turn(
        &runtime,
        &mut view,
        "Second prompt.",
        &Script::default(),
        chat,
    );
    runtime.dispose();
    let bodies_b = server.finish();
    let conv_a = conversation_of(&bodies_a[0], &project_a);
    let conv_b = conversation_of(&bodies_b[0], &project_b);
    eprintln!(
        "reopen: ends {end_a:?} {end_b:?}\nrequest A:\n{}\nrequest B:\n{}",
        conv_a.join("\n"),
        conv_b.join("\n")
    );
    for (index, (a, b)) in conv_a.iter().zip(&conv_b).enumerate() {
        if a != b {
            eprintln!("REOPEN message {index}:\n  A: {a}\n  B: {b}");
        }
    }
    assert_eq!([&end_a, &end_b], [&TurnEnd::Complete; 2]);
    for conv in [&conv_a, &conv_b] {
        let first = conv.iter().position(|m| m.ends_with("First prompt."));
        let answer = conv.iter().position(|m| m == "assistant: First answer.");
        let second = conv.iter().position(|m| m.ends_with("Second prompt."));
        assert!(
            first < answer && answer < second && first.is_some(),
            "turn 1 then turn 2 in {conv:?}"
        );
    }
    // Run 5 (item 8c, R-T18-8 settled by commit 1131463's ruling): the agent listing reaches
    // the request after the reopen on both paths, in the role each path sends it: path A as a
    // user `<system-reminder>` message, path B as a system message (the screen's model rule
    // declares `supportsMidConversationSystem: true`). The comparison above leaves out system
    // messages, so the listing is looked up in the whole request.
    let listings = |body: &str| -> Vec<(String, String)> {
        let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        value["messages"]
            .as_array()
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| {
                        let text = match &message["content"] {
                            Value::String(text) => text.clone(),
                            Value::Array(parts) => parts
                                .iter()
                                .filter_map(|part| part["text"].as_str())
                                .collect::<Vec<_>>()
                                .join("\n"),
                            _ => String::new(),
                        };
                        text.contains("Available agent types")
                            .then(|| (message["role"].as_str().unwrap_or("?").to_string(), text))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let (listing_a, listing_b) = (listings(&bodies_a[0]), listings(&bodies_b[0]));
    for (path, listing) in [("A", &listing_a), ("B", &listing_b)] {
        for (role, text) in listing {
            eprintln!("listing {path} ({role}):\n{text}");
        }
    }
    assert_eq!(listing_a.len(), 1, "path A: one agent listing");
    assert_eq!(listing_b.len(), 1, "path B: one agent listing");
    assert_eq!(listing_a[0].0, "user");
    // Run 8 item 4: with the original's default `supportsMidConversationSystem: false` the
    // runtime sends the listing as a user message too (it was `system` before).
    assert_eq!(listing_b[0].0, "user");
    let explore = |text: &str| {
        text.lines()
            .find(|line| line.contains("(Tools:"))
            .map(str::to_string)
    };
    assert_eq!(
        explore(&listing_a[0].1),
        explore(&listing_b[0].1),
        "the listing's tool line"
    );
    let plain = |conv: &[String]| {
        conv.iter()
            .filter(|m| !m.starts_with("user: <system-reminder>"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        plain(&conv_a),
        plain(&conv_b),
        "the conversation of the request after the reopen, reminders aside"
    );
}

#[test]
fn a_model_switch_keeps_the_history_on_the_runtime() {
    let _home = HomeGuard::new();
    // Item 6. The original (lanes/t18/model_switch_probe.ts): `setModel` to a second model of
    // the provider with the reasoning level the model rule declares; turn 2 goes to the second
    // model with turn 1's messages. Without a level `setModel` is refused.
    let dir_b = scratch("switch-b");
    let server = serve(vec![
        Answer::Full(answer("One.")),
        Answer::Full(answer("Two.")),
    ]);
    let id = format!("ses_switch_{}", std::process::id());
    let extras = ChatRuntimeExtras {
        models: vec!["m".to_string(), "m2".to_string()],
        ..ChatRuntimeExtras::default()
    };
    let (mut runtime, project) = build_runtime(&dir_b, &server.base_url, &id, &extras).unwrap();
    let mut view = RuntimeView::new(&id, &project);
    let (chat, end_1, _) = run_runtime_turn(
        &runtime,
        &mut view,
        "One.",
        &Script::default(),
        conversation(),
    );
    let refused = runtime.set_model("m3");
    runtime.set_model("m2").unwrap();
    assert_eq!(runtime.model(), "m2");
    let (_, end_2, _) = run_runtime_turn(&runtime, &mut view, "Two.", &Script::default(), chat);
    runtime.dispose();
    let bodies = server.finish();
    let models: Vec<String> = bodies
        .iter()
        .map(|body| serde_json::from_str::<Value>(body).unwrap()["model"].to_string())
        .collect();
    let conv = conversation_of(&bodies[1], &project);
    eprintln!(
        "switch: {end_1:?} {end_2:?} models {models:?} refused {refused:?}\nrequest 2:\n{}",
        conv.join("\n")
    );
    assert!(refused.is_err(), "a model the provider does not list");
    assert_eq!([&end_1, &end_2], [&TurnEnd::Complete; 2]);
    assert_eq!(models, vec!["\"m\"", "\"m2\""]);
    assert!(
        conv.iter().any(|m| m == "assistant: One."),
        "turn 1 in request 2"
    );
}

/// Run 4, path (A) on a configured endpoint and model (`Endpoint::configured`, as
/// `chat::configure_options` binds them); no approval is expected.
fn run_screen_turn_at(
    session: ChatSession,
    endpoint: Endpoint,
    model: &str,
    prompt: &str,
    with_prefix: bool,
) -> (Conversation, TurnEnd) {
    let (tx, rx) = mailbox();
    let mut chat = conversation();
    let tools = ChatTools::new(session.clone());
    // `with_prefix`: the context prefix the screen's `start_turn` sends (`chat::turn_prefix`:
    // instructions, the agent and skill listings).
    let prefix = if with_prefix {
        polybius::chat::turn_prefix(&chat, None, &session, model, tools.names())
    } else {
        Vec::new()
    };
    let (turn, messages) = chat.begin_turn(prompt, &prefix);
    let mut tools = tools;
    tools.set_prefix_len(prefix.len());
    let spec = TurnSpec {
        turn,
        endpoint,
        model: model.to_string(),
        sampling: Sampling::default(),
        live_stats: false,
        messages,
        tools,
        fetch: None,
        cancel: CancelToken::new(),
        tx,
    };
    let worker = std::thread::spawn(move || run_turn(spec));
    let started = Instant::now();
    let mut end = None;
    while end.is_none() {
        assert!(started.elapsed() < DEADLINE, "path A ends in time");
        let Some(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        if let NetEvent::Ended { end: ended, .. } = &event {
            end = Some(ended.clone());
        }
        if !matches!(event, NetEvent::Approval { .. }) {
            chat.apply(event);
        }
    }
    worker.join().unwrap();
    (chat, end.unwrap())
}

/// Run 4 item 1: a scratch HOME whose user file declares a provider (the scripted server,
/// key `k-test`) with two models and selects `local/m1`; the project's `zcode.json` overrides
/// one key (`model` -> `local/m2`). Both paths send their request to the declared endpoint
/// with the declared key and the project's model. Path B reads the same sources
/// (`configure_extras`: the user file, the project files, the `ZCODE_*` variables).
#[test]
fn a_declared_provider_and_model_on_both_paths() {
    let _home = HomeGuard::new();
    use polybius::chat_config::{ScreenConfig, ScreenConfigInputs};
    let mut outcomes = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("configured-{path}"));
        let server = serve(vec![Answer::Full(answer("Configured."))]);
        let authorizations = server.authorizations.clone();
        let home = dir.join("home");
        let project = dir.join("project");
        fs::create_dir_all(project.join(".git")).unwrap();
        let user = home.join(".polybius/cli/config.json");
        fs::create_dir_all(user.parent().unwrap()).unwrap();
        let declared = json!({
            "provider": {"local": {
                "kind": "openai-compatible",
                "options": {"baseURL": server.base_url, "apiKey": "k-test"},
                "models": {
                    "m1": {"limit": {"context": 32768, "output": 4096}},
                    "m2": {"limit": {"context": 16384, "output": 2048}}
                }
            }},
            "model": "local/m1"
        });
        fs::write(&user, declared.to_string()).unwrap();
        fs::write(project.join("zcode.json"), r#"{"model":"local/m2"}"#).unwrap();
        let env = vec![("HOME".to_string(), home.display().to_string())];
        let config = ScreenConfig::load(&ScreenConfigInputs {
            home: home.display().to_string(),
            working_directory: project.display().to_string(),
            env: env.clone(),
            ..ScreenConfigInputs::default()
        });
        let endpoint = config
            .endpoint()
            .cloned()
            .unwrap_or_else(|| panic!("a configured endpoint: {:?}", config.notices()));
        let model = endpoint.model_id.clone().unwrap_or_default();
        // Measured (run 4): the screen's configuration selects `m1` although the project file
        // names `local/m2` (the user file's `model` reaches the selection through the legacy
        // import of the personal layer; the project's `model` is a key of the runtime
        // configuration only). Not pinned against the original yet (lanes/t18/STATUS.md);
        // both paths must send the model the screen's configuration decided.
        eprintln!(
            "selected model {model}; `model` key sources {:?}",
            config.key_sources(&["model"])
        );
        assert_eq!(model, "m1");
        let screen_endpoint = Endpoint::configured(&endpoint);
        let end = if path == "a" {
            let session = safe_session(project.to_str().unwrap());
            run_screen_turn_at(session, screen_endpoint, &model, "Which model?", false).1
        } else {
            let mut extras = ChatRuntimeExtras::default();
            polybius::chat_runtime::configure_extras(
                &mut extras,
                &config,
                &screen_endpoint,
                &model,
                env,
            );
            assert_eq!(extras.context_window, Some(32768));
            let session_id = format!("ses_configured_{}", std::process::id());
            let (runtime, _) = build_runtime_with(
                &dir,
                &endpoint.base_url,
                &session_id,
                &extras,
                endpoint.api_key.clone(),
                &model,
            )
            .unwrap();
            let mut view = RuntimeView::new(&session_id, project.to_str().unwrap());
            let out = run_runtime_turn(
                &runtime,
                &mut view,
                "Which model?",
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            out.1
        };
        let bodies = server.finish();
        let auth = authorizations.lock().unwrap().clone();
        outcomes.push((end, bodies, auth));
    }
    for (index, (end, bodies, auth)) in outcomes.iter().enumerate() {
        let path = ["A", "B"][index];
        eprintln!("path {path}: end {end:?}, requests {}", bodies.len());
        if let Some(body) = bodies.first() {
            eprintln!("path {path} fields: {:?}", top_fields(body));
        }
        assert_eq!(end, &TurnEnd::Complete, "path {path}");
        assert_eq!(
            bodies.len(),
            1,
            "path {path}: one request to the declared endpoint"
        );
        let body: Value = serde_json::from_str(&bodies[0]).unwrap();
        assert_eq!(body["model"], "m1", "path {path}: the declared model");
        assert_eq!(
            auth,
            &["Bearer k-test".to_string()],
            "path {path}: the declared key"
        );
    }
    // The configured model's option maps reach both requests (reasoning fields, output budget).
    assert_eq!(
        top_fields(&outcomes[0].1[0]),
        top_fields(&outcomes[1].1[0]),
        "the request fields besides messages and tools"
    );
}

/// Waits for the `CompactionEvent::Ended` of a compact command on `rx`, applying every event
/// (`view`: path B's session events); returns the answer and the end.
fn drain_compaction(
    rx: &zc_rt::Mailbox<NetEvent>,
    chat: &mut Conversation,
    mut view: Option<&mut RuntimeView>,
) -> (Option<String>, TurnEnd) {
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < DEADLINE, "the compaction ends in time");
        let Some(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        match event {
            NetEvent::Session { turn, event } => {
                if let Some(view) = view.as_deref_mut() {
                    view.apply(chat, turn, &event);
                }
            }
            NetEvent::Compaction(polybius::chat_client::CompactionEvent::Ended {
                answer,
                notice,
                end,
            }) => {
                let out = (answer.clone(), end.clone());
                chat.apply(NetEvent::Compaction(
                    polybius::chat_client::CompactionEvent::Ended {
                        answer,
                        notice,
                        end,
                    },
                ));
                return out;
            }
            NetEvent::Approval { .. } => {}
            other => {
                chat.apply(other);
            }
        }
    }
}

/// The role and text of every message of a request body.
fn request_messages(body: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    value["messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .map(|message| {
                    let content = match &message["content"] {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    format!(
                        "{}: {}",
                        message["role"].as_str().unwrap_or(""),
                        content.chars().take(300).collect::<String>()
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Run 4 item 2: a turn, `/compact keep it short`, a second turn, on both paths with the same
/// scripted answers. The compaction request is the second request; the third request carries
/// the summary in place of turn 1. Every difference of the requests is printed with both texts
/// (lanes/t18/STATUS.md lists them).
#[test]
fn compact_then_a_turn_on_both_paths() {
    let _home = HomeGuard::new();
    let answers = || {
        vec![
            Answer::Full(answer("One.")),
            Answer::Full(answer(
                "<summary>The user asked for one; it was given.</summary>",
            )),
            Answer::Full(answer("Two.")),
        ]
    };
    let line = "/compact keep it short";
    // Path A.
    let dir_a = scratch("compact-a");
    let server = serve(answers());
    let project_a = dir_a.join("project").display().to_string();
    let session = safe_session(&project_a);
    let (chat, end, _) = run_screen_loop_in(
        session.clone(),
        &server.base_url,
        "Say one.",
        &Script::default(),
        conversation(),
    );
    assert_eq!(end, TurnEnd::Complete);
    let mut chat_a = chat;
    let command = polybius::chat::begin_compact_command(line, &mut chat_a, &[]).unwrap();
    let (tx, rx) = mailbox();
    let mut tools = ChatTools::new(session.clone());
    tools.set_prefix_len(command.prefix_len);
    let spec = TurnSpec {
        turn: chat_a.turn,
        endpoint: Endpoint::new(&server.base_url, None),
        model: "m".to_string(),
        sampling: Sampling::default(),
        live_stats: false,
        messages: command.messages.clone(),
        tools,
        fetch: None,
        cancel: CancelToken::new(),
        tx,
    };
    polybius::chat_agent::spawn_compact_command(spec, command.line, command.instructions);
    let (answer_a, end_a) = drain_compaction(&rx, &mut chat_a, None);
    let (chat_a, end2_a, _) = run_screen_loop_in(
        session,
        &server.base_url,
        "Say two.",
        &Script::default(),
        chat_a,
    );
    let bodies_a = server.finish();

    // Path B.
    let dir_b = scratch("compact-b");
    let server = serve(answers());
    let session_id = format!("ses_compact_{}", std::process::id());
    let (runtime, project_b) = build_runtime(
        &dir_b,
        &server.base_url,
        &session_id,
        &ChatRuntimeExtras::default(),
    )
    .unwrap();
    let mut view = RuntimeView::new(&session_id, &project_b);
    let (mut chat_b, end, _) = run_runtime_turn(
        &runtime,
        &mut view,
        "Say one.",
        &Script::default(),
        conversation(),
    );
    assert_eq!(end, TurnEnd::Complete);
    chat_b.begin_compaction("/compact keep it short");
    view.begin_turn();
    let (tx, rx) = mailbox();
    runtime.spawn_compact(chat_b.turn, line, CancelToken::new(), tx);
    let (answer_b, end_b) = drain_compaction(&rx, &mut chat_b, Some(&mut view));
    let (chat_b, end2_b, _) =
        run_runtime_turn(&runtime, &mut view, "Say two.", &Script::default(), chat_b);
    runtime.dispose();
    let bodies_b = server.finish();

    eprintln!("compaction A {answer_a:?} {end_a:?}; B {answer_b:?} {end_b:?}");
    for (index, (a, b)) in bodies_a.iter().zip(&bodies_b).enumerate() {
        let (a, b) = (request_messages(a), request_messages(b));
        eprintln!("request {} A ({} messages):", index + 1, a.len());
        for message in &a {
            eprintln!("  {message}");
        }
        eprintln!("request {} B ({} messages):", index + 1, b.len());
        for message in &b {
            eprintln!("  {message}");
        }
    }
    let rows = |chat: &Conversation, project: &str| {
        screen(chat, 100, 30)
            .into_iter()
            .map(|row| row.replace(project, "<project>").trim_end().to_string())
            .collect::<Vec<_>>()
    };
    eprintln!("screen A:\n{}", rows(&chat_a, &project_a).join("\n"));
    eprintln!("screen B:\n{}", rows(&chat_b, &project_b).join("\n"));
    assert_eq!(
        (end_a.clone(), end_b.clone()),
        (TurnEnd::Complete, TurnEnd::Complete)
    );
    assert_eq!((end2_a, end2_b), (TurnEnd::Complete, TurnEnd::Complete));
    assert_eq!((bodies_a.len(), bodies_b.len()), (3, 3));
    for (path, bodies) in [("A", &bodies_a), ("B", &bodies_b)] {
        let third = request_messages(&bodies[2]).join("\n");
        assert!(
            third.contains("The user asked for one; it was given."),
            "path {path}: the third request carries the summary"
        );
        assert!(
            !third.contains("assistant: One."),
            "path {path}: turn 1's answer is replaced by the summary"
        );
    }
    assert_eq!(answer_a, answer_b, "the command's answer line");
}

/// The stand-in stdio MCP server of `tests/approval.rs` (R26), reduced to `echo` (POSIX sh;
/// argument `<log>`): `initialize`, `tools/list`, `tools/call`, `ping`.
const MCP_STAND_IN: &str = r#"log="$1"
note() { printf '%s\t%s\n' "$$" "$1" >> "$log"; }
send() { printf '%s\n' "$1"; }
note "spawn"
while IFS= read -r line; do
  note "recv $line"
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\)}$/\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  result() { send '{"jsonrpc":"2.0","id":'"$id"',"result":'"$1"'}'; }
  case "$method" in
    initialize) result '{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"stand-in","version":"0.0.1"}}' ;;
    tools/list) result '{"tools":[{"name":"echo","description":"Echoes the text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}},"annotations":{"readOnlyHint":true}}]}' ;;
    tools/call)
      text=$(printf '%s' "$line" | sed -n 's/.*"arguments":{"text":"\([^"]*\)".*/\1/p')
      result '{"content":[{"type":"text","text":"echo: '"$text"'"}]}' ;;
    ping) result '{}' ;;
  esac
done
"#;

/// Run 8 item 3: the saved tool part of the first tool call of a session (its JSON with the
/// volatile fields and the project path neutralised), read through the store's session port.
fn saved_tool_row(store: &ScreenStore, session_id: &str, project: &str) -> Value {
    let port = store.sqlite();
    let id = serde_json::from_value(json!(session_id)).unwrap();
    let messages = port.messages(&id).expect("the session was saved");
    for message in &messages {
        for part in &message.parts {
            let value = serde_json::to_value(part).unwrap();
            if value["type"] == "tool" {
                let mut state = value.get("state").cloned().unwrap_or(Value::Null);
                if !state.is_object() {
                    state = value.clone();
                }
                // The first field of that name anywhere in the part (the display and the
                // serialization sit in the state's metadata).
                fn find<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
                    match value {
                        Value::Object(map) => map
                            .get(key)
                            .or_else(|| map.values().find_map(|inner| find(inner, key))),
                        Value::Array(items) => items.iter().find_map(|inner| find(inner, key)),
                        _ => None,
                    }
                }
                let pick = |key: &str| {
                    state
                        .get(key)
                        .or_else(|| find(&value, key))
                        .map(|field| neutral(field, project))
                        .unwrap_or(Value::Null)
                };
                return json!({
                    "tool": value.get("tool").cloned().unwrap_or(Value::Null),
                    "status": pick("status"),
                    "input": pick("input"),
                    "output": pick("output"),
                    "display": pick("display"),
                    "serialization": pick("serialization"),
                });
            }
        }
    }
    Value::Null
}

/// Run 4 item 4: the user file of a scratch HOME declares the stand-in as server `standin`;
/// the session starts it as path A does (`ChatSession::start_mcp_from`); the model calls
/// `mcp__standin__echo` once and the server's text goes back to it, on both paths.
#[test]
fn one_mcp_tool_call_on_both_paths() {
    let _home = HomeGuard::new();
    let answers = || {
        vec![
            Answer::Full(tool_call(
                "call_e",
                "mcp__standin__echo",
                json!({"text": "hello"}),
            )),
            Answer::Full(answer("Echoed.")),
        ]
    };
    let mut results = Vec::new();
    let mut asks = Vec::new();
    let mut rows: Vec<Value> = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("mcp-{path}"));
        let home = dir.join("home");
        let project = dir.join("project");
        fs::create_dir_all(home.join(".polybius/cli")).unwrap();
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::write(dir.join("server.sh"), MCP_STAND_IN).unwrap();
        let log = dir.join("server.log");
        fs::write(&log, "").unwrap();
        let declared = json!({"mcp": {"servers": {"standin": {
            "command": "sh",
            "args": [dir.join("server.sh").display().to_string(), log.display().to_string()]
        }}}});
        fs::write(home.join(".polybius/cli/config.json"), declared.to_string()).unwrap();
        let env: EnvRecord = std::env::vars()
            .filter(|(key, _)| key == "PATH")
            .chain([("HOME".to_string(), home.display().to_string())])
            .collect();
        let options = polybius::chat::parse_args(&[], |_| None).unwrap();
        let config =
            polybius::chat_config::ScreenConfig::load(&polybius::chat::screen_config_inputs(
                &options,
                &home.display().to_string(),
                project.to_str().unwrap(),
                env.clone().into_iter().collect(),
            ));
        // Run 8 item 3: each path saves into a scratch database, so the saved MCP tool row
        // (its `display` and `serialization` fields included) is compared below.
        let store = ScreenStore::open(dir.join("sessions.sqlite").to_str().unwrap()).unwrap();
        let mut session = safe_session(project.to_str().unwrap()).with_store(store.clone());
        assert_eq!(
            session.start_mcp_from(Arc::new(config), env),
            Vec::<String>::new()
        );
        let mcp = session.mcp.clone().expect("MCP is on");
        let saved_id = if path == "a" {
            session.session_id.clone()
        } else {
            format!("ses_mcp_{}", std::process::id())
        };
        // An approval, when one is asked, is granted as in the Write scenario.
        let approve = Script {
            keys: vec!["up", "up", "return"],
            ..Script::default()
        };
        let server = serve(answers());
        let (chat, end, asked) = if path == "a" {
            let (chat, end, asked) = run_screen_loop_in(
                session,
                &server.base_url,
                "Echo hello.",
                &approve,
                conversation(),
            );
            (chat, end, asked)
        } else {
            let extras = ChatRuntimeExtras {
                mcp: Some(mcp.clone()),
                session_store: Some(store.sqlite()),
                ..ChatRuntimeExtras::default()
            };
            let id = saved_id.clone();
            let (runtime, project) = build_runtime(&dir, &server.base_url, &id, &extras).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let (chat, end, asked) =
                run_runtime_turn(&runtime, &mut view, "Echo hello.", &approve, conversation());
            runtime.dispose();
            (chat, end, asked)
        };
        mcp.shut_down();
        let bodies = server.finish();
        // Run 5 item 6: the approval panel's statuses of each path (empty: not asked).
        eprintln!("path {path}: approval statuses {asked:?}");
        asks.push(asked);
        let row = saved_tool_row(&store, &saved_id, &project.display().to_string());
        eprintln!("path {path}: saved MCP tool row {row}");
        rows.push(row);
        results.push((
            chat,
            end,
            bodies,
            fs::read_to_string(&log).unwrap_or_default(),
        ));
    }
    assert_eq!(asks[0], asks[1], "both paths ask the same for the MCP call");
    assert!(
        rows[0]["display"].is_object(),
        "path A: the saved MCP row has a display"
    );
    assert!(
        rows[0]["serialization"].is_object(),
        "path A: the saved MCP row has a serialization"
    );
    assert_eq!(
        rows[0]["display"], rows[1]["display"],
        "the saved MCP row's display"
    );
    assert_eq!(
        rows[0]["serialization"], rows[1]["serialization"],
        "the saved MCP row's serialization"
    );
    assert_eq!(rows[0], rows[1], "the saved MCP tool row");
    for (index, (chat, end, bodies, log)) in results.iter().enumerate() {
        let path = ["A", "B"][index];
        eprintln!("path {path}: end {end:?}, requests {}", bodies.len());
        eprintln!("screen {path}:\n{}", screen(chat, 100, 30).join("\n"));
        assert_eq!(end, &TurnEnd::Complete, "path {path}");
        assert_eq!(bodies.len(), 2, "path {path}: two requests");
        assert!(
            bodies[0].contains("mcp__standin__echo"),
            "path {path}: the MCP tool is offered"
        );
        assert!(
            log.contains("tools/call"),
            "path {path}: the stand-in got the call"
        );
        let second: Value = serde_json::from_str(&bodies[1]).unwrap();
        let result = second["messages"]
            .as_array()
            .and_then(|messages| messages.iter().find(|message| message["role"] == "tool"))
            .map(|message| message["content"].to_string())
            .unwrap_or_default();
        eprintln!("path {path} tool result: {result}");
        assert!(
            result.contains("echo: hello"),
            "path {path}: the server's text"
        );
    }
}

/// Run 4 item 5: a scratch skill (`<project>/.zcode/skills/alpha/SKILL.md`, a scratch home):
/// the skill listing in the first request and one Skill call whose body goes back to the
/// model, on both paths (the session's skill port, as path A's start gives it).
#[test]
fn one_skill_listed_and_loaded_on_both_paths() {
    let _home = HomeGuard::new();
    use zc_adapters::skills::index::{NodeSkillAdapter, NodeSkillAdapterOptions};
    use zc_adapters::skills::roots::SkillRootResolutionOptions;
    let answers = || {
        vec![
            Answer::Full(tool_call("call_s", "Skill", json!({"skill": "alpha"}))),
            Answer::Full(answer("Loaded.")),
        ]
    };
    let mut results = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("skill-{path}"));
        let project = dir.join("project");
        fs::create_dir_all(project.join(".git")).unwrap();
        let file = project.join(".zcode/skills/alpha/SKILL.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &file,
            "---\nname: alpha\ndescription: The alpha procedure for tests.\n---\nALPHA-BODY steps.\n",
        )
        .unwrap();
        let skills: Arc<dyn zc_contracts::skills::index::SkillPort> =
            Arc::new(NodeSkillAdapter::new(NodeSkillAdapterOptions {
                roots: SkillRootResolutionOptions {
                    home_directory: Some(dir.join("home").display().to_string()),
                    ..SkillRootResolutionOptions::default()
                },
                disabled_paths: Vec::new(),
            }));
        let session = safe_session(project.to_str().unwrap()).with_skills(skills.clone());
        let server = serve(answers());
        let end = if path == "a" {
            run_screen_turn_at(
                session,
                Endpoint::new(&server.base_url, None),
                "m",
                "Use the alpha skill.",
                true,
            )
            .1
        } else {
            let extras = ChatRuntimeExtras {
                skill_port: Some(skills),
                ..ChatRuntimeExtras::default()
            };
            let id = format!("ses_skill_{}", std::process::id());
            let (runtime, project) = build_runtime(&dir, &server.base_url, &id, &extras).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let out = run_runtime_turn(
                &runtime,
                &mut view,
                "Use the alpha skill.",
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            out.1
        };
        results.push((end, server.finish()));
    }
    for (index, (end, bodies)) in results.iter().enumerate() {
        let path = ["A", "B"][index];
        eprintln!("path {path}: end {end:?}, requests {}", bodies.len());
        assert_eq!(end, &TurnEnd::Complete, "path {path}");
        assert_eq!(bodies.len(), 2, "path {path}: two requests");
        assert!(
            bodies[0].contains("The alpha procedure for tests."),
            "path {path}: the skill listing in the first request"
        );
        let second = request_messages(&bodies[1]).join("\n");
        eprintln!(
            "path {path} after the call: {}",
            second
                .lines()
                .filter(|line| line.contains("ALPHA"))
                .collect::<Vec<_>>()
                .join(" | ")
        );
        assert!(
            second.contains("ALPHA-BODY"),
            "path {path}: the skill's body"
        );
    }
}

/// Run 4 item 0: the notice of a runtime rebuilt for a model the provider does not list says
/// what happens to the history (resumed from the store when messages are saved, else empty).
#[test]
fn the_rebuilt_runtime_notice_says_what_happens_to_the_history() {
    let _home = HomeGuard::new();
    use polybius::chat_runtime::rebuilt_runtime_notice;
    assert_eq!(
        rebuilt_runtime_notice("m2", true),
        "runtime: a new runtime for model m2 (it resumes the session's saved history)"
    );
    assert_eq!(
        rebuilt_runtime_notice("m2", false),
        "runtime: a new runtime for model m2 (its history starts empty: nothing saved)"
    );
}

/// A memory store under the scenario's scratch directory (never the user's store: the path is
/// given explicitly and checked to lie under `CARGO_TARGET_TMPDIR`).
fn scratch_memory(dir: &std::path::Path) -> polybius::chat_memory::Memory {
    let root = dir.join("xksm");
    let store = root.join(".index").join(xksm::harness::STORE);
    assert!(
        root.starts_with(env!("CARGO_TARGET_TMPDIR")),
        "a scratch memory store"
    );
    let memory = polybius::chat_memory::Memory::start_at(&root, &store);
    assert!(memory.is_on(), "{:?}", memory.state());
    memory
}

/// Run 4 item 3: the built-in memory on a scratch store. Session one's turn is stored; a
/// second session's prompt recalls it (the request carries the recall block as a
/// `<system-reminder>`, the transcript the dim row); then the model calls MemoryStats once
/// and the tool's text goes back to it. Both paths with the same answers.
#[test]
fn the_memory_recalls_a_turn_and_runs_a_tool_on_both_paths() {
    let _home = HomeGuard::new();
    let answers = || {
        vec![
            Answer::Full(answer("The kernel table rotates the lattice code.")),
            Answer::Full(answer("Recalled.")),
            Answer::Full(tool_call("call_m", "MemoryStats", json!({}))),
            Answer::Full(answer("Counted.")),
        ]
    };
    let first = "How is the lattice code of a vector rotated?";
    let second = "lattice code rotation";
    let third = "How many memories are there?";
    // The title line of the block (the opening tag holds quotes, which a JSON body escapes).
    let heading = &xksm::harness::RECALL_HEADER
        .lines()
        .nth(1)
        .expect("a title line")[..40];
    let mut results = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("memory-{path}"));
        let memory = scratch_memory(&dir);
        let server = serve(answers());
        let project = dir.join("project").display().to_string();
        let (chat, ends) = if path == "a" {
            let session = safe_session(&project).with_memory(memory.clone());
            let (_, end1, _) = run_screen_loop_in(
                session.clone(),
                &server.base_url,
                first,
                &Script::default(),
                conversation(),
            );
            memory.flush();
            let mut next = session.clone();
            next.reset();
            let (chat, end2, _) = run_screen_loop_in(
                next.clone(),
                &server.base_url,
                second,
                &Script::default(),
                conversation(),
            );
            let (chat, end3, _) =
                run_screen_loop_in(next, &server.base_url, third, &Script::default(), chat);
            (chat, [end1, end2, end3])
        } else {
            let extras = ChatRuntimeExtras {
                memory: Some(memory.clone()),
                ..ChatRuntimeExtras::default()
            };
            let one = format!("ses_memory_one_{}", std::process::id());
            let (runtime, _) = build_runtime(&dir, &server.base_url, &one, &extras).unwrap();
            let mut view = RuntimeView::new(&one, &project);
            let (_, end1, _) = run_runtime_turn(
                &runtime,
                &mut view,
                first,
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            memory.flush();
            let two = format!("ses_memory_two_{}", std::process::id());
            let (runtime, _) = build_runtime(&dir, &server.base_url, &two, &extras).unwrap();
            let mut view = RuntimeView::new(&two, &project);
            let (chat, end2, _) = run_runtime_turn(
                &runtime,
                &mut view,
                second,
                &Script::default(),
                conversation(),
            );
            let (chat, end3, _) =
                run_runtime_turn(&runtime, &mut view, third, &Script::default(), chat);
            runtime.dispose();
            (chat, [end1, end2, end3])
        };
        let bodies = server.finish();
        results.push((chat, ends, bodies, project));
    }
    for (index, (chat, ends, bodies, project)) in results.iter().enumerate() {
        let path = ["A", "B"][index];
        assert_eq!(
            ends,
            &[TurnEnd::Complete, TurnEnd::Complete, TurnEnd::Complete],
            "path {path}"
        );
        assert_eq!(bodies.len(), 4, "path {path}: four requests");
        assert!(
            !bodies[0].contains(heading),
            "path {path}: nothing recalled in session one"
        );
        let recall = request_messages(&bodies[1]);
        eprintln!("path {path} request 2:");
        for message in &recall {
            eprintln!("  {}", message.chars().take(160).collect::<String>());
        }
        assert!(
            bodies[1].contains(heading),
            "path {path}: the recall block in request 2"
        );
        assert!(
            bodies[1].contains(first),
            "path {path}: session one's prompt recalled"
        );
        let tools: Value = serde_json::from_str(&bodies[2]).unwrap();
        let names: Vec<String> = tools["tools"]
            .as_array()
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        for name in [
            "MemoryRecall",
            "MemorySearch",
            "MemoryRemember",
            "MemorySessions",
            "MemoryStats",
        ] {
            assert!(
                names.contains(&name.to_string()),
                "path {path}: {name} offered"
            );
        }
        let fourth: Value = serde_json::from_str(&bodies[3]).unwrap();
        let tool_message = fourth["messages"]
            .as_array()
            .and_then(|messages| messages.iter().find(|message| message["role"] == "tool"))
            .cloned()
            .unwrap_or(Value::Null);
        eprintln!(
            "path {path} MemoryStats result: {}",
            tool_message["content"]
        );
        assert!(
            tool_message["content"].to_string().contains("memories"),
            "path {path}: the MemoryStats text goes back to the model"
        );
        let rows = screen(chat, 100, 30)
            .join("\n")
            .replace(project.as_str(), "<project>");
        eprintln!("screen {path}:\n{rows}");
        assert!(
            chat.last_recall.is_some(),
            "path {path}: the recalled block is kept (the dim row)"
        );
    }
}

// ---- run 5 -------------------------------------------------------------------------------

/// Every readable session file the memory wrote under `root` (not the index), as
/// `role | text` rows in file order: the header line of each turn (`TIME | ROLE | session ID8`)
/// is reduced to its role, `session_id` is replaced, digits of header lines are dropped.
fn memory_rows(root: &std::path::Path, session_id: &str) -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for path in entries {
            if path.file_name().is_some_and(|name| name == ".index") {
                continue;
            }
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(root, &mut files);
    let short = &session_id[..session_id.len().min(8)];
    let mut rows = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap_or_default();
        for line in text.lines() {
            // The session summary's clock times.
            if line.starts_with("- first turn:") || line.starts_with("- last turn:") {
                continue;
            }
            let line = line.replace(session_id, "<sid>").replace(short, "<sid>");
            rows.push(line);
        }
    }
    rows
}

/// Run 5 item 2: the memory's stored trace. One turn: the model thinks and calls Read, then
/// answers. Path A's `record_trace` stores the prompt, the thought, the call, its result and
/// the answer; path B stores the same from the session events (`MemoryTrace`). The session
/// files of each scratch store are compared (roles and texts; times and ids neutralised).
#[test]
fn the_memory_stores_the_same_trace_on_both_paths() {
    let _home = HomeGuard::new();
    let mut results = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("memory-trace-{path}"));
        let project = dir.join("project");
        fs::write(project.join("notes.txt"), "hello\n").unwrap();
        let file = project.join("notes.txt").display().to_string();
        let server = serve(vec![
            Answer::Full(
                [
                    delta(
                        json!({"role": "assistant", "reasoning_content": "Read the notes first."}),
                    ),
                    tool_call("call_t", "Read", json!({"file_path": file})),
                ]
                .concat(),
            ),
            Answer::Full(answer("The notes say hello.")),
        ]);
        let memory = scratch_memory(&dir);
        let prompt = "What do the notes say?";
        let (end, session_id) = if path == "a" {
            let session = safe_session(project.to_str().unwrap()).with_memory(memory.clone());
            let id = session.session_id.clone();
            let (_, end, _) = run_screen_loop_in(
                session,
                &server.base_url,
                prompt,
                &Script::default(),
                conversation(),
            );
            (end, id)
        } else {
            let extras = ChatRuntimeExtras {
                memory: Some(memory.clone()),
                ..ChatRuntimeExtras::default()
            };
            let id = format!("ses_memory_trace_{}", std::process::id());
            let (runtime, project) = build_runtime(&dir, &server.base_url, &id, &extras).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let (_, end, _) = run_runtime_turn(
                &runtime,
                &mut view,
                prompt,
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            (end, id)
        };
        memory.flush();
        let bodies = server.finish();
        let rows: Vec<String> = memory_rows(&dir.join("xksm"), &session_id)
            .into_iter()
            .map(|row| row.replace(&project.display().to_string(), "<project>"))
            .collect();
        results.push((end, bodies.len(), rows));
    }
    for (index, (end, requests, rows)) in results.iter().enumerate() {
        let path = ["A", "B"][index];
        eprintln!("path {path}: end {end:?}, {requests} requests, stored:");
        for row in rows {
            eprintln!("  {row}");
        }
        assert_eq!(end, &TurnEnd::Complete, "path {path}");
        assert_eq!(*requests, 2, "path {path}");
    }
    let (a, b) = (stored_turns(&results[0].2), stored_turns(&results[1].2));
    eprintln!("turns A {a:?}");
    eprintln!("turns B {b:?}");
    let roles: Vec<&str> = a.iter().map(|(role, _)| role.as_str()).collect();
    assert_eq!(
        roles,
        [
            SUMMARY,
            "assistant",
            "thinking",
            "tool_result",
            "tool_use",
            "user"
        ],
        "path A's trace (sorted)"
    );
    assert_eq!(a, b, "the stored turns (roles and texts)");
}

/// The role under which [`stored_turns`] lists the summary of a session.
const SUMMARY: &str = "(summary)";

/// The stored turns of [`memory_rows`] as a sorted list of `(role, text)`, and the summary of the
/// session as an entry of its own. The session files group the turns by file name, not by the
/// order they were stored (turns of one millisecond come out in name order), so the order of the
/// rows says nothing, and the summary follows whichever turn happens to be listed last.
fn stored_turns(rows: &[String]) -> Vec<(String, String)> {
    let mut turns: Vec<(String, String)> = Vec::new();
    for row in rows {
        let fields: Vec<&str> = row.split(" | ").collect();
        if fields.len() == 3 && fields[2].starts_with("session") {
            turns.push((fields[1].to_string(), String::new()));
        } else if row.starts_with("# polybius session") {
            turns.push((SUMMARY.to_string(), row.clone()));
        } else if let Some((_, text)) = turns.last_mut() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(row);
        }
    }
    for (_, text) in &mut turns {
        *text = text.trim_end().to_string();
    }
    turns.sort();
    turns
}

/// The summary of a session follows whichever turn the files list last, so it must be an entry
/// of its own: the same turns give the same list in every order of the files. (The verification
/// of commit 126ca8b failed on this: one path listed the tool call last, the other its result.)
#[test]
fn the_session_summary_is_no_part_of_a_turn() {
    let rows =
        |lines: &[&str]| -> Vec<String> { lines.iter().map(|line| (*line).to_string()).collect() };
    let call = rows(&["T | tool_use | session <sid>", "Read"]);
    let result = rows(&["T | tool_result | session <sid>", "1\thello", "2\t"]);
    let summary = rows(&[
        "# polybius session <sid>",
        "",
        "- turns: 2",
        "- working directory: <project>",
    ]);
    let one = [call.clone(), result.clone(), summary.clone()].concat();
    let other = [result, call, summary].concat();
    assert_eq!(stored_turns(&one), stored_turns(&other));
    assert_eq!(stored_turns(&one).len(), 3, "two turns and the summary");
}

/// Run 5 item 8a: "Always allow in this project" on a Bash call grants the whole tool until
/// the screen exits on both paths (the screen's rule, `chat_approval::broker_request`; the
/// runtime's Bash rule policy is not used). Two Bash calls with different commands in one
/// turn: the first asks and is granted for the project, the second runs without a question.
#[test]
fn always_allow_grants_the_whole_bash_tool_on_both_paths() {
    let _home = HomeGuard::new();
    let (a, b) = compare(
        "bash-always",
        |_| {
            vec![
                Answer::Full(tool_call(
                    "call_1",
                    "Bash",
                    json!({"command": "touch a.txt", "description": "Touch a"}),
                )),
                Answer::Full(tool_call(
                    "call_2",
                    "Bash",
                    json!({"command": "touch b.txt", "description": "Touch b"}),
                )),
                Answer::Full(answer("Touched.")),
            ]
        },
        "Touch both.",
        &Script {
            // The first prompt: "Always allow in this project"; a second prompt, if any, is
            // answered "Allow once" (so the scenario ends and the count shows it).
            keys: vec!["up", "up", "down", "return", "up", "up", "return"],
            ..Script::default()
        },
    );
    eprintln!("statuses A {:?}, B {:?}", a.statuses, b.statuses);
    assert_eq!([&a.end, &b.end], [&TurnEnd::Complete; 2]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (3, 3));
    // Run 5 pinned two questions on path B; run 6 closed it (the broker holds the screen's
    // grants, `ScreenBroker::hold_grants`). The original asks once too
    // (`lanes/t18/always_allow_probe.ts`: 1 request in turn 1, 0 for `touch b.txt` and for
    // the next turn's `touch c.txt`).
    for (path, statuses) in [("A", &a.statuses), ("B", &b.statuses)] {
        assert_eq!(
            statuses,
            &["Permission approved for this project for Bash."],
            "path {path}: asked once"
        );
    }
}

/// (run 6) `/permissions` lists the grant "Always allow" made on either path, and `/permissions
/// remove Bash` takes it back on both: the next Bash call asks again.
#[test]
fn permissions_lists_and_removes_the_grant_on_both_paths() {
    let _home = HomeGuard::new();
    use polybius::chat::permissions_command;
    let answers = || {
        vec![
            Answer::Full(tool_call(
                "call_1",
                "Bash",
                json!({"command": "touch a.txt", "description": "Touch a"}),
            )),
            Answer::Full(answer("One.")),
            Answer::Full(tool_call(
                "call_2",
                "Bash",
                json!({"command": "touch b.txt", "description": "Touch b"}),
            )),
            Answer::Full(answer("Two.")),
        ]
    };
    let always = Script {
        keys: vec!["up", "up", "down", "return"],
        ..Script::default()
    };
    let once = Script {
        keys: vec!["up", "up", "return"],
        ..Script::default()
    };
    // Path A.
    let dir_a = scratch("permissions-a");
    let server = serve(answers());
    let session_a = safe_session(dir_a.join("project").to_str().unwrap());
    let (chat, end_1a, statuses_1a) = run_screen_loop_in(
        session_a.clone(),
        &server.base_url,
        "One.",
        &always,
        conversation(),
    );
    let listed_a = permissions_command("", &session_a);
    let removed_a = permissions_command("remove Bash", &session_a);
    let (_, end_2a, statuses_2a) =
        run_screen_loop_in(session_a.clone(), &server.base_url, "Two.", &once, chat);
    let after_a = permissions_command("", &session_a);
    assert_eq!(server.finish().len(), 4);
    // Path B: the broker holds `session_b`'s grants.
    let dir_b = scratch("permissions-b");
    let server = serve(answers());
    let session_b = safe_session(dir_b.join("project").to_str().unwrap());
    let session_id = format!("ses_permissions_{}", std::process::id());
    let built = build_runtime(
        &dir_b,
        &server.base_url,
        &session_id,
        &ChatRuntimeExtras {
            grants: Some(session_b.clone()),
            ..ChatRuntimeExtras::default()
        },
    )
    .expect("path B builds");
    let mut view = RuntimeView::new(&session_id, &built.1);
    let (chat, end_1b, statuses_1b) =
        run_runtime_turn(&built.0, &mut view, "One.", &always, conversation());
    let listed_b = permissions_command("", &session_b);
    let removed_b = permissions_command("remove Bash", &session_b);
    let (_, end_2b, statuses_2b) = run_runtime_turn(&built.0, &mut view, "Two.", &once, chat);
    let after_b = permissions_command("", &session_b);
    built.0.dispose();
    assert_eq!(server.finish().len(), 4);
    eprintln!("A: {statuses_1a:?} {listed_a:?} {removed_a:?} {statuses_2a:?} {after_a:?}");
    eprintln!("B: {statuses_1b:?} {listed_b:?} {removed_b:?} {statuses_2b:?} {after_b:?}");
    assert_eq!(
        [&end_1a, &end_2a, &end_1b, &end_2b],
        [&TurnEnd::Complete; 4]
    );
    assert_eq!(
        listed_a,
        "Allowed in this project without asking (dangerous commands still ask): Bash. \
         /permissions remove <tool> takes one back. Saving is off: grants last for this run only."
    );
    assert_eq!(listed_b, listed_a);
    assert_eq!(removed_a, "Removed Bash: it asks again in this project.");
    assert_eq!(removed_b, removed_a);
    assert_eq!(
        statuses_1a,
        ["Permission approved for this project for Bash."]
    );
    assert_eq!(statuses_1b, statuses_1a);
    assert_eq!(statuses_2a, ["Permission approved for Bash."], "asks again");
    assert_eq!(statuses_2b, statuses_2a);
    assert_eq!(after_b, after_a);
}

/// Path (A) like [`run_screen_turn_at`] with the user's sampling settings.
fn run_screen_turn_sampled(
    session: ChatSession,
    endpoint: Endpoint,
    model: &str,
    prompt: &str,
    sampling: Sampling,
) -> TurnEnd {
    let (tx, rx) = mailbox();
    let mut chat = conversation();
    let tools = ChatTools::new(session);
    let (turn, messages) = chat.begin_turn(prompt, &[]);
    let spec = TurnSpec {
        turn,
        endpoint,
        model: model.to_string(),
        sampling,
        live_stats: false,
        messages,
        tools,
        fetch: None,
        cancel: CancelToken::new(),
        tx,
    };
    let worker = std::thread::spawn(move || run_turn(spec));
    let started = Instant::now();
    let mut end = None;
    while end.is_none() {
        assert!(started.elapsed() < DEADLINE, "path A ends in time");
        let Some(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        if let NetEvent::Ended { end: ended, .. } = &event {
            end = Some(ended.clone());
        }
        if !matches!(event, NetEvent::Approval { .. }) {
            chat.apply(event);
        }
    }
    worker.join().unwrap();
    end.unwrap()
}

/// A scratch HOME whose user file declares the scripted server as provider `local` with the
/// models `m1` and `m2` and selects `local/m1`; `project` may hold a `zcode.json`.
fn declared_config(
    dir: &std::path::Path,
    base_url: &str,
) -> (
    polybius::chat_config::ScreenConfig,
    Vec<(String, String)>,
    PathBuf,
) {
    use polybius::chat_config::{ScreenConfig, ScreenConfigInputs};
    let home = dir.join("home");
    let project = dir.join("project");
    assert!(
        home.starts_with(env!("CARGO_TARGET_TMPDIR")),
        "a scratch HOME"
    );
    fs::create_dir_all(project.join(".git")).unwrap();
    let user = home.join(".polybius/cli/config.json");
    fs::create_dir_all(user.parent().unwrap()).unwrap();
    let declared = json!({
        "provider": {"local": {
            "kind": "openai-compatible",
            "options": {"baseURL": base_url, "apiKey": "k-test"},
            "models": {
                "m1": {"limit": {"context": 32768, "output": 4096}},
                "m2": {"limit": {"context": 16384, "output": 2048}}
            }
        }},
        "model": "local/m1"
    });
    fs::write(&user, declared.to_string()).unwrap();
    let env = vec![("HOME".to_string(), home.display().to_string())];
    let config = ScreenConfig::load(&ScreenConfigInputs {
        home: home.display().to_string(),
        working_directory: project.display().to_string(),
        env: env.clone(),
        ..ScreenConfigInputs::default()
    });
    (config, env, project)
}

/// Run 5 item 3: `--temperature 0.5 --top-p 0.9` beside a configured model (its reasoning
/// rule). Path A sends both fields; path B puts them into the rule's option map, so both
/// requests carry `temperature=0.5` and `top_p=0.9` with the rule's own fields.
#[test]
fn the_sampling_settings_beside_a_configured_reasoning_rule_on_both_paths() {
    let _home = HomeGuard::new();
    let sampling = Sampling {
        temperature: Some(0.5),
        top_p: Some(0.9),
        max_tokens: None,
    };
    let mut fields = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("sampling-rule-{path}"));
        let server = serve(vec![Answer::Full(answer("Sampled."))]);
        let (config, env, project) = declared_config(&dir, &server.base_url);
        let endpoint = config.endpoint().cloned().expect("a configured endpoint");
        assert!(endpoint.reasoning.is_some(), "a configured reasoning rule");
        let model = endpoint.model_id.clone().unwrap_or_default();
        let screen_endpoint = Endpoint::configured(&endpoint);
        let end = if path == "a" {
            let session = safe_session(project.to_str().unwrap());
            run_screen_turn_sampled(
                session,
                screen_endpoint,
                &model,
                "Sample.",
                sampling.clone(),
            )
        } else {
            let mut extras = ChatRuntimeExtras {
                sampling: sampling.clone(),
                ..ChatRuntimeExtras::default()
            };
            polybius::chat_runtime::configure_extras(
                &mut extras,
                &config,
                &screen_endpoint,
                &model,
                env,
            );
            let id = format!("ses_sampling_rule_{}", std::process::id());
            let (runtime, _) = build_runtime_with(
                &dir,
                &endpoint.base_url,
                &id,
                &extras,
                endpoint.api_key.clone(),
                &model,
            )
            .unwrap();
            let mut view = RuntimeView::new(&id, project.to_str().unwrap());
            let out = run_runtime_turn(
                &runtime,
                &mut view,
                "Sample.",
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            out.1
        };
        let bodies = server.finish();
        assert_eq!(end, TurnEnd::Complete, "path {path}");
        assert_eq!(bodies.len(), 1, "path {path}");
        let mut top = top_fields(&bodies[0]);
        top.sort();
        eprintln!("path {path} fields: {top:?}");
        fields.push(top);
    }
    for (index, top) in fields.iter().enumerate() {
        let path = ["A", "B"][index];
        assert!(top.contains(&"temperature=0.5".to_string()), "path {path}");
        assert!(top.contains(&"top_p=0.9".to_string()), "path {path}");
    }
    assert_eq!(
        fields[0], fields[1],
        "the request fields besides messages and tools"
    );
}

/// (run 6, item 3, R-T18-9) Path B saves the memory's recall block in front of the prompt (the
/// facade takes one text; no in-process prompt hook exists, lanes/t18/STATUS.md). A reopened
/// transcript shows the typed prompt alone, as path A's row; a prompt without the block is
/// unchanged.
#[test]
fn a_saved_prompt_shows_without_the_recall_block() {
    let _home = HomeGuard::new();
    use polybius::chat_memory::Memory;
    use polybius::chat_store::strip_recall_block;
    // The block of XKS-Memory 1.0.0, and the plain block of the version before it (a session
    // saved then is reopened the same way).
    let block = format!(
        "{}[t | user | session a | memory 1] a\n{}",
        xksm::harness::RECALL_HEADER,
        xksm::harness::RECALL_CLOSE
    );
    let saved = format!("{}\nSecond prompt.", Memory::reminder(&block));
    assert_eq!(strip_recall_block(saved), "Second prompt.");
    let block = "XKS-Memory (local store) recalled 2 earlier turns:\n| user | a |\n";
    let saved = format!("{}\nSecond prompt.", Memory::reminder(block));
    assert_eq!(strip_recall_block(saved), "Second prompt.");
    assert_eq!(
        strip_recall_block("<system-reminder>\nother</system-reminder>\nKept.".to_string()),
        "<system-reminder>\nother</system-reminder>\nKept."
    );
    assert_eq!(strip_recall_block("Plain.".to_string()), "Plain.");
}

// ---- run 7 -------------------------------------------------------------------------------

/// A scripted server that answers a title request (its first message is the session title
/// system prompt) with `{"title": TITLE}` (a stream when the body asks for one) and every
/// other request with the next of `answers`. Returns the base URL, the turn bodies and the
/// title bodies; the thread ends once every answer went out and `titles` title requests came.
#[allow(clippy::type_complexity)]
fn serve_titled(
    answers: Vec<String>,
    titles: usize,
    title: &str,
) -> (
    String,
    JoinHandle<()>,
    Arc<Mutex<Vec<String>>>,
    Arc<Mutex<Vec<String>>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let turns = Arc::new(Mutex::new(Vec::new()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (turn_sink, title_sink) = (turns.clone(), asked.clone());
    let content = json!({"title": title}).to_string();
    let handle = std::thread::spawn(move || {
        let started = Instant::now();
        let mut answers = answers.into_iter();
        while started.elapsed() < DEADLINE {
            let Ok((mut stream, _)) = listener.accept() else {
                if answers.len() == 0 && title_sink.lock().unwrap().len() >= titles {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(DEADLINE)).unwrap();
            let Some(body) = read_request(&mut stream) else {
                continue;
            };
            let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let is_title = value["messages"][0]["content"]
                .as_str()
                .is_some_and(|text| text == polybius::chat_store::SESSION_TITLE_SYSTEM_PROMPT);
            let (kind, text) = if is_title {
                title_sink.lock().unwrap().push(body);
                if value["stream"] == true {
                    ("text/event-stream", answer(&content))
                } else {
                    let full = json!({"id": "chatcmpl-title", "object": "chat.completion",
                        "created": 1, "model": "m", "choices": [{"index": 0, "message":
                        {"role": "assistant", "content": content}, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 30, "completion_tokens": 8, "total_tokens": 38}});
                    ("application/json", full.to_string())
                }
            } else {
                turn_sink.lock().unwrap().push(body);
                match answers.next() {
                    Some(text) => ("text/event-stream", text),
                    None => ("text/event-stream", String::new()),
                }
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                text.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(text.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}/v1"), handle, turns, asked)
}

/// Run 7 item 4: generated titles. A saved session's first prompt on both paths with titles
/// on (path A `TitleTransport::Turn`, path B the runtime's `titleGeneration`): the title
/// request (its messages, tools, output limit, model) and the title the `/resume` list shows.
#[test]
fn a_generated_title_after_the_first_prompt_on_both_paths() {
    let _home = HomeGuard::new();
    use polybius::chat_session::TitleTransport;
    let prompt = "Explain the rotation of the lattice code";
    let mut out = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("titles-{path}"));
        let project = dir.join("project").display().to_string();
        let store = ScreenStore::open(dir.join("sessions.sqlite").to_str().unwrap()).unwrap();
        let (base_url, handle, _turns, titles) =
            serve_titled(vec![answer("Rotated.")], 1, "Lattice code rotation");
        if path == "a" {
            let session = safe_session(&project)
                .with_store(store.clone())
                .with_titles(TitleTransport::Turn);
            let (_, end, _) = run_screen_loop_in(
                session.clone(),
                &base_url,
                prompt,
                &Script::default(),
                conversation(),
            );
            assert_eq!(end, TurnEnd::Complete);
            assert!(session.titles.wait(Duration::from_secs(10)));
        } else {
            let id = safe_session("/").session_id;
            let extras = ChatRuntimeExtras {
                session_store: Some(store.sqlite()),
                titles: true,
                ..ChatRuntimeExtras::default()
            };
            let (runtime, _) = build_runtime(&dir, &base_url, &id, &extras).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let (_, end, _) = run_runtime_turn(
                &runtime,
                &mut view,
                prompt,
                &Script::default(),
                conversation(),
            );
            assert_eq!(end, TurnEnd::Complete);
            let waited = Instant::now();
            while titles.lock().unwrap().is_empty() && waited.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(300));
            runtime.dispose();
        }
        handle.join().unwrap();
        let asked = titles.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "path {path}: one title request");
        let body: Value = serde_json::from_str(&asked[0]).unwrap();
        let mut fields: Vec<String> = body
            .as_object()
            .map(|object| {
                object
                    .iter()
                    .filter(|(key, _)| key.as_str() != "messages")
                    .map(|(key, value)| format!("{key}={value}"))
                    .collect()
            })
            .unwrap_or_default();
        fields.sort();
        let messages = whole_messages(&asked[0]);
        let list = store.list_sessions(&project, 10).unwrap();
        let shown = list
            .first()
            .map(|row| row.title.clone())
            .unwrap_or_default();
        eprintln!("path {path} title request fields: {fields:?}");
        for (role, text) in &messages {
            eprintln!(
                "path {path}   {role}: {:?}",
                text.chars().take(80).collect::<String>()
            );
        }
        eprintln!("path {path} /resume title: {shown:?}");
        out.push((messages, fields, shown));
    }
    assert_eq!(out[0].0, out[1].0, "the title request's messages");
    // The one difference: path A sends `max_tokens: 5000` with the title request; path B (the
    // runtime's title sidecar over the session model) sends `max_completion_tokens: 5000` since
    // run 9 item 4, as the original does (lanes/t18/title_request_probe.ts); it sent no output
    // limit until run 9.
    assert_eq!(out[0].1, vec!["max_tokens=5000", "model=\"m\""], "path A");
    assert_eq!(
        out[1].1,
        vec!["max_completion_tokens=5000", "model=\"m\""],
        "path B"
    );
    assert_eq!(
        out[0].2, "Lattice code rotation",
        "path A: the /resume title"
    );
    assert_eq!(
        out[1].2, "Lattice code rotation",
        "path B: the /resume title"
    );
}

/// Run 7 item 5: a notice turn. Turn 1 starts `sleep 1` in the background and answers; the
/// command ends after the turn; a turn starts by itself (path A: the screen's idle delivery
/// `begin_idle_notice_turn` + `run_notice_turn`; path B: the runtime's background
/// notification). Printed and compared: the requests, the tail of the notice turn's request.
#[test]
fn a_background_command_ends_and_a_notice_turn_starts_on_both_paths() {
    let _home = HomeGuard::new();
    let answers = || {
        vec![
            Answer::Full(tool_call(
                "call_bg",
                "Bash",
                json!({"command": "sleep 1", "description": "Wait a second", "run_in_background": true}),
            )),
            Answer::Full(answer("It runs in the background.")),
            Answer::Full(answer("The wait is over.")),
        ]
    };
    let mut out = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("notice-{path}"));
        let server = serve(answers());
        let project = dir.join("project").display().to_string();
        let script = Script {
            keys: vec!["up", "up", "return"],
            ..Script::default()
        };
        if path == "a" {
            // The command's output files and HOME under the scratch directory (never the real
            // home's `.polybius`), asserted.
            let out_root = dir.join("out");
            assert!(out_root.starts_with(env!("CARGO_TARGET_TMPDIR")));
            let mut env = std::collections::BTreeMap::new();
            env.insert(
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            );
            env.insert("HOME".to_string(), dir.join("home").display().to_string());
            env.insert("SHELL".to_string(), "/bin/bash".to_string());
            let options = zc_adapters::exec::NodeExecutionAdapterOptions {
                output_root_dir: Some(out_root.display().to_string()),
                cwd_capture_dir: Some(dir.join("cwd").display().to_string()),
                process_env: Some(env),
                ..zc_adapters::exec::NodeExecutionAdapterOptions::default()
            };
            let session = safe_session(&project).with_exec_options(move || options.clone());
            let (mut chat, end, _) = run_screen_loop_in(
                session.clone(),
                &server.base_url,
                "run it",
                &script,
                conversation(),
            );
            assert_eq!(end, TurnEnd::Complete, "path A turn 1");
            let waited = Instant::now();
            let opened = loop {
                if let Some(opened) =
                    polybius::chat::begin_idle_notice_turn(&mut chat, &session, |_| Vec::new())
                {
                    break Some(opened);
                }
                if waited.elapsed() > Duration::from_secs(10) {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            let (turn, messages) = opened.expect("path A: the idle delivery opens a notice turn");
            let (tx, rx) = mailbox();
            let end = polybius::chat_agent::run_notice_turn(TurnSpec {
                turn,
                endpoint: Endpoint::new(&server.base_url, None),
                model: "m".to_string(),
                sampling: Sampling::default(),
                live_stats: false,
                messages,
                tools: ChatTools::new(session.clone()),
                fetch: None,
                cancel: CancelToken::new(),
                tx,
            });
            while let Some(event) = rx.try_recv() {
                chat.apply(event);
            }
            assert_eq!(end, TurnEnd::Complete, "path A notice turn");
        } else {
            let id = format!("ses_notice_{}", std::process::id());
            let (runtime, _) =
                build_runtime(&dir, &server.base_url, &id, &ChatRuntimeExtras::default()).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let (_, end, _) =
                run_runtime_turn(&runtime, &mut view, "run it", &script, conversation());
            assert_eq!(end, TurnEnd::Complete, "path B turn 1");
            let waited = Instant::now();
            while server.bodies.lock().unwrap().len() < 3
                && waited.elapsed() < Duration::from_secs(10)
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_millis(300));
            runtime.dispose();
        }
        let bodies = server.finish_unused();
        eprintln!("path {path}: {} requests", bodies.len());
        for (index, body) in bodies.iter().enumerate() {
            eprintln!("path {path} request {}:", index + 1);
            for message in request_messages(body) {
                eprintln!(
                    "    {}",
                    message
                        .chars()
                        .take(200)
                        .collect::<String>()
                        .replace('\n', "\\n")
                );
            }
        }
        out.push(bodies);
    }
    assert_eq!(
        out[0].len(),
        3,
        "path A: turn 1 (2 requests) and the notice turn"
    );
    let notice = whole_messages(&out[0][2]);
    assert!(
        notice
            .iter()
            .any(|(_, text)| text.contains("[SYSTEM NOTIFICATION - NOT USER INPUT]")),
        "path A: the notice in the notice turn's request"
    );
    // Run 8 (R-T18-15): path B passes the screen's lifecycle port, so the command runs in the
    // background and its end starts a notice turn there too (the original's executor queues
    // the notification: lanes/t18/background_bash_probe.ts row LIFECYCLE).
    assert_eq!(
        out[1].len(),
        3,
        "path B: turn 1 (2 requests) and the notice turn"
    );
    let started = whole_messages(&out[1][1]);
    assert!(
        started.iter().any(|(role, text)| role == "tool"
            && text.starts_with("Command running in background with ID: ")),
        "path B: the backgrounded result goes back to the model"
    );
    let notice_b = whole_messages(&out[1][2]);
    eprintln!("path B notice turn messages: {notice_b:?}");
    assert!(
        notice_b
            .iter()
            .any(|(_, text)| text.contains("<task-notification>")
                || text.contains("task-notification")),
        "path B: the task notification in the notice turn's request"
    );
    assert!(
        notice_b
            .iter()
            .any(|(_, text)| text.contains("<status>completed</status>")),
        "path B: the notice says the command completed"
    );
}

/// Run 7 item 6: the Agent tool once in the foreground. The parent calls Agent
/// (general-purpose); the child's request is answered `Child done.`; the parent gets the
/// result and answers. Printed and compared: every request (the child's included) and the
/// tool result the parent receives.
#[test]
fn the_agent_tool_in_the_foreground_on_both_paths() {
    let _home = HomeGuard::new();
    let answers = || {
        vec![
            Answer::Full(tool_call(
                "call_agent",
                "Agent",
                json!({"description": "Count files", "prompt": "Say how many files there are.", "subagent_type": "general-purpose"}),
            )),
            Answer::Full(answer("Child done.")),
            Answer::Full(answer("Parent done.")),
        ]
    };
    let script = Script {
        keys: vec!["up", "up", "return"],
        ..Script::default()
    };
    let mut out = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("agent-{path}"));
        let server = serve(answers());
        let project = dir.join("project").display().to_string();
        let end = if path == "a" {
            let session = safe_session(&project);
            run_screen_loop_in(
                session,
                &server.base_url,
                "Delegate it.",
                &script,
                conversation(),
            )
            .1
        } else {
            let id = format!("ses_agent_{}", std::process::id());
            let (runtime, _) =
                build_runtime(&dir, &server.base_url, &id, &ChatRuntimeExtras::default()).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let end =
                run_runtime_turn(&runtime, &mut view, "Delegate it.", &script, conversation()).1;
            runtime.dispose();
            end
        };
        let bodies = server.finish_unused();
        eprintln!("path {path}: end {end:?}, {} requests", bodies.len());
        for (index, body) in bodies.iter().enumerate() {
            eprintln!("path {path} request {}:", index + 1);
            for message in request_messages(body) {
                eprintln!(
                    "    {}",
                    message
                        .chars()
                        .take(160)
                        .collect::<String>()
                        .replace('\n', "\\n")
                );
            }
        }
        out.push((end, bodies));
    }
    for (index, (end, bodies)) in out.iter().enumerate() {
        let path = ["A", "B"][index];
        assert_eq!(end, &TurnEnd::Complete, "path {path}");
        assert_eq!(bodies.len(), 3, "path {path}: parent, child, parent");
        let child = whole_messages(&bodies[1]);
        assert!(
            child.iter().any(
                |(role, text)| role == "user" && text.contains("Say how many files there are.")
            ),
            "path {path}: the child's request carries the prompt"
        );
        let parent = whole_messages(&bodies[2]);
        let result = parent
            .iter()
            .find(|(role, _)| role == "tool")
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        eprintln!("path {path} result to the parent: {result:?}");
        assert!(
            result.contains("Child done."),
            "path {path}: the child's answer goes back"
        );
        // Run 8 item 5: both children carry a user `<system-reminder>` with `# currentDate`
        // before the prompt, as the original's child does (lanes/t18/child_date_probe.ts); path B
        // had none until run 8.
        let dated = child
            .iter()
            .position(|(role, text)| role == "user" && text.contains("# currentDate"));
        let prompt_at = child
            .iter()
            .position(|(role, text)| role == "user" && text.contains("Say how many files"));
        eprintln!("path {path}: child date reminder at {dated:?}, prompt at {prompt_at:?}");
        assert!(
            dated.is_some() && dated < prompt_at,
            "path {path}: the child's date reminder before the prompt"
        );
    }
    let neutral = |bodies: &Vec<String>| -> String {
        let parent = whole_messages(&bodies[2]);
        let text = parent
            .iter()
            .find(|(role, _)| role == "tool")
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        // The agent id (`agent_` + 36 characters) and the measured `duration_ms` differ.
        let text = text.split("duration_ms").next().unwrap_or("").to_string();
        text.split("agentId: agent_")
            .enumerate()
            .map(|(index, piece)| {
                if index == 0 {
                    piece.to_string()
                } else {
                    piece.chars().skip(36).collect::<String>()
                }
            })
            .collect::<Vec<_>>()
            .join("agentId: <id>")
            .split("to: 'agent_")
            .enumerate()
            .map(|(index, piece)| {
                if index == 0 {
                    piece.to_string()
                } else {
                    piece.chars().skip(36).collect::<String>()
                }
            })
            .collect::<Vec<_>>()
            .join("to: '<id>")
    };
    assert_eq!(
        neutral(&out[0].1),
        neutral(&out[1].1),
        "the result the parent gets"
    );
}

/// Run 9 item 3 (R-T18-17): a foreground general-purpose child runs a Bash command in the
/// background. The original (lanes/t18/child_background_probe.ts): the child's tool result is
/// `Command running in background with ID: exec_... You will be notified when it completes...`,
/// the child's session records `background_task_started`, `background_task_updated`,
/// `background_task_completed`; the parent's session records none of them, and no later request
/// of the parent (nor of the child, which is not asked again) carries a notification. Compared:
/// the child's tool result on both paths, and that no request follows the parent's answer.
#[test]
fn a_child_runs_a_command_in_the_background_on_both_paths() {
    let _home = HomeGuard::new();
    let answers = || {
        vec![
            Answer::Full(tool_call(
                "call_agent",
                "Agent",
                json!({"description": "Run it", "prompt": "Run echo in the background.", "subagent_type": "general-purpose"}),
            )),
            Answer::Full(tool_call(
                "call_bg",
                "Bash",
                json!({"command": "sleep 1 && echo done-bg", "description": "Echo in the background", "run_in_background": true}),
            )),
            Answer::Full(answer("Child done.")),
            Answer::Full(answer("Parent done.")),
        ]
    };
    let script = Script {
        keys: vec!["up", "up", "return"],
        ..Script::default()
    };
    let mut out = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("child-bg-{path}"));
        let server = serve(answers());
        let project = dir.join("project").display().to_string();
        let end = if path == "a" {
            let session = safe_session(&project);
            run_screen_loop_in(
                session,
                &server.base_url,
                "Delegate it.",
                &script,
                conversation(),
            )
            .1
        } else {
            let id = format!("ses_child_bg_{}", std::process::id());
            let (runtime, _) =
                build_runtime(&dir, &server.base_url, &id, &ChatRuntimeExtras::default()).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let end =
                run_runtime_turn(&runtime, &mut view, "Delegate it.", &script, conversation()).1;
            // The command ends within milliseconds; a notice turn would ask the server now.
            std::thread::sleep(Duration::from_millis(1500));
            runtime.dispose();
            end
        };
        if path == "a" {
            std::thread::sleep(Duration::from_millis(1500));
        }
        let bodies = server.finish_unused();
        eprintln!("path {path}: end {end:?}, {} requests", bodies.len());
        out.push((end, bodies));
    }
    let mut results = Vec::new();
    for (index, (end, bodies)) in out.iter().enumerate() {
        let path = ["A", "B"][index];
        assert_eq!(end, &TurnEnd::Complete, "path {path}");
        assert_eq!(
            bodies.len(),
            4,
            "path {path}: parent, child, child, parent; no request after the parent's answer"
        );
        let child = whole_messages(&bodies[2]);
        let result = child
            .iter()
            .find(|(role, _)| role == "tool")
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        eprintln!("path {path} child's tool result: {result:?}");
        let noticed: Vec<usize> = bodies
            .iter()
            .enumerate()
            .filter(|(_, body)| {
                whole_messages(body)
                    .iter()
                    .any(|(_, text)| text.contains("task-notification"))
            })
            .map(|(index, _)| index + 1)
            .collect();
        for index in &noticed {
            let notice = whole_messages(&bodies[index - 1])
                .into_iter()
                .filter(|(_, text)| text.contains("task-notification"))
                .map(|(role, text)| {
                    format!("{role}: {}", text.chars().take(300).collect::<String>())
                })
                .collect::<Vec<_>>();
            eprintln!("path {path} request {index} carries a notice: {notice:?}");
        }
        results.push((result, noticed));
    }
    for (index, (result, noticed)) in results.iter().enumerate() {
        let path = ["A", "B"][index];
        // The command ends a second after the child's last request: no request carries its
        // notice (the original: none, with `sleep 1 && echo done-bg` and with `echo done-bg`).
        assert!(
            noticed.is_empty(),
            "path {path}: no request carries the notice"
        );
        assert!(
            result.starts_with("Command running in background with ID: "),
            "path {path}: the child's command runs in the background: {result:?}"
        );
        assert!(
            result.contains("You will be notified when it completes."),
            "path {path}"
        );
    }
}

/// Run 7 item 7: a configured provider under its own id. The user file declares provider
/// `local` (models m1, m2) on server 2. Path B: a runtime on the screen's endpoint (server 1,
/// model `m`) with the configuration's providers; turn 1 there; `set_model("local/m2")`;
/// turn 2 goes to server 2 as model `m2` with `Bearer k-test` and turn 1 in its history.
/// Path A: the screen's turn on the endpoint the configured provider resolves to (its
/// `/model local/m2` switches the screen's endpoint to it). Compared: turn 2's request target
/// fields and its conversation.
#[test]
fn a_configured_provider_under_its_own_id_on_both_paths() {
    let _home = HomeGuard::new();
    let dir = scratch("providers-b");
    let first = serve(vec![Answer::Full(answer("One."))]);
    let second = serve(vec![Answer::Full(answer("Two."))]);
    let (config, _, _) = declared_config(&dir, &second.base_url);
    let providers = config.registry_providers();
    assert!(
        providers
            .iter()
            .any(|provider| provider.provider_id == "local"),
        "the configuration resolves provider local"
    );
    let id = format!("ses_providers_{}", std::process::id());
    let extras = ChatRuntimeExtras {
        providers,
        ..ChatRuntimeExtras::default()
    };
    let (mut runtime, project) = build_runtime(&dir, &first.base_url, &id, &extras).unwrap();
    let mut view = RuntimeView::new(&id, &project);
    let (chat, end1, _) = run_runtime_turn(
        &runtime,
        &mut view,
        "Say one.",
        &Script::default(),
        conversation(),
    );
    assert_eq!(end1, TurnEnd::Complete);
    assert!(
        runtime.set_model("local/m9").is_err(),
        "an unlisted model is refused"
    );
    runtime
        .set_model("local/m2")
        .expect("local/m2 is selectable");
    assert_eq!(runtime.model(), "local/m2");
    let (_, end2, _) = run_runtime_turn(&runtime, &mut view, "Say two.", &Script::default(), chat);
    runtime.dispose();
    assert_eq!(end2, TurnEnd::Complete);
    let auth_b = second.authorizations.lock().unwrap().clone();
    let bodies_one = first.finish();
    let bodies_b = second.finish();
    assert_eq!(bodies_one.len(), 1, "turn 1 on the screen's endpoint");
    assert_eq!(
        bodies_b.len(),
        1,
        "turn 2 on the configured provider's server"
    );
    let body_b: Value = serde_json::from_str(&bodies_b[0]).unwrap();
    let conversation_b: Vec<String> = whole_messages(&bodies_b[0])
        .into_iter()
        .filter(|(role, _)| role != "system")
        .map(|(role, text)| format!("{role}: {text}"))
        .collect();

    // Path A on the endpoint `/model local/m2` selects (the configured base URL and key).
    let dir_a = scratch("providers-a");
    let server_a = serve(vec![Answer::Full(answer("Two."))]);
    let (config_a, _, project_a) = declared_config(&dir_a, &server_a.base_url);
    let session = safe_session(project_a.to_str().unwrap()).with_config(Arc::new(config_a));
    let (_, end_a) = run_screen_turn_at(
        session,
        Endpoint::new(&server_a.base_url, Some("k-test".to_string())),
        "m2",
        "Say two.",
        false,
    );
    assert_eq!(end_a, TurnEnd::Complete);
    let auth_a = server_a.authorizations.lock().unwrap().clone();
    let bodies_a = server_a.finish();
    let body_a: Value = serde_json::from_str(&bodies_a[0]).unwrap();
    eprintln!("B turn 2 conversation: {conversation_b:?}");
    eprintln!(
        "A model {} auth {auth_a:?}; B model {} auth {auth_b:?}",
        body_a["model"], body_b["model"]
    );
    assert_eq!(body_a["model"], "m2");
    assert_eq!(body_b["model"], "m2");
    assert_eq!(auth_a, vec!["Bearer k-test".to_string()]);
    assert_eq!(auth_b, vec!["Bearer k-test".to_string()]);
    assert!(
        conversation_b.contains(&"assistant: One.".to_string()),
        "path B keeps turn 1 across the provider switch"
    );
}

/// An answer whose usage reports `prompt` input tokens.
fn answer_used(text: &str, prompt: u64) -> String {
    [
        delta(json!({"role": "assistant", "content": text})),
        finish("stop", prompt, 4),
    ]
    .concat()
}

/// Whether a request body is a compaction request (its last user message is the summary order).
fn is_compaction_request(body: &str) -> bool {
    whole_messages(body)
        .iter()
        .rev()
        .find(|(role, _)| role == "user")
        .is_some_and(|(_, text)| text.starts_with("CRITICAL: Respond with TEXT ONLY"))
}

/// Run 7 item 3: automatic compaction. A context window of 100000 tokens; turn 1's answer
/// reports 96000 input tokens (above path A's default 95 percent setting, 95000, below its
/// guard, 99000). Turn 2 on both paths with the same scripted answers: which requests each
/// path sends (a compaction request before turn 2's request or not), and turn 2's request.
#[test]
fn automatic_compaction_at_a_full_window_on_both_paths() {
    let _home = HomeGuard::new();
    let window = 100_000_u64;
    let answers = || {
        vec![
            Answer::Full(answer("One.")),
            Answer::Full(answer("Two.")),
            Answer::Full(answer_used("Three.", 96_000)),
            Answer::Full(answer(
                "<summary>The user asked for three numbers; they were given.</summary>",
            )),
            Answer::Full(answer("Four.")),
        ]
    };
    let prompts = ["Say one.", "Say two.", "Say three.", "Say four."];
    let mut results = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("auto-compact-{path}"));
        let server = serve(answers());
        let project = dir.join("project").display().to_string();
        let mut ends = Vec::new();
        if path == "a" {
            let session = safe_session(&project);
            session.set_context_window_option(Some(window));
            session.set_auto_compact(polybius::chat_compact::AUTO_COMPACT_DEFAULT);
            let mut chat = conversation();
            for prompt in prompts {
                let (next, end, _) = run_screen_loop_in(
                    session.clone(),
                    &server.base_url,
                    prompt,
                    &Script::default(),
                    chat,
                );
                chat = next;
                ends.push(end);
            }
        } else {
            let extras = ChatRuntimeExtras {
                context_window: Some(window),
                ..ChatRuntimeExtras::default()
            };
            let id = format!("ses_auto_compact_{}", std::process::id());
            let (runtime, _) = build_runtime(&dir, &server.base_url, &id, &extras).unwrap();
            let mut view = RuntimeView::new(&id, &project);
            let mut chat = conversation();
            for prompt in prompts {
                let (next, end, _) =
                    run_runtime_turn(&runtime, &mut view, prompt, &Script::default(), chat);
                chat = next;
                ends.push(end);
            }
            runtime.dispose();
        }
        let bodies = server.finish_unused();
        eprintln!("path {path}: ends {ends:?}, {} requests", bodies.len());
        for (index, body) in bodies.iter().enumerate() {
            eprintln!(
                "path {path} request {} compaction={}",
                index + 1,
                is_compaction_request(body)
            );
            for message in request_messages(body) {
                eprintln!("    {}", message.chars().take(140).collect::<String>());
            }
        }
        results.push((ends, bodies));
    }
    let shape = |bodies: &Vec<String>| -> Vec<bool> {
        bodies
            .iter()
            .map(|body| is_compaction_request(body))
            .collect()
    };
    let (a, b) = (&results[0], &results[1]);
    assert_eq!(a.0, vec![TurnEnd::Complete; 4], "path A");
    assert_eq!(b.0, vec![TurnEnd::Complete; 4], "path B");
    let compacted = vec![false, false, false, true, false];
    assert_eq!(shape(&a.1), compacted, "path A compacts before turn 4");
    assert_eq!(shape(&b.1), compacted, "path B compacts before turn 4");
}

/// The text of every message of a request (role and whole content).
fn whole_messages(body: &str) -> Vec<(String, String)> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    value["messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .map(|message| {
                    let content = match &message["content"] {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    (message["role"].as_str().unwrap_or("").to_string(), content)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Run 7 item 1: the recall block through the runtime's hook runner. Session one stores a
/// turn; session two's prompt recalls it. Path A sends the block as its own user message
/// `<system-reminder>\n{block}</system-reminder>` right before the prompt; path B (a
/// UserPromptSubmit hook on an in-memory hook runner in the runtime's dependencies) sends it
/// as the original sends hook context (lanes/t18/hook_recall_probe.ts):
/// `<system-reminder>\nUserPromptSubmit hook additional context: \n#1\n{block}\n</system-reminder>`
/// as its own user message; the prompt message is the typed text on both paths, and both
/// paths save the typed text as the prompt.
#[test]
fn the_recall_block_reaches_the_model_as_hook_context_on_the_runtime() {
    let _home = HomeGuard::new();
    let answers = || {
        vec![
            Answer::Full(answer("The kernel table rotates the lattice code.")),
            Answer::Full(answer("Recalled.")),
        ]
    };
    let first = "How is the lattice code of a vector rotated?";
    let second = "lattice code rotation";
    let mut blocks = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("hook-recall-{path}"));
        let memory = scratch_memory(&dir);
        let server = serve(answers());
        let project = dir.join("project").display().to_string();
        let store = ScreenStore::open(dir.join("sessions.sqlite").to_str().unwrap()).unwrap();
        let two_id;
        if path == "a" {
            let session = safe_session(&project).with_memory(memory.clone());
            run_screen_loop_in(
                session.clone(),
                &server.base_url,
                first,
                &Script::default(),
                conversation(),
            );
            memory.flush();
            let next = safe_session(&project)
                .with_memory(memory.clone())
                .with_store(store.clone());
            two_id = next.session_id.clone();
            let (_, end, _) = run_screen_loop_in(
                next,
                &server.base_url,
                second,
                &Script::default(),
                conversation(),
            );
            assert_eq!(end, TurnEnd::Complete);
        } else {
            let extras = ChatRuntimeExtras {
                memory: Some(memory.clone()),
                ..ChatRuntimeExtras::default()
            };
            let one = format!("ses_hook_recall_one_{}", std::process::id());
            let (runtime, _) = build_runtime(&dir, &server.base_url, &one, &extras).unwrap();
            let mut view = RuntimeView::new(&one, &project);
            run_runtime_turn(
                &runtime,
                &mut view,
                first,
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            memory.flush();
            two_id = safe_session("/").session_id;
            let extras = ChatRuntimeExtras {
                memory: Some(memory.clone()),
                session_store: Some(store.sqlite()),
                ..ChatRuntimeExtras::default()
            };
            let (runtime, _) = build_runtime(&dir, &server.base_url, &two_id, &extras).unwrap();
            let mut view = RuntimeView::new(&two_id, &project);
            let (chat, end, _) = run_runtime_turn(
                &runtime,
                &mut view,
                second,
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            assert_eq!(end, TurnEnd::Complete);
            assert!(chat.last_recall.is_some(), "path B: the dim row");
        }
        let bodies = server.finish();
        assert_eq!(bodies.len(), 2, "path {path}");
        let messages = whole_messages(&bodies[1]);
        let at = messages
            .iter()
            .position(|(role, text)| role == "user" && text == second)
            .unwrap_or_else(|| panic!("path {path}: the typed prompt as its own message"));
        for (index, (role, text)) in messages.iter().enumerate() {
            let head: String = text.chars().take(90).collect();
            eprintln!("path {path} request 2 [{index}] {role}: {head:?}");
        }
        let recall_at = messages
            .iter()
            .position(|(_, text)| text.contains(xksm::harness::RECALL_HEADER))
            .unwrap_or_else(|| panic!("path {path}: the recall block in request 2"));
        let (role, text) = &messages[recall_at];
        eprintln!("path {path} recall message [{recall_at}], prompt [{at}] ({role}):\n{text}");
        let inner = if path == "a" {
            assert_eq!((role.as_str(), recall_at + 2), ("user", at), "path A");
            text.strip_prefix("<system-reminder>\n")
                .and_then(|rest| rest.strip_suffix("</system-reminder>"))
                .expect("path A: the memory's reminder")
        } else {
            // Run 8 item 4: with the original's default `supportsMidConversationSystem: false`
            // the hook context is its own `user` `<system-reminder>` message before the agent
            // listing and the prompt, at the position path A's reminder has
            // (lanes/t18/message_roles_probe.ts). The text keeps the runtime's header line.
            assert_eq!((role.as_str(), recall_at + 2), ("user", at), "path B");
            text.strip_prefix("<system-reminder>\nUserPromptSubmit hook additional context: \n#1\n")
                .and_then(|rest| rest.strip_suffix("</system-reminder>"))
                .map(str::trim_end)
                .expect("path B: the hook context text")
        };
        assert!(inner.starts_with(xksm::harness::RECALL_HEADER));
        assert!(inner.contains(first), "path {path}: session one recalled");
        // The header line of each recalled turn names its time and session: neutralised.
        let neutral_block = inner
            .trim_end()
            .lines()
            .map(|line| {
                if line.starts_with('[') {
                    line.split(" | ").nth(1).unwrap_or("").to_string()
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        blocks.push(neutral_block);
        let loaded = store.load(&two_id).expect("session two saved");
        let items = format!("{:?}", loaded.items);
        eprintln!("path {path} saved items: {items}");
        assert!(
            items.contains(&format!("{second:?}")),
            "path {path}: the typed prompt saved"
        );
        assert!(
            !items.contains(&format!("</system-reminder>\\n{second}")),
            "path {path}: no block in front of the saved prompt"
        );
    }
    assert_eq!(
        blocks[0], blocks[1],
        "the same recalled block on both paths"
    );
}

/// Run 8 item 7: `/model local/m2` typed into a screen whose configuration declares provider
/// `local` (m1 and m2, key `k-test`) at the second scripted server. The screen's own dispatch
/// of the line (`routes_to_registry` then `configured_model_command`, as `App::command` runs
/// them) moves the options to the provider's endpoint; the next turn of each path then goes
/// to that server: path A through the screen's loop, path B through a runtime built from the
/// options as `chat.rs` builds it (`ensure_runtime`). Checked: the server the request reaches,
/// its model and its key.
#[test]
fn a_typed_model_command_moves_the_next_request_on_both_paths() {
    let _home = HomeGuard::new();
    let mut seen = Vec::new();
    for path in ["a", "b"] {
        let dir = scratch(&format!("typed-model-{path}"));
        let own = serve(Vec::new());
        let configured = serve(vec![Answer::Full(answer("Two."))]);
        let (config, _, project) = declared_config(&dir, &configured.base_url);
        let config = Arc::new(config);
        let mut options = polybius::chat::parse_args(&[], |_| None).unwrap();
        options.endpoint = Endpoint::new(&own.base_url, None);
        let mut chat = conversation();
        chat.model = Some("m".to_string());
        let session = safe_session(project.to_str().unwrap()).with_config(config.clone());
        let (name, argument) = ("/model", "local/m2");
        assert!(
            polybius::chat::routes_to_registry(name, &options, &config),
            "path {path}: the screen routes /model to the configuration's registry"
        );
        let answer_text = polybius::chat::configured_model_command(
            name,
            argument,
            &mut options,
            &mut chat,
            &session,
            &config,
        );
        eprintln!(
            "path {path}: {answer_text:?}; endpoint {} key {:?} model {:?}",
            options.endpoint.base_url, options.endpoint.api_key, chat.model
        );
        let model = chat.model.clone().expect("a model after /model");
        let end = if path == "a" {
            run_screen_turn_at(session, options.endpoint.clone(), &model, "Say two.", false).1
        } else {
            let id = format!("ses_typed_model_{}", std::process::id());
            let (runtime, project_b) = build_runtime_with(
                &dir,
                &options.endpoint.base_url,
                &id,
                &ChatRuntimeExtras::default(),
                options.endpoint.api_key.clone(),
                &model,
            )
            .unwrap();
            let mut view = RuntimeView::new(&id, &project_b);
            let (_, end, _) = run_runtime_turn(
                &runtime,
                &mut view,
                "Say two.",
                &Script::default(),
                conversation(),
            );
            runtime.dispose();
            end
        };
        assert_eq!(end, TurnEnd::Complete, "path {path}");
        let auth = configured.authorizations.lock().unwrap().clone();
        let bodies = configured.finish();
        let own_bodies = own.finish_unused();
        assert!(
            own_bodies.is_empty(),
            "path {path}: nothing reaches the old endpoint"
        );
        assert_eq!(
            bodies.len(),
            1,
            "path {path}: the request reaches the provider's server"
        );
        let body: Value = serde_json::from_str(&bodies[0]).unwrap();
        seen.push((body["model"].clone(), auth));
    }
    eprintln!("A {:?}\nB {:?}", seen[0], seen[1]);
    assert_eq!(seen[0].0, "m2", "path A: the model");
    assert_eq!(
        seen[0].1,
        vec!["Bearer k-test".to_string()],
        "path A: the key"
    );
    assert_eq!(seen[0], seen[1], "both paths: endpoint, model and key");
}

/// Run 10 item 2: the original's project memory on path B is off unless the configuration
/// turns it on (`ChatRuntimeExtras::project_memory`); with it off the runtime's own switch
/// (`isProjectMemoryEnabled`) is false, so no extraction request is scheduled
/// (lanes/t18/project_memory_switch_probe.ts: `memory.enabled` false, 0 extraction requests).
#[test]
fn the_originals_project_memory_is_off_on_path_b_unless_turned_on() {
    let _home = HomeGuard::new();
    let dir = scratch("project-memory-switch");
    let mut seen = Vec::new();
    for on in [false, true] {
        let extras = ChatRuntimeExtras {
            project_memory: on,
            ..ChatRuntimeExtras::default()
        };
        let (runtime, _) =
            build_runtime(&dir, "http://127.0.0.1:9/v1", "ses_project_memory", &extras).unwrap();
        seen.push(
            zc_core::runtime::helpers::project_memory_extraction::is_project_memory_enabled(
                runtime.runtime(),
            ),
        );
        runtime.dispose();
    }
    assert_eq!(seen, [false, true], "off by default, on when turned on");
    assert!(
        !dir.join("home")
            .join(DATA_ROOT)
            .join("cli/memories")
            .exists()
            && !dir.join("storage/memories").exists(),
        "no memory files"
    );
}

// ---- run 16 ------------------------------------------------------------------------------

/// The child's prompt in `subagent_observation_probe.ts`.
const OBSERVED_TASK: &str = "CHILD-TASK-14: count the files.";

/// A server for one parent and one child whose requests race: the child's (its prompt is a
/// user message) is answered once `release` is set, the parent's in the order of `answers`.
/// Ends when `stop` is set.
fn serve_parent_and_child(
    answers: Vec<String>,
    release: Arc<std::sync::atomic::AtomicBool>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) -> (String, JoinHandle<()>) {
    use std::sync::atomic::Ordering::SeqCst;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let handle = std::thread::spawn(move || {
        let started = Instant::now();
        let mut answers = answers.into_iter();
        let mut children = Vec::new();
        while started.elapsed() < DEADLINE && !stop.load(SeqCst) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(DEADLINE)).unwrap();
            let Some(body) = read_request(&mut stream) else {
                continue;
            };
            let send = |mut stream: TcpStream, text: String| {
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    text.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(text.as_bytes());
            };
            let is_child = whole_messages(&body)
                .iter()
                .any(|(role, text)| role == "user" && text.contains(OBSERVED_TASK));
            if is_child {
                let release = release.clone();
                children.push(std::thread::spawn(move || {
                    let started = Instant::now();
                    while !release.load(SeqCst) && started.elapsed() < DEADLINE {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    send(stream, answer("CHILD-REPORT-14 done."));
                }));
            } else {
                send(stream, answers.next().unwrap_or_default());
            }
        }
        for child in children {
            child.join().unwrap();
        }
    });
    (format!("http://127.0.0.1:{port}/v1"), handle)
}

/// The mask of `subagent_observation_probe.ts` over one JSON line: UUIDs and agent ids; also
/// the time part of a message id, which the record keeps.
fn observation_masked(line: &str) -> String {
    let uuid_at = |bytes: &[u8], at: usize| -> bool {
        bytes.len() >= at + 36
            && bytes[at..at + 36]
                .iter()
                .enumerate()
                .all(|(index, byte)| match index {
                    8 | 13 => *byte == b'-',
                    14.. => byte.is_ascii_digit() || (b'a'..=b'f').contains(byte) || *byte == b'-',
                    _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(byte),
                })
    };
    let bytes = line.as_bytes();
    let mut ids = String::new();
    let mut at = 0;
    while at < line.len() {
        if uuid_at(bytes, at) {
            ids.push_str("ID");
            at += 36;
        } else {
            let c = line[at..].chars().next().unwrap();
            ids.push(c);
            at += c.len_utf8();
        }
    }
    // `agent_[0-9a-z]+` as the probe replaces it (from the left, so the child's session id
    // `sess_subagent_agent_<uuid>` becomes `sess_subagent_ID_ID`), then `msg_[0-9a-z]+`.
    let mut out = ids;
    for (mark, put) in [("agent_", "ID"), ("msg_", "T")] {
        let mut next = String::new();
        let mut rest = out.as_str();
        while let Some(found) = rest.find(mark) {
            let (before, after) = rest.split_at(found + mark.len());
            next.push_str(before);
            rest = after.trim_start_matches(|c: char| c.is_ascii_digit() || c.is_ascii_lowercase());
            if rest.len() < after.len() {
                next.push_str(put);
            }
        }
        next.push_str(rest);
        out = next;
    }
    out
}

/// The masked values: times present as `T`, positive revisions and sequence numbers as `N`.
fn observation_neutral(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (key, inner) in fields.iter_mut() {
                match key.as_str() {
                    "startedAt" | "endedAt" if inner.is_number() => *inner = json!("T"),
                    "revision" | "sequenceNumber" if inner.as_i64().is_some_and(|n| n > 0) => {
                        *inner = json!("N");
                    }
                    _ => observation_neutral(inner),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(observation_neutral),
        _ => {}
    }
}

/// Run 16 item 1: `subagent_observation.rs` itself against the record of the original's
/// application object (`lanes/t18/subagent_observation_probe.out`, 10 lines): the directory and
/// the transcript before, after a foreground child's turn, while a background child waits and
/// after it ended, and a stranger's id.
#[test]
fn the_subagent_observation_equals_the_originals_record() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let _home = HomeGuard::new();
    let mut lines: Vec<String> = Vec::new();
    for background in [false, true] {
        let name = if background {
            "background"
        } else {
            "foreground"
        };
        let dir = scratch(&format!("observation-{name}"));
        let mut input = json!({"description": "Count files", "prompt": OBSERVED_TASK,
            "subagent_type": "general-purpose"});
        if background {
            input["run_in_background"] = json!(true);
        }
        let release = Arc::new(AtomicBool::new(!background));
        let stop = Arc::new(AtomicBool::new(false));
        let (base_url, server) = serve_parent_and_child(
            vec![
                tool_call("call_agent", "Agent", input),
                answer("The child reported."),
                answer("Noted the report."),
            ],
            release.clone(),
            stop.clone(),
        );
        let store = ScreenStore::open(dir.join("sessions.sqlite").to_str().unwrap()).unwrap();
        let extras = ChatRuntimeExtras {
            session_store: Some(store.sqlite()),
            ..ChatRuntimeExtras::default()
        };
        let id = safe_session("/").session_id;
        let (runtime, project) = build_runtime(&dir, &base_url, &id, &extras).unwrap();
        let observation = runtime.subagent_observation().expect("saving is on");
        let mut out = |label: &str, mut value: Value| {
            observation_neutral(&mut value);
            lines.push(observation_masked(&format!("{label}\t{value}")));
        };
        let mut read = |when: &str| {
            let directory = observation.read_subagents(None, None).unwrap();
            let directory = serde_json::to_value(&directory).unwrap();
            let children = directory["childSessionIds"].as_array().unwrap().clone();
            out(&format!("{name} {when} directory"), directory);
            for child in children {
                let transcript = observation
                    .read_subagent_transcript(child.as_str().unwrap())
                    .unwrap();
                let mut transcript = serde_json::to_value(&transcript).unwrap();
                let mut types: Vec<Value> = Vec::new();
                for event in transcript["events"].as_array().unwrap() {
                    // Recorded by the network adapter, for which the probe has a stand-in.
                    if event["type"] != "model_network_status" && !types.contains(&event["type"]) {
                        types.push(event["type"].clone());
                    }
                }
                transcript["events"] = Value::Array(types);
                out(&format!("{name} {when} transcript"), transcript);
            }
        };
        read("before");
        let mut view = RuntimeView::new(&id, &project);
        let script = Script {
            keys: vec!["up", "up", "return"],
            ..Script::default()
        };
        let (_, end, _) =
            run_runtime_turn(&runtime, &mut view, "Use a child.", &script, conversation());
        assert_eq!(end, TurnEnd::Complete, "{name}");
        // As the probe: once the child's request is out.
        let started = Instant::now();
        loop {
            let children = observation
                .read_subagents(None, None)
                .unwrap()
                .child_session_ids;
            let asked = children.iter().any(|child| {
                observation
                    .read_subagent_transcript(child)
                    .unwrap()
                    .events
                    .iter()
                    .any(|event| {
                        event.type_
                            == zc_contracts::events::session_events::SessionEventType::ModelRequest
                    })
            });
            if asked {
                break;
            }
            assert!(started.elapsed() < DEADLINE, "the child asks in time");
            std::thread::sleep(Duration::from_millis(20));
        }
        read("after the turn");
        if background {
            release.store(true, SeqCst);
            let started = Instant::now();
            while observation
                .read_subagents(None, None)
                .unwrap()
                .ended
                .items
                .is_empty()
            {
                assert!(started.elapsed() < DEADLINE, "the child ends in time");
                std::thread::sleep(Duration::from_millis(20));
            }
            read("after the child");
        }
        let error = observation
            .read_subagent_transcript("sess_nobody")
            .expect_err("a stranger's id");
        out(
            &format!("{name} stranger"),
            json!(format!("Error: {}", error.message())),
        );
        runtime.dispose();
        stop.store(true, SeqCst);
        server.join().unwrap();
    }
    let record: Vec<String> = include_str!("../../../lanes/t18/subagent_observation_probe.out")
        .lines()
        .map(observation_masked)
        .collect();
    for (index, line) in lines.iter().enumerate() {
        if record.get(index) != Some(line) {
            eprintln!(
                "line {index}\n  original {:?}\n  port     {line:?}",
                record.get(index)
            );
        }
    }
    let values = |lines: &[String]| -> Vec<(String, Value)> {
        lines
            .iter()
            .map(|line| {
                let (label, value) = line.split_once('\t').unwrap();
                (label.to_string(), serde_json::from_str(value).unwrap())
            })
            .collect()
    };
    assert_eq!(record.len(), 10, "the record's lines");
    assert_eq!(values(&lines), values(&record));
}

/// An execution port that starts nothing: it notes each program it is asked for and answers as a
/// machine that has none of them.
#[derive(Default)]
struct NoPrograms(Mutex<Vec<String>>);

impl zc_contracts::interfaces::execution_port::ExecutionPort for NoPrograms {
    fn run(
        &self,
        request: &zc_contracts::interfaces::execution_port::ExecutionRequest,
        _options: &zc_contracts::interfaces::execution_port::ExecutionRunOptions,
        _cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::execution_port::ExecutionResult,
        zc_contracts::interfaces::session_port::PortError,
    > {
        use zc_contracts::interfaces::execution_port::{
            ExecutionCommand, ExecutionResult, ExecutionStatus, ExecutionStreamResult,
        };
        if let ExecutionCommand::Argv { file, args } = &request.command {
            let args = args.clone().unwrap_or_default().join(" ");
            self.0.lock().unwrap().push(format!("{file} {args}"));
        }
        let nothing = || ExecutionStreamResult {
            text: String::new(),
            bytes: 0,
            truncated: false,
            artifact_path: None,
            artifact_bytes: None,
            artifact_truncated: None,
        };
        Ok(ExecutionResult {
            status: ExecutionStatus::Failed,
            exit_code: Some(127),
            signal: None,
            stdout: nothing(),
            stderr: nothing(),
            duration_ms: 1,
            timed_out: false,
            cancelled: false,
            started_at: 0,
            completed_at: 0,
            pid: None,
            error: None,
            resolved_cwd: None,
        })
    }
}

/// One turn on the runtime as the screen builds it, whose model reads `file` (written with
/// `bytes`) with the further `input` of the Read tool; the bodies of its requests. The
/// configuration declares the provider `seeing` with a model that takes pictures and PDF files;
/// `model` is what `/model` selects before the turn (`None`: the session's own model `m`). Every
/// program the runtime asks for goes to `programs`.
fn read_a_medium(
    name: &str,
    model: Option<&str>,
    medium: (&str, &[u8]),
    input: Value,
    programs: Arc<NoPrograms>,
) -> Vec<String> {
    let extras = ChatRuntimeExtras::default();
    read_a_medium_as(name, "m", extras, model, medium, input, programs)
}

/// [`read_a_medium`] in a session of its `own` model, with further `extras` (the session's
/// provider id).
fn read_a_medium_as(
    name: &str,
    own: &str,
    extras: ChatRuntimeExtras,
    model: Option<&str>,
    (file, bytes): (&str, &[u8]),
    input: Value,
    programs: Arc<NoPrograms>,
) -> Vec<String> {
    use polybius::chat_config::{ScreenConfig, ScreenConfigInputs};
    let dir = scratch(name);
    let project = dir.join("project").display().to_string();
    let home = dir.join("home").display().to_string();
    let path = dir.join("project").join(file);
    fs::write(&path, bytes).unwrap();
    let mut arguments = input;
    arguments["file_path"] = json!(path.display().to_string());
    let server = serve(vec![
        Answer::Full(tool_call("call_1", "Read", arguments)),
        Answer::Full(answer("Seen.")),
    ]);
    let user = dir.join("home").join(DATA_ROOT).join("cli/config.json");
    fs::create_dir_all(user.parent().unwrap()).unwrap();
    let declared = json!({"provider": {"seeing": {
        "kind": "openai-compatible",
        "options": {"baseURL": server.base_url, "apiKey": "k-test"},
        "models": {"glm-5.3-flash": {"limit": {"context": 32768, "output": 4096}}}
    }}});
    fs::write(&user, declared.to_string()).unwrap();
    let config = ScreenConfig::load(&ScreenConfigInputs {
        home: home.clone(),
        working_directory: project.clone(),
        env: vec![("HOME".to_string(), home.clone())],
        ..ScreenConfigInputs::default()
    });
    let session = safe_session(&project);
    let session_id = format!("ses_{name}_{}", std::process::id());
    let mut env = EnvRecord::new();
    env.insert("HOME".to_string(), home.clone());
    let mut runtime = build_chat_runtime_with(
        &ChatRuntimeInput {
            session_id: session_id.clone(),
            working_directory: project.clone(),
            home,
            storage_root: dir.join("storage").display().to_string(),
            base_url: server.base_url.clone(),
            api_key: None,
            model: own.to_string(),
            env,
            execution_port: Some(programs),
            file_system_port: Some(session.file_system.clone()),
            http_client_port: Some(session.http_client.clone()),
            bash_background_lifecycle: None,
        },
        &ChatRuntimeExtras {
            grants: Some(session.clone()),
            providers: config.registry_providers(),
            ..extras
        },
    )
    .unwrap();
    if let Some(model) = model {
        runtime.set_model(model).expect("the model is selectable");
    }
    let mut view = RuntimeView::new(&session_id, &project);
    let (_, end, _) = run_runtime_turn(
        &runtime,
        &mut view,
        "Read it.",
        &Script::default(),
        conversation(),
    );
    runtime.dispose();
    let bodies = server.finish();
    assert_eq!(end, TurnEnd::Complete);
    assert_eq!(bodies.len(), 2, "the call, then the answer to its result");
    bodies
}

/// The content of the tool results in a request, as JSON text.
fn tool_results(body: &str) -> String {
    let body: Value = serde_json::from_str(body).unwrap();
    let messages = body["messages"].as_array().unwrap();
    let results: Vec<&Value> = messages.iter().filter(|m| m["role"] == "tool").collect();
    json!(results).to_string()
}

/// A PNG of one pixel, base64.
const DOT_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// The runtime of the screen has an image processor: a picture that the model reads is in the
/// next request, when the selected model takes pictures.
#[test]
fn a_picture_that_a_configured_model_reads_reaches_it() {
    let _home = HomeGuard::new();
    let bodies = read_a_medium(
        "picture-seeing",
        Some("seeing/glm-5.3-flash"),
        ("dot.png", &zc_libs::codec::base64_decode_lenient(DOT_PNG)),
        json!({}),
        Arc::default(),
    );
    assert!(
        bodies[1].contains(&format!("data:image/png;base64,{DOT_PNG}")),
        "{}",
        tool_results(&bodies[1])
    );
}

/// What the session's own model gets for the same picture: the screen's model rule declares no
/// picture input, so the core sends its replacement text.
#[test]
fn a_picture_that_the_sessions_own_model_reads_is_left_out_with_a_text() {
    let _home = HomeGuard::new();
    let bodies = read_a_medium(
        "picture-own",
        None,
        ("dot.png", &zc_libs::codec::base64_decode_lenient(DOT_PNG)),
        json!({}),
        Arc::default(),
    );
    assert!(!bodies[1].contains(DOT_PNG), "no picture in the request");
    assert!(
        bodies[1].contains("the selected model does not support image input."),
        "{}",
        tool_results(&bodies[1])
    );
}

/// The runtime of the screen has a PDF port, and it asks the session's execution port for its
/// programs. The double has none, so the port answers before it makes a directory.
#[test]
fn a_range_of_pdf_pages_asks_the_sessions_execution_port() {
    let _home = HomeGuard::new();
    let programs = Arc::new(NoPrograms::default());
    let bodies = read_a_medium(
        "pdf-pages",
        Some("seeing/glm-5.3-flash"),
        ("a.pdf", b"%PDF-1.4\n"),
        json!({"pages": "1-2"}),
        programs.clone(),
    );
    assert!(
        bodies[1].contains("pdftoppm is not installed."),
        "{}",
        tool_results(&bodies[1])
    );
    let asked = programs.0.lock().unwrap().clone();
    let of_the_port: Vec<&String> = asked.iter().filter(|a| a.starts_with("pdf")).collect();
    assert_eq!(of_the_port, ["pdftoppm -v"]);
}

/// The models of the session's own provider keep the input format their configuration resolves
/// to: the session's own model, and another one selected later beside an own model that no
/// configuration describes.
#[test]
fn a_picture_reaches_the_configured_models_of_the_sessions_own_provider() {
    let _home = HomeGuard::new();
    let picture = zc_libs::codec::base64_decode_lenient(DOT_PNG);
    let missing: Vec<String> = [
        ("picture-own-configured", "glm-5.3-flash", None),
        ("picture-own-switched", "m", Some("seeing/glm-5.3-flash")),
    ]
    .into_iter()
    .filter_map(|(name, own, model)| {
        let extras = ChatRuntimeExtras {
            provider_id: Some("seeing".to_string()),
            ..ChatRuntimeExtras::default()
        };
        let medium = ("dot.png", picture.as_slice());
        let bodies = read_a_medium_as(name, own, extras, model, medium, json!({}), Arc::default());
        let request: Value = serde_json::from_str(&bodies[1]).unwrap();
        assert_eq!(request["model"], "glm-5.3-flash", "{name}");
        (!bodies[1].contains(&format!("data:image/png;base64,{DOT_PNG}")))
            .then(|| format!("{name}: {}", tool_results(&bodies[1])))
    })
    .collect();
    assert!(missing.is_empty(), "{missing:#?}");
}

/// A model that no configuration describes gets the replacement text also on a provider whose
/// other model takes pictures.
#[test]
fn an_undescribed_model_inherits_no_picture_input_from_its_provider() {
    let _home = HomeGuard::new();
    let extras = ChatRuntimeExtras {
        provider_id: Some("seeing".to_string()),
        models: vec!["m2".to_string()],
        ..ChatRuntimeExtras::default()
    };
    let bodies = read_a_medium_as(
        "picture-undescribed",
        "glm-5.3-flash",
        extras,
        Some("m2"),
        ("dot.png", &zc_libs::codec::base64_decode_lenient(DOT_PNG)),
        json!({}),
        Arc::default(),
    );
    assert!(!bodies[1].contains(DOT_PNG), "no picture in the request");
    assert!(
        bodies[1].contains("the selected model does not support image input."),
        "{}",
        tool_results(&bodies[1])
    );
}
