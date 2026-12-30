//! `polybius -p` as a program: the built binary runs the recorded cases of the original's
//! headless prompt mode against a scripted server, and its standard output, standard error, exit
//! status and requests are compared with the original's record.
//!
//! The record is `lanes/t23/headless_probe.out`, written by `lanes/t23/headless_probe.ts` (the
//! original under bun, the same server, the same command lines). Its names are mapped by
//! `zc_shared::data_root::port_names`; ids, times, the port and the version are masked on both
//! sides.
//!
//! No text compared here holds a machine path or its length: the server takes the project
//! directory out of a tool result before it cuts the text, and every fast case runs three times,
//! in scratch directories whose names differ in length by 0, 3 and 12 characters.
//!
//! One case is different, and it is asserted as different: `stream-json`, see its test.

use std::collections::BTreeSet;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use zc_json::utf16;
use zc_regex::JsRegex;
use zc_shared::data_root::{ZCODE_DATA_ROOT_DIR_NAME, port_names};
use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};

/// The original's record.
const RECORD: &str = concat!(
    include_str!("../../../lanes/t23/headless_probe.out"),
    include_str!("../../../lanes/t23/headless_goal_probe.out"),
    include_str!("../../../lanes/t23/headless_custom_probe.out"),
    include_str!("../../../lanes/t23/headless_expert_probe.out")
);

/// How much longer the scratch directory's name becomes in each run of a case.
const PADDINGS: [usize; 3] = [0, 3, 12];

/// The limit of one run of the program (the slow server-error case needs about 4 minutes).
const DEADLINE: Duration = Duration::from_secs(420);

/// What the server says for a failure; the program's requests of that turn all fail.
const FAILURE: &str = "{\"error\":{\"message\":\"scripted failure\"}}";

/// One recorded case, or one run of this program in the same form.
#[derive(Debug, Clone, Default, PartialEq)]
struct Row {
    argv: Vec<String>,
    exit: i32,
    stdout: String,
    stderr: String,
    requests: Vec<String>,
}

/// The recorded cases in their order.
fn record() -> Vec<(String, Row)> {
    fn parsed<T: serde::de::DeserializeOwned>(text: &str) -> T {
        // The argv line of a case with standard input ends with ` stdin "..."`.
        serde_json::Deserializer::from_str(text)
            .into_iter::<T>()
            .next()
            .expect("a value in the record")
            .expect("JSON in the record")
    }
    let mut rows: Vec<(String, Row)> = Vec::new();
    for line in RECORD.lines() {
        if let Some(name) = line.strip_prefix("CASE ") {
            rows.push((name.to_string(), Row::default()));
            continue;
        }
        let (_, row) = rows.last_mut().expect("a case before its fields");
        let (field, value) = line.trim_start().split_once(' ').expect("a field line");
        match field {
            "argv" => row.argv = parsed(value),
            "exit" => row.exit = parsed(value),
            "stdout" => row.stdout = port_names(&parsed::<String>(value)),
            "stderr" => row.stderr = port_names(&parsed::<String>(value)),
            "requests" => row.requests = parsed(value),
            other => panic!("unknown field in the record: {other}"),
        }
    }
    rows
}

fn recorded(name: &str) -> Row {
    record()
        .into_iter()
        .find(|(case, _)| case == name)
        .map(|(_, row)| row)
        .unwrap_or_else(|| panic!("no recorded case {name}"))
}

/// Replaces what differs between two runs of the same program.
fn mask(text: &str) -> String {
    const MASKS: [(&str, &str, &str); 10] = [
        ("Time: \\d+ seconds", "g", "Time: <n> seconds"),
        (
            "\\d{4}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d\\.\\d{3}Z",
            "g",
            "<iso>",
        ),
        (
            "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
            "g",
            "<uuid>",
        ),
        ("msg_[0-9a-z]+_", "g", "msg_"),
        ("127\\.0\\.0\\.1:\\d+", "g", "127.0.0.1:<port>"),
        ("\\b1[78]\\d{11}(\\.\\d+)?\\b", "g", "0"),
        ("^zcode \\d+\\.\\d+\\.\\d+$", "gm", "zcode <version>"),
        (
            "\"(spanId|parentSpanId|operationId)\":\"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{2}\"",
            "g",
            "\"$1\":\"<span>\"",
        ),
        (
            "\"(durationMs|duration|timeToFirst[A-Za-z]+Ms)\":\\d+(\\.\\d+)?",
            "g",
            "\"$1\":0",
        ),
        (
            "[A-Z][a-z]{2}, \\d\\d [A-Z][a-z]{2} \\d{4} \\d\\d:\\d\\d:\\d\\d GMT",
            "g",
            "<date>",
        ),
    ];
    MASKS
        .iter()
        .fold(text.to_string(), |text, (pattern, flags, with)| {
            JsRegex::new(pattern, flags)
                .expect("a valid mask")
                .replace_all(&text, with)
        })
}

/// What the server saw and what it needs to know of the running case.
#[derive(Default)]
struct Script {
    /// The kind of every model request since the last [`Server::begin`].
    seen: Vec<String>,
    project: String,
}

