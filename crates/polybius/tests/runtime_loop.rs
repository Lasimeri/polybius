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
use polybius::chat_runtime::{ChatRuntimeInput, build_chat_runtime};
use polybius::chat_runtime_events::RuntimeView;
use polybius::chat_session::ChatSession;
use polybius::chat_state::Conversation;
use polybius::chat_tools::ChatTools;
use polybius::chat_view::{Frame, Ui, build};
use serde_json::{Value, json};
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

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("runtime-loop-{}", std::process::id()))
        .join(name);
    fs::create_dir_all(dir.join("home")).unwrap();
    fs::create_dir_all(dir.join("project")).unwrap();
    dir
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
}

/// The scripted server: answers the requests in order, records their bodies.
struct Server {
    base_url: String,
    bodies: Arc<Mutex<Vec<String>>>,
    handle: Option<JoinHandle<()>>,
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
                    if answers.len() == 0 && open.is_empty() {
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
            let (text, hang) = match answers.next() {
                Some(Answer::Full(text)) => (text, false),
                Some(Answer::Hang(text)) => (text, true),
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
    }
}

impl Server {
    fn finish(mut self) -> Vec<String> {
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
        self.bodies.lock().unwrap().clone()
    }
}

fn screen(chat: &Conversation, cols: u16, rows: u16) -> Vec<String> {
    let theme = Theme::dark();
    let composer = TextArea::new();
    let scroll = ScrollState::following();
    let ui = Ui::default();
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
}

/// Whether Escape is due now (asked once per event; true at most once).
fn escape_due(script: &Script, chat: &Conversation, cancel: &CancelToken) -> bool {
    script.escape
        && !cancel.is_cancelled()
        && chat
            .active_reply()
            .is_some_and(|reply| !reply.text().is_empty())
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
        for key in self.keys.drain(..) {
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
    let (tx, rx) = mailbox();
    let cancel = CancelToken::new();
    let mut chat = conversation();
    let (turn, messages) = chat.begin_turn(prompt, &[]);
    let session = ChatSession::new(dir.join("project").to_str().unwrap());
    let mut tools = ChatTools::new(session.clone());
    tools.set_prompter(Arc::new(ScreenPrompter::new(tx.clone(), turn, session)));
    let mut panel = Panel {
        keys: script.keys.clone(),
        ..Panel::default()
    };
    let spec = TurnSpec {
        turn,
        endpoint: Endpoint::new(base_url, None),
        model: "m".to_string(),
        sampling: Sampling::default(),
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
    let mut panel = Panel {
        keys: script.keys.clone(),
        ..Panel::default()
    };
    let project = dir.join("project").display().to_string();
    let home = dir.join("home").display().to_string();
    let mut env = EnvRecord::new();
    env.insert("HOME".to_string(), home.clone());
    let session_id = format!("ses_runtime_loop_{}", std::process::id());
    let session = ChatSession::new(&project);
    let runtime = build_chat_runtime(&ChatRuntimeInput {
        session_id: session_id.clone(),
        working_directory: project.clone(),
        home,
        storage_root: dir.join("storage").display().to_string(),
        base_url: base_url.to_string(),
        api_key: None,
        model: "m".to_string(),
        env,
        execution_port: None,
        file_system_port: Some(session.file_system.clone()),
        http_client_port: Some(session.http_client.clone()),
    })?;
    let mut view = RuntimeView::new(&session_id, &project);
    let (tx, rx) = mailbox();
    let cancel = CancelToken::new();
    let mut chat = conversation();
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
    runtime.dispose();
    eprintln!(
        "path B status {:?}, last error {:?}",
        view.state.status, view.state.last_error
    );
    Ok((chat, end.unwrap(), panel.statuses))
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
