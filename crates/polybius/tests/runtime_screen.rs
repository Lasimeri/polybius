//! The chat screen as a whole program under a pseudo-terminal, on its own loop (path A) and on
//! the ported runtime (path B, `--runtime`), against a scripted model on the loopback address.
//!
//! Each scenario starts the built binary (`polybius chat`) twice under `zc_testkit::pty_driver`,
//! in a scratch project, with every directory the program derives from its environment (HOME,
//! `ZCODE_STORAGE_DIR`, `XKSM_HOME`, the session database, TMPDIR) set to a scratch one under
//! `CARGO_TARGET_TMPDIR` (asserted), the memory off (on in the two memory scenarios of run 11,
//! with `XKSM_HOME` the scratch one and `XKSID_DISABLE=1`), and an environment that holds nothing else
//! of the machine but `PATH`. A scenario waits on screen content with a deadline, ends the
//! program with the quit key (killed after a deadline) and observes its exit. It compares the
//! transcript rows of both runs and names every row that differs.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use zc_rt::child::ChildSpec;
use zc_testkit::pty_driver::{PtyDriver, Screen};

/// The home data root's directory name (R-ROOT-1: it becomes `.polybius` in a later sweep;
/// lines added from run 10 on take it from here).
const DATA_ROOT: &str = ".polybius";

/// How long any one wait of a scenario may take.
const DEADLINE: Duration = Duration::from_secs(30);
/// How long the program may take to exit after the quit key before it is killed.
const EXIT_DEADLINE: Duration = Duration::from_secs(10);
const ROWS: u16 = 30;
const COLS: u16 = 100;

// ---------------------------------------------------------------------------------------------
// Scratch directories
// ---------------------------------------------------------------------------------------------

/// A scenario's scratch directory for one path: `project`, `home`, `storage`, `xksm`, `db`,
/// `tmp`, every one under `CARGO_TARGET_TMPDIR`.
///
/// (run 15) Both paths of a scenario run in the SAME directory, `<scenario>/run`, one after the
/// other; when a run is over its directory is renamed to `<scenario>/<path>`. A screen that
/// shows a scratch path therefore shows the same characters on both paths and wraps them at the
/// same column, whatever the length of the build directory's path is. (Before, the paths ended
/// in `/a` and `/b`, and a mask looked for them inside one screen row: a comparison passed or
/// failed by the length of the build directory's path.)
struct Scratch {
    root: PathBuf,
    /// `a` or `b` (or the scenario's own name of the variant): the directory's final name.
    path: String,
}

/// The variable that lengthens every scratch path by that many characters: the control that no
/// scenario depends on where a printed path wraps (lanes/t18/STATUS.md, run 15).
const PATH_PAD: &str = "RUNTIME_SCREEN_PATH_PAD";

impl Scratch {
    fn new(scenario: &str, path: &str) -> Scratch {
        let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let pad = std::env::var(PATH_PAD)
            .ok()
            .map_or(0, |text| text.parse::<usize>().expect("a number"));
        let root = tmp
            .join(format!(
                "runtime-screen-{}{}",
                std::process::id(),
                "p".repeat(pad)
            ))
            .join(scenario)
            .join("run");
        assert!(!root.exists(), "{} is in use", root.display());
        for leaf in ["project", "home", "storage", "xksm", "db", "tmp"] {
            let dir = root.join(leaf);
            assert!(
                dir.starts_with(tmp),
                "{leaf} lies under CARGO_TARGET_TMPDIR"
            );
            fs::create_dir_all(&dir).unwrap();
        }
        Scratch {
            root,
            path: path.to_string(),
        }
    }

    fn dir(&self, leaf: &str) -> PathBuf {
        self.root.join(leaf)
    }
}

impl Drop for Scratch {
    /// The run is over: its directory takes its final name.
    fn drop(&mut self) {
        let renamed = fs::rename(&self.root, self.root.with_file_name(&self.path));
        if !std::thread::panicking() {
            renamed.expect("the run's directory takes its final name");
        }
    }
}

/// Every entry below `dir` (recursively), sorted.
fn entries_below(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<String>) {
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
    walk(dir, &mut out);
    out.sort();
    out
}

/// Asserts at the end of a scenario that the test process's own HOME received nothing.
struct HomeGuard(Vec<String>);

impl HomeGuard {
    fn home() -> Option<PathBuf> {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
    }

    fn new() -> HomeGuard {
        HomeGuard(Self::home().map(|h| entries_below(&h)).unwrap_or_default())
    }
}

impl Drop for HomeGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let after = Self::home().map(|h| entries_below(&h)).unwrap_or_default();
        let new: Vec<&String> = after.iter().filter(|e| !self.0.contains(e)).collect();
        assert!(
            new.is_empty(),
            "the scenario wrote into the test's HOME: {new:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The scripted model server
// ---------------------------------------------------------------------------------------------

fn chunk(choice: Value) -> String {
    let body = json!({
        "id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 1, "model": "m",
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
            "usage": {"prompt_tokens": prompt, "completion_tokens": completion,
                      "total_tokens": prompt + completion},
        })
    ));
    out.push_str("data: [DONE]\n\n");
    out
}

fn answer(text: &str) -> String {
    let mut out = delta(json!({"role": "assistant", "content": text}));
    out.push_str(&finish("stop", 40, 3));
    out
}

fn tool_call(id: &str, name: &str, arguments: Value) -> String {
    let mut out = delta(json!({"role": "assistant", "tool_calls": [{
        "index": 0, "id": id, "type": "function",
        "function": {"name": name, "arguments": arguments.to_string()},
    }]}));
    out.push_str(&finish("tool_calls", 50, 12));
    out
}

/// One scripted answer of a chat completions request.
#[derive(Clone)]
enum Answer {
    /// The whole body, then the connection closes.
    Full(String),
    /// The first body, then (once the server's `release` flag is set) the second.
    Paused(String, String),
    /// The body, then the connection stays open until the client goes (or the deadline).
    Hang(String),
}

/// One recorded request: method and path, body.
#[derive(Clone, Debug)]
struct Request {
    path: String,
    body: String,
    /// The `authorization` header's value ("" when the request had none; run 10).
    auth: String,
}

/// The `authorization` header of a request head ("" when it has none).
fn auth_header(head: &str) -> String {
    head.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("authorization")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default()
}

/// The scripted server: `GET .../models` answers `models`; a title request (one whose body
/// carries the title generator's instruction) answers `Title.`; every other POST takes the next
/// scripted answer.
struct Server {
    base_url: String,
    requests: Arc<Mutex<Vec<Request>>>,
    release: Arc<AtomicBool>,
    /// (run 21) Of every [`Answer::Paused`]: the time before its first body was written and the
    /// time before its second was.
    pauses: Arc<Mutex<Vec<(Instant, Instant)>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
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
    let head = String::from_utf8_lossy(&data[..header_end]).into_owned();
    let line = head.lines().next().unwrap_or_default().to_string();
    let lower = head.to_lowercase();
    let length = lower
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse::<usize>().ok());
    let chunked = lower.contains("transfer-encoding: chunked");
    let mut body = data[header_end..].to_vec();
    if let Some(length) = length {
        while body.len() < length {
            let n = stream.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
    } else if chunked {
        while !body.ends_with(b"0\r\n\r\n") {
            let n = stream.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        let mut out = Vec::new();
        let mut rest = body.as_slice();
        while let Some(end) = rest.windows(2).position(|w| w == b"\r\n") {
            let size = usize::from_str_radix(String::from_utf8_lossy(&rest[..end]).trim(), 16)
                .unwrap_or(0);
            if size == 0 {
                break;
            }
            let start = end + 2;
            out.extend_from_slice(&rest[start..start + size]);
            rest = &rest[start + size + 2..];
        }
        body = out;
    }
    Some((
        format!("{line}\n{}", auth_header(&head)),
        String::from_utf8_lossy(&body).into_owned(),
    ))
}

fn write_sse(stream: &mut TcpStream, text: &str) {
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        text.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(text.as_bytes());
    let _ = stream.flush();
}

/// Whether a body is the title generator's request (it is answered `Title.` and takes no
/// scripted answer).
fn is_title_request(body: &str) -> bool {
    body.contains("This is a title-generation task")
}

/// Whether a body is the project memory extraction request the runtime sends after a turn
/// with tool calls (path B only; answered `Nothing to save.`, takes no scripted answer).
fn is_memory_request(body: &str) -> bool {
    body.contains("You are now acting as the memory extraction subagent")
}

/// (run 14) The first words of the prompt the subagent scenarios give the child.
const CHILD_TASK: &str = "CHILD-TASK-14";

/// (run 14) Whether a body is a subagent's request: its own prompt is a user message (the
/// main session holds it only in the arguments of its Agent call). Answered by
/// [`child_answer`] once the server's `release` flag is set, on a thread of its own, so the main
/// session's requests keep their scripted order; it takes no scripted answer.
fn is_child_request(body: &str) -> bool {
    body.contains(CHILD_TASK)
        && messages(body)
            .iter()
            .any(|(role, text)| role == "user" && text.starts_with(CHILD_TASK))
}

fn child_answer(mut stream: TcpStream, release: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let started = Instant::now();
        while !release.load(Ordering::SeqCst) && started.elapsed() < DEADLINE {
            std::thread::sleep(Duration::from_millis(5));
        }
        write_sse(&mut stream, &answer("CHILD-REPORT-14 done."));
    });
}

/// A request that is neither a turn's nor a compaction's.
fn is_side_request(body: &str) -> bool {
    is_title_request(body) || is_memory_request(body) || is_child_request(body)
}

/// The title answer: a streamed one when the request streams, else one JSON completion.
fn title_answer(stream: &mut TcpStream, body: &str) {
    let content = "{\"title\":\"Screen title\"}";
    if body.contains("\"stream\":true") {
        write_sse(stream, &answer(content));
        return;
    }
    let text = json!({
        "id": "chatcmpl-title", "object": "chat.completion", "created": 1, "model": "m",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content},
                     "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
    })
    .to_string();
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        text.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(text.as_bytes());
}