struct Server {
    port: u16,
    script: Arc<Mutex<Script>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port on the loopback");
        let port = listener.local_addr().expect("the bound address").port();
        let script = Arc::new(Mutex::new(Script::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let (script, stop) = (script.clone(), stop.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let Ok(mut stream) = stream else { continue };
                    let script = script.clone();
                    // A connection stays open for more requests and ends with the program.
                    std::thread::spawn(move || while answer(&mut stream, &script).is_some() {});
                }
            })
        };
        Server {
            port,
            script,
            stop,
            handle: Some(handle),
        }
    }

    /// Starts a new run: no requests seen yet, tool paths under `project`.
    fn begin(&self, project: &Path) {
        *self.script.lock().unwrap() = Script {
            seen: Vec::new(),
            project: project.display().to_string(),
        };
    }

    fn seen(&self) -> Vec<String> {
        self.script.lock().unwrap().seen.clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wakes the accept call.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Reads one request: its first line and its body.
fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut data = Vec::new();
    let mut buffer = [0_u8; 8192];
    let mut more = |data: &mut Vec<u8>| -> Option<()> {
        let count = stream.read(&mut buffer).ok()?;
        data.extend_from_slice(&buffer[..count]);
        (count > 0).then_some(())
    };
    let head_end = loop {
        if let Some(at) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
        more(&mut data)?;
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())?
    });
    if length.is_none() && head.to_lowercase().contains("transfer-encoding") {
        panic!("the server of this test reads no chunked request body");
    }
    while data.len() < head_end + length.unwrap_or(0) {
        more(&mut data)?;
    }
    let first = head.lines().next().unwrap_or_default().to_string();
    let body = String::from_utf8_lossy(&data[head_end..]).into_owned();
    Some((first, body))
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, extra: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ndate: Tue, 22 Dec 2026 00:00:00 GMT\r\n{extra}content-length: {}\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

/// One streamed completion: `delta`, the finish reason, the usage.
fn sse(delta: &Value, finish: &str) -> String {
    let chunk = |choices: Value| json!({"id": "c", "object": "chat.completion.chunk", "created": 1, "model": "m", "choices": choices});
    let mut usage = chunk(json!([]));
    usage["usage"] = json!({"prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12});
    let chunks = [
        chunk(json!([{"index": 0, "delta": delta, "finish_reason": null}])),
        chunk(json!([{"index": 0, "delta": {}, "finish_reason": finish}])),
        usage,
    ];
    let mut body: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect();
    body.push_str("data: [DONE]\n\n");
    body
}

/// The script of `headless_probe.ts`: the words of the prompt choose the answer to the next
/// request of the connection. `None` at the end of the connection.
/// The phase and the node a scripted prompt of the expert workflow is for.
fn expert_activity(prompt: &str) -> Option<(String, Option<String>)> {
    if !prompt.contains("GRAPHTASK") && !prompt.contains("FAILTASK") {
        return None;
    }
    let rest = prompt
        .strip_prefix("You are running the ZCode workflow phase: ")
        .or_else(|| prompt.strip_prefix("You are running a ZCode workflow node inside phase: "))?;
    let phase = rest.split_once('.')?.0.to_string();
    let node = prompt
        .lines()
        .find_map(|line| line.strip_prefix("Node id: "));
    Some((phase, node.map(str::to_string)))
}

fn answer(stream: &mut TcpStream, script: &Mutex<Script>) -> Option<()> {
    let (first, body) = read_request(stream)?;
    if first.starts_with("GET ") {
        let models = json!({"object": "list", "data": [{"id": "m", "object": "model"}]});
        respond(
            stream,
            "200 OK",
            "application/json",
            "",
            &models.to_string(),
        );
        return Some(());
    }
    let body: Value = serde_json::from_str(&body).expect("a JSON request body");
    let messages = body["messages"].as_array().cloned().unwrap_or_default();
    let all = body["messages"].to_string();
    let last = messages.last().cloned().unwrap_or_default();
    let last_text = last["content"]
        .as_str()
        .map_or_else(|| last["content"].to_string(), str::to_string);
    let mut script = script.lock().unwrap();
    let project = script.project.clone();
    let text = |content: &str| sse(&json!({"role": "assistant", "content": content}), "stop");
    let call = |name: &str, arguments: Value| {
        let function = json!({"name": name, "arguments": arguments.to_string()});
        let call = json!({"index": 0, "id": "call_1", "type": "function", "function": function});
        sse(
            &json!({"role": "assistant", "tool_calls": [call]}),
            "tool_calls",
        )
    };
    let (kind, events) = if body["tools"].as_array().is_none_or(Vec::is_empty) {
        ("aux", text("Probe title"))
    } else if all.contains("READIMAGE") {
        // The picture may stand in a message behind the tool's, so any tool message counts.
        match messages.iter().find(|message| message["role"] == "tool") {
            Some(result) => {
                let seen = all.contains(&format!("data:image/png;base64,{DOT_PNG}"));
                let said = result["content"].to_string();
                let said = utf16::slice(&said, 0, 90);
                (
                    "after-image",
                    text(&format!("Image: {seen}. Tool said: {said}")),
                )
            }
            None => {
                let arguments = json!({"file_path": format!("{project}/dot.png")});
                ("main-tool", call("Read", arguments))
            }
        }
    } else if last["role"] == "tool" {
        let plain = last_text.replace(&project, "PROJECT");
        let cut = utf16::slice(&plain, 0, 60);
        let spaces = JsRegex::new("\\s+", "g").expect("a valid pattern");
        (
            "after-tool",
            text(&format!("Tool said: {}", spaces.replace_all(&cut, " "))),
        )
    } else if let Some((phase, node)) = expert_activity(&last_text) {
        // As in `headless_probe.ts`: FAILTASK gets one refusal in its first node of a run.
        let place = match &node {
            Some(node) => format!("{phase}:{node}"),
            None => phase.clone(),
        };
        let refused = script.seen.iter().any(|kind| kind.contains("refused"));
        if node.is_some() && last_text.contains("FAILTASK") && !refused {
            script.seen.push(format!("expert-refused:{place}"));
            let refusal = "{\"error\":{\"message\":\"scripted refusal\"}}";
            respond(stream, "400 Bad Request", "application/json", "", refusal);
            return Some(());
        }
        let artifact = if last_text.contains("Architecture graph contract:") {
            json!({"nodes": [
                {"id": "one", "title": "First node", "description": "the first unit", "prompt": "Do the first."},
                {"id": "two", "title": "Second node", "description": "the second unit", "dependsOn": ["one"]},
            ], "edges": []})
            .to_string()
        } else {
            format!("Artifact of {phase}.")
        };
        script.seen.push(format!("expert:{place}"));
        drop(script);
        respond(stream, "200 OK", "text/event-stream", "", &text(&artifact));
        return Some(());
    } else if last_text.contains("ECHO") {
        // The start of the prompt as the model gets it: what a slash command became.
        let cut = utf16::slice(&last_text.replace(&project, "PROJECT"), 0, 220);
        let spaces = JsRegex::new("\\s+", "g").expect("a valid pattern");
        (
            "main",
            text(&format!("Prompt: {}", spaces.replace_all(&cut, " "))),
        )
    } else if all.contains("PLAIN") {
        ("main", text("Plain answer."))
    } else if all.contains("SECOND") {
        ("main", text("forgot"))
    } else if all.contains("READFILE") {
        let arguments = json!({"file_path": format!("{project}/note.txt")});
        ("main-tool", call("Read", arguments))
    } else if all.contains("WRITEFILE") {
        let arguments = json!({"file_path": format!("{project}/new.txt"), "content": "x"});
        ("main-tool", call("Write", arguments))
    } else if all.contains("FAILFAST") || all.contains("FAIL500") {
        script.seen.push("main-500".to_string());
        let wait = if all.contains("FAILFAST") {
            "retry-after: 0\r\n"
        } else {
            ""
        };
        respond(
            stream,
            "500 Internal Server Error",
            "application/json",
            wait,
            FAILURE,
        );
        return Some(());
    } else {
        ("main-other", text("Other."))
    };
    script.seen.push(kind.to_string());
    drop(script);
    respond(stream, "200 OK", "text/event-stream", "", &events);
    Some(())
}

/// A fresh home and project of one case, under this test binary's scratch directory.
struct Place {
    dir: PathBuf,
}

impl Place {
    fn new(case: &str, padding: usize, server: &Server) -> Place {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("headless{}", "p".repeat(padding)))
            .join(case);
        let _ = std::fs::remove_dir_all(&dir);
        let cli = dir.join("home").join(ZCODE_DATA_ROOT_DIR_NAME).join("cli");
        for path in [&cli, &dir.join("project/.git"), &dir.join("tmp")] {
            std::fs::create_dir_all(path).expect("a scratch directory");
        }
        std::fs::write(dir.join("project/note.txt"), "hello from note\n").expect("the note");
        let base_url = format!("http://127.0.0.1:{}/v1", server.port);
        if case.starts_with("hooks-") {
            // Hooks of the project that nobody has trusted, as in `headless_probe.ts`.
            let hooks = json!({"hooks": {"enabled": true, "events": {
                "UserPromptSubmit": [{"hooks": [
                    {"type": "command", "command": "echo hooked"},
                    {"type": "command", "command": "echo off", "enabled": false},
                ]}],
                "PreToolUse": [{"matcher": "Read", "hooks": [
                    {"type": "command", "command": "echo tool"},
                ]}],
            }}});
            let project_dir = dir.join("project").join(ORIGINAL_PROJECT_DIR_NAME);
            std::fs::create_dir_all(&project_dir).expect("the project directory");
            std::fs::write(project_dir.join("config.json"), hooks.to_string())
                .expect("the project file");
        }
        let mut config = json!({
            "provider": {"local": {
                "kind": "openai-compatible",
                "options": {"baseURL": base_url, "apiKey": "k-test"},
                "models": {"m": {}},
            }},
            "model": "local/m",
        });
        if case.starts_with("hooks-on-") {
            config["hooks"] = json!({"enabled": true});
        }
        if case == "read-image" {
            // An id whose built-in rule takes image input: for any other the adapter leaves the
            // picture out of the request and says so.
            config["provider"]["local"]["models"] = json!({"glm-5.3-flash": {}});
            config["model"] = json!("local/glm-5.3-flash");
        }
        std::fs::write(cli.join("config.json"), config.to_string()).expect("the user file");
        Place { dir }
    }

    /// Runs the built program with `argv` and nothing of the test's environment but `PATH`.
    fn run(&self, server: &Server, argv: &[String]) -> Row {
        let project = self.dir.join("project");
        server.begin(&project);
        let mut child = Command::new(env!("CARGO_BIN_EXE_polybius"))
            .args(argv)
            .current_dir(&project)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", self.dir.join("home"))
            .env("TMPDIR", self.dir.join("tmp"))
            .env("XKSM_HOME", self.dir.join("home/xksm"))
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the program starts");
        let reader = |mut pipe: Box<dyn std::io::Read + Send>| {
            std::thread::spawn(move || {
                let mut text = Vec::new();
                let _ = pipe.read_to_end(&mut text);
                String::from_utf8_lossy(&text).into_owned()
            })
        };
        let stdout = reader(Box::new(child.stdout.take().expect("a pipe")));
        let stderr = reader(Box::new(child.stderr.take().expect("a pipe")));
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().expect("the program's status") {
                break status;
            }
            if started.elapsed() > DEADLINE {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{argv:?} did not end; requests: {:?}", server.seen());
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        Row {
            argv: argv.to_vec(),
            exit: status.code().unwrap_or(-1),
            stdout: stdout.join().expect("the output reader"),
            stderr: stderr.join().expect("the error reader"),
            requests: server.seen(),
        }
    }
}

/// Compares a run with the recorded case. Of a failed turn only the last line of standard error
/// counts: before it the original's runtime (bun) dumps the error object.
fn assert_equal(case: &str, padding: usize, actual: &Row) {
    let expected = recorded(case);
    let error = |text: &str| {
        let masked = mask(text);
        if case.starts_with("server-error") {
            let last = masked.trim_end().lines().last();
            return last.unwrap_or_default().to_string();
        }
        masked
    };
    let at = format!("case {case}, padding {padding}");
    assert_eq!(mask(&actual.stdout), mask(&expected.stdout), "stdout, {at}");
    assert_eq!(
        error(&actual.stderr),
        error(&expected.stderr),
        "stderr, {at}"
    );
    assert_eq!(actual.exit, expected.exit, "exit, {at}");
    assert_eq!(actual.requests, expected.requests, "requests, {at}");
}

/// Runs a case with its recorded command line under every padding.
fn check(case: &str) {
    let server = Server::start();
    for padding in PADDINGS {
        let place = Place::new(case, padding, &server);
        assert_equal(case, padding, &place.run(&server, &recorded(case).argv));
    }
}

#[test]
fn every_recorded_case_has_a_test() {
    // `expert_command` runs every case whose name starts with `expert-`.
    let names = record().into_iter().map(|(name, _)| name);
    let names: Vec<String> = names.filter(|name| !name.starts_with("expert-")).collect();
    assert_eq!(
        names,
        [
            "text",
            "json",
            "stream-json",
            "json-flag",
            "read-tool",
            "write-build-mode",
            "write-yolo",
            "server-error",
            "server-error-fast",
            "empty-prompt",
            "stdin-dash",
            "stdin-missing-value",
            "bad-format",
            "init-command",
            "workflow-command",
            "workflow-disabled",
            "help-command",
            "hooks-off-text",
            "hooks-on-text",
            "hooks-on-json",
            "resume-first",
            "resume-second",
            "continue",
            "resume-unknown",
            "goal-none",
            "goal-replace-usage",
            "goal-set",
            "goal-show",
            "goal-exists",
            "goal-pause",
            "goal-resume",
            "goal-replace",
            "goal-show-json",
            "goal-clear",
            "goal-clear-again",
            "goal-pause-none",
            "goal-stream",
        ]
        .iter()
        .chain(&CUSTOM_CASES)
        .copied()
        .collect::<Vec<_>>()
    );
}

/// Runs one prompt under a configuration of the port's own and answers what the user gets, with
/// the number of connections that reached the one address that the configuration names: a listener
/// of this function's own, which closes every connection at once. The scripted server of the suite
/// stands beside it and is named nowhere.
fn run_and_count_arrivals(case: &str, config: impl FnOnce(&str) -> Value) -> (Row, usize) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port on the loopback");
    let address = listener.local_addr().expect("the bound address");
    let (tell, told) = std::sync::mpsc::channel();
    let counter = std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if tell.send(stream.peer_addr().ok()).is_err() {
                return;
            }
        }
    });
    let server = Server::start();
    let place = Place::new(case, 0, &server);
    let file = place.dir.join("home").join(ZCODE_DATA_ROOT_DIR_NAME);
    let config = config(&format!("http://{address}/v1"));
    std::fs::write(file.join("cli/config.json"), config.to_string()).expect("the user file");
    let mut row = place.run(&server, &["-p".to_string(), "say hello".to_string()]);
    let scratch = place.dir.display().to_string();
    for text in [&mut row.stdout, &mut row.stderr] {
        *text = mask(&text.replace(&scratch, "SCRATCH"));
    }
    // Connections are accepted in their order, so whatever the program opened stands before this.
    let last = TcpStream::connect(address).expect("the listener stands");
    let last = last.local_addr().ok();
    let mut arrived = 0;
    while told
        .recv_timeout(Duration::from_secs(5))
        .expect("the listener tells of a connection within 5 seconds")
        != last
    {
        arrived += 1;
    }
    // With nobody to tell, the next connection ends the thread.
    drop(told);
    let _ = TcpStream::connect(address);
    counter.join().expect("the listener's thread");
    (row, arrived)
}