fn serve(models: &[&str], answers: Vec<Answer>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    let release = Arc::new(AtomicBool::new(false));
    let released = release.clone();
    let pauses = Arc::new(Mutex::new(Vec::new()));
    let noted = pauses.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let model_list = json!({
        "object": "list",
        // (run 14) `ID@TOKENS` reports a context window as llama.cpp does (`meta.n_ctx`).
        "data": models.iter().map(|id| match id.split_once('@') {
            Some((id, window)) => json!({"id": id, "object": "model",
                "meta": {"n_ctx": window.parse::<u64>().unwrap()}}),
            None => json!({"id": id, "object": "model"}),
        }).collect::<Vec<_>>(),
    })
    .to_string();
    let handle = std::thread::spawn(move || {
        let started = Instant::now();
        let mut answers = answers.into_iter();
        let mut open: Vec<TcpStream> = Vec::new();
        while started.elapsed() < Duration::from_secs(120) && !stopped.load(Ordering::SeqCst) {
            let (mut stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(_) => {
                    // A hanging answer's connection is dropped once the client left.
                    open.retain(|stream| {
                        let mut probe = [0u8; 1];
                        let _ = stream.set_nonblocking(true);
                        matches!(stream.peek(&mut probe),
                            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock)
                    });
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(DEADLINE)).unwrap();
            let Some((line_and_auth, body)) = read_request(&mut stream) else {
                continue;
            };
            let (line, auth) = line_and_auth
                .split_once('\n')
                .map(|(line, auth)| (line.to_string(), auth.to_string()))
                .unwrap_or_default();
            let path = line
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_string();
            recorded.lock().unwrap().push(Request {
                path: path.clone(),
                body: body.clone(),
                auth,
            });
            if line.starts_with("GET") && path.ends_with("/models") {
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    model_list.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(model_list.as_bytes());
                continue;
            }
            if is_title_request(&body) {
                title_answer(&mut stream, &body);
                continue;
            }
            if is_child_request(&body) {
                child_answer(stream, released.clone());
                continue;
            }
            if is_memory_request(&body) {
                write_sse(&mut stream, &answer("Nothing to save."));
                continue;
            }
            match answers.next() {
                Some(Answer::Full(text)) => write_sse(&mut stream, &text),
                Some(Answer::Hang(text)) => {
                    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(text.as_bytes());
                    let _ = stream.flush();
                    open.push(stream);
                }
                Some(Answer::Paused(first, rest)) => {
                    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
                    let before_first = Instant::now();
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(first.as_bytes());
                    let _ = stream.flush();
                    let paused = Instant::now();
                    while !released.load(Ordering::SeqCst) && paused.elapsed() < DEADLINE {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    noted.lock().unwrap().push((before_first, Instant::now()));
                    let _ = stream.write_all(rest.as_bytes());
                    let _ = stream.flush();
                }
                None => {
                    let _ = stream.write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                    );
                }
            }
        }
    });
    Server {
        base_url: format!("http://127.0.0.1:{port}/v1"),
        requests,
        release,
        pauses,
        stop,
        handle: Some(handle),
    }
}

impl Server {
    /// The bodies of the chat completions requests that are not title requests, in order.
    fn turn_bodies(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.path.ends_with("/chat/completions") && !is_side_request(&r.body))
            .map(|r| r.body.clone())
            .collect()
    }

    /// (run 10) The `authorization` header of each turn request, in order.
    fn turn_auths(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.path.ends_with("/chat/completions") && !is_side_request(&r.body))
            .map(|r| r.auth.clone())
            .collect()
    }

    /// How many project memory extraction requests arrived.
    fn memory_requests(&self) -> usize {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| is_memory_request(&r.body))
            .count()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.release.store(true, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The program
// ---------------------------------------------------------------------------------------------

/// The program under the pseudo-terminal; killed on drop when it has not exited.
struct Program {
    driver: PtyDriver,
    exited: bool,
    /// The server's requests, shown when a wait fails.
    seen: Option<Arc<Mutex<Vec<Request>>>>,
}

/// The environment of the program: `PATH` of the test process, the terminal, and every
/// directory it derives from its environment set to a scratch one.
fn program_env(scratch: &Scratch) -> Vec<(String, String)> {
    let path = |leaf: &str| scratch.dir(leaf).display().to_string();
    vec![
        ("PATH".into(), std::env::var("PATH").unwrap_or_default()),
        ("TERM".into(), "xterm-256color".into()),
        ("LANG".into(), "C.UTF-8".into()),
        ("HOME".into(), path("home")),
        ("TMPDIR".into(), path("tmp")),
        ("ZCODE_STORAGE_DIR".into(), path("storage")),
        ("XKSM_HOME".into(), path("xksm")),
        (
            "ZCODE_SESSION_DB_PATH".into(),
            scratch
                .dir("db")
                .join("sessions.sqlite")
                .display()
                .to_string(),
        ),
        ("POLYBIUS_MEMORY".into(), "off".into()),
    ]
}

impl Program {
    fn start(scratch: &Scratch, args: &[&str]) -> Program {
        Program::start_env(scratch, args, &[])
    }

    /// (run 10) [`Program::start`] with variables beside [`program_env`]'s.
    fn start_env(scratch: &Scratch, args: &[&str], extra: &[(&str, &str)]) -> Program {
        let mut env = program_env(scratch);
        env.extend(
            extra
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        );
        Program::start_with(scratch, args, env)
    }

    /// (R-ROOT-1) Starts the program with exactly the variables `env` (a later pair of a
    /// name replaces an earlier one).
    fn start_with(scratch: &Scratch, args: &[&str], env: Vec<(String, String)>) -> Program {
        let mut spec = ChildSpec::new(env!("CARGO_BIN_EXE_polybius"))
            .arg("chat")
            .args(args.iter().copied())
            .cwd(scratch.dir("project"))
            .clear_env();
        for (key, value) in env {
            spec = spec.env(key, value);
        }
        let driver = PtyDriver::spawn_spec(&spec, ROWS, COLS).expect("the program starts");
        Program {
            driver,
            exited: false,
            seen: None,
        }
    }

    /// Starts the program against `server` (its requests are shown when a wait fails).
    fn against(scratch: &Scratch, server: &Server, args: &[&str]) -> Program {
        let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
        all.extend(args.iter().copied());
        let mut program = Program::start(scratch, &all);
        program.seen = Some(server.requests.clone());
        program
    }

    fn requests_text(&self) -> String {
        let Some(seen) = &self.seen else {
            return String::new();
        };
        seen.lock()
            .unwrap()
            .iter()
            .map(|r| {
                let body: String = r.body.chars().rev().take(600).collect();
                format!("{} ...{}", r.path, body.chars().rev().collect::<String>())
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn wait_text(&mut self, needle: &str) {
        self.wait(&format!("{needle:?}"), |screen| screen.contains(needle));
    }

    fn wait(&mut self, what: &str, predicate: impl FnMut(&Screen) -> bool) {
        if let Err(error) = self.driver.wait_for(predicate, DEADLINE) {
            panic!(
                "waiting for {what}: {error}\nrequests:\n{}",
                self.requests_text()
            );
        }
    }

    fn keys(&mut self, keys: &[u8]) {
        self.driver.send_keys(keys).unwrap();
    }

    /// Types `text` and Enter.
    fn submit(&mut self, text: &str) {
        self.driver.send_str(text).unwrap();
        // Let the screen take the text as typed before Enter (a paste would hold the Enter).
        let _ = self
            .driver
            .settle(Duration::from_millis(50), Duration::from_millis(500));
        self.keys(b"\r");
    }

    fn rows(&self) -> Vec<String> {
        let screen = self.driver.screen();
        (0..screen.rows()).map(|row| screen.row_text(row)).collect()
    }

    /// Ends the program with the quit key (Ctrl+D on an empty input box); kills it after
    /// `EXIT_DEADLINE`. Returns whether it exited by itself.
    fn quit(&mut self) -> bool {
        let _ = self.driver.send_keys(b"\x15");
        let _ = self.driver.send_keys(b"\x04");
        let by_itself = self.driver.wait_exit(EXIT_DEADLINE).is_ok();
        if !by_itself {
            let _ = self.driver.kill();
            let _ = self.driver.wait_exit(EXIT_DEADLINE);
        }
        self.exited = true;
        by_itself
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        if !self.exited {
            let _ = self.driver.kill();
            let _ = self.driver.wait_exit(EXIT_DEADLINE);
        }
    }
}

fn dump(rows: &[String]) -> String {
    rows.iter()
        .enumerate()
        .map(|(i, row)| format!("{i:2}|{row}"))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------------------------
// Running a scenario on both paths
// ---------------------------------------------------------------------------------------------

/// The input box says this while no turn runs.
const READY: &str = "Type a prompt";

fn ready(screen: &Screen) -> bool {
    screen.contains(READY)
}

impl Program {
    /// Waits until the input box takes a prompt again.
    fn wait_ready(&mut self) {
        self.wait("the input box to be ready", ready);
    }

    /// Waits until `server` has recorded `count` turn requests and the screen is ready.
    fn wait_turns(&mut self, server: &Server, count: usize) {
        let started = Instant::now();
        while server.turn_bodies().len() < count || !ready(self.driver.screen()) {
            assert!(
                started.elapsed() < DEADLINE,
                "waiting for {count} turn requests (have {}):\n{}\nrequests:\n{}",
                server.turn_bodies().len(),
                self.driver.screen().render(),
                self.requests_text()
            );
            let _ = self.driver.pump(Duration::from_millis(20));
        }
    }

    /// The transcript region: the rows above the input box (its top border starts with the
    /// rounded corner) less the row above it, which holds the side grid's header.
    fn transcript(&mut self) -> Vec<String> {
        let _ = self
            .driver
            .settle(Duration::from_millis(200), Duration::from_secs(2));
        let rows = self.rows();
        let top = rows
            .iter()
            .position(|row| row.trim_start().starts_with('\u{256d}'))
            .expect("the input box is on the screen");
        let rows: Vec<String> = rows[..top.saturating_sub(1)]
            .iter()
            .map(|row| row.trim_end().to_string())
            .collect();
        zeroed_ids(&rows)
    }

    /// (run 18) Submits `command` and returns the transcript with its answer: the first settled
    /// one that differs from the one before the command and holds `needle`. A quiet screen alone
    /// is not enough: it is quiet too while the answer has not begun.
    fn answered(&mut self, command: &str, needle: &str) -> Vec<String> {
        let before = self.transcript();
        self.submit(command);
        self.changed(command, &before, needle)
    }

    /// The first settled transcript unlike `before` that holds `needle`.
    fn changed(&mut self, what: &str, before: &[String], needle: &str) -> Vec<String> {
        let started = Instant::now();
        loop {
            let rows = self.transcript();
            if rows != before && rows.iter().any(|row| row.contains(needle)) {
                return rows;
            }
            assert!(
                started.elapsed() < DEADLINE,
                "{what} answers {needle:?} in time:\n{}",
                dump(&rows)
            );
        }
    }

    /// (run 18) `/compact`, whose summary request is the server's `count`-th, until the summary
    /// has come and the input box is free again.
    fn compacted(&mut self, server: &Server, count: usize) {
        let before = self.transcript();
        self.submit("/compact");
        self.wait_turns(server, count);
        self.changed("/compact", &before, "");
        self.wait_ready();
    }
}

/// (run 15) The rows with every random id written as zeros of the same length, also where the
/// id or its mark is wrapped onto the next row: the masks of the scenarios look inside one row,
/// and a path before an id decides where the id wraps.
fn zeroed_ids(rows: &[String]) -> Vec<String> {
    // A mark, the most characters its id has, whether the id is more than hexadecimal.
    const MARKS: [(&str, usize, bool); 6] = [
        ("exec_", 36, false),
        ("sess_", 36, false),
        ("agent_", 36, false),
        ("rewind_", 36, false),
        ("checkpoint_", 36, false),
        ("zcode-bash-", 6, true),
    ];
    let mut grid: Vec<Vec<char>> = rows.iter().map(|row| row.chars().collect()).collect();
    // The text of the rows in reading order: without the indentation and the scroll bar.
    let mut text: Vec<(usize, usize)> = Vec::new();
    for (row, chars) in grid.iter().enumerate() {
        let blank = |c: &char| c.is_whitespace() || *c == '\u{2502}' || *c == '\u{2503}';
        let Some(first) = chars.iter().position(|c| !blank(c)) else {
            continue;
        };
        let last = chars.iter().rposition(|c| !blank(c)).unwrap_or(first);
        text.extend((first..=last).map(|column| (row, column)));
    }
    for at in 0..text.len() {
        for (mark, most, any) in MARKS {
            let marked = mark.chars().enumerate().all(|(index, wanted)| {
                text.get(at + index)
                    .is_some_and(|&(row, column)| grid[row][column] == wanted)
            });
            if !marked {
                continue;
            }
            for &(row, column) in text.iter().skip(at + mark.len()).take(most) {
                let c = grid[row][column];
                if !(c.is_ascii_hexdigit() || c == '-' || any && c.is_ascii_alphanumeric()) {
                    break;
                }
                grid[row][column] = '0';
            }
        }
    }
    grid.into_iter()
        .map(|row| row.into_iter().collect())
        .collect()
}

/// The control of [`zeroed_ids`]: an id wrapped at any column gives the same characters for
/// two different ids, and nothing else changes.
#[test]
fn a_random_id_is_masked_wherever_it_wraps() {
    let line = |id: &str| format!("| sess_{id} | in /x/zcode-bash-{}/exec_{id} end", &id[..6]);
    let one = line("0f3a1b2c-1111-4222-8333-444455556666");
    let two = line("9e8d7c6b-aaaa-4bbb-9ccc-ddddeeeeffff");
    for width in 8..one.len() {
        let wrapped = |text: &str| -> Vec<String> {
            text.as_bytes()
                .chunks(width)
                .map(|part| format!("  {}", String::from_utf8_lossy(part)))
                .collect()
        };
        assert_eq!(
            zeroed_ids(&wrapped(&one)),
            zeroed_ids(&wrapped(&two)),
            "wrapped at {width}"
        );
    }
    let plain = vec!["  Tool agent_type sess".to_string(), "  done".to_string()];
    assert_eq!(zeroed_ids(&plain), plain);
}

/// What one path of a scenario left: the transcript rows, the turn request bodies, whether the
/// program exited by itself after the quit key.
struct Run {
    rows: Vec<String>,
    bodies: Vec<String>,
    exited: bool,
    /// The project memory extraction requests (path B after a turn with tool calls).
    memory: usize,
    /// (run 10) The `authorization` header of each turn request.
    auths: Vec<String>,
    /// (run 10) The entries under the scratch HOME's `.polybius/cli/memories` (the original's
    /// project memory files).
    memory_files: Vec<String>,
}

/// `(role, text)` of each message of a request body (text parts joined).
fn messages(body: &str) -> Vec<(String, String)> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    value["messages"]
        .as_array()
        .map(|all| {
            all.iter()
                .map(|message| {
                    let content = match &message["content"] {
                        Value::String(text) => text.clone(),
                        Value::Array(parts) => parts
                            .iter()
                            .filter_map(|part| part["text"].as_str())
                            .collect::<Vec<_>>()
                            .join(""),
                        _ => String::new(),
                    };
                    (
                        message["role"].as_str().unwrap_or_default().to_string(),
                        content,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a request carries a message of `role` whose text contains `text`.
fn carries(body: &str, role: &str, text: &str) -> bool {
    messages(body)
        .iter()
        .any(|(r, content)| r == role && content.contains(text))
}

/// Runs `drive` on path A (no switch) and on path B (`--runtime`), each in its own scratch
/// directory and against its own server of `models` and the scripted answers `answers`.
/// `setup` prepares the scratch directory first. `drive` starts the program(s) and returns
/// whether the last one exited by itself and its transcript rows.
fn both(
    scenario: &str,
    models: &[&str],
    setup: impl Fn(&Scratch),
    answers: impl Fn(&Scratch) -> Vec<Answer>,
    drive: impl Fn(&Scratch, &Server, &[&str]) -> (Vec<String>, bool),
) -> (Run, Run) {
    let _home = HomeGuard::new();
    let mut runs = Vec::new();
    for (path, args) in [("a", Vec::<&str>::new()), ("b", vec!["--runtime"])] {
        let scratch = Scratch::new(scenario, path);
        setup(&scratch);
        let server = serve(models, answers(&scratch));
        let (rows, exited) = drive(&scratch, &server, &args);
        let root = scratch.root.display().to_string();
        let rows = rows.iter().map(|row| neutral(row, &root)).collect();
        let bodies = server.turn_bodies();
        let memory = server.memory_requests();
        let auths = server.turn_auths();
        let memory_files = entries_below(&scratch.dir("home").join(DATA_ROOT).join("cli/memories"));
        drop(server);
        runs.push(Run {
            rows,
            bodies,
            exited,
            memory,
            auths,
            memory_files,
        });
    }
    let b = runs.pop().unwrap();
    let a = runs.pop().unwrap();
    (a, b)
}

/// A transcript row with the path's scratch directory written `<scratch>` and a session id
/// written `sess_<id>` (each path has its own of both).
fn neutral(row: &str, root: &str) -> String {
    let row = row.replace(root, "<scratch>");
    let mut out = String::new();
    let mut rest = row.as_str();
    while let Some(at) = rest.find("sess_") {
        out.push_str(&rest[..at]);
        out.push_str("sess_<id>");
        let tail = &rest[at + 5..];
        let end = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(tail.len());
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// The rows that differ between the two transcripts: `(row, A, B)`.
fn differing(a: &Run, b: &Run) -> Vec<(usize, String, String)> {
    let count = a.rows.len().max(b.rows.len());
    (0..count)
        .filter_map(|row| {
            let left = a.rows.get(row).cloned().unwrap_or_default();
            let right = b.rows.get(row).cloned().unwrap_or_default();
            (left != right).then_some((row, left, right))
        })
        .collect()
}

/// Prints both transcripts and asserts that exactly the rows `expected` differ (each named in
/// the scenario with its reason).
fn assert_rows(scenario: &str, a: &Run, b: &Run, expected: &[usize]) {
    let diff = differing(a, b);
    eprintln!(
        "== {scenario} A\n{}\n== {scenario} B\n{}",
        dump(&a.rows),
        dump(&b.rows)
    );
    for (row, left, right) in &diff {
        eprintln!("{scenario} row {row} differs:\n  A {left:?}\n  B {right:?}");
    }
    let rows: Vec<usize> = diff.iter().map(|(row, _, _)| *row).collect();
    assert_eq!(rows, expected, "{scenario}: the rows that differ");
    assert!(
        a.exited && b.exited,
        "{scenario}: both programs exited by themselves"
    );
}

fn no_setup(_: &Scratch) {}

/// One turn: types `prompt`, waits for `reply` and for the input box.
fn turn(program: &mut Program, prompt: &str, reply: &str) {
    program.submit(prompt);
    program.wait_text(reply);
    program.wait_ready();
}

// ---------------------------------------------------------------------------------------------
// The scenarios
// ---------------------------------------------------------------------------------------------

/// a. A prompt, Enter, the answer.
#[test]
fn a_prompt_and_its_answer_on_both_paths() {
    let (a, b) = both(
        "a-plain",
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer("Hello there."))],
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Say hello.", "Hello there.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows("a", &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (1, 1));
    // Item 4: the output limit of the main request. Path B sends the original's
    // `max_completion_tokens=32000` (lanes/t18/main_request_limit_probe.ts); path A sends no
    // output limit without `--max-tokens`.
    let limit = |body: &str| {
        let value: Value = serde_json::from_str(body).unwrap();
        (
            value["max_completion_tokens"].clone(),
            value["max_tokens"].clone(),
        )
    };
    assert_eq!(limit(&a.bodies[0]), (Value::Null, Value::Null), "path A");
    assert_eq!(limit(&b.bodies[0]), (json!(32000), Value::Null), "path B");
}

/// b. A Read call, then the answer.
#[test]
fn a_read_call_and_the_answer_on_both_paths() {
    let (a, b) = both(
        "b-read",
        &["m"],
        |scratch| fs::write(scratch.dir("project").join("notes.txt"), "hello\n").unwrap(),
        |scratch| {
            let file = scratch
                .dir("project")
                .join("notes.txt")
                .display()
                .to_string();
            vec![
                Answer::Full(tool_call("call_r", "Read", json!({"file_path": file}))),
                Answer::Full(answer("It says hello.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Read the notes.", "It says hello.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows("b", &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (2, 2));
    // Path B's runtime asks for the project memory extraction after a turn with tool calls
    // (the original's `memory extraction subagent`); path A has no such request.
    eprintln!(
        "b: memory extraction requests A {} B {}; memory files A {:?} B {:?}",
        a.memory, b.memory, a.memory_files, b.memory_files
    );
    // Run 10 (item 2): the original's project memory is off on path B unless the configuration
    // turns it on explicitly: no extraction request and no memory files on either path (run 9
    // measured B 1 request and `.polybius/cli/memories/projects/...` under the scratch HOME).
    assert_eq!((a.memory, b.memory), (0, 0), "extraction requests");
    assert!(a.memory_files.is_empty() && b.memory_files.is_empty());
    for body in [&a.bodies[1], &b.bodies[1]] {
        assert!(
            body.contains("hello"),
            "the second request carries the file's text"
        );
    }
}

/// c. A Write that asks: the approval panel, allow once, the file exists.
#[test]
fn a_write_that_asks_allowed_once_on_both_paths() {
    let (a, b) = both(
        "c-write",
        &["m"],
        no_setup,
        |scratch| {
            let file = scratch.dir("project").join("a.txt").display().to_string();
            vec![
                Answer::Full(tool_call(
                    "call_w",
                    "Write",
                    json!({"file_path": file, "content": "hello\n"}),
                )),
                Answer::Full(answer("Written.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Write the file.");
            program.wait_text("Allow once");
            let mut presses = 0;
            while !program.driver.screen().contains("> Allow once") {
                assert!(presses < 4, "the panel selects Allow once");
                program.keys(b"\x1b[A");
                let _ = program
                    .driver
                    .settle(Duration::from_millis(100), Duration::from_secs(1));
                presses += 1;
            }
            program.keys(b"\r");
            program.wait_text("Written.");
            program.wait_ready();
            assert_eq!(
                fs::read_to_string(scratch.dir("project").join("a.txt")).unwrap(),
                "hello\n",
                "the file exists in the scratch project"
            );
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows("c", &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (2, 2));
}

/// d. Escape while the model answers: the row says interrupted, the program takes input.
#[test]
fn escape_while_the_model_answers_on_both_paths() {
    let (a, b) = both(
        "d-escape",
        &["m"],
        no_setup,
        |_| {
            vec![Answer::Hang(delta(
                json!({"role": "assistant", "content": "Partial words"}),
            ))]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Talk long.");
            program.wait_text("Partial words");
            program.keys(b"\x1b");
            program.wait("the interrupted row", |screen| {
                screen.text().to_lowercase().contains("interrupted")
            });
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows("d", &a, &b, &[]);
}

/// e. A prompt typed while the model answers, then the second answer (the queue).
#[test]
fn a_prompt_typed_while_the_model_answers_on_both_paths() {
    let (a, b) = both(
        "e-queue",
        &["m"],
        no_setup,
        |_| {
            let mut rest = delta(json!({"content": " and done."}));
            rest.push_str(&finish("stop", 40, 4));
            vec![
                Answer::Paused(
                    delta(json!({"role": "assistant", "content": "First part"})),
                    rest,
                ),
                Answer::Full(answer("Second answer.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("First prompt.");
            program.wait_text("First part");
            program.submit("Second prompt.");
            let _ = program
                .driver
                .settle(Duration::from_millis(300), Duration::from_secs(2));
            server.release.store(true, Ordering::SeqCst);
            program.wait_text("Second answer.");
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows("e", &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (2, 2));
    for body in [&a.bodies[1], &b.bodies[1]] {
        assert!(carries(body, "user", "Second prompt."));
        assert!(carries(body, "user", "First prompt."));
    }
}

/// The user configuration of scenario f: one provider on `base_url` that lists two models.
fn provider_config(scratch: &Scratch, base_url: &str) {
    fs::create_dir_all(scratch.dir("project").join(".git")).unwrap();
    let user = scratch.dir("home").join(".polybius/cli/config.json");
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
    fs::write(user, declared.to_string()).unwrap();
}

/// f. `/model` after the first turn with a configured provider that lists two models, then a
/// turn: the request names the second model and still carries the first turn.
#[test]
fn a_model_command_after_a_turn_on_both_paths() {
    let (a, b) = both(
        "f-model",
        &["m1", "m2"],
        no_setup,
        |_| vec![Answer::Full(answer("One.")), Answer::Full(answer("Two."))],
        |scratch, server, args| {
            provider_config(scratch, &server.base_url);
            let mut program = Program::start(scratch, args);
            program.seen = Some(server.requests.clone());
            program.wait_ready();
            turn(&mut program, "Say one.", "One.");
            program.submit("/model local/m2");
            let _ = program
                .driver
                .settle(Duration::from_millis(300), Duration::from_secs(2));
            program.wait_ready();
            turn(&mut program, "Say two.", "Two.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    // Run 9 measured rows 10, 11, 13, 14, 16 different: B rebuilt its runtime and showed
    // "runtime: a new runtime for model m2 (it resumes the session's saved history)". Run 10
    // (item 5): the configured provider's model is bound as `local/m2` on the built runtime
    // (`ChatRuntime::set_model`), no rebuild and no notice: the rows are equal.
    assert_rows("f", &a, &b, &[]);
    assert!(!b.rows.iter().any(|row| row.contains("runtime:")));
    for (path, run) in [("A", &a), ("B", &b)] {
        assert_eq!(run.bodies.len(), 2, "path {path}");
        let second: Value = serde_json::from_str(&run.bodies[1]).unwrap();
        assert_eq!(second["model"], "m2", "path {path}: the second model");
        // Run 11 (item 3): the model line names the configured provider's own id, as the
        // original writes it (`local/m`, lanes/t18/model_line_probe.ts case CONFIGURED).
        for (index, model) in [(0, "m1"), (1, "m2")] {
            let system = &messages(&run.bodies[index])[0].1;
            assert!(
                system.contains(&format!(
                    "You are powered by the model named local/{model}."
                )),
                "path {path} request {index}: {}",
                system
                    .lines()
                    .find(|line| line.contains("powered by"))
                    .unwrap_or("no model line")
            );
        }
        assert!(
            carries(&run.bodies[1], "user", "Say one."),
            "path {path}: the first turn is carried"
        );
    }
    // Run 17 item 2b: each model's own output maximum, as the original sends it for the same
    // configuration (lanes/t18/provider_output_limit_probe.out). Path A sends it too, when the
    // configuration states one.
    let limits: Vec<(Value, Value)> =
        include_str!("../../../lanes/t18/provider_output_limit_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["model"].is_string())
            .map(|row| {
                (
                    row["model"].clone(),
                    row["limits"]["max_completion_tokens"].clone(),
                )
            })
            .take(2)
            .collect();
    assert_eq!(limits[1], (json!("m2"), json!(2048)));
    for (path, run) in [("A", &a), ("B", &b)] {
        let sent: Vec<(Value, Value)> = run
            .bodies
            .iter()
            .map(|body| serde_json::from_str::<Value>(body).unwrap())
            .map(|body| (body["model"].clone(), body["max_completion_tokens"].clone()))
            .collect();
        assert_eq!(sent, limits, "path {path}: the output limits");
    }
}

/// g. `/compact`, then a turn.
#[test]
fn compact_then_a_turn_on_both_paths() {
    let (a, b) = both(
        "g-compact",
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(answer("One.")),
                Answer::Full(answer("Summary of the talk.")),
                Answer::Full(answer("Two.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Say one.", "One.");
            program.submit("/compact");
            program.wait_turns(server, 2);
            turn(&mut program, "Say two.", "Two.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    // Item 5: the summary's role and position. The original (lanes/t18/compact_summary_role_probe.ts,
    // `supportsMidConversationSystem` false): system, user skills reminder, user context
    // reminder, USER summary ("This session is being continued from a previous conversation
    // ..."), user agent listing, user prompt. Both paths: system, user context reminder, user
    // summary, user agent listing, user prompt (the screen has no skills reminder).
    let mut shapes = Vec::new();
    for (path, run) in [("A", &a), ("B", &b)] {
        let all = messages(&run.bodies[2]);
        for (index, (role, text)) in all.iter().enumerate() {
            let shown: String = text.chars().take(150).collect();
            eprintln!("g path {path} request 3 [{index}] {role} {shown:?}");
        }
        let shape: Vec<String> = all
            .iter()
            .map(|(role, text)| {
                let kind = if text.starts_with("This session is being continued") {
                    "summary"
                } else if text.contains("Available agent types") {
                    "listing"
                } else if text.contains("# currentDate") {
                    "context"
                } else if text == "Say two." {
                    "prompt"
                } else {
                    "other"
                };
                format!("{role} {kind}")
            })
            .collect();
        shapes.push(shape);
    }
    assert_eq!(
        shapes[0],
        [
            "system other",
            "user context",
            "user summary",
            "user listing",
            "user prompt"
        ],
        "path A"
    );
    assert_eq!(shapes[0], shapes[1], "both paths");
    assert_rows("g", &a, &b, &[]);
    for (path, run) in [("A", &a), ("B", &b)] {
        assert_eq!(run.bodies.len(), 3, "path {path}");
        assert!(
            run.bodies[2].contains("Summary of the talk."),
            "path {path}: the turn after the compaction carries the summary"
        );
    }
}

/// h. Quit, start again with `-c`: the transcript is back and the next request carries the
/// earlier turn.
#[test]
fn continue_after_a_restart_on_both_paths() {
    let (a, b) = both(
        "h-continue",
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer("One.")), Answer::Full(answer("Two."))],
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Say one.", "One.");
            assert!(program.quit(), "the first run exits by itself");
            let mut again: Vec<&str> = args.to_vec();
            again.push("-c");
            let mut program = Program::against(scratch, server, &again);
            program.wait_text("One.");
            program.wait_ready();
            turn(&mut program, "Say two.", "Two.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows("h", &a, &b, &[]);
    for (path, run) in [("A", &a), ("B", &b)] {
        assert_eq!(run.bodies.len(), 2, "path {path}");
        assert!(
            carries(&run.bodies[1], "user", "Say one."),
            "path {path}: the earlier turn is carried"
        );
        assert!(
            carries(&run.bodies[1], "assistant", "One."),
            "path {path}: the earlier answer is carried"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Run 10: what the real program sends
// ---------------------------------------------------------------------------------------------

/// The names of the tools a request offers, in order.
fn tool_names(body: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    value["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .map(|tool| {
                    tool["function"]["name"]
                        .as_str()
                        .or_else(|| tool["name"].as_str())
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The top-level keys of a request, sorted.
fn top_keys(body: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let mut keys: Vec<String> = value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

/// `role: first line` of each message of a request (the line cut at 90 characters).
fn message_heads(body: &str) -> Vec<String> {
    messages(body)
        .iter()
        .map(|(role, text)| {
            let first: String = text
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(90)
                .collect();
            format!("{role}: {first}")
        })
        .collect()
}

/// Messages with path B's provider id in the model line written as path A's.
fn model_neutral(all: Vec<(String, String)>) -> Vec<(String, String)> {
    all.into_iter()
        .map(|(role, text)| {
            (
                role,
                text.replace("model named personal:polybius/", "model named polybius/"),
            )
        })
        .collect()
}

/// Prints one request of both paths (tools, top-level keys, messages).
fn print_request(scenario: &str, a: &str, b: &str) {
    for (path, body) in [("A", a), ("B", b)] {
        eprintln!("{scenario} {path} tools {:?}", tool_names(body));
        eprintln!("{scenario} {path} keys {:?}", top_keys(body));
        for (index, head) in message_heads(body).iter().enumerate() {
            eprintln!("{scenario} {path} [{index}] {head:?}");
        }
    }
}

/// i. The first request of a session: the tool list, the messages and the top-level fields.
#[test]
fn the_first_request_of_a_session_on_both_paths() {
    let (a, b) = both(
        "i-first",
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer("Hello there."))],
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Say hello.", "Hello there.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    print_request("i", &a.bodies[0], &b.bodies[0]);
    eprintln!("i auth A {:?} B {:?}", a.auths, b.auths);
    let (ma, mb) = (messages(&a.bodies[0]), messages(&b.bodies[0]));
    for index in 0..ma.len().min(mb.len()) {
        if ma[index] != mb[index] {
            eprintln!(
                "i [{index}] A {:?}\ni [{index}] B {:?}",
                ma[index].1, mb[index].1
            );
        }
    }
    assert_rows("i", &a, &b, &[]);
    // Measured: the same 19 tools in the same order on both paths (Glob and Grep included).
    let tools = tool_names(&a.bodies[0]);
    assert_eq!(tools.len(), 19, "path A's tools");
    assert!(tools.iter().any(|t| t == "Glob") && tools.iter().any(|t| t == "Grep"));
    assert_eq!(tools, tool_names(&b.bodies[0]), "the tool lists");
    // The messages: system, two user reminders, the prompt, equal in role and text.
    assert_eq!(ma.len(), 4);
    // Run 11 (item 3): the model line names the endpoint's provider id on both paths (the
    // original writes the configured provider's own id, `local/m`,
    // lanes/t18/model_line_probe.ts; the screen's own endpoint is `polybius`). Path B wrote
    // `personal:polybius/m` before run 11.
    for (path, all) in [("A", &ma), ("B", &mb)] {
        assert!(
            all[0]
                .1
                .contains("You are powered by the model named polybius/m."),
            "path {path}"
        );
    }
    let same = |body: &str| model_neutral(messages(body));
    assert_eq!(same(&a.bodies[0]), same(&b.bodies[0]), "the messages");
    // The top-level fields: B has A's plus the original's output limit (run 9 item 4).
    let mut keys = top_keys(&a.bodies[0]);
    keys.push("max_completion_tokens".into());
    keys.sort();
    assert_eq!(keys, top_keys(&b.bodies[0]), "the top-level fields");
    // Without a key: A sends no header, B the original's placeholder (R-T18-3).
    assert_eq!(a.auths, [""], "path A");
    assert_eq!(b.auths, ["Bearer none"], "path B");
}

/// i2. The same with a key (`--api-key k-test`): the header of both paths.
#[test]
fn the_key_header_on_both_paths() {
    let (a, b) = both(
        "i2-key",
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer("Hello there."))],
        |scratch, server, args| {
            let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
            all.extend(args.iter().copied());
            let mut program = Program::start_env(scratch, &all, &[("POLYBIUS_API_KEY", "k-test")]);
            program.seen = Some(server.requests.clone());
            program.wait_ready();
            turn(&mut program, "Say hello.", "Hello there.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    eprintln!("i2 auth A {:?} B {:?}", a.auths, b.auths);
    assert_rows("i2", &a, &b, &[]);
    assert_eq!(a.auths, ["Bearer k-test"], "path A");
    assert_eq!(b.auths, ["Bearer k-test"], "path B");
}

/// l. The footer after one answer: the generation speed's presence and place on both paths.
#[test]
fn the_footer_after_an_answer_on_both_paths() {
    let footers = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = footers.clone();
    let (a, b) = both(
        "l-footer",
        &["m"],
        no_setup,
        // One piece, as scenario a: run 9 measured A `gen 375.0 tok/s`, B none.
        |_| vec![Answer::Full(answer("Hello there again."))],
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Say hello.", "Hello there again.");
            let rows = program.transcript();
            let all = program.rows();
            seen.lock().unwrap().push(all[all.len() - 2].clone());
            (rows, program.quit())
        },
    );
    let footers = footers.lock().unwrap().clone();
    eprintln!("l footers {footers:?}");
    assert_rows("l", &a, &b, &[]);
    // The values may differ (times of the two runs); presence and place may not: the footer
    // with each number written `N`.
    let shape = |row: &str| -> String {
        let mut out = String::new();
        let mut in_number = false;
        for c in row.chars() {
            if c.is_ascii_digit() || (in_number && c == '.') {
                if !in_number {
                    out.push('N');
                }
                in_number = true;
            } else {
                in_number = false;
                out.push(c);
            }
        }
        // A value's width moves the row's padding (`96.8` against `107.1`): spaces collapse.
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert!(footers[0].contains(" tok/s"), "path A shows a speed");
    assert_eq!(shape(&footers[0]), shape(&footers[1]), "the footer rows");
}

/// The marker lines of item 3's instruction files.
const MARKERS: [&str; 3] = [
    "MARKER-HOME-FILE",
    "MARKER-ZCODIUM-AGENTS",
    "MARKER-PROJECT-AGENTS",
];

/// Item 3's files: `~/CLAUDE.md`, `~/.polybius/AGENTS.md`, a git project with `AGENTS.md`.
fn instruction_files(scratch: &Scratch) {
    let home = scratch.dir("home");
    let project = scratch.dir("project");
    fs::create_dir_all(project.join(".git")).unwrap();
    fs::create_dir_all(home.join(DATA_ROOT)).unwrap();
    fs::write(
        home.join("CLAUDE.md"),
        format!("{}\nHome rule.\n", MARKERS[0]),
    )
    .unwrap();
    fs::write(
        home.join(DATA_ROOT).join("AGENTS.md"),
        format!("{}\nZcodium rule.\n", MARKERS[1]),
    )
    .unwrap();
    fs::write(
        project.join("AGENTS.md"),
        format!("{}\nProject rule.\n", MARKERS[2]),
    )
    .unwrap();
}

/// `marker -> [(message index, role)]` of a request body.
fn marker_places(body: &str) -> Vec<(String, Vec<(usize, String)>)> {
    let all = messages(body);
    MARKERS
        .iter()
        .map(|marker| {
            let places = all
                .iter()
                .enumerate()
                .filter(|(_, (_, text))| text.contains(marker))
                .map(|(index, (role, _))| (index, role.clone()))
                .collect();
            (marker.to_string(), places)
        })
        .collect()
}

/// k. The instruction files: which markers reach the model on each path, in which message;
/// with `--no-home-file`; with `--system`.
#[test]
fn instruction_files_on_both_paths() {
    let variants: [(&str, &[&str]); 3] = [
        ("k-files", &[]),
        ("k-no-home", &["--no-home-file"]),
        ("k-system", &["--system", "Custom body."]),
    ];
    for (scenario, extra) in variants {
        let (a, b) = both(
            scenario,
            &["m"],
            instruction_files,
            |_| vec![Answer::Full(answer("Hello there."))],
            |scratch, server, args| {
                let mut all: Vec<&str> = extra.to_vec();
                all.extend(args.iter().copied());
                let mut program = Program::against(scratch, server, &all);
                program.wait_ready();
                turn(&mut program, "Say hello.", "Hello there.");
                let rows = program.transcript();
                (rows, program.quit())
            },
        );
        for (path, run) in [("A", &a), ("B", &b)] {
            eprintln!(
                "{scenario} {path} markers {:?}",
                marker_places(&run.bodies[0])
            );
            for (index, (role, text)) in messages(&run.bodies[0]).iter().enumerate() {
                if MARKERS.iter().any(|m| text.contains(m)) || index == 0 {
                    let around: Vec<String> = text
                        .lines()
                        .filter(|line| {
                            MARKERS.iter().any(|m| line.contains(m))
                                || line.contains("AGENTS")
                                || line.contains("CLAUDE")
                                || line.contains("Custom body")
                        })
                        .map(|line| line.chars().take(140).collect())
                        .collect();
                    eprintln!("{scenario} {path} [{index}] {role} {around:?}");
                }
            }
        }
        assert_rows(scenario, &a, &b, &[]);
        // Run 10: both paths send the same files in the same message (the context reminder,
        // message 1, under `# agentsMd`, before `# currentDate`: lanes/t18/agents_md_probe.ts
        // shows the original's block in its context reminder), and the same system message.
        let places = marker_places(&a.bodies[0]);
        assert_eq!(
            places,
            marker_places(&b.bodies[0]),
            "{scenario}: the markers"
        );
        let expected: Vec<bool> = match scenario {
            "k-files" => vec![true, true, true],
            _ => vec![false, true, true],
        };
        let found: Vec<bool> = places
            .iter()
            .map(|(_, at)| at == &[(1, "user".to_string())])
            .collect();
        assert_eq!(found, expected, "{scenario}: which markers reach message 1");
        let same = |body: &str| model_neutral(messages(body));
        assert_eq!(
            same(&a.bodies[0]),
            same(&b.bodies[0]),
            "{scenario}: the messages"
        );
        let block = &messages(&b.bodies[0])[1].1;
        assert!(
            block.contains("# agentsMd") && block.find("# agentsMd") < block.find("# currentDate")
        );
        if scenario == "k-system" {
            let system = &messages(&b.bodies[0])[0].1;
            assert!(
                system.ends_with("\nCustom body."),
                "--system on path B: {system:?}"
            );
            assert_eq!(
                system,
                &messages(&a.bodies[0])[0].1,
                "--system on both paths"
            );
        }
    }
}

/// Whether the screen asked for the tool call: waits for the approval panel or for `reply`;
/// a panel is answered Allow once.
fn asked_then_answered(program: &mut Program, reply: &str) -> bool {
    let mut asked = false;
    program.wait(&format!("the panel or {reply:?}"), |screen| {
        screen.contains("Allow once") || screen.contains(reply)
    });
    if program.driver.screen().contains("Allow once") {
        asked = true;
        let mut presses = 0;
        while !program.driver.screen().contains("> Allow once") {
            assert!(presses < 4, "the panel selects Allow once");
            program.keys(b"\x1b[A");
            let _ = program
                .driver
                .settle(Duration::from_millis(100), Duration::from_secs(1));
            presses += 1;
        }
        program.keys(b"\r");
        program.wait_text(reply);
    }
    program.wait_ready();
    asked
}

/// j. Two Bash calls through the real program: `echo hi`, then `rm -f x.txt`; whether each
/// asks for approval.
#[test]
fn bash_calls_and_their_questions_on_both_paths() {
    let asked = Arc::new(Mutex::new(Vec::<(String, bool, bool)>::new()));
    let seen = asked.clone();
    let (a, b) = both(
        "j-bash",
        &["m"],
        |scratch| fs::write(scratch.dir("project").join("x.txt"), "x\n").unwrap(),
        |_| {
            vec![
                Answer::Full(tool_call(
                    "call_e",
                    "Bash",
                    json!({"command": "echo hi", "description": "Say hi"}),
                )),
                Answer::Full(answer("Said hi.")),
                Answer::Full(tool_call(
                    "call_r",
                    "Bash",
                    json!({"command": "rm -f x.txt", "description": "Remove x"}),
                )),
                Answer::Full(answer("Removed.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Say hi.");
            let echo = asked_then_answered(&mut program, "Said hi.");
            program.submit("Remove x.");
            let rm = asked_then_answered(&mut program, "Removed.");
            let path = if args.is_empty() { "A" } else { "B" };
            seen.lock().unwrap().push((path.to_string(), echo, rm));
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let asked = asked.lock().unwrap().clone();
    eprintln!("j asked (path, echo hi, rm -f): {asked:?}");
    assert_eq!(
        asked,
        [
            ("A".to_string(), false, true),
            ("B".to_string(), false, true)
        ],
        "echo hi runs without a question, rm -f asks, on both paths"
    );
    assert_rows("j", &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (4, 4));
}

// ---------------------------------------------------------------------------------------------
// The data root and the variable names (ruling R-ROOT-1)
// ---------------------------------------------------------------------------------------------

/// A directory `name` in `home` as another program could have left it: a configuration file
/// and a provider file that are not JSON (reading either shows an error), a database file
/// that is not a database, an instruction file with a marker. Returns each file's bytes.
fn decoy(home: &Path, name: &str) -> Vec<(PathBuf, Vec<u8>)> {
    let marker = format!("DECOY-INSTRUCTIONS-OF-{}\n", name.trim_start_matches('.'));
    let files = [
        ("cli/config.json", "{ this is not JSON".to_string()),
        ("cli/db/db.sqlite", "this is not a database".to_string()),
        ("v2/provider_config.json", "{ this is not JSON".to_string()),
        ("AGENTS.md", marker),
    ];
    files
        .into_iter()
        .map(|(leaf, text)| {
            let path = home.join(name).join(leaf);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, &text).unwrap();
            (path, text.into_bytes())
        })
        .collect()
}

/// R-ROOT-1. With no variable that moves the storage or the database, the whole program keeps
/// its data under `<home>/.polybius`: the session database is created there and the
/// instruction file there reaches the model. A data root of the original and one of the
/// official client that already lie in the home are neither read (their broken configuration
/// shows no error, their instruction marker reaches no request) nor written (the same entries
/// with the same bytes afterwards).
#[test]
fn the_data_root_is_this_programs_own_on_both_paths() {
    use zc_shared::data_root::{
        LEGACY_ZCODE_DATA_ROOT_DIR_NAME, ORIGINAL_DATA_ROOT_DIR_NAME, ZCODE_DATA_ROOT_DIR_NAME,
    };
    let _home = HomeGuard::new();
    assert_eq!(DATA_ROOT, ZCODE_DATA_ROOT_DIR_NAME);
    let others = [ORIGINAL_DATA_ROOT_DIR_NAME, LEGACY_ZCODE_DATA_ROOT_DIR_NAME];
    for (path, args) in [("a", Vec::<&str>::new()), ("b", vec!["--runtime"])] {
        let scratch = Scratch::new("data-root", path);
        let home = scratch.dir("home");
        let decoys: Vec<(PathBuf, Vec<u8>)> =
            others.iter().flat_map(|name| decoy(&home, name)).collect();
        let listings = || -> Vec<Vec<String>> {
            others
                .iter()
                .map(|name| entries_below(&home.join(name)))
                .collect()
        };
        let before = listings();
        assert_eq!(before.iter().map(Vec::len).sum::<usize>(), 14, "{before:?}");
        fs::create_dir_all(home.join(DATA_ROOT)).unwrap();
        fs::write(
            home.join(DATA_ROOT).join("AGENTS.md"),
            "OWN-ROOT-INSTRUCTIONS\n",
        )
        .unwrap();
        let server = serve(&["m"], vec![Answer::Full(answer("Hello there."))]);
        // The program's variables without the two that move the storage and the database.
        let env: Vec<(String, String)> = program_env(&scratch)
            .into_iter()
            .filter(|(name, _)| !name.starts_with("ZCODE_"))
            .collect();
        let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
        all.extend(args.iter().copied());
        let mut program = Program::start_with(&scratch, &all, env);
        program.seen = Some(server.requests.clone());
        program.wait_ready();
        turn(&mut program, "Say hello.", "Hello there.");
        let rows = program.transcript();
        assert!(program.quit(), "path {path}: the program exits by itself");
        let bodies = server.turn_bodies();
        drop(server);
        // Its own root is used ...
        let database = home.join(DATA_ROOT).join("cli/db/db.sqlite");
        assert!(
            database.is_file(),
            "path {path}: {} is missing; the home holds {:?}",
            database.display(),
            entries_below(&home)
        );
        assert_eq!(bodies.len(), 1, "path {path}");
        assert!(
            bodies[0].contains("OWN-ROOT-INSTRUCTIONS"),
            "path {path}: the instruction file of its own root reaches the model"
        );
        // ... and the others are neither read ...
        assert!(!bodies[0].contains("DECOY-INSTRUCTIONS"), "path {path}");
        let screen = rows.join("\n");
        assert!(
            !screen.contains("JSON") && !screen.contains("DECOY"),
            "path {path}:\n{}",
            dump(&rows)
        );
        // ... nor written.
        assert_eq!(listings(), before, "path {path}: the same entries");
        for (file, bytes) in &decoys {
            assert_eq!(
                &fs::read(file).unwrap(),
                bytes,
                "path {path}: {}",
                file.display()
            );
        }
        // Nothing else in the home is named after the original.
        let named_after_the_original: Vec<String> = entries_below(&home)
            .into_iter()
            .filter(|entry| entry.contains(ORIGINAL_DATA_ROOT_DIR_NAME))
            .filter(|entry| !entry.starts_with(&home.join(others[0]).display().to_string()))
            .collect();
        assert_eq!(
            named_after_the_original,
            Vec::<String>::new(),
            "path {path}"
        );
    }
}

/// R-ROOT-1. `POLYBIUS_X` is read before the original's `ZCODE_X`: with both names of the
/// database variable set, the session is saved in the file this program's name points to and
/// the file of the original's name is not created.
#[test]
fn this_programs_variable_names_win_on_both_paths() {
    let _home = HomeGuard::new();
    for (path, args) in [("a", Vec::<&str>::new()), ("b", vec!["--runtime"])] {
        let scratch = Scratch::new("variable-names", path);
        // `program_env` sets the original's name to `db/sessions.sqlite`.
        let by_the_originals_name = scratch.dir("db").join("sessions.sqlite");
        let by_this_programs_name = scratch.dir("db").join("own.sqlite");
        let own = by_this_programs_name.display().to_string();
        let server = serve(&["m"], vec![Answer::Full(answer("Hello there."))]);
        let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
        all.extend(args.iter().copied());
        let mut program = Program::start_env(
            &scratch,
            &all,
            &[("POLYBIUS_SESSION_DB_PATH", own.as_str())],
        );
        program.seen = Some(server.requests.clone());
        program.wait_ready();
        turn(&mut program, "Say hello.", "Hello there.");
        assert!(program.quit(), "path {path}: the program exits by itself");
        drop(server);
        assert!(
            by_this_programs_name.is_file(),
            "path {path}: {:?}",
            entries_below(&scratch.dir("db"))
        );
        assert!(
            !by_the_originals_name.exists(),
            "path {path}: {:?}",
            entries_below(&scratch.dir("db"))
        );
    }
}

/// Every file below `dir` with its bytes, sorted by path.
fn files_with_bytes(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = entries_below(dir)
        .into_iter()
        .filter(|entry| Path::new(entry).is_file())
        .map(|entry| {
            let bytes = fs::read(&entry).unwrap();
            (entry, bytes)
        })
        .collect();
    out.sort();
    out
}

/// An agent profile file whose description is `marker`.
fn agent_profile(path: &Path, name: &str, marker: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        format!("---\nname: {name}\ndescription: {marker}\ntools: Read\n---\nYou are {name}.\n"),
    )
    .unwrap();
}

/// R-ROOT-1 (project level), rulings R-ROOT-2 and R-ROOT-3, on both paths.
/// (a) A project with only the original's `.zcode/` and `zcode.json` is read: both agent
/// profiles of `.zcode/agents` reach the request. (c) `/locale en-US` changes `ui.locale`,
/// which only `zcode.json` declares: `polybius.json` is created from `zcode.json`'s content
/// plus the change, and every file under `.zcode/` and `zcode.json` keep their bytes.
/// (b) With both names present the polybius names win: `polybius.json` is the file read and
/// written, and a profile of `.polybius/agents` replaces the profile of the same name of
/// `.zcode/agents` while the other `.zcode` profile stays.
#[test]
fn a_projects_names_are_read_polybius_first_and_written_polybius_only_on_both_paths() {
    let _home = HomeGuard::new();
    for (path, args) in [("a", Vec::<&str>::new()), ("b", vec!["--runtime"])] {
        for both_names in [false, true] {
            let case = if both_names { "both" } else { "original-only" };
            let scratch = Scratch::new("project-names", &format!("{path}-{case}"));
            let project = scratch.dir("project");
            agent_profile(
                &project.join(".zcode/agents/rev.md"),
                "rev",
                "ORIGINAL-AGENT-REV",
            );
            agent_profile(
                &project.join(".zcode/agents/other.md"),
                "other",
                "ORIGINAL-AGENT-OTHER",
            );
            fs::write(
                project.join("zcode.json"),
                "{\"ui\":{\"locale\":\"zh-CN\"},\"keep\":1}\n",
            )
            .unwrap();
            if both_names {
                agent_profile(
                    &project.join(".polybius/agents/rev.md"),
                    "rev",
                    "POLYBIUS-AGENT-REV",
                );
                fs::write(
                    project.join("polybius.json"),
                    "{\"ui\":{\"locale\":\"fa-IR\"},\"own\":2}\n",
                )
                .unwrap();
            }
            let original_files = {
                let mut files = files_with_bytes(&project.join(".zcode"));
                files.push((
                    project.join("zcode.json").display().to_string(),
                    fs::read(project.join("zcode.json")).unwrap(),
                ));
                files
            };
            let original_entries = entries_below(&project.join(".zcode"));

            let server = serve(&["m"], vec![Answer::Full(answer("Hello there."))]);
            let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
            all.extend(args.iter().copied());
            let mut program = Program::start(&scratch, &all);
            program.seen = Some(server.requests.clone());
            program.wait_ready();
            turn(&mut program, "Say hello.", "Hello there.");
            program.submit("/locale en-US");
            program.wait_text("Locale switched to en-US.");
            program.wait_ready();
            let rows = program.transcript();
            assert!(
                program.quit(),
                "path {path} {case}: the program exits by itself"
            );
            let bodies = server.turn_bodies();
            drop(server);
            assert_eq!(bodies.len(), 1, "path {path} {case}");
            let body = &bodies[0];
            let has = |marker: &str| body.contains(marker);

            // Reads: the locale of the configuration file that is read is noted at start.
            let screen_lines = rows.join("\n");
            let noted = if both_names { "fa-IR" } else { "zh-CN" };
            assert!(
                screen_lines.contains(&format!("config: the UI locale is {noted};")),
                "path {path} {case}:\n{}",
                dump(&rows)
            );
            // Reads: the agent profiles reach the request on both paths (run 11: path B's
            // runtime takes the profiles the screen loaded, `ChatRuntimeExtras::agent_profiles`).
            assert!(
                has("ORIGINAL-AGENT-OTHER"),
                "path {path} {case}: the .zcode profile reaches the request"
            );
            if both_names {
                assert!(has("POLYBIUS-AGENT-REV"), "path {path} {case}");
                assert!(
                    !has("ORIGINAL-AGENT-REV"),
                    "path {path} {case}: the same-named .zcode profile is replaced"
                );
            } else {
                assert!(has("ORIGINAL-AGENT-REV"), "path {path} {case}");
            }

            // The write lands under this program's name ...
            let written = project.join("polybius.json");
            // The answer names the written file (the screen wraps a long path).
            let screen: String = rows.iter().map(|row| row.trim()).collect();
            assert!(
                screen.contains(&format!("Config:{}", written.display())),
                "path {path} {case}:\n{}",
                dump(&rows)
            );
            let expected = if both_names {
                "{\n  \"ui\": {\n    \"locale\": \"en-US\"\n  },\n  \"own\": 2\n}\n"
            } else {
                "{\n  \"ui\": {\n    \"locale\": \"en-US\"\n  },\n  \"keep\": 1\n}\n"
            };
            assert_eq!(
                fs::read_to_string(&written).unwrap(),
                expected,
                "path {path} {case}"
            );
            // ... and the original's files have the same entries and bytes afterwards.
            let mut after = files_with_bytes(&project.join(".zcode"));
            after.push((
                project.join("zcode.json").display().to_string(),
                fs::read(project.join("zcode.json")).unwrap(),
            ));
            assert_eq!(after, original_files, "path {path} {case}");
            assert_eq!(
                entries_below(&project.join(".zcode")),
                original_entries,
                "path {path} {case}"
            );
        }
    }
}

/// The memory's variables of a scenario that turns it on: on, the store under the scratch
/// directory's `xksm` (already [`program_env`]'s `XKSM_HOME`), no injection watcher.
const MEMORY_ON: &[(&str, &str)] = &[("POLYBIUS_MEMORY", "on"), ("XKSID_DISABLE", "1")];

/// Run 11 item 6: the memory in the whole program on both paths. Session 1 says something and
/// the program quits; session 2 (a new program, a new session) asks about it: its request
/// carries the `xks-memory-reference` element in the same message (role and index) on both
/// paths, and the transcript shows the recall row on both. The store lies under the scratch
/// directory and the test's HOME receives nothing.
#[test]
fn the_memory_recalls_an_earlier_session_on_both_paths() {
    const SAID: &str = "The rotation codeword of the quartz lattice is ZEBRAFINCH.";
    const ASKED: &str = "Which rotation codeword does the quartz lattice use?";
    let _home = HomeGuard::new();
    let mut places = Vec::new();
    for (path, args) in [("a", Vec::<&str>::new()), ("b", vec!["--runtime"])] {
        let scratch = Scratch::new("memory-recall", path);
        let server = serve(
            &["m"],
            vec![
                Answer::Full(answer("Noted.")),
                Answer::Full(answer("ZEBRAFINCH.")),
            ],
        );
        let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
        all.extend(args.iter().copied());
        let mut first = Program::start_env(&scratch, &all, MEMORY_ON);
        first.seen = Some(server.requests.clone());
        first.wait_ready();
        turn(&mut first, SAID, "Noted.");
        assert!(first.quit(), "path {path}: session 1 exits by itself");
        drop(first);
        let mut second = Program::start_env(&scratch, &all, MEMORY_ON);
        second.seen = Some(server.requests.clone());
        second.wait_ready();
        turn(&mut second, ASKED, "ZEBRAFINCH.");
        let rows = second.transcript();
        assert!(second.quit(), "path {path}: session 2 exits by itself");
        let bodies = server.turn_bodies();
        drop(server);
        assert_eq!(bodies.len(), 2, "path {path}");
        let all_messages = messages(&bodies[1]);
        let found: Vec<(usize, String)> = all_messages
            .iter()
            .enumerate()
            .filter(|(_, (_, text))| text.contains("<xks-memory-reference"))
            .map(|(index, (role, _))| (index, role.clone()))
            .collect();
        assert_eq!(
            found.len(),
            1,
            "path {path}: one message carries the element: {:?}",
            message_heads(&bodies[1])
        );
        let (index, _) = &found[0];
        assert!(
            all_messages[*index].1.contains("ZEBRAFINCH"),
            "path {path}: the element holds session 1's words"
        );
        assert!(
            !messages(&bodies[0])
                .iter()
                .any(|(_, text)| text.contains("<xks-memory-reference")),
            "path {path}: session 1 recalls nothing"
        );
        assert!(
            rows.iter().any(|row| row.contains("recalled")),
            "path {path}: the recall row:\n{}",
            dump(&rows)
        );
        // The prompt's own message follows the element's.
        assert!(
            all_messages[index + 1..]
                .iter()
                .any(|(role, text)| role == "user" && text.contains(ASKED)),
            "path {path}"
        );
        places.push(found[0].clone());
        assert!(
            !entries_below(&scratch.dir("xksm")).is_empty(),
            "path {path}: the store is the scratch one"
        );
    }
    eprintln!(
        "memory element (index, role) A {:?} B {:?}",
        places[0], places[1]
    );
    assert_eq!(places[0], places[1], "the element's message on both paths");
}

/// Run 11 item 6: an older store file (`.index/agents.xksm`, SQLite) beside an empty new store:
/// the notice row is shown once, and the old file keeps its bytes, on both paths.
#[test]
fn an_older_memory_store_gives_one_notice_and_keeps_its_bytes_on_both_paths() {
    let (a, b) = both(
        "memory-legacy",
        &["m"],
        |scratch| {
            let old = scratch.dir("xksm").join(".index/agents.xksm");
            fs::create_dir_all(old.parent().unwrap()).unwrap();
            let mut bytes = b"SQLite format 3\0".to_vec();
            bytes.resize(1024, 7);
            fs::write(old, bytes).unwrap();
        },
        |_| vec![Answer::Full(answer("Hello there."))],
        |scratch, server, args| {
            let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
            all.extend(args.iter().copied());
            let mut program = Program::start_env(scratch, &all, MEMORY_ON);
            program.seen = Some(server.requests.clone());
            program.wait_ready();
            turn(&mut program, "Say hello.", "Hello there.");
            let rows = program.transcript();
            let exited = program.quit();
            let mut expected = b"SQLite format 3\0".to_vec();
            expected.resize(1024, 7);
            assert_eq!(
                fs::read(scratch.dir("xksm").join(".index/agents.xksm")).unwrap(),
                expected,
                "the old store keeps its bytes"
            );
            (rows, exited)
        },
    );
    assert_rows("memory-legacy", &a, &b, &[]);
    for (path, run) in [("A", &a), ("B", &b)] {
        let notices = run
            .rows
            .iter()
            .filter(|row| row.contains("an older XKS-Memory store"))
            .count();
        assert_eq!(notices, 1, "path {path}:\n{}", dump(&run.rows));
    }
}

/// Run 11 item 4: `/system TEXT` typed after the first turn (path B's runtime is built by then)
/// reaches the next request: its system message starts with TEXT (the custom system prompt
/// replaces the prompt's body) on both paths, and the first request does not carry it.
#[test]
fn a_system_command_after_the_runtime_is_built_reaches_the_next_request_on_both_paths() {
    const CUSTOM: &str = "You are the custom prompt RUN11-SYSTEM.";
    let (a, b) = both(
        "system-late",
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer("One.")), Answer::Full(answer("Two."))],
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Say one.", "One.");
            program.submit(&format!("/system {CUSTOM}"));
            program.wait_text("custom system prompt set");
            program.wait_ready();
            turn(&mut program, "Say two.", "Two.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows("system-late", &a, &b, &[]);
    for (path, run) in [("A", &a), ("B", &b)] {
        assert_eq!(run.bodies.len(), 2, "path {path}");
        let first = messages(&run.bodies[0]);
        let second = messages(&run.bodies[1]);
        assert!(
            !first[0].1.contains(CUSTOM),
            "path {path}: the first request has the default prompt"
        );
        assert_eq!(second[0].0, "system", "path {path}");
        assert!(
            second[0].1.contains(CUSTOM),
            "path {path}: the second request's system message carries the custom prompt: {:?}",
            second[0].1.chars().take(200).collect::<String>()
        );
        assert!(
            carries(&run.bodies[1], "user", "Say one."),
            "path {path}: the first turn is carried"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Run 12
// ---------------------------------------------------------------------------------------------

/// Runs `git args` in `dir` with a fixed identity and fixed dates (the values of
/// lanes/t18/env_facts_probe.ts, so that the commit hash equals the probe's), with HOME the
/// scenario's scratch home and no system configuration.
fn git(scratch: &Scratch, dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", scratch.dir("home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Probe User")
        .env("GIT_AUTHOR_EMAIL", "probe@example.invalid")
        .env("GIT_COMMITTER_NAME", "Probe User")
        .env("GIT_COMMITTER_EMAIL", "probe@example.invalid")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05Z")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05Z")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

/// The probe's GIT case: a repository on `main`, user `Probe User`, one commit of `a.txt`,
/// `b.txt` untracked.
fn git_project(scratch: &Scratch) {
    let project = scratch.dir("project");
    git(scratch, &project, &["init", "-q", "-b", "main"]);
    git(scratch, &project, &["config", "user.name", "Probe User"]);
    fs::write(project.join("a.txt"), "a\n").unwrap();
    git(scratch, &project, &["add", "a.txt"]);
    git(scratch, &project, &["commit", "-q", "-m", "first commit"]);
    fs::write(project.join("b.txt"), "b\n").unwrap();
}

/// The environment block of a system message: from `# Environment` to the blank line.
fn environment_block(system: &str) -> String {
    let start = system.find("# Environment").expect("an environment block");
    let rest = &system[start..];
    rest[..rest.find("\n\n").unwrap_or(rest.len())].to_string()
}

/// Run 12 item 1. The environment facts of the first request in a git repository and outside
/// one. Expected values: lanes/t18/env_facts_probe.ts (`.out`), the original's first MAIN
/// request: `- Is a git repository: yes` and the system message ending in the `gitStatus:`
/// section (branch, main branch, user, status lines, recent commits) in the repository;
/// `- Is a git repository: no` and no such section outside one. Before run 12 path A and B
/// both wrote `yes` without the section (`ChatSession::env_info` read `.git/HEAD` only).
#[test]
fn the_environment_facts_of_a_git_repository_and_of_a_plain_directory_on_both_paths() {
    const SNAPSHOT: &str = "\n\ngitStatus: This is the git status at the start of the conversation. Note that this status is a snapshot in time, and will not update during the conversation.\n\nCurrent branch: main\n\nMain branch (you will usually use this for PRs): main\n\nGit user: Probe User\n\nStatus:\n?? b.txt\n\nRecent commits:\naf67225 first commit";
    for (case, setup, flag) in [
        ("env-git", git_project as fn(&Scratch), "yes"),
        ("env-plain", no_setup as fn(&Scratch), "no"),
    ] {
        let (a, b) = both(
            case,
            &["m"],
            setup,
            |_| vec![Answer::Full(answer("Hello there."))],
            |scratch, server, args| {
                let mut program = Program::against(scratch, server, args);
                program.wait_ready();
                turn(&mut program, "Say hello.", "Hello there.");
                let rows = program.transcript();
                (rows, program.quit())
            },
        );
        assert_rows(case, &a, &b, &[]);
        let mut blocks = Vec::new();
        for (path, run) in [("a", &a), ("b", &b)] {
            let all = messages(&run.bodies[0]);
            assert_eq!(all[0].0, "system", "{case} path {path}");
            let system = &all[0].1;
            let block = environment_block(system);
            eprintln!("{case} {path} {block:?}");
            assert!(
                block.contains(&format!("\n- Is a git repository: {flag}\n")),
                "{case} path {path}: {block:?}"
            );
            if flag == "yes" {
                assert!(
                    system.ends_with(SNAPSHOT),
                    "{case} path {path}: the system message ends with the snapshot: {:?}",
                    &system[system.len().saturating_sub(500)..]
                );
            } else {
                assert!(!system.contains("gitStatus:"), "{case} path {path}");
            }
            blocks.push(block);
        }
        assert_eq!(blocks[0], blocks[1], "{case}: the environment blocks");
    }
}

/// Run 17 item 1. The original's context source in the first request: the environment block and
/// the meta context message for a project with a `.git` entry, an instruction file and a package
/// file. Expected values: lanes/t18/context_source_request_probe.out, the original's real
/// application object. LATE: the file is rewritten while the program waits for the first
/// prompt, and counts. CHANGED: it is rewritten after the first turn, and does not count until
/// `/new` starts another session (the original makes a new application then: its first request
/// is LATE's). NOSHELL: no `SHELL` in the environment, the shell the Bash tool runs is named.
/// ABOVE: started two directories below the project root.
#[test]
fn the_context_source_of_the_original_feeds_the_first_request_on_both_paths() {
    let record: Vec<Value> = include_str!("../../../lanes/t18/context_source_request_probe.out")
        .lines()
        .map(|line| serde_json::from_str(line).expect("a row of the record"))
        .collect();
    let today = std::process::Command::new("date")
        .arg("+%F")
        .output()
        .expect("date runs");
    let today = String::from_utf8(today.stdout).unwrap().trim().to_string();
    let host = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap();
    // The record's text on this machine, for a program whose project lies at `project`.
    let expected = |case: &str, request: u64, column: usize, root: &str| -> String {
        let row = record
            .iter()
            .find(|row| row[0] == case && row[1] == request)
            .expect("the record has the case");
        let project = if case == "ABOVE" {
            root.to_string()
        } else {
            format!("{root}/project")
        };
        row[column]
            .as_str()
            .unwrap()
            .replace("SCRATCH/project/a/b", &format!("{root}/project"))
            .replace("SCRATCH/project", &project)
            .replace(
                &format!(
                    "SCRATCH/home/{}",
                    zc_shared::data_root::ORIGINAL_DATA_ROOT_DIR_NAME
                ),
                &format!("{root}/home/{DATA_ROOT}"),
            )
            .replace("HOST", host.trim())
            .replace("DATE", &today)
            .replace("local/m", "polybius/m")
    };
    for case in ["FILES", "NOSHELL", "LATE", "CHANGED", "ABOVE"] {
        let top = |scratch: &Scratch| match case {
            "ABOVE" => scratch.root.clone(),
            _ => scratch.dir("project"),
        };
        let root = std::cell::RefCell::new(String::new());
        let (a, b) = both(
            &format!("context-source-{case}"),
            &["m"],
            |scratch| {
                let project = top(scratch);
                let home = scratch.dir("home").join(DATA_ROOT);
                fs::create_dir_all(project.join(".git")).unwrap();
                fs::create_dir_all(&home).unwrap();
                fs::write(home.join("AGENTS.md"), "User rule.\n").unwrap();
                fs::write(project.join("AGENTS.md"), "Project rule one.\n").unwrap();
                fs::write(
                    project.join("package.json"),
                    r#"{"name":"x","scripts":{"build":"tsc"}}"#,
                )
                .unwrap();
            },
            |_| {
                vec![
                    Answer::Full(answer("Answer one.")),
                    Answer::Full(answer("Answer two.")),
                    Answer::Full(answer("Answer three.")),
                ]
            },
            |scratch, server, args| {
                *root.borrow_mut() = scratch.root.display().to_string();
                let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
                all.extend(args.iter().copied());
                let shell: &[(&str, &str)] = match case {
                    "NOSHELL" => &[],
                    _ => &[("SHELL", "/usr/bin/zsh")],
                };
                let rewrite =
                    || fs::write(top(scratch).join("AGENTS.md"), "Project rule two.\n").unwrap();
                let mut program = Program::start_env(scratch, &all, shell);
                program.seen = Some(server.requests.clone());
                program.wait_ready();
                if case == "LATE" {
                    rewrite();
                }
                turn(&mut program, "Say one.", "Answer one.");
                if case == "CHANGED" {
                    rewrite();
                    turn(&mut program, "Say two.", "Answer two.");
                    program.submit("/new");
                    program.wait("the first session to leave the screen", |screen| {
                        !screen.contains("Answer two.") && ready(screen)
                    });
                    turn(&mut program, "Say three.", "Answer three.");
                }
                let rows = program.transcript();
                (rows, program.quit())
            },
        );
        let root = root.into_inner();
        assert_rows(case, &a, &b, &[]);
        // (request of the run, the record's row that is its expected value)
        let requests: &[(usize, &str, u64)] = match case {
            "CHANGED" => &[(0, "CHANGED", 1), (1, "CHANGED", 2), (2, "LATE", 1)],
            _ => &[(0, case, 1)],
        };
        for (path, run) in [("A", &a), ("B", &b)] {
            assert_eq!(run.bodies.len(), requests.len(), "{case} path {path}");
            for (index, row, request) in requests {
                let all = messages(&run.bodies[*index]);
                assert_eq!(
                    environment_block(&all[0].1),
                    expected(row, *request, 2, &root),
                    "{case} path {path} request {index}: the environment block"
                );
                assert_eq!(all[1].0, "user");
                assert_eq!(
                    all[1].1,
                    expected(row, *request, 3, &root),
                    "{case} path {path} request {index}: the context message"
                );
            }
        }
    }
}

/// The `N tok/s` value of the footer's generation speed (`gen N tok/s`), if shown.
fn generation_speed(footer: &str) -> Option<f64> {
    let at = footer.find(" tok/s")?;
    let head = &footer[..at];
    let start = head
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(0, |i| i + 1);
    head[start..].parse().ok()
}

/// Run 12 item 2. The footer's speed against a server that pauses a known time. The clock:
/// the time the program received each piece of the stream (wall milliseconds), on both paths:
/// path A stamps its stream's receipt, path B the runtime's event times
/// (`SessionEvent::timestamp`, taken when the runtime's adapter received the piece), not the
/// time the screen applied the event (a burst arrives in one frame). The speed is the usage's
/// completion tokens over the time from the first piece to the usage piece
/// (`Reply::speed`): here 50 tokens over a pause of 1,000 ms, about 50 tok/s.
///
/// (run 21) The bounds come from this very run, not from a constant, so a loaded machine cannot
/// break them. The program received the first piece after the server began to write it and before
/// the screen showed it, and the usage after the server began to write the rest and before the
/// turn was over. The time it measured therefore lies between the shortest and the longest time
/// these four moments allow. On a quiet machine that window is narrower than the 10 % either way
/// it replaces.
#[test]
fn the_footers_speed_after_a_known_pause_on_both_paths() {
    const PAUSE: Duration = Duration::from_millis(1000);
    const TOKENS: u64 = 50;
    /// The program's two stamps are whole milliseconds.
    const STAMPS: f64 = 0.001;
    /// The footer shows one decimal.
    const SHOWN: f64 = 0.05;
    let footers = Arc::new(Mutex::new(Vec::<(String, f64, f64)>::new()));
    let seen = footers.clone();
    let (a, b) = both(
        "footer-pause",
        &["m"],
        no_setup,
        |_| {
            let first = delta(json!({"role": "assistant", "content": "Paused "}));
            let mut rest = delta(json!({"content": "answer done."}));
            rest.push_str(&finish("stop", 40, TOKENS));
            vec![Answer::Paused(first, rest)]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Say something.");
            program.wait_text("Paused");
            let first_shown = Instant::now();
            std::thread::sleep(PAUSE);
            server.release.store(true, Ordering::SeqCst);
            program.wait_text("answer done.");
            program.wait_ready();
            let turn_over = Instant::now();
            let rows = program.transcript();
            let all = program.rows();
            let pauses = server.pauses.lock().unwrap().clone();
            let [(before_first, before_rest)] = pauses[..] else {
                panic!("one paused answer: {}", pauses.len());
            };
            let shortest = (before_rest - first_shown).as_secs_f64();
            let longest = (turn_over - before_first).as_secs_f64();
            let footer = all[all.len() - 2].clone();
            seen.lock().unwrap().push((footer, shortest, longest));
            (rows, program.quit())
        },
    );
    let footers = footers.lock().unwrap().clone();
    eprintln!("footer-pause footers {footers:?}");
    assert_rows("footer-pause", &a, &b, &[]);
    assert_eq!(footers.len(), 2);
    for (path, (footer, shortest, longest)) in ["A", "B"].iter().zip(&footers) {
        let speed = generation_speed(footer).expect("a speed in the footer");
        let slowest = TOKENS as f64 / (longest + STAMPS) - SHOWN;
        let fastest = TOKENS as f64 / (shortest - STAMPS) + SHOWN;
        eprintln!("footer-pause path {path}: {slowest:.2} <= {speed} <= {fastest:.2}");
        assert!(
            (slowest..=fastest).contains(&speed),
            "path {path}: {speed} tok/s, possible are {slowest:.2} to {fastest:.2}"
        );
    }
}

/// The `tool` messages of a request body.
fn tool_results(body: &str) -> Vec<String> {
    messages(body)
        .into_iter()
        .filter(|(role, _)| role == "tool")
        .map(|(_, text)| text)
        .collect()
}

/// Run 12 item 3: one tool call of `name` with `arguments`, then the answer `reply`, on both
/// paths; asserts the transcript rows equal (but `differ`) and returns both runs.
fn one_tool_call(
    scenario: &str,
    setup: impl Fn(&Scratch),
    name: &str,
    arguments: impl Fn(&Scratch) -> Value,
    reply: &str,
    differ: &[usize],
) -> (Run, Run) {
    let (a, b) = both(
        scenario,
        &["m"],
        setup,
        |scratch| {
            vec![
                Answer::Full(tool_call("call_t", name, arguments(scratch))),
                Answer::Full(answer(reply)),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Do the thing.");
            let asked = asked_then_answered(&mut program, reply);
            eprintln!("{scenario} asked {asked}");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_rows(scenario, &a, &b, differ);
    assert_eq!((a.bodies.len(), b.bodies.len()), (2, 2), "{scenario}");
    (a, b)
}

/// Run 12 item 3, TodoWrite and the todo section: the rows (the todo section included) and the
/// tool result the second request carries.
#[test]
fn todo_write_and_the_todo_section_on_both_paths() {
    let (a, b) = one_tool_call(
        "todo",
        no_setup,
        "TodoWrite",
        |_| {
            json!({"todos": [
                {"content": "Write the plan", "status": "in_progress", "priority": "high"},
                {"content": "Check the plan", "status": "pending", "priority": "low"},
            ]})
        },
        "Todos written.",
        &[],
    );
    let (ta, tb) = (tool_results(&a.bodies[1]), tool_results(&b.bodies[1]));
    eprintln!("todo tool results A {ta:?}\ntodo tool results B {tb:?}");
    assert_eq!(ta, tb, "the tool results");
    assert!(
        a.rows
            .iter()
            .any(|row| row.contains("in_progress: Write the plan")),
        "the running todo is on the screen"
    );
}

/// Run 12 item 3, TodoWrite with input outside its schema (`activeForm`, no `priority`): the
/// rows are equal, the tool result's error text is not. Measured: path A writes the schema
/// library's issue list (`InputValidationError: [ { "code": "invalid_value", ... "path":
/// ["todos", 0, "priority"] ...`: the missing `priority`), path B `InputValidationError:
/// TodoWrite failed due to the following issue:` and the unexpected `activeForm`. Which text the original
/// writes is not probed yet: recorded as different and open.
#[test]
fn todo_write_with_input_outside_its_schema_on_both_paths() {
    let (a, b) = one_tool_call(
        "todo-bad",
        no_setup,
        "TodoWrite",
        |_| {
            json!({"todos": [
                {"content": "Write the plan", "status": "in_progress", "activeForm": "Writing the plan"},
            ]})
        },
        "Todos refused.",
        &[],
    );
    let (ta, tb) = (tool_results(&a.bodies[1]), tool_results(&b.bodies[1]));
    eprintln!("todo-bad tool results A {ta:?}\ntodo-bad tool results B {tb:?}");
    // Run 13 item 2: the original's text (lanes/t18/todo_schema_probe.ts case SCENARIO), now
    // on both paths.
    let original = "<tool_use_error>InputValidationError: TodoWrite failed due to the following issue:\nAn unexpected parameter `activeForm` was provided</tool_use_error>";
    assert_eq!(ta, vec![original.to_string()], "path A");
    assert_eq!(tb, vec![original.to_string()], "path B");
}

/// A server of one HTML page on the loopback address (WebFetch's target); returns its URL and
/// the count of connections it took.
fn page_server(text: &'static str) -> (String, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let connections = Arc::new(Mutex::new(0));
    let counted = connections.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(4) {
            let Ok(mut stream) = stream else { continue };
            *counted.lock().unwrap() += 1;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut head = [0u8; 4096];
            let _ = stream.read(&mut head);
            let page =
                format!("<html><head><title>Page</title></head><body><p>{text}</p></body></html>");
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}",
                    page.len()
                )
                .as_bytes(),
            );
        }
    });
    (format!("http://127.0.0.1:{port}/page"), connections)
}

/// Run 12 item 3, WebFetch against a page server on 127.0.0.1 (one server, the same URL on
/// both paths): the approval panel (Allow once), then the original's egress guard refuses the
/// loopback address before any connection (lanes/t18/webfetch_loopback_probe.ts: the
/// original's `assertWebFetchLiteralEgress` refuses `http://127.0.0.1:8080/page` with
/// `WebFetch cannot access private or local IP addresses`). Rows, tool results and the page
/// server's 0 connections are equal on both paths.
#[test]
fn web_fetch_of_a_loopback_page_on_both_paths() {
    let (url, connections) = page_server("PAGE-MARKER-12");
    let (a, b) = one_tool_call(
        "webfetch",
        no_setup,
        "WebFetch",
        |_| json!({"url": url, "prompt": "What does the page say?"}),
        "The page says hello.",
        &[],
    );
    let (ta, tb) = (tool_results(&a.bodies[1]), tool_results(&b.bodies[1]));
    eprintln!("webfetch tool results A {ta:?}\nwebfetch tool results B {tb:?}");
    assert!(
        ta.iter()
            .any(|t| t.contains("WebFetch cannot access private or local IP addresses")),
        "the guard's refusal"
    );
    assert_eq!(ta, tb, "the tool results");
    assert_eq!(
        *connections.lock().unwrap(),
        0,
        "the page server was not reached"
    );
}

/// Run 12 item 3, the Skill tool loading a project's `SKILL.md`: the rows, the skill listing
/// of the first request and what the second request carries of the skill's body.
#[test]
fn the_skill_tool_loads_a_skill_md_on_both_paths() {
    let (a, b) = one_tool_call(
        "skill",
        |scratch| {
            let dir = scratch.dir("project").join(DATA_ROOT).join("skills/greet");
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                "---\nname: greet\ndescription: Greets the user by the house rule.\n---\n\nSKILL-BODY-MARKER-12: say good day.\n",
            )
            .unwrap();
        },
        "Skill",
        |_| json!({"skill": "greet"}),
        "Skill loaded.",
        &[],
    );
    for (path, run) in [("A", &a), ("B", &b)] {
        assert!(
            run.bodies[0].contains("Greets the user by the house rule."),
            "path {path}: the first request lists the skill"
        );
        assert!(
            run.bodies[1].contains("SKILL-BODY-MARKER-12"),
            "path {path}: the second request carries the skill's body"
        );
    }
    let (ma, mb) = later_messages("skill", &a, &b);
    assert_eq!(
        ma, mb,
        "the second request's messages after the system message"
    );
}

/// `(role, text)` of each message of a request.
type Messages = Vec<(String, String)>;

/// The second request's messages after the system message, with every differing index printed.
fn later_messages(scenario: &str, a: &Run, b: &Run) -> (Messages, Messages) {
    let later = |run: &Run| -> Messages { messages(&run.bodies[1]).into_iter().skip(1).collect() };
    let (ma, mb) = (later(a), later(b));
    for index in 0..ma.len().max(mb.len()) {
        if ma.get(index) != mb.get(index) {
            eprintln!(
                "{scenario} [{index}] A {:?}\n{scenario} [{index}] B {:?}",
                ma.get(index),
                mb.get(index)
            );
        }
    }
    (ma, mb)
}

/// Run 12 item 3, EnterPlanMode: the rows and the second request.
#[test]
fn enter_plan_mode_on_both_paths() {
    let (a, b) = one_tool_call(
        "plan-enter",
        no_setup,
        "EnterPlanMode",
        |_| json!({}),
        "Planning now.",
        &[],
    );
    let (ma, mb) = later_messages("plan-enter", &a, &b);
    assert_eq!(
        ma, mb,
        "the second request's messages after the system message"
    );
}

/// Per turn of a run: whether the tool call asked, and the title of the input box after it.
type AskedAndTitles = (Vec<bool>, Vec<String>);

/// Run 17: the permission mode of the screen is the runtime's. Before, path B's runtime stayed
/// in `build` whatever `--mode`, `--yolo`, `/mode`, F5 and Shift+Tab said, and the screen did not
/// see EnterPlanMode. Four turns, each with one tool call: Write in `build` asks; after
/// `/mode yolo` it does not; after `/mode build` it asks again; EnterPlanMode shows `Plan` on
/// the input box.
#[test]
fn a_mode_switch_reaches_the_tools_on_both_paths() {
    let scenario = "mode-switch";
    let seen: Arc<Mutex<Vec<AskedAndTitles>>> = Arc::default();
    let facts = seen.clone();
    let write = |scratch: &Scratch, name: &str| {
        let file = scratch.dir("project").join(name).display().to_string();
        Answer::Full(tool_call(
            &format!("call_{name}"),
            "Write",
            json!({"file_path": file, "content": "x\n"}),
        ))
    };
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |scratch| {
            vec![
                write(scratch, "one.txt"),
                Answer::Full(answer("Answer one.")),
                write(scratch, "two.txt"),
                Answer::Full(answer("Answer two.")),
                write(scratch, "three.txt"),
                Answer::Full(answer("Answer three.")),
                Answer::Full(tool_call("call_plan", "EnterPlanMode", json!({}))),
                Answer::Full(answer("Answer four.")),
            ]
        },
        move |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            let mut asked = Vec::new();
            let mut titles = Vec::new();
            for (mode, prompt, reply) in [
                ("", "Prompt one.", "Answer one."),
                ("/mode yolo", "Prompt two.", "Answer two."),
                ("/mode build", "Prompt three.", "Answer three."),
                ("", "Prompt four.", "Answer four."),
            ] {
                if !mode.is_empty() {
                    program.submit(mode);
                    let _ = program
                        .driver
                        .settle(Duration::from_millis(300), Duration::from_secs(2));
                }
                program.submit(prompt);
                asked.push(asked_then_answered(&mut program, reply));
                let _ = program
                    .driver
                    .settle(Duration::from_millis(200), Duration::from_secs(2));
                // The input box names the mode in its top border.
                let rows = program.rows();
                let title = rows
                    .iter()
                    .rev()
                    .find_map(|row| row.split_once("\u{256d}\u{2500} "))
                    .expect("the input box");
                titles.push(
                    title
                        .1
                        .split(" \u{2500}")
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
            for name in ["one.txt", "two.txt", "three.txt"] {
                assert!(scratch.dir("project").join(name).exists(), "{name}");
            }
            facts.lock().unwrap().push((asked, titles));
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let seen = seen.lock().unwrap();
    for (path, (asked, titles)) in ["A", "B"].iter().zip(seen.iter()) {
        assert_eq!(
            asked,
            &[true, false, true, false],
            "path {path}: the questions"
        );
        assert_eq!(
            titles,
            &["Build", "UNRESTRICTED: nothing asks", "Build", "Plan"],
            "path {path}: the mode on the screen"
        );
    }
    assert_equal_masked(scenario, &a, &b);
}

/// (run 18) One answer with several tool calls.
fn tool_calls(calls: &[(String, &str, Value)]) -> String {
    let list: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(index, (id, name, arguments))| {
            json!({"index": index, "id": id, "type": "function",
                   "function": {"name": name, "arguments": arguments.to_string()}})
        })
        .collect();
    let mut out = delta(json!({"role": "assistant", "tool_calls": list}));
    out.push_str(&finish("tool_calls", 50, 12));
    out
}

/// (run 18) A row of the original's record lanes/t18/mode_permission_probe.out.
fn mode_record(kind: &str, label: &str) -> Value {
    let head = format!("{kind}\t{label}\t");
    let line = include_str!("../../../lanes/t18/mode_permission_probe.out")
        .lines()
        .find_map(|line| line.strip_prefix(&head))
        .unwrap_or_else(|| panic!("{kind} {label} in the record"));
    serde_json::from_str(line).unwrap()
}

/// (run 18) Which scripted call the open, untouched approval panel asks about: the `<n>` of
/// `CALL-<n>-` in its input; a Write, whose long path pushes the mark out of the panel, is the
/// first `w<n>.txt` that `project` does not hold yet (the calls run one after the other).
fn asked_call(screen: &Screen, project: &Path) -> Option<usize> {
    let text = screen.render();
    let panel = &text[text.find("Approval required:")?..];
    // Deny is selected while the panel is new.
    panel.find("> Deny")?;
    if panel.starts_with("Approval required: Write") {
        // Calls 1 and 4 of the run-* cases are Bash commands.
        let bash: &[usize] = if project.join("started").exists() {
            &[1, 4]
        } else {
            &[]
        };
        return (1..10)
            .find(|call| !bash.contains(call) && !project.join(format!("w{call}.txt")).exists());
    }
    let mark = &panel[panel.find("CALL-")? + "CALL-".len()..];
    mark.split('-').next()?.parse().ok()
}

/// (run 18) Allows every question once until `reply` stands on the screen; the calls asked
/// about, in order.
fn allow_until(program: &mut Program, project: &Path, reply: &str) -> Vec<usize> {
    let mut asked: Vec<usize> = Vec::new();
    loop {
        let last = asked.last().copied();
        let new = |screen: &Screen| asked_call(screen, project).filter(|call| Some(*call) != last);
        program.wait(&format!("a new question or {reply:?}"), |screen| {
            screen.contains(reply) || new(screen).is_some()
        });
        let Some(call) = new(program.driver.screen()) else {
            break;
        };
        program.choose("Allow once");
        asked.push(call);
    }
    program.wait_ready();
    asked
}

/// (run 18) What the original's record says of its calls: the 1-based numbers of the ones that
/// asked, and per call the text of its refusal (`None`: it ran).
fn recorded_calls(record: &Value) -> (Vec<usize>, Vec<Option<String>>) {
    let rows = record["rows"].as_array().unwrap();
    let asked = (1..=rows.len())
        .filter(|call| rows[call - 1][1] == json!(true))
        .collect();
    let refused = rows
        .iter()
        .map(|row| {
            let text = row[3].as_str().unwrap();
            (text != "ok").then(|| text.to_string())
        })
        .collect();
    (asked, refused)
}

/// (run 18) The refusal texts of a request's tool results: `None` for a call that ran.
fn refusals(body: &str) -> Vec<Option<String>> {
    tool_results(body)
        .into_iter()
        .map(|text| text.starts_with("Plan mode only allows").then_some(text))
        .collect()
}

/// The mode names in the input box's border.
const MODE_TITLES: [(&str, &str); 5] = [
    ("plan", "Plan"),
    ("build", "Build"),
    ("edit", "Edit"),
    ("guarded", "YOLO ON"),
    ("yolo", "UNRESTRICTED"),
];

/// (run 18) Both paths equal, or, when the mode refused a call, equal requests and the rows
/// of a refused call as run 14 found them: the original's interface leaves it `pending` (SCREEN
/// rows of lanes/t18/mode_permission_probe.out), and so does path B; path A says `failed` and
/// why.
fn assert_equal_but_refused_rows(scenario: &str, a: &Run, b: &Run, refused: bool) {
    if !refused {
        return assert_equal_masked(scenario, a, b);
    }
    let record = mode_record("SCREEN", "plan-six-in-one");
    assert_eq!(record["rows"][2], json!([1, "Write", "pending", null]));
    let sent = |run: &Run| -> Vec<Vec<(String, String)>> {
        let neutral = |body: &String| {
            let later = messages(body).into_iter().skip(1);
            later.map(|(role, text)| (role, masked(&text))).collect()
        };
        run.bodies.iter().map(neutral).collect()
    };
    assert_eq!(sent(a), sent(b), "{scenario}: the requests");
    for (path, run, word) in [("A", a, " failed"), ("B", b, " pending")] {
        let states: Vec<&str> = run
            .rows
            .iter()
            .map(|row| row.trim_matches(|c: char| !c.is_ascii()).trim())
            .filter(|row| row.starts_with("Tool ") && !row.ends_with(" completed"))
            .collect();
        assert!(!states.is_empty(), "path {path}, {scenario}");
        assert!(
            states.iter().all(|row| row.ends_with(word)),
            "path {path}, {scenario}: {states:?}"
        );
    }
}

fn wait_mode(program: &mut Program, mode: &str) {
    let title = MODE_TITLES
        .iter()
        .find(|(name, _)| *name == mode)
        .unwrap()
        .1;
    program.wait(&format!("the box names {title}"), |screen| {
        screen
            .render()
            .lines()
            .any(|row| row.trim_start().starts_with('\u{256d}') && row.contains(title))
    });
}

/// Run 18 item 1a: which tools ask in which mode, against the original's record (MODE rows of
/// lanes/t18/mode_permission_probe.out): a Write, a Bash command that changes files, one that
/// does not, an MCP call, a Read in the project and a Read outside it, all in one answer.
#[test]
fn every_mode_asks_for_the_tools_the_original_asks_for_on_both_paths() {
    // Plan mode over yolo: the MCP call does not ask (plan keeps the mode below it).
    for mode in ["plan", "build", "edit", "guarded", "yolo", "yolo+plan"] {
        let scenario = format!("mode-tools-{mode}");
        let seen: Arc<Mutex<Vec<Vec<usize>>>> = Arc::default();
        let facts = seen.clone();
        let (a, b) = both(
            &scenario,
            &["m"],
            |scratch| {
                let script = scratch.dir("tmp").join("stand-in-18.sh");
                fs::write(&script, MCP_STAND_IN).unwrap();
                user_config(
                    scratch,
                    &json!({"mcp": {"servers": {"stand": {
                        "type": "stdio", "command": "sh",
                        "args": [script.display().to_string()], "timeoutMs": 5000}}}}),
                );
                fs::create_dir_all(scratch.dir("outside")).unwrap();
                // The project's own w2.txt is only for `asked_call`: the next missing one is w3.
                for (dir, name) in [("project", "w1"), ("project", "w2"), ("outside", "w2")] {
                    fs::write(scratch.dir(dir).join(format!("{name}.txt")), "text\n").unwrap();
                }
            },
            |scratch| {
                let path =
                    |dir: &str, name: &str| scratch.dir(dir).join(name).display().to_string();
                // The Reads stand first: the original and path B schedule the Reads of an
                // answer before the calls ahead of them (SCREEN plan-six-in-one), path A
                // keeps the model's order.
                let calls = [
                    ("Read", json!({"file_path": path("project", "w1.txt")})),
                    ("Read", json!({"file_path": path("outside", "w2.txt")})),
                    (
                        "Write",
                        json!({"content": "x\n", "file_path": path("project", "w3.txt")}),
                    ),
                    (
                        "Bash",
                        json!({"command": "touch CALL-4-.txt", "description": "Run it"}),
                    ),
                    (
                        "Bash",
                        json!({"command": "echo CALL-5-", "description": "Run it"}),
                    ),
                    ("mcp__stand__echo", json!({"text": "CALL-6-"})),
                ];
                let calls: Vec<(String, &str, Value)> = calls
                    .into_iter()
                    .enumerate()
                    .map(|(at, (name, input))| (format!("call_{}", at + 1), name, input))
                    .collect();
                vec![
                    Answer::Full(tool_calls(&calls)),
                    Answer::Full(answer("All six are over.")),
                ]
            },
            move |scratch, server, args| {
                // `/mode edit` and Enter take the list's first match, plan (its description says
                // "edit"), as the original's filter does; edit mode comes from the start.
                let mut args = args.to_vec();
                if mode == "edit" {
                    args.extend(["--mode", "edit"]);
                }
                let mut program = Program::against(scratch, server, &args);
                program.wait_ready();
                for step in mode.split('+') {
                    if step != "edit" {
                        program.submit(&format!("/mode {step}"));
                    }
                    wait_mode(&mut program, step);
                }
                program.submit("Do all six.");
                let asked = allow_until(&mut program, &scratch.dir("project"), "All six are over.");
                facts.lock().unwrap().push(asked);
                let rows = program.transcript();
                (rows, program.quit())
            },
        );
        let (asked, refused) = recorded_calls(&mode_record("MODE", mode));
        let seen = seen.lock().unwrap();
        for (path, run, seen) in [("A", &a, &seen[0]), ("B", &b, &seen[1])] {
            assert_eq!(seen, &asked, "path {path}, {mode}: the questions");
            assert_eq!(
                refusals(&run.bodies[1]),
                refused,
                "path {path}, {mode}: the refusals"
            );
        }
        assert_equal_but_refused_rows(&scenario, &a, &b, refused.iter().any(Option::is_some));
    }
}

/// Run 18, R-T18-18: Reads of one answer run side by side and their rows stand in the order of
/// the calls, as in the original (SCREEN plan-six-in-one of lanes/t18/mode_permission_probe.out:
/// Read 5 before Read 6). Six Reads here, since a race between two shows in few runs only: path
/// B had it in 2 of 10 before its calls were put in line.
#[test]
fn the_reads_of_one_answer_stand_in_call_order_on_both_paths() {
    let record = mode_record("SCREEN", "plan-six-in-one");
    assert_eq!(record["rows"][0], json!([5, "Read", "completed", null]));
    assert_eq!(record["rows"][1], json!([6, "Read", "completed", null]));
    let scenario = "reads-in-order";
    let names = ["r1", "r2", "r3", "r4", "r5", "r6"].map(|name| format!("{name}.txt"));
    let (a, b) = both(
        scenario,
        &["m"],
        |scratch| {
            for name in &names {
                fs::write(scratch.dir("project").join(name), "text\n").unwrap();
            }
        },
        |scratch| {
            let calls: Vec<(String, &str, Value)> = names
                .iter()
                .map(|name| {
                    let file = scratch.dir("project").join(name).display().to_string();
                    (format!("call_{name}"), "Read", json!({"file_path": file}))
                })
                .collect();
            vec![
                Answer::Full(tool_calls(&calls)),
                Answer::Full(answer("All are read.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Read them.", "All are read.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    for (path, run) in [("A", &a), ("B", &b)] {
        let read: Vec<&str> = run
            .rows
            .iter()
            .filter_map(|row| row.trim_start().strip_prefix("Read r"))
            .filter_map(|rest| rest.split_whitespace().next())
            .collect();
        let expected: Vec<&str> = names.iter().map(|name| &name[1..]).collect();
        assert_eq!(read, expected, "path {path}:\n{}", dump(&run.rows));
    }
    assert_equal_masked(scenario, &a, &b);
}

/// (run 19) A row of the original's record lanes/t18/busy_command_probe.out.
fn busy_record(kind: &str, label: &str) -> Value {
    let head = format!("{kind}\t{label}\t");
    let line = include_str!("../../../lanes/t18/busy_command_probe.out")
        .lines()
        .find_map(|line| line.strip_prefix(&head))
        .unwrap_or_else(|| panic!("{kind} {label} in the record"));
    serde_json::from_str(line).unwrap()
}

/// Run 19 item 1: slash commands entered while a turn runs, against the original's record (BUSY
/// rows of lanes/t18/busy_command_probe.out). `/mode`, a prompt and an unknown command are
/// queued in the order they came and act on nothing; `/model` answers at once, and the running
/// turn's next request keeps its model. The original's interface drops its queue at the turn's
/// end; this screen's rule for a queued prompt (`queue_after_turn`) holds for the commands too:
/// they run after the turn, oldest first.
#[test]
fn commands_typed_while_a_turn_runs_on_both_paths() {
    let queued = busy_record("BUSY", "three");
    for (index, sent) in queued["sent"].as_array().unwrap().iter().enumerate() {
        assert_eq!(sent["kind"], "queued");
        assert_eq!(sent["queueLength"], json!(index + 1));
    }
    assert_eq!(queued["mode"], json!(["build", "build", "build"]));
    assert_eq!(busy_record("BUSY", "unknown")["sent"][0]["kind"], "queued");
    let model = busy_record("BUSY", "model");
    assert_eq!(model["sent"][0]["kind"], "command_result");
    let served = |index: usize| {
        let name = model["served"][index].as_str().unwrap();
        name.split(' ').next().unwrap().to_string()
    };
    assert_eq!([served(0), served(1)], ["glm-4.6", "glm-4.6"]);
    assert_eq!(served(2), "other-1");

    let scenario = "busy-commands";
    let (a, b) = both(
        scenario,
        &["m1", "m2"],
        no_setup,
        |_| {
            vec![
                Answer::Paused(
                    delta(json!({"role": "assistant", "content": "Working on it."})),
                    tool_call(
                        "call_1",
                        "Bash",
                        json!({"command": "echo ran", "description": "Run it"}),
                    ),
                ),
                Answer::Full(answer("The first is done.")),
                Answer::Full(answer("The second is done.")),
            ]
        },
        |scratch, server, args| {
            provider_config(scratch, &server.base_url);
            let mut program = Program::start(scratch, args);
            program.seen = Some(server.requests.clone());
            program.wait_ready();
            program.submit("Say one.");
            program.wait_text("Working on it.");
            for (index, line) in ["/mode yolo", "Plain words.", "/nope at all"]
                .iter()
                .enumerate()
            {
                program.submit(line);
                program.wait_text(&format!("Queue ({})", index + 1));
                program.wait_text(&format!("{}.  {line}", index + 1));
            }
            program.submit("/model local/m2");
            program.wait_text("Model switched to local/m2");
            let shown = program.driver.screen().render();
            assert!(
                shown.contains("Queue (3)"),
                "/model is not queued:\n{shown}"
            );
            assert!(
                !shown.contains("unknown command"),
                "/nope has not run:\n{shown}"
            );
            wait_mode(&mut program, "build");
            server.release.store(true, Ordering::SeqCst);
            program.wait_text("The second is done.");
            program.wait_text("unknown command /nope");
            program.wait_ready();
            wait_mode(&mut program, "yolo");
            let rows = program.transcript();
            assert!(!program.driver.screen().contains("Queue ("));
            (rows, program.quit())
        },
    );
    for (path, run) in [("A", &a), ("B", &b)] {
        let models: Vec<Value> = run
            .bodies
            .iter()
            .map(|body| serde_json::from_str::<Value>(body).unwrap()["model"].clone())
            .collect();
        assert_eq!(models, ["m1", "m1", "m2"], "path {path}: the models");
        for (index, body) in run.bodies.iter().enumerate() {
            assert!(
                !body.contains("/nope at all"),
                "path {path} request {index}"
            );
            assert!(!body.contains("/mode yolo"), "path {path} request {index}");
            assert_eq!(
                body.contains("Plain words."),
                index == 2,
                "path {path} request {index}"
            );
        }
        let at = |text: &str| {
            run.rows
                .iter()
                .position(|row| row.contains(text))
                .unwrap_or_else(|| panic!("path {path}: {text:?}\n{}", dump(&run.rows)))
        };
        assert!(at("The first is done.") < at("Plain words."), "path {path}");
        assert!(at("Plain words.") < at("The second is done."));
        assert!(at("The second is done.") < at("unknown command /nope"));
    }
    assert_equal_masked(scenario, &a, &b);
}

/// Run 19: a line the program prints while a turn runs (the answer of `/model`) leaves the turn
/// running. The rows stand as the original's (the last frame of BUSY model): the text and the
/// tool call of the running step, the command's answer, the next step's text. The line stood
/// behind the streaming reply before: the box was free at once, the tool call and the rest of the
/// answer were never shown.
#[test]
fn a_line_printed_during_a_turn_leaves_it_running_on_both_paths() {
    let record = busy_record("BUSY", "model");
    let frame = record["last"].as_array().unwrap();
    let at = |text: &str| {
        frame
            .iter()
            .position(|row| row.as_str().unwrap().contains(text))
            .unwrap_or_else(|| panic!("{text:?} in the record"))
    };
    assert!(at("Working.") < at("Tool Bash completed"));
    assert!(at("Tool Bash completed") < at("Model switched to"));
    assert!(at("Model switched to") < at("Done."));

    let scenario = "busy-line";
    let running: Arc<Mutex<Vec<bool>>> = Arc::default();
    let seen = running.clone();
    let (a, b) = both(
        scenario,
        &["m1", "m2"],
        no_setup,
        |_| {
            vec![
                Answer::Paused(
                    delta(json!({"role": "assistant", "content": "Working on it."})),
                    tool_call(
                        "call_1",
                        "Bash",
                        json!({"command": "echo ran", "description": "Run it"}),
                    ),
                ),
                Answer::Full(answer("The turn is done.")),
            ]
        },
        move |scratch, server, args| {
            provider_config(scratch, &server.base_url);
            let mut program = Program::start(scratch, args);
            program.seen = Some(server.requests.clone());
            program.wait_ready();
            program.submit("Say one.");
            program.wait_text("Working on it.");
            program.submit("/model local/m2");
            program.wait_text("Model switched to local/m2");
            let _ = program
                .driver
                .settle(Duration::from_millis(200), Duration::from_secs(1));
            seen.lock().unwrap().push(!ready(program.driver.screen()));
            server.release.store(true, Ordering::SeqCst);
            program.wait_turns(server, 2);
            let _ = program
                .driver
                .settle(Duration::from_millis(600), Duration::from_secs(3));
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let running = running.lock().unwrap();
    for (path, run, running) in [("A", &a, running[0]), ("B", &b, running[1])] {
        eprintln!(
            "== {scenario} {path}: the turn runs on: {running}\n{}",
            dump(&run.rows)
        );
    }
    for (path, run) in [("A", &a), ("B", &b)] {
        let at = |text: &str| {
            run.rows
                .iter()
                .position(|row| row.contains(text))
                .unwrap_or_else(|| panic!("path {path}: {text:?} is on the screen"))
        };
        assert!(at("Working on it.") < at("Tool Bash completed"));
        assert!(at("Tool Bash completed") < at("Model switched to"));
        assert!(at("Model switched to") < at("The turn is done."));
    }
    assert_eq!(*running, [true, true]);
    assert_equal_masked(scenario, &a, &b);
}

/// Run 19: the two commands of this screen alone that act at once while a turn runs, as their
/// twins do (the coordinator's ruling): `/yolo` (F5) and `/agents` (a click on a subagent).
#[test]
fn yolo_and_agents_act_at_once_during_a_turn_on_both_paths() {
    let scenario = "busy-own";
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            let mut rest = delta(json!({"content": " and done."}));
            rest.push_str(&finish("stop", 100, 4));
            vec![Answer::Paused(
                delta(json!({"role": "assistant", "content": "First part"})),
                rest,
            )]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Say one.");
            program.wait_text("First part");
            program.submit("/yolo on");
            program.wait_text("YOLO ON: dangerous commands still ask");
            program.submit("/agents 7");
            program.wait_text("No subagent 7: /agents lists them.");
            let shown = program.driver.screen();
            assert!(!shown.contains("Queue ("), "nothing is queued");
            assert!(!ready(shown), "the turn runs on");
            server.release.store(true, Ordering::SeqCst);
            program.wait_text("First part and done.");
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_equal_masked(scenario, &a, &b);
}

/// Run 19 item 1: `/compact` and `/exit` entered while a turn runs are queued as the original
/// queues them (BUSY compact, exit). After the turn the compaction runs as a turn of its own, and
/// `/exit`, which waited behind it, leaves the program when it is over.
#[test]
fn a_queued_compact_and_exit_run_after_the_turn_on_both_paths() {
    for label in ["compact", "exit"] {
        let record = busy_record("BUSY", label);
        assert_eq!(record["sent"][0]["kind"], "queued", "{label}");
        assert_eq!(record["exited"], json!(false), "{label}");
    }
    let scenario = "busy-compact-exit";
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            let mut rest = delta(json!({"content": " and done."}));
            rest.push_str(&finish("stop", 100, 4));
            vec![
                Answer::Paused(
                    delta(json!({"role": "assistant", "content": "First part"})),
                    rest,
                ),
                Answer::Full(answer("Summary of the talk.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Say one.");
            program.wait_text("First part");
            for (index, line) in ["/compact", "/exit"].iter().enumerate() {
                program.submit(line);
                program.wait_text(&format!("{}.  {line}", index + 1));
            }
            assert_eq!(server.turn_bodies().len(), 1, "nothing ran yet");
            let rows = program.transcript();
            server.release.store(true, Ordering::SeqCst);
            let exited = program.driver.wait_exit(DEADLINE).is_ok();
            program.exited = exited;
            (rows, exited)
        },
    );
    for (path, run) in [("A", &a), ("B", &b)] {
        assert!(run.exited, "path {path}: /exit ran after the compaction");
        assert_eq!(run.bodies.len(), 2, "path {path}: the turn, the summary");
    }
    assert_equal_masked(scenario, &a, &b);
}

/// Run 19 item 1: which mode `/mode <text>` and Enter choose at rest, against the original's
/// record (IDLE rows): `edit` chooses plan there too, whose description holds the word.
#[test]
fn the_mode_a_typed_text_chooses_on_both_paths() {
    let scenario = "mode-typed";
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| Vec::new(),
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            for text in ["edit", "guarded", "yolo", "build", "plan"] {
                let line = format!("/mode {text}");
                let record = busy_record("IDLE", &line);
                let chosen = record["submitted"][0]
                    .as_str()
                    .and_then(|sent| sent.strip_prefix("/mode "))
                    .unwrap()
                    .to_string();
                assert_eq!(chosen, if text == "edit" { "plan" } else { text });
                program.submit(&line);
                wait_mode(&mut program, &chosen);
            }
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_equal_masked(scenario, &a, &b);
}

/// Run 18 item 1b: Shift+Tab while a turn runs, against the original's record (SWITCH run-*
/// rows of lanes/t18/mode_permission_probe.out): the first call of four, a Bash command, runs
/// on; the calls after it, and those of the turn's next request, follow the new mode.
#[test]
fn a_mode_switch_while_a_tool_runs_on_both_paths() {
    for (label, start, presses, next) in [
        ("run-yolo-plan", "yolo", 1, "plan"),
        ("run-yolo-build", "yolo", 2, "build"),
        ("run-build-yolo", "build", 2, "yolo"),
    ] {
        let scenario = format!("mode-{label}");
        let seen: Arc<Mutex<Vec<Vec<usize>>>> = Arc::default();
        let facts = seen.clone();
        let (a, b) = both(
            &scenario,
            &["m"],
            no_setup,
            |scratch| {
                let write = |call: usize| {
                    let file = scratch.dir("project").join(format!("w{call}.txt"));
                    let input = json!({"content": format!("CALL-{call}-\n"),
                                       "file_path": file.display().to_string()});
                    (format!("call_{call}"), "Write", input)
                };
                let bash = |call: usize, command: &str| {
                    let input = json!({"command": command, "description": "Run it"});
                    (format!("call_{call}"), "Bash", input)
                };
                vec![
                    Answer::Full(tool_calls(&[
                        bash(
                            1,
                            "echo CALL-1-; touch started; while [ ! -f go ]; do sleep 0.05; done",
                        ),
                        write(2),
                        write(3),
                        bash(4, "touch CALL-4-.txt"),
                    ])),
                    Answer::Full(tool_calls(&[write(5)])),
                    Answer::Full(answer("The switch is over.")),
                ]
            },
            move |scratch, server, args| {
                let mut program = Program::against(scratch, server, args);
                program.wait_ready();
                program.submit(&format!("/mode {start}"));
                wait_mode(&mut program, start);
                program.submit("Do all five.");
                let mut asked = Vec::new();
                if start == "build" {
                    program.wait("the first question", |screen| {
                        asked_call(screen, &scratch.dir("project")) == Some(1)
                    });
                    program.choose("Allow once");
                    asked.push(1);
                }
                let started = Instant::now();
                while !scratch.dir("project").join("started").exists() {
                    assert!(started.elapsed() < DEADLINE, "the command runs");
                    let _ = program.driver.pump(Duration::from_millis(20));
                }
                for _ in 0..presses {
                    program.keys(b"\x1b[Z");
                }
                wait_mode(&mut program, next);
                fs::write(scratch.dir("project").join("go"), "").unwrap();
                let project = scratch.dir("project");
                asked.extend(allow_until(&mut program, &project, "The switch is over."));
                wait_mode(&mut program, next);
                facts.lock().unwrap().push(asked);
                let rows = program.transcript();
                (rows, program.quit())
            },
        );
        let (asked, refused) = recorded_calls(&mode_record("SWITCH", label));
        let seen = seen.lock().unwrap();
        for (path, run, seen) in [("A", &a, &seen[0]), ("B", &b, &seen[1])] {
            assert_eq!(seen, &asked, "path {path}, {label}: the questions");
            assert_eq!(
                refusals(&run.bodies[2]),
                refused,
                "path {path}, {label}: the refusals"
            );
        }
        assert_equal_but_refused_rows(&scenario, &a, &b, refused.iter().any(Option::is_some));
    }
}

/// Run 18 item 1b: Shift+Tab while a question waits. The original's panel takes the key and
/// switches nothing (KEY busy-question of lanes/t18/mode_permission_probe.out: 0 switches, the
/// question stays); so the calls after it still ask in build mode. The same key right after
/// the turn switches (KEY idle).
#[test]
fn the_mode_key_while_a_question_waits_on_both_paths() {
    let key = |label: &str| mode_record("KEY", label);
    assert_eq!(key("busy-question")["switched"], json!(0));
    assert_eq!(key("busy-question")["questions"], json!(1));
    assert_eq!(key("idle")["switched"], json!(1));
    let scenario = "mode-key-question";
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |scratch| {
            let write = |call: usize| {
                let file = scratch.dir("project").join(format!("w{call}.txt"));
                let input = json!({"content": format!("CALL-{call}-\n"),
                                   "file_path": file.display().to_string()});
                (format!("call_{call}"), "Write", input)
            };
            vec![
                Answer::Full(tool_calls(&[write(1), write(2)])),
                Answer::Full(answer("Both are written.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Write two.");
            let project = scratch.dir("project");
            program.wait("the first question", |screen| {
                asked_call(screen, &project) == Some(1)
            });
            for _ in 0..2 {
                program.keys(b"\x1b[Z");
            }
            let _ = program
                .driver
                .settle(Duration::from_millis(300), Duration::from_secs(2));
            let stays = asked_call(program.driver.screen(), &project);
            assert_eq!(stays, Some(1), "it stays");
            // The model wrote `content` first; the question shows the schema's order (INPUT).
            assert!(program.driver.screen().contains("{\"file_path\":"));
            assert_eq!(
                allow_until(&mut program, &project, "Both are written."),
                [1, 2]
            );
            wait_mode(&mut program, "build");
            program.keys(b"\x1b[Z");
            wait_mode(&mut program, "guarded");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_equal_masked(scenario, &a, &b);
}

/// Run 12 item 3, a background command: Bash with `run_in_background`, the rows and the
/// request that carries the completion notice. Run 13 item 3: the command waits for a file
/// `go` that the scenario writes only after the turn has ended, so the notice can never ride
/// on the second request; it starts a turn by itself (the third request), whose answer the
/// scenario waits for. No timing is relied on.
#[test]
fn a_background_command_on_both_paths() {
    let scenario = "bash-bg";
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(tool_call(
                    "call_t",
                    "Bash",
                    json!({"command": "while [ ! -f go ]; do sleep 0.05; done; echo bg-done-12",
                           "run_in_background": true, "description": "Print a marker"}),
                )),
                Answer::Full(answer("Started it.")),
                Answer::Full(answer("Noted the finish.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Do the thing.");
            asked_then_answered(&mut program, "Started it.");
            assert_eq!(server.turn_bodies().len(), 2, "no notice before `go`");
            fs::write(scratch.dir("project").join("go"), "").unwrap();
            program.wait_text("Noted the finish.");
            program.wait_turns(server, 3);
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    // The command's random id (`exec_<uuid>`) and the output file's random directory
    // (`zcode-bash-XXXXXX`) are zeros in both transcripts (`zeroed_ids`).
    assert_rows(scenario, &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (3, 3), "{scenario}");
    for (path, run) in [("A", &a), ("B", &b)] {
        assert!(
            carries(&run.bodies[2], "user", "bg-done-12")
                || run.bodies[2].contains("<status>completed</status>"),
            "path {path}: the third request carries the completion notice"
        );
        assert!(
            !run.bodies[1].contains("<status>completed</status>"),
            "path {path}: the second request carries no notice"
        );
    }
    let masked = |text: &str| -> String {
        let mut out = String::new();
        let mut rest = text;
        loop {
            let next = ["exec_", "sess_", "zcode-bash-"]
                .iter()
                .filter_map(|mark| rest.find(mark).map(|at| (at, *mark)))
                .min();
            let Some((at, mark)) = next else { break };
            out.push_str(&rest[..at + mark.len()]);
            out.push_str("<id>");
            rest = rest[at + mark.len()..]
                .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '-');
        }
        out.push_str(rest);
        out
    };
    let mask_all = |run: &Run, index: usize| -> Vec<(String, String)> {
        messages(&run.bodies[index])
            .into_iter()
            .skip(1)
            .map(|(role, text)| (role, masked(&text)))
            .collect()
    };
    for index in [1, 2] {
        let (ma, mb) = (mask_all(&a, index), mask_all(&b, index));
        for at in 0..ma.len().max(mb.len()) {
            if ma.get(at) != mb.get(at) {
                eprintln!(
                    "bash-bg request {index} [{at}] A {:?}\nB {:?}",
                    ma.get(at),
                    mb.get(at)
                );
            }
        }
        assert_eq!(
            ma, mb,
            "request {index}'s messages after the system message"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Run 13: the rest of the audit
// ---------------------------------------------------------------------------------------------

impl Program {
    /// Waits for the approval panel, moves the selection to the option that starts with
    /// `label` and takes it.
    fn choose(&mut self, label: &str) {
        self.wait_text(label);
        let marked = format!("> {label}");
        let mut presses = 0;
        while !self.driver.screen().contains(&marked) {
            assert!(
                presses < 8,
                "the panel selects {label:?}:\n{}",
                self.driver.screen().render()
            );
            // The selection starts on the last option (Deny) and does not wrap: Up.
            self.keys(b"\x1b[A");
            let _ = self
                .driver
                .settle(Duration::from_millis(100), Duration::from_secs(1));
            presses += 1;
        }
        self.keys(b"\r");
    }

    /// The input box's top border (it names the mode).
    fn box_border(&self) -> String {
        self.rows()
            .into_iter()
            .find(|row| row.trim_start().starts_with('\u{256d}'))
            .unwrap_or_default()
            .trim_end()
            .to_string()
    }
}

/// Run 13 item 1a: "Always allow in this project" for a Write and the mode chosen with
/// Shift+Tab, then a restart: the second Write runs without the panel and the screen starts in
/// the stored mode, on both paths.
#[test]
fn a_stored_grant_and_the_stored_mode_across_a_restart_on_both_paths() {
    let borders = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = borders.clone();
    let (a, b) = both(
        "grant",
        &["m"],
        no_setup,
        |scratch| {
            let file = |name: &str| scratch.dir("project").join(name).display().to_string();
            vec![
                Answer::Full(tool_call(
                    "call_w1",
                    "Write",
                    json!({"file_path": file("a.txt"), "content": "one\n"}),
                )),
                Answer::Full(answer("First written.")),
                Answer::Full(tool_call(
                    "call_w2",
                    "Write",
                    json!({"file_path": file("b.txt"), "content": "two\n"}),
                )),
                Answer::Full(answer("Second written.")),
            ]
        },
        move |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Write a.");
            program.choose("Always allow in this project");
            program.wait_text("First written.");
            program.wait_ready();
            let before = program.box_border();
            program.keys(b"\x1b[Z");
            let _ = program
                .driver
                .settle(Duration::from_millis(200), Duration::from_secs(2));
            let chosen = program.box_border();
            assert!(program.quit(), "the first run exits by itself");
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            let restarted = program.box_border();
            // Back to the first mode before the second Write, so the grant alone decides.
            let mut presses = 0;
            while program.box_border() != before {
                assert!(presses < 8, "Shift+Tab comes back to {before:?}");
                program.keys(b"\x1b[Z");
                let _ = program
                    .driver
                    .settle(Duration::from_millis(200), Duration::from_secs(2));
                presses += 1;
            }
            program.submit("Write b.");
            let asked = asked_then_answered(&mut program, "Second written.");
            seen.lock()
                .unwrap()
                .push(format!("{before} | {chosen} | {restarted} | asked {asked}"));
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let borders = borders.lock().unwrap().clone();
    eprintln!("grant borders {borders:#?}");
    assert_rows("grant", &a, &b, &[]);
    assert_eq!(
        borders[0], borders[1],
        "the modes and the question on A and B"
    );
    assert!(
        borders[0].ends_with("asked false"),
        "the stored grant holds"
    );
    let parts: Vec<&str> = borders[0].split(" | ").collect();
    assert_ne!(parts[0], parts[1], "Shift+Tab changed the mode");
    assert_eq!(parts[1], parts[2], "the stored mode after the restart");
    assert_eq!((a.bodies.len(), b.bodies.len()), (4, 4));
}

/// The process ids whose command line contains `marker`.
fn processes_with(marker: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .filter(|entry| {
            fs::read(entry.path().join("cmdline"))
                .map(|bytes| {
                    String::from_utf8_lossy(&bytes)
                        .replace('\0', " ")
                        .contains(marker)
                })
                .unwrap_or(false)
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Run 13 item 1i: a background command still running when the program exits is stopped with
/// it: no process of the command is left, on both paths.
#[test]
fn a_background_command_is_stopped_when_the_program_exits_on_both_paths() {
    let left = Arc::new(Mutex::new(Vec::<(usize, usize)>::new()));
    let seen = left.clone();
    let marker = format!("sleep 13{}", std::process::id() % 1000 + 1000);
    let command = format!("{marker}; echo never");
    let (a, b) = both(
        "bash-exit",
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(tool_call(
                    "call_t",
                    "Bash",
                    json!({"command": command, "run_in_background": true,
                           "description": "Sleep long"}),
                )),
                Answer::Full(answer("Started the sleep.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Start it.");
            asked_then_answered(&mut program, "Started the sleep.");
            let running = processes_with(&marker).len();
            let rows = program.transcript();
            let exited = program.quit();
            let started = Instant::now();
            while !processes_with(&marker).is_empty() && started.elapsed() < EXIT_DEADLINE {
                std::thread::sleep(Duration::from_millis(50));
            }
            seen.lock()
                .unwrap()
                .push((running, processes_with(&marker).len()));
            (rows, exited)
        },
    );
    let left = left.lock().unwrap().clone();
    eprintln!("bash-exit (running, left) per path {left:?}");
    for (path, (running, after)) in ["A", "B"].iter().zip(&left) {
        assert!(
            *running >= 1,
            "path {path}: the command ran before the exit"
        );
        assert_eq!(*after, 0, "path {path}: no process of the command is left");
    }
    assert_rows("bash-exit", &a, &b, &[]);
}

impl Server {
    /// (run 13) The bodies of the title requests, in order.
    fn title_bodies(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| is_title_request(&r.body))
            .map(|r| r.body.clone())
            .collect()
    }
}

/// Run 13 item 1g: the generated title: one title request after the first prompt on both
/// paths, its messages equal, and the title in the `/resume` list.
#[test]
fn the_generated_title_on_both_paths() {
    let titles = Arc::new(Mutex::new(
        Vec::<(usize, Vec<(String, String)>, bool)>::new(),
    ));
    let seen = titles.clone();
    let (a, b) = both(
        "title",
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer("Hello there."))],
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            // Long enough for a title (`should_generate_title`: a short input keeps its own).
            turn(
                &mut program,
                "Please greet me warmly in the morning.",
                "Hello there.",
            );
            let started = Instant::now();
            while server.title_bodies().is_empty() && started.elapsed() < DEADLINE {
                let _ = program.driver.pump(Duration::from_millis(20));
            }
            // The title is stored after its answer; give the screen a moment.
            let _ = program
                .driver
                .settle(Duration::from_millis(300), Duration::from_secs(2));
            program.submit("/resume");
            let listed = program
                .driver
                .wait_for(|s| s.contains("Screen title"), Duration::from_secs(5))
                .is_ok();
            program.keys(b"\x1b");
            let _ = program
                .driver
                .settle(Duration::from_millis(200), Duration::from_secs(2));
            let bodies = server.title_bodies();
            for r in server.requests.lock().unwrap().iter() {
                let head: String = r.body.chars().take(200).collect();
                eprintln!("title request {} {head}", r.path);
            }
            seen.lock().unwrap().push((
                bodies.len(),
                bodies.first().map(|b| messages(b)).unwrap_or_default(),
                listed,
            ));
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let titles = titles.lock().unwrap().clone();
    for (path, (count, msgs, listed)) in ["A", "B"].iter().zip(&titles) {
        eprintln!("title path {path}: {count} requests, listed {listed}, messages {msgs:?}");
    }
    assert_eq!(titles[0].0, 1, "path A: one title request");
    assert_eq!(titles[1].0, 1, "path B: one title request");
    assert_eq!(titles[0].1, titles[1].1, "the title requests' messages");
    assert_eq!(
        titles[0].2, titles[1].2,
        "the title in the /resume list on both"
    );
    assert!(titles[0].2, "the title is listed");
    assert_rows("title", &a, &b, &[]);
}

/// The id of the newest saved session of the scratch database, from the `/resume` list is not
/// stable to read; the session id is read from the database file's text instead (`sess_` and
/// 36 characters of a UUID, the first one found).
fn session_ids(scratch: &Scratch) -> Vec<String> {
    let mut ids = Vec::new();
    for entry in entries_below(&scratch.dir("db")) {
        let Ok(bytes) = fs::read(&entry) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let mut rest = text.as_ref();
        while let Some(at) = rest.find("sess_") {
            let tail = &rest[at..];
            let id: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if id.len() == 5 + 36 && !ids.contains(&id) {
                ids.push(id);
            }
            rest = &tail[5..];
        }
    }
    ids
}

/// Run 13 item 1b: a Write (Allow once) makes a checkpoint; `/rewind` lists it, `/rewind
/// latest` removes the file the tool created; `/fork latest` starts a new session; then a
/// restart with `--resume ID` of the first session brings its transcript back and the next
/// request carries its turns. Rows and requests on both paths.
#[test]
fn rewind_fork_and_resume_by_id_on_both_paths() {
    let facts = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = facts.clone();
    let (a, b) = both(
        "rewind",
        &["m"],
        no_setup,
        |scratch| {
            let file = scratch.dir("project").join("a.txt").display().to_string();
            vec![
                Answer::Full(tool_call(
                    "call_w",
                    "Write",
                    json!({"file_path": file, "content": "hello\n"}),
                )),
                Answer::Full(answer("Written.")),
                Answer::Full(answer("Resumed answer.")),
            ]
        },
        move |scratch, server, args| {
            let file = scratch.dir("project").join("a.txt");
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Write the file.");
            asked_then_answered(&mut program, "Written.");
            let first = session_ids(scratch);
            let mut fact = format!(
                "after write: file {} sessions {}",
                file.exists(),
                first.len()
            );
            program.answered("/rewind", "");
            program.wait_ready();
            program.answered("/rewind latest", "");
            program.wait_ready();
            fact.push_str(&format!("; after rewind: file {}", file.exists()));
            let forked = program.answered("/fork latest", "");
            program.wait_ready();
            fact.push_str(&format!(
                "; after fork: sessions {}",
                session_ids(scratch).len()
            ));
            eprintln!("rewind forked screen:\n{}", dump(&forked));
            assert!(program.quit(), "the first run exits by itself");
            let id = first.first().cloned().expect("a saved session id");
            let mut again: Vec<&str> = args.to_vec();
            again.push("--resume");
            again.push(&id);
            let mut program = Program::against(scratch, server, &again);
            program.wait_text("Written.");
            program.wait_ready();
            turn(&mut program, "And now?", "Resumed answer.");
            seen.lock().unwrap().push(fact);
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let facts = facts.lock().unwrap().clone();
    eprintln!("rewind facts {facts:#?}");
    assert_eq!(facts[0], facts[1], "the file and the sessions on A and B");
    assert_rows("rewind", &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (3, 3));
    // The rewind's and the checkpoint's random ids are masked.
    let ids = |text: String| -> String {
        let mut out = String::new();
        let mut rest = text.as_str();
        loop {
            let next = ["rewind_", "checkpoint_"]
                .iter()
                .filter_map(|mark| rest.find(mark).map(|at| (at, *mark)))
                .min();
            let Some((at, mark)) = next else { break };
            out.push_str(&rest[..at + mark.len()]);
            out.push_str("<id>");
            rest = rest[at + mark.len()..]
                .trim_start_matches(|c: char| c.is_ascii_hexdigit() || c == '-');
        }
        out.push_str(rest);
        out
    };
    let (ma, mb) = (
        messages(&a.bodies[2])
            .into_iter()
            .skip(1)
            .map(|(r, t)| (r, ids(t)))
            .collect::<Vec<_>>(),
        messages(&b.bodies[2])
            .into_iter()
            .skip(1)
            .map(|(r, t)| (r, ids(t)))
            .collect::<Vec<_>>(),
    );
    for at in 0..ma.len().max(mb.len()) {
        if ma.get(at) != mb.get(at) {
            eprintln!("rewind [{at}] A {:?}\nB {:?}", ma.get(at), mb.get(at));
        }
    }
    assert_eq!(
        ma, mb,
        "the resumed request's messages after the system message"
    );
}

/// Run 13 item 1e: a tool call that opens a panel (`opens`: text the panel shows), answered by
/// `keys` (each followed by a settle), then the answer `reply`; asserts the rows equal and
/// returns both runs. The panel's screen is printed.
fn a_panel_call(
    scenario: &str,
    calls: Vec<(&'static str, Value)>,
    opens: &'static str,
    keys: &'static [&'static [u8]],
    reply: &'static str,
) -> (Run, Run) {
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            let mut all: Vec<Answer> = calls
                .iter()
                .enumerate()
                .map(|(i, (name, input))| {
                    Answer::Full(tool_call(&format!("call_{i}"), name, input.clone()))
                })
                .collect();
            all.push(Answer::Full(answer(reply)));
            all
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Do the thing.");
            program.wait_text(opens);
            let _ = program
                .driver
                .settle(Duration::from_millis(200), Duration::from_secs(2));
            eprintln!("{scenario} panel:\n{}", program.driver.screen().render());
            for key in keys {
                if key.starts_with(b"TEXT:") {
                    program
                        .driver
                        .send_str(std::str::from_utf8(&key[5..]).unwrap())
                        .unwrap();
                } else {
                    program.keys(key);
                }
                let _ = program
                    .driver
                    .settle(Duration::from_millis(200), Duration::from_secs(2));
            }
            program.wait_text(reply);
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    (a, b)
}

/// An answer whose usage reports `prompt` prompt tokens.
fn answer_at(text: &str, prompt: u64) -> String {
    let mut out = delta(json!({"role": "assistant", "content": text}));
    out.push_str(&finish("stop", prompt, 3));
    out
}

/// Run 13 item 1f: automatic compaction at the threshold. Window 10,000 tokens, threshold 75
/// percent; the first answer reports 9,000 prompt tokens, so the second prompt compacts
/// first (a summary request), then runs. Rows and request counts on both paths.
#[test]
fn automatic_compaction_at_the_threshold_on_both_paths() {
    let (a, b) = both(
        "auto-compact",
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(answer_at("First answer.", 9000)),
                Answer::Full(answer_at("Summary of the talk.", 100)),
                Answer::Full(answer_at("Second answer.", 200)),
            ]
        },
        |scratch, server, args| {
            let mut all = args.to_vec();
            all.extend(["--context-window", "10000", "--auto-compact", "75"]);
            let mut program = Program::against(scratch, server, &all);
            program.wait_ready();
            turn(&mut program, "First question.", "First answer.");
            turn(&mut program, "Second question.", "Summary of the talk.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    for (path, run) in [("A", &a), ("B", &b)] {
        eprintln!(
            "auto-compact path {path}: {} requests; last request's messages {:?}",
            run.bodies.len(),
            messages(run.bodies.last().unwrap())
                .into_iter()
                .skip(1)
                .map(|(r, t)| (r, t.chars().take(160).collect::<String>()))
                .collect::<Vec<_>>()
        );
    }
    // Measured (run 13): with one earlier turn neither path compacts (both draw the separator
    // `Context is up to date; no compression needed`); both send the second prompt as the
    // second request with equal messages, so the scripted "Summary of the talk." is that
    // turn's answer. Run 14 item 1c: both paths show it. Before, path B drew the separator as
    // an item after the streaming reply, and every later event of the turn was dropped.
    assert_rows("auto-compact", &a, &b, &[]);
    assert_eq!(b.rows[14].trim(), "Summary of the talk.");
    assert_eq!(
        (a.bodies.len(), b.bodies.len()),
        (2, 2),
        "the request counts"
    );
    assert_eq!(
        messages(&a.bodies[1])
            .into_iter()
            .skip(1)
            .collect::<Vec<_>>(),
        messages(&b.bodies[1])
            .into_iter()
            .skip(1)
            .collect::<Vec<_>>(),
        "the second request's messages after the system message"
    );
}

/// Run 13 item 1f: the guard at a full context. Window 10,000, automatic compaction off; the
/// first answer reports 9,500 prompt tokens (within 1,000 of the window), so the second
/// prompt is not sent and comes back into the input box.
#[test]
fn the_guard_at_a_full_context_on_both_paths() {
    let (a, b) = both(
        "full-guard",
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer_at("First answer.", 9500))],
        |scratch, server, args| {
            let mut all = args.to_vec();
            all.extend(["--context-window", "10000", "--auto-compact", "off"]);
            let mut program = Program::against(scratch, server, &all);
            program.wait_ready();
            turn(&mut program, "First question.", "First answer.");
            program.submit("Second question.");
            let _ = program
                .driver
                .settle(Duration::from_millis(500), Duration::from_secs(3));
            let screen = program.rows();
            eprintln!("full-guard screen:\n{}", dump(&screen));
            assert!(
                screen.iter().any(|row| row.contains("Second question.")),
                "the prompt is back in the input box"
            );
            let rows = program.transcript();
            assert!(
                !rows.iter().any(|row| row.contains("Second question.")),
                "the prompt row is not in the transcript"
            );
            (rows, program.quit())
        },
    );
    // Run 14 item 1b: the original has no guard (lanes/t18/full_context_probe.ts case FULL-OFF
    // sends the prompt), the README promises the screen's: path B now runs it before it hands
    // the prompt to the runtime (`App::runtime_context_is_full`), with the same count and text.
    assert_rows("full-guard", &a, &b, &[]);
    assert!(
        b.rows
            .iter()
            .any(|row| row.contains("Context is full (9,509 of 10,000 tokens)")),
        "path B names the count"
    );
    assert_eq!(
        (a.bodies.len(), b.bodies.len()),
        (1, 1),
        "the second prompt is not sent"
    );
}

/// Run 16 item 3b: what a prompt the guard refused leaves in the database: nothing, as the
/// original stores nothing of a prompt a hook refuses (lanes/t18/refused_prompt_probe.out,
/// `HOOK REFUSED prompt. stored`). The reopened session shows and carries the first turn only.
#[test]
fn a_refused_prompt_is_not_saved_on_both_paths() {
    use zc_adapters::storage::session_store::rows::SqliteDb;
    let scenario = "refused-prompt";
    let stored: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let seen = stored.clone();
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(answer_at("First answer.", 9500)),
                Answer::Full(answer_at("Third answer.", 700)),
            ]
        },
        move |scratch, server, args| {
            let mut all = args.to_vec();
            all.extend(["--context-window", "10000", "--auto-compact", "off"]);
            let mut program = Program::against(scratch, server, &all);
            program.wait_ready();
            turn(&mut program, "First question.", "First answer.");
            program.submit("Second question.");
            program.wait_text("Context is full");
            assert!(program.quit(), "the first run exits by itself");
            let path = scratch.dir("db").join("sessions.sqlite");
            let db = SqliteDb::open(path.to_str().unwrap(), 5_000, true).unwrap();
            let texts = db
                .all(
                    "select json_extract(m.data, '$.role') || ': ' || substr(json_extract(p.data, '$.text'), 1, 40) as t from part p join message m on m.id = p.message_id where json_extract(p.data, '$.type') = 'text' and json_extract(m.data, '$.metadata.source') is null order by m.sequence",
                    &[],
                )
                .unwrap()
                .iter()
                .map(|row| row.text("t").unwrap())
                .collect::<Vec<_>>();
            let messages = db
                .get(
                    "select count(*) as n from message where json_extract(data, '$.metadata.source') is null",
                    &[],
                )
                .unwrap()
                .unwrap()
                .int("n")
                .unwrap();
            drop(db);
            let mut kept = texts;
            kept.push(format!("{messages} messages"));
            seen.lock().unwrap().push(kept);
            // Reopened with a window that has room again.
            let mut again: Vec<&str> = args.to_vec();
            again.push("-c");
            let mut program = Program::against(scratch, server, &again);
            program.wait_text("First answer.");
            program.wait_ready();
            turn(&mut program, "Third question.", "Third answer.");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let stored = stored.lock().unwrap();
    eprintln!("{scenario} stored A {:?}\nB {:?}", stored[0], stored[1]);
    assert_eq!(
        stored[0],
        [
            "user: First question.",
            "assistant: First answer.",
            "2 messages"
        ]
    );
    assert_eq!(stored[0], stored[1]);
    assert_equal_masked(scenario, &a, &b);
    for (path, run) in [("A", &a), ("B", &b)] {
        assert_eq!(run.bodies.len(), 2, "path {path}");
        assert!(
            !run.bodies[1].contains("Second question."),
            "path {path}: the refused prompt is not carried"
        );
    }
}

/// Run 17 item 2: the same for a prompt that waited in the queue: it is typed while the first
/// answer streams, that answer fills the context, and the queued prompt is refused when its
/// turn begins. It goes back into the input box, no request carries it and nothing of it is
/// stored. (The guard and the kept queue are this program's; that a refused prompt leaves
/// nothing is the original's rule, lanes/t18/refused_prompt_probe.out, HOOK.)
#[test]
fn a_refused_queued_prompt_is_not_saved_on_both_paths() {
    use zc_adapters::storage::session_store::rows::SqliteDb;
    let scenario = "refused-queued";
    let stored: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let seen = stored.clone();
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            let mut rest = delta(json!({"content": " and done."}));
            rest.push_str(&finish("stop", 9500, 4));
            vec![Answer::Paused(
                delta(json!({"role": "assistant", "content": "First part"})),
                rest,
            )]
        },
        move |scratch, server, args| {
            let mut all = args.to_vec();
            all.extend(["--context-window", "10000", "--auto-compact", "off"]);
            let mut program = Program::against(scratch, server, &all);
            program.wait_ready();
            program.submit("First question.");
            program.wait_text("First part");
            program.submit("Queued question.");
            program.wait_text("Queued question.");
            server.release.store(true, Ordering::SeqCst);
            program.wait_text("Context is full");
            let _ = program
                .driver
                .settle(Duration::from_millis(300), Duration::from_secs(2));
            let rows = program.transcript();
            let input = program
                .rows()
                .iter()
                .filter(|row| row.contains("Queued question."))
                .count();
            assert_eq!(input, 1, "the prompt is once on the screen, in the box");
            // Two presses: the first clears the text in the box.
            program.keys(b"\x03");
            let _ = program
                .driver
                .settle(Duration::from_millis(100), Duration::from_secs(1));
            let exited = program.quit();
            let path = scratch.dir("db").join("sessions.sqlite");
            let db = SqliteDb::open(path.to_str().unwrap(), 5_000, true).unwrap();
            let texts = db
                .all(
                    "select json_extract(m.data, '$.role') || ': ' || substr(json_extract(p.data, '$.text'), 1, 40) as t from part p join message m on m.id = p.message_id where json_extract(p.data, '$.type') = 'text' and json_extract(m.data, '$.metadata.source') is null order by m.sequence",
                    &[],
                )
                .unwrap()
                .iter()
                .map(|row| row.text("t").unwrap())
                .collect::<Vec<_>>();
            seen.lock().unwrap().push(texts);
            (rows, exited)
        },
    );
    let stored = stored.lock().unwrap();
    assert_eq!(
        stored[0],
        ["user: First question.", "assistant: First part and done."],
        "path A"
    );
    assert_eq!(stored[0], stored[1], "the stored messages");
    assert_equal_masked(scenario, &a, &b);
    assert_eq!((a.bodies.len(), b.bodies.len()), (1, 1), "one request");
}

/// Run 16 item 3a: after `/model` to a model with another window the runtime's output limit
/// follows the new model's window, as the original's does (lanes/t18/model_window_limit_probe.out:
/// 32,000 at window 60,000; at window 9,000 the window less the 303 tokens in use, the estimate
/// of the new prompt, 2, and 1,000: 7,695; back on the first model 32,000). Path A sends no
/// output limit (`the_first_request_of_a_session_on_both_paths`).
#[test]
fn the_output_limit_follows_the_models_window_on_both_paths() {
    let scenario = "model-window";
    let (a, b) = both(
        scenario,
        &["m@60000", "narrow@9000"],
        no_setup,
        |_| {
            vec![
                Answer::Full(answer_at("Answer one.", 300)),
                Answer::Full(answer_at("Answer two.", 400)),
                Answer::Full(answer_at("Answer three.", 500)),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "One.", "Answer one.");
            for (model, prompt, reply) in [
                ("narrow", "Two.", "Answer two."),
                ("m", "Three.", "Answer three."),
            ] {
                program.submit(&format!("/model {model}"));
                let _ = program
                    .driver
                    .settle(Duration::from_millis(300), Duration::from_secs(2));
                program.wait_ready();
                turn(&mut program, prompt, reply);
            }
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_equal_masked(scenario, &a, &b);
    let limits = |run: &Run| -> Vec<(String, Value)> {
        run.bodies
            .iter()
            .map(|body| {
                let body: Value = serde_json::from_str(body).unwrap();
                let model = body["model"].as_str().unwrap().to_string();
                (model, body["max_completion_tokens"].clone())
            })
            .collect()
    };
    eprintln!("{scenario} A {:?}\nB {:?}", limits(&a), limits(&b));
    let sent = |values: [Value; 3]| -> Vec<(String, Value)> {
        ["m", "narrow", "m"]
            .iter()
            .map(|model| model.to_string())
            .zip(values)
            .collect()
    };
    assert_eq!(limits(&b), sent([json!(32000), json!(7695), json!(32000)]));
    assert_eq!(limits(&a), sent([Value::Null, Value::Null, Value::Null]));
}

/// A tool call whose usage reports `prompt` prompt tokens.
fn tool_call_at(id: &str, name: &str, arguments: Value, prompt: u64) -> String {
    let mut out = delta(json!({"role": "assistant", "tool_calls": [{
        "index": 0, "id": id, "type": "function",
        "function": {"name": name, "arguments": arguments.to_string()},
    }]}));
    out.push_str(&finish("tool_calls", prompt, 12));
    out
}

/// Run 14 item 1b, the guard in the middle of a turn: the first answer calls Read and reports
/// 9,500 of 10,000 tokens with automatic compaction off, so the request that would carry the
/// tool result is over the limit.
#[test]
fn the_guard_in_the_middle_of_a_turn_on_both_paths() {
    let (a, b) = both(
        "full-mid",
        &["m"],
        |scratch| fs::write(scratch.dir("project").join("n.txt"), "note\n").unwrap(),
        |scratch| {
            let file = scratch.dir("project").join("n.txt").display().to_string();
            vec![
                Answer::Full(tool_call_at(
                    "call_r",
                    "Read",
                    json!({"file_path": file}),
                    9500,
                )),
                Answer::Full(answer("Read it.")),
            ]
        },
        |scratch, server, args| {
            let mut all = args.to_vec();
            all.extend(["--context-window", "10000", "--auto-compact", "off"]);
            let mut program = Program::against(scratch, server, &all);
            program.wait_ready();
            program.submit("Read the note.");
            program.wait("the end of the turn", |s| {
                s.contains("Context is full") || s.contains("Read it.")
            });
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    // Measured (run 14): path A's guard checks every request and ends the turn (rows 8 and 9:
    // `error: Context is full (9,515 of 10,000 tokens). ...`); path B's guard stands in front of
    // the runtime, which has none of its own (the original's behaviour,
    // lanes/t18/full_context_probe.ts case FULL-OFF), so the request with the result is sent.
    assert_rows("full-mid", &a, &b, &[8, 9]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (1, 2));
    assert_eq!(b.rows[8].trim(), "Read it.");
}

/// Run 14 item 2f: an automatic compaction that runs. Window 10,000, threshold 75 percent
/// (7,500): two small turns, a third whose answer reports 9,000 tokens; the fourth prompt
/// compacts first (the fourth request asks for the summary) and its own request (the fifth)
/// carries the summary. Then `/autocompact` prints the context in use, and `/autocompact off`
/// with a context above the limit turns the guard on without a restart.
#[test]
fn an_automatic_compaction_that_runs_on_both_paths() {
    let (a, b) = both(
        "compact-runs",
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(answer_at("First answer.", 100)),
                Answer::Full(answer_at("Second answer.", 200)),
                Answer::Full(answer_at("Third answer.", 9000)),
                Answer::Full(answer_at("SUMMARY-MARK-14 of the talk.", 9100)),
                Answer::Full(answer_at("Fourth answer.", 9400)),
            ]
        },
        |scratch, server, args| {
            let mut all = args.to_vec();
            all.extend(["--context-window", "10000", "--auto-compact", "75"]);
            let mut program = Program::against(scratch, server, &all);
            program.wait_ready();
            turn(&mut program, "One?", "First answer.");
            turn(&mut program, "Two?", "Second answer.");
            turn(&mut program, "Three?", "Third answer.");
            turn(&mut program, "Four?", "Fourth answer.");
            program.submit("/autocompact off");
            program.wait_text("Automatic compaction is off");
            program.submit("/autocompact");
            program.wait_text("Context in use");
            program.submit("Five?");
            program.wait_text("Context is full");
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    for (path, run) in [("A", &a), ("B", &b)] {
        for (index, body) in run.bodies.iter().enumerate() {
            let heads: Vec<String> = messages(body)
                .into_iter()
                .skip(1)
                .map(|(r, t)| format!("{r} {:?}", t.chars().take(60).collect::<String>()))
                .collect();
            eprintln!("compact-runs {path} request {index}: {heads:#?}");
        }
    }
    assert_rows("compact-runs", &a, &b, &[]);
    assert_eq!((a.bodies.len(), b.bodies.len()), (5, 5));
    for index in 0..5 {
        let later = |run: &Run| {
            messages(&run.bodies[index])
                .into_iter()
                .skip(1)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            later(&a),
            later(&b),
            "request {index} after the system message"
        );
    }
    assert!(
        b.bodies[4].contains("SUMMARY-MARK-14"),
        "the summary is carried"
    );
    assert!(
        !b.bodies[4].contains("First answer."),
        "the first turn is summarized"
    );
}

/// Run 13 item 1e, ExitPlanMode declined with feedback: the plan review takes typed text and
/// Enter; the rows and the last request (which carries the feedback).
#[test]
fn exit_plan_mode_declined_with_feedback_on_both_paths() {
    let (a, b) = a_panel_call(
        "plan-no",
        vec![
            ("EnterPlanMode", json!({})),
            (
                "ExitPlanMode",
                json!({"plan": "1. Read the file.\n2. Fix the typo."}),
            ),
        ],
        "Fix the typo.",
        &[b"TEXT:Add a test step.", b"\r"],
        "I will revise the plan.",
    );
    // Measured, the original's behaviour (run 14, lanes/t18/plan_feedback_probe.ts case
    // FEEDBACK: no result event for the denied call, its reducer leaves `pending` and draws no
    // feedback row): the requests are equal (the tool result `The plan
    // was not approved by the user.`, then the feedback as a user message), the rows are not.
    // Path A: row 8 `Tool ExitPlanMode failed`, row 10 the result text, row 13 the feedback
    // as a prompt row, row 16 the answer. Path B: row 8 `Tool ExitPlanMode pending` (the
    // reducer's part is never settled), no result or feedback row, the answer at row 11.
    assert_rows("plan-no", &a, &b, &[8, 10, 11, 13, 16]);
    assert_eq!(a.rows[8].trim(), "Tool ExitPlanMode failed");
    assert_eq!(b.rows[8].trim(), "Tool ExitPlanMode pending");
    for (path, run) in [("A", &a), ("B", &b)] {
        assert!(
            run.bodies.last().unwrap().contains("Add a test step."),
            "path {path}: the feedback reaches the model"
        );
    }
    let last = |run: &Run| {
        messages(run.bodies.last().unwrap())
            .into_iter()
            .skip(1)
            .collect::<Vec<_>>()
    };
    let (ma, mb) = (last(&a), last(&b));
    for at in 0..ma.len().max(mb.len()) {
        if ma.get(at) != mb.get(at) {
            eprintln!("plan-no [{at}] A {:?}\nB {:?}", ma.get(at), mb.get(at));
        }
    }
    assert_eq!(
        ma, mb,
        "the last request's messages after the system message"
    );
}

/// Run 13 item 1e, AskUserQuestion: the panel, the first option taken with Enter, the rows and
/// the second request.
#[test]
fn ask_user_question_and_its_panel_on_both_paths() {
    let (a, b) = a_panel_call(
        "ask",
        vec![(
            "AskUserQuestion",
            json!({"questions": [{"question": "Which colour?", "header": "Colour",
                "options": [{"label": "Red", "description": "The warm one"},
                            {"label": "Blue", "description": "The cool one"}],
                "multiSelect": false}]}),
        )],
        "Which colour?",
        // Enter takes Red, the review panel's Enter submits.
        &[b"\r", b"\r"],
        "Red it is.",
    );
    assert_rows("ask", &a, &b, &[]);
    let (ma, mb) = later_messages("ask", &a, &b);
    assert_eq!(
        ma, mb,
        "the second request's messages after the system message"
    );
}

// ---------------------------------------------------------------------------------------------
// Run 14: subagents, MCP, the memory commands and tools
// ---------------------------------------------------------------------------------------------

impl Server {
    /// (run 14) The bodies of the subagents' requests, in order.
    fn child_bodies(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| is_child_request(&r.body))
            .map(|r| r.body.clone())
            .collect()
    }
}

/// `text` with every random part masked: the ids that follow a known mark, numbers of
/// milliseconds or tokens after a known word.
fn masked(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        let next = [
            "exec_",
            "sess_",
            "agent_",
            "zcode-bash-",
            "duration_ms>",
            "duration_ms: ",
        ]
        .iter()
        .filter_map(|mark| rest.find(mark).map(|at| (at, *mark)))
        .min();
        let Some((at, mark)) = next else { break };
        out.push_str(&rest[..at + mark.len()]);
        rest = &rest[at + mark.len()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_hexdigit() || c == '-'))
            .unwrap_or(rest.len());
        if end > 0 {
            out.push_str("<id>");
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Asserts the rows and every turn request's messages (after the system message) equal once
/// masked, printing what differs first.
fn assert_equal_masked(scenario: &str, a: &Run, b: &Run) {
    let rows = |run: &Run| -> Vec<String> { run.rows.iter().map(|r| masked(r)).collect() };
    let (ra, rb) = (rows(a), rows(b));
    eprintln!(
        "== {scenario} A\n{}\n== {scenario} B\n{}",
        dump(&ra),
        dump(&rb)
    );
    assert_eq!(
        a.bodies.len(),
        b.bodies.len(),
        "{scenario}: the request counts"
    );
    for index in 0..a.bodies.len() {
        let later = |run: &Run| -> Messages {
            messages(&run.bodies[index])
                .into_iter()
                .skip(1)
                .map(|(role, text)| (role, masked(&text)))
                .collect()
        };
        let (ma, mb) = (later(a), later(b));
        for at in 0..ma.len().max(mb.len()) {
            if ma.get(at) != mb.get(at) {
                eprintln!(
                    "{scenario} request {index} [{at}] A {:?}\nB {:?}",
                    ma.get(at),
                    mb.get(at)
                );
            }
        }
        assert_eq!(ma, mb, "{scenario}: request {index}");
    }
    assert_eq!(ra, rb, "{scenario}: the rows");
    assert!(
        a.exited && b.exited,
        "{scenario}: both exited by themselves"
    );
}

/// (run 15) The number of the last `Context in use: N` of the rows.
fn last_count(rows: &[String]) -> u64 {
    const MARK: &str = "Context in use: ";
    let row = rows
        .iter()
        .rfind(|row| row.contains(MARK))
        .expect("the count is on the screen");
    let count: String = row[row.find(MARK).unwrap() + MARK.len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(|c| *c != ',')
        .collect();
    count
        .parse()
        .unwrap_or_else(|_| panic!("a number:\n{}", dump(rows)))
}

/// (run 16) A session saved by the program before run 16, which counted the merged system
/// prompt: no system message is in the database (the prompt is built anew for every request),
/// so the count after `/compact` in the compaction's row is all such a session can hold of it.
/// The row gets a count one lower, as the older program wrote it at some path lengths; a
/// reopened session does not show a saved count (`none measured yet`), the next request has one
/// system message, and the next answer's usage is the count.
#[test]
fn a_session_saved_with_the_older_count_continues_on_both_paths() {
    use zc_adapters::storage::session_store::rows::SqliteDb;
    let scenario = "older-count";
    let (a, b) = both(
        scenario,
        &["m@10000"],
        no_setup,
        |_| {
            vec![
                Answer::Full(answer_at("One.", 100)),
                Answer::Full(answer_at("Summary of the talk.", 200)),
                Answer::Full(answer_at("Two.", 300)),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "Say one.", "One.");
            program.compacted(server, 2);
            let count = last_count(&program.answered("/autocompact", "Context in use: "));
            assert!(program.quit(), "the first run exits by itself");
            let path = scratch.dir("db").join("sessions.sqlite");
            let db = SqliteDb::open(path.to_str().unwrap(), 5_000, false).unwrap();
            let number =
                |sql: &str| -> i64 { db.get(sql, &[]).unwrap().unwrap().int("n").unwrap() };
            assert_eq!(
                number(
                    "select count(*) as n from message where json_extract(data, '$.role') not in ('user', 'assistant')"
                ),
                0,
                "no system message is saved"
            );
            assert_eq!(
                number(
                    "select count(*) as n from part where instr(data, 'You are ZCode, an interactive coding agent') > 0"
                ),
                0,
                "nor its text"
            );
            let field = |count: u64| format!("\"truePostCompactTokenCount\":{count}");
            let holding = |count: u64| {
                number(&format!(
                    "select count(*) as n from part where instr(data, '{}') > 0",
                    field(count)
                ))
            };
            let rows_with_it = holding(count);
            assert!(rows_with_it > 0, "the count {count} is saved");
            db.exec(&format!(
                "update part set data = replace(data, '{}', '{}')",
                field(count),
                field(count - 1)
            ))
            .unwrap();
            assert_eq!(holding(count - 1), rows_with_it);
            drop(db);
            let mut again: Vec<&str> = args.to_vec();
            again.push("-c");
            let mut program = Program::against(scratch, server, &again);
            program.wait_text("One.");
            program.wait_ready();
            let reopened = program
                .answered("/autocompact", "Automatic compaction: ")
                .join(" ");
            let reopened = reopened.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                reopened.contains("Context in use: none measured yet."),
                "a reopened session shows no saved count: {reopened}"
            );
            turn(&mut program, "Say two.", "Two.");
            let rows = program.answered("/autocompact", "Context in use: ");
            assert_eq!(last_count(&rows), 303, "the answer's usage counts");
            (rows, program.quit())
        },
    );
    assert_equal_masked(scenario, &a, &b);
    for (path, run) in [("A", &a), ("B", &b)] {
        let systems = messages(&run.bodies[2])
            .iter()
            .filter(|(role, _)| role == "system")
            .count();
        assert_eq!(systems, 1, "path {path}: one system message on the wire");
        assert!(
            run.bodies[2].contains("Summary of the talk."),
            "path {path}"
        );
    }
}

fn child_call(background: bool) -> String {
    let mut input = json!({"description": "Count files",
        "prompt": format!("{CHILD_TASK} count the files and report."),
        "subagent_type": "general-purpose"});
    if background {
        input["run_in_background"] = json!(true);
    }
    tool_call("call_a", "Agent", input)
}

/// What the subagent scenarios keep of each path beside the [`Run`]: the child's request
/// messages and the screen after `/agents` and `/agents 1`.
type ChildFacts = Arc<Mutex<Vec<(Vec<Messages>, Vec<String>, Vec<String>)>>>;

/// (run 15) The rows of the sidebar's subagent section, from its header to the next empty row
/// (none while the section is not drawn): the terminal is made wide enough for the sidebar and
/// set back.
fn subagent_section(program: &mut Program) -> Vec<String> {
    let mut resize = |rows: u16, cols: u16| {
        program.driver.resize(rows, cols).unwrap();
        let _ = program
            .driver
            .settle(Duration::from_millis(200), Duration::from_secs(2));
        program.rows()
    };
    let rows = resize(48, 140);
    resize(ROWS, COLS);
    let Some((header, column)) = rows.iter().enumerate().find_map(|(row, text)| {
        let at = text.find(" Subagents (")?;
        Some((row, text[..at].chars().count().saturating_sub(1)))
    }) else {
        return Vec::new();
    };
    rows[header..]
        .iter()
        .map(|row| {
            let text: String = row.chars().skip(column).collect();
            text.trim_end().to_string()
        })
        .take_while(|row| !row.is_empty())
        .collect()
}

/// The sidebar's section and `/agents`, then `/agents 1` (the read-only view), then Escape:
/// both screens' rows.
fn agents_screens(program: &mut Program) -> (Vec<String>, Vec<String>) {
    let mut list = subagent_section(program);
    list.extend(program.answered("/agents", "opens one read-only"));
    program.submit("/agents 1");
    program.wait("the view's body", |screen| {
        screen.contains("Read-only") && !screen.contains("Loading subagent output...")
    });
    let _ = program
        .driver
        .settle(Duration::from_millis(200), Duration::from_secs(2));
    // The open view replaces the input box: the whole screen but its last row (the footer).
    let mut view = program.rows();
    view.pop();
    program.keys(b"\x1b");
    let _ = program
        .driver
        .settle(Duration::from_millis(200), Duration::from_secs(2));
    (list, view)
}

fn print_child_facts(scenario: &str, facts: &ChildFacts) {
    for (path, (requests, list, view)) in ["A", "B"].iter().zip(facts.lock().unwrap().iter()) {
        eprintln!(
            "{scenario} {path}: {} child requests\nlist\n{}\nview\n{}",
            requests.len(),
            dump(list),
            dump(view)
        );
    }
}

/// Run 14 item 2c: a foreground subagent: the Agent call, the child's own request, the
/// parent's request with the child's report, then `/agents` and the subagent view.
#[test]
fn a_foreground_subagent_and_its_view_on_both_paths() {
    let scenario = "agent-fg";
    let facts: ChildFacts = Arc::default();
    let seen = facts.clone();
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(child_call(false)),
                Answer::Full(answer("The child reported.")),
            ]
        },
        move |scratch, server, args| {
            server.release.store(true, Ordering::SeqCst);
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Use a child.");
            asked_then_answered(&mut program, "The child reported.");
            let rows = program.transcript();
            let (list, view) = agents_screens(&mut program);
            let children = server.child_bodies().iter().map(|b| messages(b)).collect();
            seen.lock().unwrap().push((children, list, view));
            (rows, program.quit())
        },
    );
    print_child_facts(scenario, &facts);
    assert_equal_masked(scenario, &a, &b);
    assert!(
        b.bodies[1].contains("CHILD-REPORT-14"),
        "the report reaches the parent"
    );
    let facts = facts.lock().unwrap();
    let child = |at: usize| -> Vec<Messages> {
        facts[at]
            .0
            .iter()
            .map(|all| {
                all.iter()
                    .map(|(role, text)| (role.clone(), masked(text)))
                    .collect()
            })
            .collect()
    };
    assert_eq!(child(0), child(1), "the child's requests");
    assert_subagent_view(&facts);
}

/// (run 15) The sidebar's section, `/agents` and the view are equal on both paths: path B draws
/// them from the port of the original's chain (bootstrap/src/app/subagent-observation.ts,
/// tui/src/app-subagents.ts, app-subagent-transcript.ts, app-subagent-view.tsx,
/// app-sidebar-subagents.tsx). Path A's rows are pinned as they were before run 15.
fn assert_subagent_view(facts: &[(Vec<Messages>, Vec<String>, Vec<String>)]) {
    let texts = |rows: &[String]| -> Vec<String> {
        rows.iter()
            .map(|row| masked(row.trim()))
            .filter(|row| !row.is_empty())
            .collect()
    };
    let list = texts(&facts[0].1);
    assert_eq!(list[..2], ["\u{25bc} Subagents (0)", "\u{25b6} Ended (1)"]);
    assert_eq!(
        list[list.len() - 3..],
        [
            "Subagents of this session (running first):",
            "1. Count files (general-purpose, completed)",
            "/agents N opens one read-only; esc returns."
        ]
    );
    assert_eq!(
        texts(&facts[0].2),
        [
            "\u{2190} Main conversation",
            "Count files \u{b7} completed",
            "Read-only \u{b7} Esc to return",
            "CHILD-TASK-14 count the files and report.",
            "CHILD-REPORT-14 done."
        ]
    );
    let all = |rows: &[String]| -> Vec<String> { rows.iter().map(|row| masked(row)).collect() };
    assert_eq!(all(&facts[0].1), all(&facts[1].1), "the section and list");
    assert_eq!(all(&facts[0].2), all(&facts[1].2), "the view");
}

/// Run 14 item 2c: a background subagent: the turn ends while the child waits; the child then
/// answers, and its completion notice starts a turn by itself.
#[test]
fn a_background_subagent_and_its_notice_on_both_paths() {
    let scenario = "agent-bg";
    let facts: ChildFacts = Arc::default();
    let seen = facts.clone();
    let live: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let live_seen = live.clone();
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(child_call(true)),
                Answer::Full(answer("Started the child.")),
                Answer::Full(answer("Noted the report.")),
            ]
        },
        move |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Use a child.");
            asked_then_answered(&mut program, "Started the child.");
            assert_eq!(
                server.turn_bodies().len(),
                2,
                "no notice before the child's end"
            );
            // Run 16: the sidebar's section while the child waits for its answer.
            let children = Instant::now();
            while server.child_bodies().is_empty() {
                assert!(children.elapsed() < DEADLINE, "the child asks in time");
                std::thread::sleep(Duration::from_millis(20));
            }
            live_seen
                .lock()
                .unwrap()
                .push(subagent_section(&mut program));
            assert_eq!(server.turn_bodies().len(), 2, "the child still runs");
            server.release.store(true, Ordering::SeqCst);
            program.wait_text("Noted the report.");
            program.wait_turns(server, 3);
            let rows = program.transcript();
            let (list, view) = agents_screens(&mut program);
            let children = server.child_bodies().iter().map(|b| messages(b)).collect();
            seen.lock().unwrap().push((children, list, view));
            (rows, program.quit())
        },
    );
    print_child_facts(scenario, &facts);
    assert_equal_masked(scenario, &a, &b);
    assert!(
        b.bodies[2].contains("CHILD-REPORT-14"),
        "the notice carries the report"
    );
    let live = live.lock().unwrap();
    eprintln!(
        "{scenario} while the child runs\nA\n{}\nB\n{}",
        dump(&live[0]),
        dump(&live[1])
    );
    assert!(!live[0].is_empty(), "the section is drawn while it runs");
    assert_eq!(live[0], live[1], "the section while the child runs");
    let facts = facts.lock().unwrap();
    assert_subagent_view(&facts);
}

/// A stand-in MCP server (POSIX sh, newline-delimited JSON-RPC): `echo` answers, `slow` never
/// does; neither is marked read-only, so the screen asks.
const MCP_STAND_IN: &str = r#"while IFS= read -r line; do
  printf '%s\n' "$line" >> "$0.log"
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\)}$/\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  result() { printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":'"$1"'}'; }
  case "$method" in
    initialize) result '{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"stand-in","version":"0.0.1"}}' ;;
    tools/list) result '{"tools":[{"name":"echo","description":"Echoes the text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}},{"name":"slow","description":"Never answers.","inputSchema":{"type":"object"}}]}' ;;
    tools/call)
      case "$line" in
        *'"name":"echo"'*) result '{"content":[{"type":"text","text":"ECHO-MARK-14"}]}' ;;
      esac ;;
    ping) result '{}' ;;
  esac
done
"#;

/// (run 16) The `tools/call` request the original sent to a server of `kind` (`near` is stdio,
/// `far` is http), ids masked: lanes/t18/mcp_call_meta_probe.out.
fn recorded_mcp_call(kind: &str) -> String {
    let line = include_str!("../../../lanes/t18/mcp_call_meta_probe.out")
        .lines()
        .find(|line| line.starts_with(&format!("CALL {kind}\t")))
        .expect("the record holds the call");
    line.rsplit('\t').next().unwrap().to_string()
}

/// (run 16) A `tools/call` request as a server got it, masked as the probe masks it.
fn masked_mcp_call(request: &str, workspace: &str) -> String {
    let mut text = request.replace(workspace, "<workspace>");
    for (field, mask) in [
        ("trace_id", "<uuid>"),
        ("span_id", "<span>"),
        ("parent_span_id", "<span>"),
        ("session_id", "<session>"),
    ] {
        let mark = format!("\"{field}\":\"");
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find(&mark) {
            let (before, after) = rest.split_at(at + mark.len());
            out.push_str(before);
            let end = after.find('"').unwrap();
            assert!(end > 0, "{field} is not empty: {request}");
            out.push_str(mask);
            rest = &after[end..];
        }
        out.push_str(rest);
        text = out;
    }
    let mark = "\"turn_id\":\"turn_";
    text.split(mark)
        .enumerate()
        .map(|(index, piece)| match index {
            0 => piece.to_string(),
            _ => format!("<uuid>{}", &piece[piece.find('"').unwrap()..]),
        })
        .collect::<Vec<_>>()
        .join(mark)
}

/// Writes the user configuration file of the scratch HOME.
fn user_config(scratch: &Scratch, config: &Value) {
    let file = scratch.dir("home").join(DATA_ROOT).join("cli/config.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, config.to_string()).unwrap();
}

/// Run 14 item 2d: a stdio MCP server declared in the user's configuration file and started by
/// the program: one call with its approval panel, one call that runs into the server's
/// `timeoutMs`; no process of the server is left after the exit.
#[test]
fn mcp_calls_on_a_stdio_server_on_both_paths() {
    let scenario = "mcp-stdio";
    let asked = Arc::new(Mutex::new(Vec::<(String, usize)>::new()));
    let seen = asked.clone();
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    let calls_seen = calls.clone();
    let (a, b) = both(
        scenario,
        &["m"],
        |scratch| {
            let script = scratch.dir("tmp").join("stand-in-14.sh");
            fs::write(&script, MCP_STAND_IN).unwrap();
            user_config(
                scratch,
                &json!({"mcp": {"servers": {"stand": {
                    "type": "stdio", "command": "sh",
                    "args": [script.display().to_string()], "timeoutMs": 1500}}}}),
            );
        },
        |_| {
            vec![
                Answer::Full(tool_call(
                    "call_1",
                    "mcp__stand__echo",
                    json!({"text": "hi"}),
                )),
                Answer::Full(tool_call("call_2", "mcp__stand__slow", json!({}))),
                Answer::Full(answer("Both calls are over.")),
            ]
        },
        move |scratch, server, args| {
            let marker = scratch
                .dir("tmp")
                .join("stand-in-14.sh")
                .display()
                .to_string();
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Call the server.");
            program.wait_text("Allow once");
            let _ = program
                .driver
                .settle(Duration::from_millis(200), Duration::from_secs(2));
            let panel = program.driver.screen().render();
            program.choose("Allow once");
            let started = Instant::now();
            while server.turn_bodies().len() < 2 {
                assert!(started.elapsed() < DEADLINE, "the second request");
                let _ = program.driver.pump(Duration::from_millis(20));
            }
            asked_then_answered(&mut program, "Both calls are over.");
            let rows = program.transcript();
            assert!(!processes_with(&marker).is_empty(), "the server runs");
            let exited = program.quit();
            let started = Instant::now();
            while !processes_with(&marker).is_empty() && started.elapsed() < EXIT_DEADLINE {
                std::thread::sleep(Duration::from_millis(20));
            }
            seen.lock()
                .unwrap()
                .push((panel, processes_with(&marker).len()));
            let workspace = scratch.dir("project").display().to_string();
            let log = fs::read_to_string(format!("{marker}.log")).unwrap();
            let call = log
                .lines()
                .find(|line| line.contains("\"tools/call\""))
                .expect("the server got the call");
            calls_seen
                .lock()
                .unwrap()
                .push(masked_mcp_call(call, &workspace));
            (rows, exited)
        },
    );
    // Run 16 item 4: what the call tells the server, byte for byte but the ids.
    let calls = calls.lock().unwrap();
    let recorded = recorded_mcp_call("near");
    eprintln!(
        "mcp-stdio call\noriginal {recorded}\nA        {}\nB        {}",
        calls[0], calls[1]
    );
    assert_eq!(calls[0], recorded, "path A tells a stdio server the same");
    assert_eq!(calls[1], recorded, "path B tells a stdio server the same");
    let asked = asked.lock().unwrap();
    eprintln!("mcp-stdio panel A\n{}\npanel B\n{}", asked[0].0, asked[1].0);
    assert_eq!(
        (asked[0].1, asked[1].1),
        (0, 0),
        "no server process is left"
    );
    // The footer's elapsed time differs from run to run: digits masked.
    assert_eq!(
        no_digits(&asked[0].0),
        no_digits(&asked[1].0),
        "the approval panel's screen"
    );
    assert_equal_masked(scenario, &a, &b);
    for (path, run) in [("A", &a), ("B", &b)] {
        eprintln!(
            "mcp-stdio {path} results {:?}",
            tool_results(&run.bodies[2])
        );
        assert!(run.bodies[1].contains("ECHO-MARK-14"), "path {path}");
    }
}

/// Run 17 item 2a: which parent span each call names to its server. Expected: the original's
/// record (lanes/t18/mcp_call_meta_probe.out, SPANS and DISTINCT): one call in the first
/// answer, two in the second; the parent is the model request's span, so the two of one answer
/// share it; one trace and one turn, a span of its own for every call. Before, path A named the
/// turn's span for all three.
#[test]
fn the_parent_spans_of_mcp_calls_on_both_paths() {
    let record = |key: &str| -> Value {
        let line = include_str!("../../../lanes/t18/mcp_call_meta_probe.out")
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}\t")))
            .expect("the record holds the row");
        serde_json::from_str(line).unwrap()
    };
    let parents: Vec<Value> = record("SPANS")
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call[2].clone())
        .collect();
    let metas: Arc<Mutex<Vec<Vec<Value>>>> = Arc::default();
    let seen = metas.clone();
    let echo = |index: u64, text: &str| {
        json!({
            "index": index, "id": format!("call_{text}"), "type": "function",
            "function": {
                "name": "mcp__stand__echo",
                "arguments": json!({"text": text}).to_string()
            },
        })
    };
    let calls = move |calls: Value| {
        let mut out = delta(json!({"role": "assistant", "tool_calls": calls}));
        out.push_str(&finish("tool_calls", 50, 12));
        Answer::Full(out)
    };
    let (a, b) = both(
        "mcp-spans",
        &["m"],
        |scratch| {
            let script = scratch.dir("tmp").join("stand-in-17.sh");
            fs::write(&script, MCP_STAND_IN).unwrap();
            user_config(
                scratch,
                &json!({"mcp": {"servers": {"stand": {
                    "type": "stdio", "command": "sh",
                    "args": [script.display().to_string()], "timeoutMs": 5000}}}}),
            );
        },
        |_| {
            vec![
                calls(json!([echo(0, "1")])),
                calls(json!([echo(0, "2"), echo(1, "3")])),
                Answer::Full(answer("All calls are over.")),
            ]
        },
        move |scratch, server, args| {
            let mut all = args.to_vec();
            all.push("--yolo");
            let mut program = Program::against(scratch, server, &all);
            program.wait_ready();
            turn(&mut program, "Call the server.", "All calls are over.");
            let rows = program.transcript();
            let exited = program.quit();
            let log = scratch.dir("tmp").join("stand-in-17.sh.log");
            let mut sent: Vec<Value> = fs::read_to_string(log)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .filter(|message| message["method"] == "tools/call")
                .map(|message| message["params"].clone())
                .collect();
            sent.sort_by_key(|params| params["arguments"]["text"].as_str().map(str::to_string));
            seen.lock().unwrap().push(sent);
            (rows, exited)
        },
    );
    assert_equal_masked("mcp-spans", &a, &b);
    let distinct = record("DISTINCT");
    for (path, sent) in ["A", "B"].iter().zip(metas.lock().unwrap().iter()) {
        let mut names: Vec<&Value> = Vec::new();
        let named: Vec<Value> = sent
            .iter()
            .map(|params| {
                let parent = &params["_meta"]["parent_span_id"];
                assert!(parent.as_str().is_some_and(|id| !id.is_empty()));
                let at = names.iter().position(|name| *name == parent);
                let at = at.unwrap_or_else(|| {
                    names.push(parent);
                    names.len() - 1
                });
                json!(format!("PARENT-{}", at + 1))
            })
            .collect();
        assert_eq!(named, parents, "path {path}: the parents");
        let count = |field: &str| {
            sent.iter()
                .map(|params| params["_meta"][field].to_string())
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        };
        assert_eq!(
            json!({
                "calls": sent.len(), "traces": count("trace_id"),
                "turns": count("turn_id"), "spans": count("span_id"),
            }),
            distinct,
            "path {path}"
        );
    }
}

/// Run 14: the window the server reports (`meta.n_ctx` 10,000, no `--context-window`) and the
/// default setting of 95 percent (never above the full limit: 9,000): the third prompt, after an
/// answer of 9,200 tokens, compacts first. Then `/compact` and the context in use after it.
#[test]
fn the_window_the_server_reports_on_both_paths() {
    let scenario = "server-window";
    let (a, b) = both(
        scenario,
        &["m@10000"],
        no_setup,
        |_| {
            vec![
                Answer::Full(answer_at("First answer.", 100)),
                Answer::Full(answer_at("Second answer.", 9200)),
                Answer::Full(answer_at("SUMMARY-ONE.", 9300)),
                Answer::Full(answer_at("Third answer.", 300)),
                Answer::Full(answer_at("SUMMARY-TWO.", 400)),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            turn(&mut program, "One?", "First answer.");
            turn(&mut program, "Two?", "Second answer.");
            turn(&mut program, "Three?", "Third answer.");
            program.submit("/autocompact");
            program.wait_text("Context in use: 303");
            program.compacted(server, 5);
            let rows = program.answered("/autocompact", "Context in use: ");
            (rows, program.quit())
        },
    );
    // Run 16: the count after `/compact` is an estimate, per message its characters divided by 3
    // and rounded up. The original rounds its three system messages one by one
    // (lanes/t18/compact_count_probe.ts), as path B did; path A counted them merged and was one
    // token lower at some lengths of the working directory's path.
    let (count_a, count_b) = (last_count(&a.rows), last_count(&b.rows));
    eprintln!("{scenario} count after /compact A {count_a} B {count_b}");
    assert_eq!(count_a, count_b);
    assert_equal_masked(scenario, &a, &b);
    assert_eq!(b.bodies.len(), 5);
    // The system message on the wire, which `assert_equal_masked` leaves out: one, the same bytes
    // on both paths, in every turn request and in both summary requests (2 and 4).
    for index in 0..5 {
        let systems = |run: &Run| -> Vec<String> {
            messages(&run.bodies[index])
                .into_iter()
                .filter(|(role, _)| role == "system")
                .map(|(_, text)| text)
                .collect()
        };
        assert_eq!(systems(&a).len(), 1, "request {index}");
        assert_eq!(systems(&a), systems(&b), "request {index}");
    }
    assert!(
        b.bodies[3].contains("SUMMARY-ONE."),
        "compacted at the server's window"
    );
}

/// Run 14: a Write the user denies in the panel, on both paths.
#[test]
fn a_denied_write_on_both_paths() {
    let (a, b) = both(
        "deny",
        &["m"],
        no_setup,
        |scratch| {
            let file = scratch.dir("project").join("a.txt").display().to_string();
            vec![
                Answer::Full(tool_call(
                    "call_w",
                    "Write",
                    json!({"file_path": file, "content": "one\n"}),
                )),
                Answer::Full(answer("Not written.")),
            ]
        },
        |scratch, server, args| {
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Write a.");
            program.choose("Deny");
            program.wait_text("Not written.");
            program.wait_ready();
            assert!(!scratch.dir("project").join("a.txt").exists());
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    eprintln!(
        "deny results A {:?}\nB {:?}",
        tool_results(&a.bodies[1]),
        tool_results(&b.bodies[1])
    );
    assert_eq!(tool_results(&a.bodies[1]), tool_results(&b.bodies[1]));
    // The original's behaviour (lanes/t18/plan_feedback_probe.ts case WRITE): its runtime emits
    // `permission_resolved` with `deny` and no result event for the call, and its reducer leaves
    // the row at `pending`. Path A settles the row (`failed`, `Denied in TUI`).
    assert_rows("deny", &a, &b, &[6, 9, 10, 11]);
    assert_eq!(a.rows[6].trim(), "Tool Write failed");
    assert_eq!(b.rows[6].trim(), "Tool Write pending");
}

/// (run 14 item 3) A remote MCP server of the test on 127.0.0.1 (streamable HTTP at `/mcp`,
/// one tool `echo`); with `oauth` it wants `Bearer granted` and is its own authorization
/// server. `seen` holds `METHOD PATH auth=... BODY` of every request.
struct RemoteMcp {
    base: String,
    seen: Arc<Mutex<Vec<String>>>,
    cancel: zc_rt::CancelToken,
}

impl Drop for RemoteMcp {
    fn drop(&mut self) {
        self.cancel.cancel(zc_rt::CancelReason::Shutdown);
    }
}

fn remote_mcp(oauth: bool) -> RemoteMcp {
    use zc_net::server::{IncomingRequest, ResponseWriter};
    let server = zc_net::server::Server::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://127.0.0.1:{}", server.local_addr().port());
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let cancel = zc_rt::CancelToken::new();
    let (log, b) = (seen.clone(), base.clone());
    let handler = move |req: &mut IncomingRequest<'_>, w: &mut ResponseWriter<'_>| {
        let body = String::from_utf8_lossy(&req.read_body_all()?).into_owned();
        let auth = req.header("authorization").unwrap_or_default().to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {} auth={auth} {body}", req.method, req.path()));
        let msg: Value = serde_json::from_str(&body).unwrap_or_default();
        match (req.method.as_str(), req.path()) {
            ("POST", "/mcp") if oauth && auth != "Bearer granted" => {
                w.status(401);
                w.header(
                    "www-authenticate",
                    &format!(
                        "Bearer resource_metadata=\"{b}/.well-known/oauth-protected-resource\""
                    ),
                );
                w.send("unauthorized")
            }
            ("POST", "/mcp") => {
                let result = match msg["method"].as_str() {
                    Some("initialize") => json!({"protocolVersion": "2025-11-25",
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "remote", "version": "1"}}),
                    Some("tools/list") => json!({"tools": [{"name": "echo",
                        "description": "Echo", "inputSchema": {"type": "object"}}]}),
                    Some("tools/call") => {
                        json!({"content": [{"type": "text", "text": "REMOTE-MARK-14"}]})
                    }
                    _ => json!({}),
                };
                if msg.get("id").is_none() {
                    w.status(202);
                    return w.send(b"");
                }
                w.status(200);
                w.send_json(&json!({"jsonrpc": "2.0", "id": msg["id"], "result": result}))
            }
            ("GET", "/.well-known/oauth-protected-resource") => {
                w.status(200);
                w.send_json(&json!({"resource": format!("{b}/mcp"), "authorization_servers": [b]}))
            }
            ("GET", "/.well-known/oauth-authorization-server") => {
                w.status(200);
                w.send_json(&json!({"issuer": b,
                    "authorization_endpoint": format!("{b}/authorize"),
                    "token_endpoint": format!("{b}/token"),
                    "registration_endpoint": format!("{b}/register"),
                    "response_types_supported": ["code"],
                    "code_challenge_methods_supported": ["S256"]}))
            }
            ("POST", "/register") => {
                w.status(201);
                w.send_json(&json!({"client_id": "remote-client"}))
            }
            ("POST", "/token") => {
                w.status(200);
                w.send_json(&json!({"access_token": "granted", "token_type": "Bearer",
                    "refresh_token": "r", "expires_in": 3600}))
            }
            ("GET", "/mcp") => {
                w.status(405);
                w.send(b"")
            }
            _ => {
                w.status(404);
                w.send(b"")
            }
        }
    };
    let stop = cancel.clone();
    std::thread::spawn(move || {
        let _ = server.serve(handler, &stop);
    });
    RemoteMcp { base, seen, cancel }
}

/// What a user's browser does after the login: requests the `redirect_uri` of the
/// authorization address with a code and the address's state.
fn call_the_callback(address: &str) {
    let url = zc_net::url::Url::parse(address).unwrap();
    let pairs = url.query_pairs();
    let get = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let target = format!(
        "{}?code=c1&state={}",
        get("redirect_uri"),
        zc_net::url::encode_uri_component(&get("state"))
    );
    assert!(target.starts_with("http://127.0.0.1:") || target.starts_with("http://localhost:"));
    let client = zc_net::client::Client::new(Default::default());
    let _ = client.send(
        zc_net::client::Request::get(zc_net::url::Url::parse(&target).unwrap()),
        &zc_rt::CancelToken::new(),
    );
}

fn remote_servers(url: &str) -> Value {
    json!({"mcp": {"servers": {"far": {"type": "http", "url": url, "timeoutMs": 5000}}}})
}

/// Run 14 item 3: a tool call on a remote server without an authorization, on both paths.
#[test]
fn a_tool_call_on_a_remote_mcp_server_on_both_paths() {
    let scenario = "mcp-remote";
    let workspace = Mutex::new(String::new());
    let remote = remote_mcp(false);
    let url = format!("{}/mcp", remote.base);
    let (a, b) = both(
        scenario,
        &["m"],
        |scratch| user_config(scratch, &remote_servers(&url)),
        |_| {
            vec![
                Answer::Full(tool_call("call_1", "mcp__far__echo", json!({"text": "hi"}))),
                Answer::Full(answer("The remote call is over.")),
            ]
        },
        |scratch, server, args| {
            *workspace.lock().unwrap() = scratch.dir("project").display().to_string();
            let mut program = Program::against(scratch, server, args);
            program.wait_ready();
            program.submit("Call the server.");
            assert!(asked_then_answered(
                &mut program,
                "The remote call is over."
            ));
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_equal_masked(scenario, &a, &b);
    assert!(b.bodies[1].contains("REMOTE-MARK-14"));
    let calls: Vec<String> = remote
        .seen
        .lock()
        .unwrap()
        .iter()
        .filter(|line| line.contains("tools/call"))
        .cloned()
        .collect();
    assert_eq!(calls.len(), 2, "one call per path");
    // Run 16 item 4: what the call tells the remote server, byte for byte but the ids.
    let recorded = recorded_mcp_call("far");
    let workspace = workspace.lock().unwrap().clone();
    for (path, call) in ["A", "B"].iter().zip(&calls) {
        let body = &call[call.find('{').unwrap()..];
        let sent = masked_mcp_call(body, &workspace);
        eprintln!("mcp-remote call\noriginal {recorded}\n{path}        {sent}");
        assert_eq!(sent, recorded, "path {path} tells a remote server the same");
    }
}

/// The program's variables for the authorization scenarios: `PATH` holds nothing but a
/// directory with a stand-in `xdg-open`, which writes its argument to `tmp/opened`. No browser
/// can be found, let alone started.
fn no_browser(scratch: &Scratch) -> Vec<(String, String)> {
    use std::os::unix::fs::PermissionsExt;
    let bin = scratch.dir("tmp").join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = bin.join("xdg-open");
    let opened = scratch.dir("tmp").join("opened");
    fs::write(
        &script,
        format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", opened.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let mut env = program_env(scratch);
    env.push(("PATH".into(), bin.display().to_string()));
    env
}

/// Run 14 item 3: a remote server that asks for an authorization, on both paths: the address is
/// in the transcript and was handed to the opener; the screen takes and answers a prompt
/// meanwhile; after the callback the server's tool is offered and called.
#[test]
fn a_remote_mcp_server_with_an_authorization_on_both_paths() {
    let scenario = "mcp-oauth";
    let remotes = [remote_mcp(true), remote_mcp(true)];
    let which = |scratch: &Scratch| usize::from(scratch.path == "b");
    let (a, b) = both(
        scenario,
        &["m"],
        |scratch| {
            let url = format!("{}/mcp", remotes[which(scratch)].base);
            user_config(scratch, &remote_servers(&url));
        },
        |_| {
            vec![
                Answer::Full(answer("Hello while waiting.")),
                Answer::Full(tool_call("call_1", "mcp__far__echo", json!({}))),
                Answer::Full(answer("The granted call is over.")),
            ]
        },
        |scratch, server, args| {
            let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
            all.extend(args.iter().copied());
            let mut program = Program::start_with(scratch, &all, no_browser(scratch));
            program.seen = Some(server.requests.clone());
            program.wait_text("asks for your authorization");
            program.wait_text("/authorize?");
            program.wait_ready();
            turn(&mut program, "Say hello.", "Hello while waiting.");
            assert!(!tool_names(&server.turn_bodies()[0]).contains(&"mcp__far__echo".into()));
            let opened = fs::read_to_string(scratch.dir("tmp").join("opened")).unwrap();
            assert!(opened.starts_with(&format!("{}/authorize?", remotes[which(scratch)].base)));
            call_the_callback(&opened);
            let started = Instant::now();
            loop {
                program.submit("/mcp list");
                let _ = program
                    .driver
                    .settle(Duration::from_millis(200), Duration::from_secs(2));
                if program
                    .driver
                    .screen()
                    .contains("connected via http; 1 tool")
                {
                    break;
                }
                assert!(started.elapsed() < DEADLINE, "the server connects");
            }
            program.submit("/new");
            program.wait_ready();
            let _ = program
                .driver
                .settle(Duration::from_millis(500), Duration::from_secs(3));
            program.submit("Call the server.");
            assert!(asked_then_answered(
                &mut program,
                "The granted call is over."
            ));
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_equal_masked(scenario, &a, &b);
    assert!(b.bodies[2].contains("REMOTE-MARK-14"));
}

/// Run 14 item 3: Escape ends the wait for an authorization; the server is disconnected, the
/// screen says so, and the program leaves by itself. A second start is quit while it waits.
#[test]
fn escape_ends_the_wait_for_an_authorization_on_both_paths() {
    let remote = remote_mcp(true);
    let url = format!("{}/mcp", remote.base);
    let (a, b) = both(
        "mcp-escape",
        &["m"],
        |scratch| user_config(scratch, &remote_servers(&url)),
        |_| Vec::new(),
        |scratch, server, args| {
            let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
            all.extend(args.iter().copied());
            let mut waiting = Program::start_with(scratch, &all, no_browser(scratch));
            waiting.wait_text("asks for your authorization");
            assert!(waiting.quit(), "the program leaves while a server waits");
            let mut program = Program::start_with(scratch, &all, no_browser(scratch));
            program.wait_text("asks for your authorization");
            program.wait_ready();
            program.keys(b"\x1b");
            program.wait_text("Authorization of MCP server far cancelled.");
            program.submit("/mcp list");
            program.wait_text("far: disconnected via http; 0 tools");
            (Vec::new(), program.quit())
        },
    );
    assert!(a.exited && b.exited);
    assert_eq!((a.bodies.len(), b.bodies.len()), (0, 0));
}

/// Run 14 item 3, the session alone: the opener gets the address, calls the callback, and the
/// server connects; the credentials lie in the test's own store.
#[test]
fn an_mcp_session_authorizes_a_remote_server_with_its_opener() {
    use polybius::chat_config::{ScreenConfig, ScreenConfigInputs};
    use polybius::chat_mcp::{McpRemote, McpServers, McpSession};
    use zc_adapters::auth::shared_credentials::{
        SharedZCodeCredentialStoreOptions, create_shared_zcode_credential_store,
    };
    let _home = HomeGuard::new();
    let scratch = Scratch::new("mcp-session", "x");
    let remote = remote_mcp(true);
    user_config(&scratch, &remote_servers(&format!("{}/mcp", remote.base)));
    let home = scratch.dir("home").display().to_string();
    let store = create_shared_zcode_credential_store(&SharedZCodeCredentialStoreOptions {
        base_dir: Some(scratch.dir("storage").display().to_string()),
        env: [("ZCODE_CREDENTIAL_SECRET".to_string(), "t".to_string())].into(),
        home: home.clone(),
        ..Default::default()
    });
    let opened: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = opened.clone();
    let session = McpSession::start_with(
        McpServers::from_config(&ScreenConfig::load(&ScreenConfigInputs {
            home,
            working_directory: scratch.dir("project").display().to_string(),
            ..ScreenConfigInputs::default()
        })),
        &[],
        Default::default(),
        &scratch.dir("project").display().to_string(),
        "0.0.1",
        McpRemote {
            opener: Arc::new(move |url| {
                seen.lock().unwrap().push(url.to_string());
                let url = url.to_string();
                std::thread::spawn(move || call_the_callback(&url));
                Ok(())
            }),
            credential_store: Some(Arc::new(store)),
        },
    );
    let started = Instant::now();
    while !session
        .command("list")
        .contains("connected via http; 1 tool")
    {
        assert!(started.elapsed() < DEADLINE, "{}", session.command("list"));
        std::thread::sleep(Duration::from_millis(20));
    }
    let opened = opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 1);
    let notices = session.take_notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        notices[0].ends_with(&opened[0]),
        "the address is in the line"
    );
    assert!(!session.cancel_authorizations(), "nothing waits any more");
    session.shut_down();
}

/// The memory's answers with what differs between two stores masked: ids and digits.
fn no_digits(text: &str) -> String {
    let mut out = String::new();
    for c in masked(text).chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
    out
}

/// Run 14 item 2h: the `/memory` commands after one turn, and `/memory last`. `/memory
/// sessions` prints the working directory, so the scenario runs with three lengths of it (0, 3
/// and 12 characters more): the answers are equal wherever the path wraps (run 15).
#[test]
fn the_memory_commands_on_both_paths() {
    for pad in ["", "-12", "-12-columns-"] {
        memory_commands(&format!("memory-commands{pad}"));
    }
}

fn memory_commands(scenario: &str) {
    let screens = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let seen = screens.clone();
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| vec![Answer::Full(answer("The heron is noted."))],
        move |scratch, server, args| {
            let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
            all.extend(args.iter().copied());
            let mut program = Program::start_env(scratch, &all, MEMORY_ON);
            program.wait_ready();
            turn(
                &mut program,
                "The marsh bird is a HERON.",
                "The heron is noted.",
            );
            let mut kept = Vec::new();
            for command in [
                "/memory last",
                "/memory remember The reed colour is OCHRE.",
                "/memory search OCHRE",
                "/memory search HERON",
                "/memory all HERON",
                "/memory sessions",
                "/memory stats",
            ] {
                // Run 16: every command adds an answer to the transcript; a quiet screen is not
                // enough, the store can take longer than the quiet time.
                let shown = program
                    .answered(command, "")
                    .into_iter()
                    .map(|row| no_digits(&row))
                    .collect::<Vec<_>>();
                kept.push(format!("{command}\n{}", dump(&shown)));
            }
            seen.lock().unwrap().push(kept);
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    let screens = screens.lock().unwrap();
    for (left, right) in screens[0].iter().zip(&screens[1]) {
        eprintln!("memory-commands A {left}");
        if left != right {
            eprintln!("memory-commands DIFFERS B {right}");
        }
    }
    assert_eq!(
        screens[0], screens[1],
        "{scenario}: the answers of the commands"
    );
    assert!(screens[1][2].contains("OCHRE"), "the note is found");
    assert_eq!((a.bodies.len(), b.bodies.len()), (1, 1));
    assert!(a.exited && b.exited);
}

/// Run 14 item 2h: the five memory tools, one call each in one turn; the results the model
/// reads and the rows, digits masked (times and sizes).
#[test]
fn the_five_memory_tools_on_both_paths() {
    let scenario = "memory-tools";
    let (a, b) = both(
        scenario,
        &["m"],
        no_setup,
        |_| {
            vec![
                Answer::Full(tool_call(
                    "call_1",
                    "MemoryRemember",
                    json!({"text": "The reed colour is OCHRE."}),
                )),
                Answer::Full(tool_call(
                    "call_2",
                    "MemorySearch",
                    json!({"query": "OCHRE"}),
                )),
                Answer::Full(tool_call(
                    "call_3",
                    "MemoryRecall",
                    json!({"query": "reed colour"}),
                )),
                Answer::Full(tool_call("call_4", "MemorySessions", json!({}))),
                Answer::Full(tool_call("call_5", "MemoryStats", json!({}))),
                Answer::Full(answer("Five tools called.")),
            ]
        },
        |scratch, server, args| {
            let mut all = vec!["--base-url", server.base_url.as_str(), "--model", "m"];
            all.extend(args.iter().copied());
            let mut program = Program::start_env(scratch, &all, MEMORY_ON);
            program.seen = Some(server.requests.clone());
            program.wait_ready();
            program.submit("Call the memory tools.");
            let started = Instant::now();
            while !program.driver.screen().contains("Five tools called.") {
                assert!(started.elapsed() < DEADLINE, "the end of the turn");
                if program.driver.screen().contains("Allow once") {
                    program.choose("Allow once");
                }
                let _ = program.driver.pump(Duration::from_millis(50));
            }
            program.wait_ready();
            let rows = program.transcript();
            (rows, program.quit())
        },
    );
    assert_eq!((a.bodies.len(), b.bodies.len()), (6, 6));
    let results = |run: &Run| -> Vec<String> {
        messages(&run.bodies[5])
            .into_iter()
            .filter(|(role, _)| role == "tool")
            .map(|(_, text)| no_digits(&text))
            .collect()
    };
    let (ta, tb) = (results(&a), results(&b));
    for (left, right) in ta.iter().zip(&tb) {
        eprintln!("memory-tools A {left:?}\nmemory-tools B {right:?}");
    }
    assert_eq!(ta, tb, "the five results");
    assert_eq!(tb.len(), 5);
    assert!(tb[1].contains("OCHRE") && tb[2].contains("OCHRE"));
    let rows = |run: &Run| -> Vec<String> { run.rows.iter().map(|r| no_digits(r)).collect() };
    eprintln!(
        "memory-tools rows A\n{}\nB\n{}",
        dump(&rows(&a)),
        dump(&rows(&b))
    );
    assert_eq!(rows(&a), rows(&b), "the rows");
    assert!(a.exited && b.exited);
}

/// Run 13 item 1e, ExitPlanMode after EnterPlanMode: the plan review approved with Enter.
#[test]
fn exit_plan_mode_approved_on_both_paths() {
    let (a, b) = a_panel_call(
        "plan-ok",
        vec![
            ("EnterPlanMode", json!({})),
            (
                "ExitPlanMode",
                json!({"plan": "1. Read the file.\n2. Fix the typo."}),
            ),
        ],
        "Fix the typo.",
        &[b"\r"],
        "Plan approved, going on.",
    );
    assert_rows("plan-ok", &a, &b, &[]);
    let last = |run: &Run| {
        messages(run.bodies.last().unwrap())
            .into_iter()
            .skip(1)
            .collect::<Vec<_>>()
    };
    let (ma, mb) = (last(&a), last(&b));
    for at in 0..ma.len().max(mb.len()) {
        if ma.get(at) != mb.get(at) {
            eprintln!("plan-ok [{at}] A {:?}\nB {:?}", ma.get(at), mb.get(at));
        }
    }
    assert_eq!(
        ma, mb,
        "the last request's messages after the system message"
    );
}