/// A case of the port's own: no record of the original stands behind it.
#[test]
fn the_ports_own_case_of_a_configuration_with_no_model() {
    let (row, arrived) = run_and_count_arrivals("own-no-model", |base_url| {
        json!({"provider": {"local": {
            "kind": "openai-compatible",
            "options": {"baseURL": base_url, "apiKey": "k-test"},
            "models": {},
        }}})
    });
    assert_eq!(
        (row.exit, row.stdout.as_str(), row.stderr.as_str()),
        (1, "", "Error: Model creation failed (traceId: <uuid>)\n")
    );
    assert_eq!((row.requests, arrived), (Vec::new(), 0));
}

/// A case of the port's own: no record of the original stands behind it.
#[test]
fn the_ports_own_case_of_a_provider_that_lacks_its_key() {
    let (row, arrived) = run_and_count_arrivals("own-no-key", |base_url| {
        json!({
            "provider": {"local": {
                "kind": "openai-compatible",
                "options": {"baseURL": base_url},
                "models": {"m": {}},
            }},
            "model": "local/m",
        })
    });
    assert_eq!(
        (row.exit, row.stdout.as_str(), row.stderr.as_str()),
        (1, "", "Error: Model creation failed (traceId: <uuid>)\n")
    );
    assert_eq!((row.requests, arrived), (Vec::new(), 0));
}

#[test]
fn text() {
    check("text");
}

#[test]
fn json() {
    check("json");
}

#[test]
fn json_flag() {
    check("json-flag");
}

#[test]
fn read_tool() {
    check("read-tool");
}

#[test]
fn write_build_mode() {
    check("write-build-mode");
}

#[test]
fn write_yolo() {
    check("write-yolo");
}

/// The recorded case with the original's own delays between its 11 requests.
#[test]
#[ignore = "takes about 4 minutes: 10 retries, 2 s doubling to 60 s; server_error_fast is its twin"]
fn server_error() {
    let server = Server::start();
    let place = Place::new("server-error", 0, &server);
    let actual = place.run(&server, &recorded("server-error").argv);
    assert_equal("server-error", 0, &actual);
}

/// The same failure from a server that answers `retry-after: 0`.
#[test]
fn server_error_fast() {
    check("server-error-fast");
}

#[test]
fn empty_prompt() {
    check("empty-prompt");
}

#[test]
fn stdin_dash() {
    check("stdin-dash");
}

#[test]
fn stdin_missing_value() {
    check("stdin-missing-value");
}

#[test]
fn bad_format() {
    check("bad-format");
}

#[test]
fn init_command() {
    check("init-command");
}

#[test]
fn workflow_command() {
    check("workflow-command");
}

#[test]
fn workflow_disabled() {
    check("workflow-disabled");
}

#[test]
fn help_command() {
    check("help-command");
}

/// The hooks of a project that nobody has trusted leave no trace, whether the user's file enables
/// hooks or not.
#[test]
fn untrusted_project_hooks() {
    check("hooks-off-text");
    check("hooks-on-text");
    check("hooks-on-json");
}

/// `/goal`: two commands without a goal, then the whole life of one in one session (the record's
/// `headless_goal_probe.out`, written by `headless_probe.ts goal`).
/// A PNG of one pixel, base64.
const DOT_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// The model asks to read a picture of the project, and the next request carries it: the program
/// hands the image processor to the core. No record: the original's program was not run on it
/// (its handler was, lanes/t23/read_media_probe.out).
#[test]
fn a_picture_that_the_model_reads_reaches_the_model() {
    let server = Server::start();
    let place = Place::new("read-image", 0, &server);
    let bytes = zc_libs::codec::base64_decode_lenient(DOT_PNG);
    std::fs::write(place.dir.join("project/dot.png"), bytes).expect("the picture");
    let argv = ["-p", "READIMAGE"].map(str::to_string);
    let row = place.run(&server, &argv);
    assert!(row.stdout.starts_with("Image: true."), "{}", row.stdout);
}

#[test]
fn goal_command() {
    let server = Server::start();
    for padding in PADDINGS {
        let place = Place::new("goal", padding, &server);
        for case in ["goal-none", "goal-replace-usage"] {
            assert_equal(case, padding, &place.run(&server, &recorded(case).argv));
        }
        let first = place.run(&server, &recorded("goal-set").argv);
        assert_equal("goal-set", padding, &first);
        let result: Value = serde_json::from_str(&first.stdout).expect("the JSON result");
        let id = result["sessionId"].as_str().expect("a session id");
        for case in [
            "goal-show",
            "goal-exists",
            "goal-pause",
            "goal-resume",
            "goal-replace",
            "goal-show-json",
            "goal-clear",
            "goal-clear-again",
            "goal-pause-none",
            "goal-stream",
        ] {
            let mut argv = recorded(case).argv;
            *argv.last_mut().expect("the session id") = id.to_string();
            assert_equal(case, padding, &place.run(&server, &argv));
        }
    }
}

/// The cases of `headless_custom_probe.out`, written by `headless_probe.ts custom`: runs in one
/// home and one project with the files of `headless_custom_files.json`. The lists of skills are
/// recorded without the skills the original brings along.
const CUSTOM_CASES: [&str; 23] = [
    "custom-greet",
    "custom-case",
    "custom-bare",
    "custom-json",
    "custom-plain",
    "custom-nested",
    "custom-shell",
    "custom-skilled",
    "custom-user",
    "custom-attachment",
    "custom-unknown",
    "custom-unknown-json",
    "custom-unknown-stream",
    "custom-reserved",
    "custom-reserved-json",
    "custom-locked",
    "custom-slash",
    "custom-path",
    "custom-help",
    "custom-help-one",
    "custom-help-none",
    "custom-skill",
    "custom-skill-json",
];

/// The custom commands, `/help` with them and `/skill` without a name: what the model gets, what
/// the command center answers.
#[test]
fn custom_commands() {
    use std::os::unix::fs::PermissionsExt;

    let given: Value = serde_json::from_str(include_str!(
        "../../../lanes/t23/headless_custom_files.json"
    ))
    .expect("the files");
    let server = Server::start();
    for padding in PADDINGS {
        let place = Place::new("custom", padding, &server);
        let full = |path: &str| {
            let path = path.replace("DATAROOT", ZCODE_DATA_ROOT_DIR_NAME);
            place.dir.join(path.replace("PROJECTDIR", PROJECT_DIR_NAME))
        };
        for (path, text) in given["files"].as_object().expect("the files") {
            let path = full(path);
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
            std::fs::write(path, text.as_str().expect("a text")).expect("a file");
        }
        let locked = full(given["locked"].as_str().expect("a path"));
        std::fs::set_permissions(locked, std::fs::Permissions::from_mode(0o000)).expect("the mode");
        let scratch = place.dir.display().to_string();
        for case in CUSTOM_CASES {
            let expected = recorded(case);
            let actual = place.run(&server, &expected.argv);
            let at = format!("case {case}, padding {padding}");
            // This program's name of the project's directory.
            let stdout = expected.stdout.replace("SCRATCH/orig-custom", "SCRATCH");
            let stdout = stdout.replace(
                &format!("/{ORIGINAL_PROJECT_DIR_NAME}/"),
                &format!("/{PROJECT_DIR_NAME}/"),
            );
            assert_eq!(
                mask(&actual.stdout.replace(&scratch, "SCRATCH")),
                mask(&stdout),
                "stdout, {at}"
            );
            assert_eq!(actual.stderr, expected.stderr, "stderr, {at}");
            assert_eq!(actual.exit, expected.exit, "exit, {at}");
            assert_eq!(actual.requests, expected.requests, "requests, {at}");
        }
    }
}

/// `/expert` (`headless_expert_probe.out`, written by `headless_probe.ts expert`): runs of the
/// workflow with a fixed model, their status, their end and their resumption, in one project. A
/// refused activity makes the original's runtime (bun) dump the error object; this program writes
/// nothing there.
#[test]
fn expert_command() {
    // `wf_expert_` and a UUID.
    let id_in = |text: &str| {
        let start = text.find("wf_expert_")?;
        text.get(start..start + 46).map(str::to_string)
    };
    let server = Server::start();
    for padding in PADDINGS {
        let place = Place::new("expert", padding, &server);
        let scratch = place.dir.display().to_string();
        let mut ids: Vec<(String, String)> = Vec::new();
        let cases = record()
            .into_iter()
            .filter(|(case, _)| case.starts_with("expert-"));
        let mut runs = 0;
        for (case, expected) in cases {
            let mut argv = expected.argv.clone();
            for (recorded, actual) in &ids {
                argv[1] = argv[1].replace(recorded, actual);
            }
            let actual = place.run(&server, &argv);
            let at = format!("case {case}, padding {padding}");
            let stdout = expected.stdout.replace("SCRATCH/orig-expert", "SCRATCH");
            assert_eq!(
                mask(&actual.stdout.replace(&scratch, "SCRATCH")),
                mask(&stdout),
                "stdout, {at}"
            );
            assert_eq!(actual.stderr, "", "stderr, {at}");
            assert_eq!(actual.exit, expected.exit, "exit, {at}");
            assert_eq!(actual.requests, expected.requests, "requests, {at}");
            if let (Some(recorded), Some(actual)) = (id_in(&stdout), id_in(&actual.stdout)) {
                ids.push((recorded, actual));
            }
            runs += 1;
        }
        assert_eq!(runs, 22, "every recorded run");
    }
}

/// The original's record of its `hooks` command as a program, written by
/// `lanes/t23/hooks_program_probe.ts`: one JSON object per run.
const HOOKS_RECORD: &str = include_str!("../../../lanes/t23/hooks_program_probe.out");

/// `polybius hooks ...`: the 31 command lines in a project without hooks (place `bare`), and a
/// chain of reviews, grants and revocations in one home of a project with three (place `hooks`).
/// BUNDLE and DIGEST0 in a recorded command line are the digests the program itself reported.
#[test]
fn hooks_command() {
    let server = Server::start();
    for padding in PADDINGS {
        let bare = Place::new("bare", padding, &server);
        let hooks = Place::new("hooks-on-command", padding, &server);
        let mut digests: Option<(String, String)> = None;
        let mut runs = 0;
        for line in HOOKS_RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row of the record");
            let place = if row["place"] == "bare" {
                &bare
            } else {
                &hooks
            };
            let argv: Vec<String> =
                serde_json::from_value(row["argv"].clone()).expect("a command line");
            let argv: Vec<String> = argv
                .into_iter()
                .map(|arg| match (&digests, arg.as_str()) {
                    (Some((bundle, _)), "BUNDLE") => bundle.clone(),
                    (Some((_, first)), "DIGEST0") => first.clone(),
                    _ => arg,
                })
                .collect();
            let actual = place.run(&server, &argv);
            let at = format!("{} {}, padding {padding}", row["place"], row["argv"]);
            let scratch = place.dir.display().to_string();
            for (field, text) in [("stdout", &actual.stdout), ("stderr", &actual.stderr)] {
                let expected = row[field].as_str().expect("a recorded text");
                assert_eq!(
                    text.replace(&scratch, "SCRATCH"),
                    port_names(expected),
                    "{field}, {at}"
                );
            }
            assert_eq!(json!(actual.exit), row["exit"], "exit, {at}");
            assert!(actual.requests.is_empty(), "no request, {at}");
            if argv == ["hooks", "trust", "review", "--json"] && row["place"] == "hooks" {
                let review: Value = serde_json::from_str(&actual.stdout).expect("the review");
                let text = |value: &Value| value.as_str().expect("a digest").to_string();
                digests = Some((
                    text(&review["bundleDigest"]),
                    text(&review["items"][0]["hookDeclarationDigest"]),
                ));
            }
            runs += 1;
        }
        assert_eq!(runs, 48, "every recorded run");
    }
}

/// The original's record of its `skills` and `commands` commands with fixed answers, written by
/// `lanes/t23/list_commands_probe.ts`.
const LIST_COMMANDS_RECORD: &str = include_str!("../../../lanes/t23/list_commands_probe.out");

/// `polybius skills ...` and `polybius commands ...`: the recorded command lines that end before
/// anything is loaded, and both lists of a home and a project that have none.
#[test]
fn skills_and_commands_commands() {
    let server = Server::start();
    let place = Place::new("list-commands", 0, &server);
    let mut runs = 0;
    for line in LIST_COMMANDS_RECORD.lines().skip(1) {
        let row: Value = serde_json::from_str(line).expect("a row of the record");
        let empty_list = row["args"] == json!(["list"])
            && row["answer"] == "none"
            && row["options"] == json!({});
        if !row["call"].is_null() && !empty_list {
            continue;
        }
        let mut argv = vec![row["command"].as_str().expect("a command").to_string()];
        argv.extend(serde_json::from_value::<Vec<String>>(row["args"].clone()).expect("arguments"));
        for option in ["json", "verbose"] {
            if row["options"][option] == true {
                argv.push(format!("--{option}"));
            }
        }
        let actual = place.run(&server, &argv);
        assert_eq!(
            json!([actual.exit, actual.stdout, actual.stderr]),
            json!([row["exit"], row["stdout"], row["stderr"]]),
            "{argv:?}"
        );
        assert!(actual.requests.is_empty(), "no request, {argv:?}");
        runs += 1;
    }
    assert_eq!(runs, 26, "12 refused command lines and one empty list each");
}

/// The original's record of its `plugins` command as a program, written by
/// `lanes/t23/plugins_program_probe.ts` without the plugins the original brings along: the files
/// the places start with, then one JSON object per run.
const PLUGINS_RECORD: &str = include_str!("../../../lanes/t23/plugins_program_probe.out");

/// The record above, taken under bun, with node's messages of `JSON.parse` in place of bun's: the
/// rows `record` of engine_errors_probe.out, recorded under node v26.15.0 (24.14.0, which the
/// original's package names, is not measured). Neither text holds a character that JSON escapes.
fn plugins_record() -> String {
    let mut lines: Vec<String> = PLUGINS_RECORD.lines().map(str::to_string).collect();
    let mut changed = 0;
    for row in include_str!("../../../lanes/t23/engine_errors_probe.out").lines() {
        let row: Value = serde_json::from_str(row).expect("a JSON row");
        if row["record"] != "lanes/t23/plugins_program_probe.out" {
            continue;
        }
        let line = row["line"].as_u64().expect("a line") as usize - 1;
        let text = |key: &str| row[key].as_str().expect("a text").to_string();
        assert!(lines[line].contains(&text("bun")), "line {}", line + 1);
        lines[line] = lines[line].replace(&text("bun"), &text("text"));
        changed += 1;
    }
    assert_eq!(changed, 6);
    lines.join("\n")
}

/// `polybius plugins ...` with the real functions behind it: a home with an empty configuration
/// (`bare`), a chain of runs in a home whose configuration names two plugin directories
/// (`local`), a change of the project's file (`scoped`), and the life of a plugin from a
/// marketplace that is a local directory (`market`: the record writes files on the way and holds
/// the configuration as it stands).
#[test]
fn plugins_command() {
    let server = Server::start();
    for padding in PADDINGS {
        let record = plugins_record();
        let mut lines = record.lines();
        let files: Value =
            serde_json::from_str(lines.next().expect("the files")).expect("the files");
        let places = ["bare", "local", "scoped", "market"].map(|name| {
            let place = Place::new(&format!("plugins-{name}"), padding, &server);
            let write = |path: &str, text: &str| {
                let path = path.replace("DATAROOT", ZCODE_DATA_ROOT_DIR_NAME);
                let path = place.dir.join(path);
                std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
                let text = text.replace("SCRATCH", &place.dir.display().to_string());
                std::fs::write(path, text).expect("a file");
            };
            if name == "bare" {
                write("home/DATAROOT/cli/config.json", "{}");
            } else {
                for (path, text) in files["files"].as_object().expect("the files") {
                    write(path, text.as_str().expect("a text"));
                }
            }
            (name, place)
        });
        let mut runs = 0;
        for line in lines {
            let row: Value = serde_json::from_str(line).expect("a row of the record");
            let (_, place) = places
                .iter()
                .find(|(name, _)| row["place"] == *name)
                .expect("a place");
            let scratch = place.dir.display().to_string();
            // A path or a text of the record with this program's names of the data root and of the
            // project's directory.
            let named = |text: &str| {
                text.replace("DATAROOT", ZCODE_DATA_ROOT_DIR_NAME).replace(
                    &format!("/{ORIGINAL_PROJECT_DIR_NAME}/"),
                    &format!("/{PROJECT_DIR_NAME}/"),
                )
            };
            if let Some(path) = row["write"].as_str() {
                let path = place.dir.join(named(path));
                std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
                std::fs::write(path, row["text"].as_str().expect("a text")).expect("a file");
                continue;
            }
            if let Some(path) = row["read"].as_str() {
                let found = std::fs::read_to_string(place.dir.join(named(path))).ok();
                let found = found.map(|text| text.replace(&scratch, "SCRATCH"));
                assert_eq!(found, row["text"].as_str().map(named), "the file {path}");
                continue;
            }
            let argv: Vec<String> =
                serde_json::from_value(row["argv"].clone()).expect("a command line");
            let argv: Vec<String> = argv
                .iter()
                .map(|arg| arg.replace("SCRATCH", &scratch))
                .collect();
            let actual = place.run(&server, &argv);
            let at = format!("{} {}, padding {padding}", row["place"], row["argv"]);
            for (field, text) in [("stdout", &actual.stdout), ("stderr", &actual.stderr)] {
                // `mask` for the times of `lastUpdated` and `installedAt`.
                let expected = mask(&named(row[field].as_str().expect("a recorded text")));
                let text = mask(&text.replace(&scratch, "SCRATCH"));
                assert_eq!(text, expected, "{field}, {at}");
            }
            assert_eq!(json!(actual.exit), row["exit"], "exit, {at}");
            assert!(actual.requests.is_empty(), "no request, {at}");
            runs += 1;
        }
        assert_eq!(runs, 73, "every recorded run");
    }
}

/// Four runs in one home: a session, its resumption by id, the latest session, an unknown id.
#[test]
fn resume() {
    let server = Server::start();
    for padding in PADDINGS {
        let place = Place::new("resume", padding, &server);
        let first = place.run(&server, &recorded("resume-first").argv);
        assert_equal("resume-first", padding, &first);
        let result: Value = serde_json::from_str(&first.stdout).expect("the JSON result");
        let id = result["sessionId"].as_str().expect("a session id");
        for case in ["resume-second", "continue", "resume-unknown"] {
            let mut argv = recorded(case).argv;
            if case == "resume-second" {
                *argv.last_mut().expect("the session id") = id.to_string();
            }
            assert_equal(case, padding, &place.run(&server, &argv));
        }
    }
}

/// Every key path at which two JSON values differ; two objects with the same entries in another
/// order differ at their own path.
fn different_paths(original: &Value, port: &Value, at: &str, out: &mut BTreeSet<String>) {
    // As text: `Value` compares objects without regard to the order of their keys.
    let texts = [original.to_string(), port.to_string()];
    if texts[0] == texts[1] {
        return;
    }
    let (Value::Object(a), Value::Object(b)) = (original, port) else {
        out.insert(at.to_string());
        return;
    };
    let before = out.len();
    for key in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        let null = Value::Null;
        let (left, right) = (a.get(key), b.get(key));
        if left.is_none() || right.is_none() {
            out.insert(format!("{at}.{key}"));
            continue;
        }
        let (left, right) = (left.unwrap_or(&null), right.unwrap_or(&null));
        different_paths(left, right, &format!("{at}.{key}"), out);
    }
    if out.len() == before {
        out.insert(format!("{at} (key order)"));
    }
}

/// The six attribution headers of the original, not sent by this program (the deviation in
/// `zc-adapters/src/model/runner_attribution.rs`).
const ATTRIBUTION_HEADERS: [&str; 6] = [
    "x-query-id",
    "x-request-id",
    "x-session-id",
    "x-zcode-query-source",
    "x-zcode-session-type",
    "x-zcode-trace-id",
];

/// Takes the original's identifying headers (`buildCliZCodeSourceHeaders` and
/// [`ATTRIBUTION_HEADERS`]) out of the record's model request events, as this program sends none
/// of them (the deviations in `zc-bootstrap/src/model_config.rs` and `runner_attribution.rs`),
/// and lowers `requestHeaderCount` by their number. Gives the names it took, sorted.
fn without_identifying_headers(events: &mut [Value]) -> Vec<String> {
    let mut identifying: BTreeSet<String> = ATTRIBUTION_HEADERS.map(String::from).into();
    for line in include_str!("../../../lanes/t23/source_headers_probe.out").lines() {
        let row: Value = serde_json::from_str(line).expect("a recorded case");
        for header in row["headers"].as_array().expect("headers") {
            identifying.insert(header[0].as_str().expect("a name").to_ascii_lowercase());
        }
    }
    let mut taken = BTreeSet::new();
    for event in events {
        let Some(payload) = event.get_mut("payload").and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(headers) = payload
            .get_mut("requestHeaders")
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        let before = headers.len();
        headers.retain(|name, _| {
            let keep = !identifying.contains(name);
            if !keep {
                taken.insert(name.clone());
            }
            keep
        });
        let removed = before - headers.len();
        let count = payload["requestHeaderCount"].as_u64().expect("a count");
        payload["requestHeaderCount"] = Value::from(count - removed as u64);
    }
    taken.into_iter().collect()
}

/// The one case that is not equal. The original seeds its official plugins into the data root at
/// every start; their skills give the first turn one more message and a `skills` part of the
/// context. Whether those plugin files enter this repository is the owner's open decision. Every
/// other value of the 13 lines is equal. This test fails on the day the case becomes equal: then
/// it is replaced by `check("stream-json")`.
#[test]
fn stream_json_differs_only_by_the_skills_of_the_official_plugins() {
    let lines = |text: &str| -> Vec<Value> {
        mask(text)
            .lines()
            .map(|line| serde_json::from_str(line).expect("one JSON document per line"))
            .collect()
    };
    let sources = |event: &Value| -> Vec<String> {
        event["payload"]["contextUsageBreakdown"]
            .as_array()
            .expect("the parts of the context")
            .iter()
            .map(|part| part["source"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    let expected = recorded("stream-json");
    let mut original = lines(&expected.stdout);
    let identifying = without_identifying_headers(&mut original);
    assert_eq!(
        identifying,
        [
            "http-referer",
            "user-agent",
            "x-client-language",
            "x-client-timezone",
            "x-os-category",
            "x-os-version",
            "x-platform",
            "x-query-id",
            "x-release-channel",
            "x-request-id",
            "x-session-id",
            "x-title",
            "x-zcode-agent",
            "x-zcode-app-version",
            "x-zcode-query-source",
            "x-zcode-session-type",
            "x-zcode-trace-id",
        ]
    );
    let server = Server::start();
    for padding in PADDINGS {
        let place = Place::new("stream-json", padding, &server);
        let actual = place.run(&server, &expected.argv);
        assert_eq!(
            (actual.exit, &actual.stderr, &actual.requests),
            (expected.exit, &expected.stderr, &expected.requests),
            "padding {padding}"
        );
        let port = lines(&actual.stdout);
        assert_eq!(port.len(), original.len(), "lines, padding {padding}");
        let mut different = BTreeSet::new();
        for (index, (a, b)) in original.iter().zip(&port).enumerate() {
            different_paths(a, b, &format!("{:02}", index + 1), &mut different);
        }
        assert_eq!(
            different.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "03.payload.messageCount",
                "11.payload.contextUsageBreakdown",
                "12.payload.cacheStats.cachedMessages",
                "12.payload.cacheStats.totalMessages",
            ],
            "padding {padding}"
        );
        let mut without_skills = sources(&original[10]);
        without_skills.retain(|source| source != "skills");
        assert_ne!(without_skills, sources(&original[10]));
        assert_eq!(sources(&port[10]), without_skills, "padding {padding}");
        for (line, pointer) in [
            (2, "/payload/messageCount"),
            (11, "/payload/cacheStats/totalMessages"),
            (11, "/payload/cacheStats/cachedMessages"),
        ] {
            let count = |events: &[Value]| events[line].pointer(pointer).and_then(Value::as_i64);
            assert_eq!(
                count(&port).map(|count| count + 1),
                count(&original),
                "{pointer}, padding {padding}"
            );
        }
    }
}
