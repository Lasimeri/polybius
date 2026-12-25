//! Port of `apps/zcode-cli/packages/adapters/src/mcp/stdio-transport.ts`
//! (`ProcessTreeStdioClientTransport`) together with the part of the MCP SDK's
//! `StdioClientTransport` it extends: the server process, newline-delimited JSON-RPC on its
//! standard input and output, its standard error, its exit, and the disposal that stops the
//! whole process tree before the pipes close.
//!
//! Differences:
//! - The process is started by `zc_rt::child::spawn_child` as the leader of a new session and
//!   process group (the SDK starts it in the caller's group): the tree can be signalled as a
//!   group, and a server cannot read from or draw on the terminal the chat screen owns.
//! - The environment is exactly the one given ([`StdioServerParameters::env`]); the caller
//!   merges the SDK's defaults, the application's environment and the declaration's `env`.
//! - A spawn failure reads like the original's (`ENOENT: no such file or directory,
//!   posix_spawn '<command>'`, `EACCES: permission denied, posix_spawn '<command>'`).
//! - The Windows job object and the official MCP request meta provider are not ported (stdio
//!   servers of the user's own files only; Linux and macOS).
//! - Messages are handed to a listener on the transport's reader thread
//!   ([`TransportEvent`]); a line that is not JSON is reported as [`TransportEvent::Error`] and
//!   skipped (the SDK's `onerror`), the exit of the process as [`TransportEvent::Closed`].

use std::io::{ErrorKind, Write};
use std::process::ChildStdin;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Map, Value};
use zc_rt::child::{ChildEvent, ChildSpec, RunningChild, spawn_child};
use zc_rt::registry::Handle;
use zc_rt::{CancelToken, RtError};

use super::process_tree::terminate_mcp_stdio_process_tree;

/// How to start a server. Its debug text holds no secret: the command, the arguments and the
/// values of the environment are named by their lengths.
#[derive(Clone, PartialEq, Eq)]
pub struct StdioServerParameters {
    /// The program (looked up in the `PATH` of `env` unless it holds a slash).
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// Its working directory; `None` keeps the caller's.
    pub cwd: Option<String>,
    /// Its whole environment.
    pub env: Vec<(String, String)>,
}

impl std::fmt::Debug for StdioServerParameters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        struct Length(usize);
        impl std::fmt::Debug for Length {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{} bytes", self.0)
            }
        }
        struct Arguments<'a>(&'a [String]);
        impl std::fmt::Debug for Arguments<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{} ", self.0.len())?;
                let lengths = self.0.iter().map(|argument| Length(argument.len()));
                f.debug_list().entries(lengths).finish()
            }
        }
        struct Named<'a>(&'a [(String, String)]);
        impl std::fmt::Debug for Named<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let entries = self
                    .0
                    .iter()
                    .map(|(name, value)| (name, Length(value.len())));
                f.debug_map().entries(entries).finish()
            }
        }
        f.debug_struct("StdioServerParameters")
            .field("command", &Length(self.command.len()))
            .field("args", &Arguments(&self.args))
            .field("cwd", &self.cwd)
            .field("env", &Named(&self.env))
            .finish()
    }
}

/// `StdioProcessExitInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdioProcessExitInfo {
    /// The exit code, when the process exited by itself.
    pub exit_code: Option<i32>,
    /// Epoch milliseconds of the exit.
    pub exited_at: i64,
    /// The terminating signal's name (`SIGTERM`), when a signal ended it.
    pub signal: Option<String>,
    /// Epoch milliseconds of the start.
    pub started_at: i64,
}

/// What the transport reports to its listener.
#[derive(Debug, Clone, PartialEq)]
pub enum TransportEvent {
    /// One JSON-RPC message from the server.
    Message(Value),
    /// A line that is not a JSON message (`onerror`).
    Error(String),
    /// The process exited; nothing follows (`onclose`).
    Closed,
}

/// The listener of a transport's events.
pub type TransportListener = Arc<dyn Fn(TransportEvent) + Send + Sync>;
/// The listener of the server's standard error (each chunk as text).
pub type StderrListener = Arc<dyn Fn(&str) + Send + Sync>;

/// `ProcessTreeStdioClientTransport`: one running server.
pub struct ProcessTreeStdioClientTransport {
    pid: u32,
    child: Arc<RunningChild>,
    stdin: Mutex<Option<ChildStdin>>,
    exit: Arc<Mutex<Option<StdioProcessExitInfo>>>,
    reader: Mutex<Option<Handle<()>>>,
}

fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn wall_ms() -> i64 {
    use zc_rt::Clock;
    zc_rt::SystemClock::new().wall_ms()
}

impl ProcessTreeStdioClientTransport {
    /// `start()`: starts the process and its reader thread.
    pub fn start(
        server: &StdioServerParameters,
        on_event: TransportListener,
        on_stderr: StderrListener,
    ) -> Result<ProcessTreeStdioClientTransport, String> {
        let mut spec = ChildSpec::new(server.command.clone())
            .args(server.args.iter().cloned())
            .clear_env();
        for (key, value) in &server.env {
            spec = spec.env(key.clone(), value.clone());
        }
        if let Some(cwd) = &server.cwd {
            spec = spec.cwd(cwd.clone());
        }
        let started_at = wall_ms();
        let mut child = spawn_child(&spec).map_err(|error| spawn_error(&server.command, &error))?;
        let stdin = child.take_stdin();
        let pid = child.pid();
        let child = Arc::new(child);
        let exit = Arc::new(Mutex::new(None));
        let reader = {
            let (child, exit) = (child.clone(), exit.clone());
            zc_rt::registry::spawn("mcp-stdio-reader", move || {
                read_events(&child, &exit, started_at, &on_event, &on_stderr);
            })
        };
        Ok(ProcessTreeStdioClientTransport {
            pid,
            child,
            stdin: Mutex::new(stdin),
            exit,
            reader: Mutex::new(Some(reader)),
        })
    }

    /// `send()`: one message as a line on the server's standard input. `Not connected` once the
    /// transport is closed.
    pub fn send(&self, message: &Value) -> Result<(), String> {
        let mut line = zc_json::stringify::to_string(message);
        line.push('\n');
        let mut stdin = relock(&self.stdin);
        let Some(pipe) = stdin.as_mut() else {
            return Err("Not connected".to_string());
        };
        pipe.write_all(line.as_bytes())
            .and_then(|()| pipe.flush())
            .map_err(|error| error.to_string())
    }

    /// The server's process id.
    pub fn pid(&self) -> Option<u32> {
        Some(self.pid)
    }

    /// `processExit`: how the process ended, once it has.
    pub fn process_exit(&self) -> Option<StdioProcessExitInfo> {
        relock(&self.exit).clone()
    }

    /// `processAlive`.
    pub fn process_alive(&self) -> bool {
        self.child.try_wait().is_none()
    }

    /// `_dispose` / `close()`: stops the process tree (SIGINT, SIGTERM, SIGKILL), closes the
    /// pipes and waits for the reader. The error names processes that survived SIGKILL; the
    /// pipes are closed anyway (the original's cleanup is best effort).
    pub fn close(&self) -> Result<(), String> {
        let terminated = match i32::try_from(self.pid) {
            Ok(pid) => terminate_mcp_stdio_process_tree(pid),
            Err(_) => Ok(()),
        };
        relock(&self.stdin).take();
        self.child.kill_now();
        if let Some(reader) = relock(&self.reader).take() {
            let _ = reader.join();
        }
        terminated
    }
}

impl Drop for ProcessTreeStdioClientTransport {
    fn drop(&mut self) {
        relock(&self.stdin).take();
        self.child.kill_now();
    }
}

/// The reader thread: output lines to messages, standard error to its listener, the exit.
fn read_events(
    child: &RunningChild,
    exit: &Mutex<Option<StdioProcessExitInfo>>,
    started_at: i64,
    on_event: &TransportListener,
    on_stderr: &StderrListener,
) {
    let never = CancelToken::new();
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        match child.events().recv(&never) {
            Ok(ChildEvent::Stdout(chunk)) => {
                buffer.extend_from_slice(&chunk);
                while let Some(newline) = buffer.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=newline).collect();
                    on_event(parse_line(&line[..line.len() - 1]));
                }
            }
            Ok(ChildEvent::Stderr(chunk)) => on_stderr(&String::from_utf8_lossy(&chunk)),
            Ok(ChildEvent::Exit { status, signal }) => {
                relock(exit).get_or_insert(StdioProcessExitInfo {
                    exit_code: status,
                    exited_at: wall_ms(),
                    signal: signal.map(crate::exec::process_tree::signal_name),
                    started_at,
                });
                on_event(TransportEvent::Closed);
                return;
            }
            Err(_) => {
                on_event(TransportEvent::Closed);
                return;
            }
        }
    }
}

/// The SDK's `ReadBuffer.readMessage` for one line (a trailing `\r` dropped).
fn parse_line(line: &[u8]) -> TransportEvent {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let text = String::from_utf8_lossy(line);
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(message)) if message.get("jsonrpc") == Some(&Value::from("2.0")) => {
            TransportEvent::Message(Value::Object(message))
        }
        Ok(_) => TransportEvent::Error(format!("Invalid JSON-RPC message: {text}")),
        Err(error) => TransportEvent::Error(error.to_string()),
    }
}

/// The original's text of a failed spawn.
fn spawn_error(command: &str, error: &RtError) -> String {
    let kind = match error {
        RtError::Io(io) => Some(io.kind()),
        _ => None,
    };
    match kind {
        Some(ErrorKind::NotFound) => {
            format!("ENOENT: no such file or directory, posix_spawn '{command}'")
        }
        Some(ErrorKind::PermissionDenied) => {
            format!("EACCES: permission denied, posix_spawn '{command}'")
        }
        _ => error.to_string(),
    }
}

/// `mergeRequestMeta`: a request or notification gets `params._meta` merged with `meta` (the
/// given keys win); a response is left alone, as is everything when `meta` is empty.
pub fn merge_request_meta(message: Value, meta: Option<&Map<String, Value>>) -> Value {
    let Some(meta) = meta.filter(|meta| !meta.is_empty()) else {
        return message;
    };
    let Value::Object(mut message) = message else {
        return message;
    };
    if !message.contains_key("method") {
        return Value::Object(message);
    }
    let mut params = match message.remove("params") {
        Some(Value::Object(params)) => params,
        _ => Map::new(),
    };
    let mut merged = match params.remove("_meta") {
        Some(Value::Object(existing)) => existing,
        _ => Map::new(),
    };
    for (key, value) in meta {
        merged.insert(key.clone(), value.clone());
    }
    params.insert("_meta".into(), Value::Object(merged));
    message.insert("params".into(), Value::Object(params));
    Value::Object(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{Duration, Instant};
    use zc_rt::mailbox;

    fn base_env() -> Vec<(String, String)> {
        std::env::vars().filter(|(key, _)| key == "PATH").collect()
    }

    /// No original has these texts: a failure names the case, never the invented secret.
    #[test]
    fn the_debug_text_of_the_parameters_holds_no_secret() {
        let text = format!(
            "{:?}",
            StdioServerParameters {
                command: "/run invented-command".to_string(),
                args: vec!["--key=invented-argument".into(), "-v".into()],
                cwd: Some("/w".to_string()),
                env: vec![(
                    "HTTP_PROXY".to_string(),
                    "http://user:invented-password@127.0.0.1:1".to_string(),
                )],
            }
        );
        let expected = "StdioServerParameters { command: 21 bytes, args: 2 [23 bytes, 2 bytes], \
                        cwd: Some(\"/w\"), env: {\"HTTP_PROXY\": 41 bytes} }";
        let cases = [
            ("the command", !text.contains("invented-command")),
            ("an argument", !text.contains("invented-argument")),
            ("a proxy's password", !text.contains("invented-password")),
            ("the whole text", text == expected),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    /// A line server: `cat` echoes every message back; the exit is reported once.
    #[test]
    fn lines_go_out_and_come_back_as_messages() {
        let (tx, rx) = mailbox::<TransportEvent>();
        let tx = Mutex::new(tx);
        let transport = ProcessTreeStdioClientTransport::start(
            &StdioServerParameters {
                command: "sh".to_string(),
                args: vec!["-c".into(), "echo oops >&2; exec cat".into()],
                cwd: None,
                env: base_env(),
            },
            Arc::new(move |event| {
                let _ = relock(&tx).send(event);
            }),
            Arc::new(|_| {}),
        )
        .expect("sh starts");
        assert!(transport.process_alive());
        let message = json!({"method": "ping", "jsonrpc": "2.0", "id": 0});
        transport.send(&message).expect("sent");
        let never = CancelToken::new();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5), &never)
                .expect("open"),
            Some(TransportEvent::Message(message))
        );
        relock(&transport.stdin)
            .as_mut()
            .expect("open")
            .write_all(b"not json\r\n{\"jsonrpc\":\"1.0\"}\n")
            .expect("written");
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5), &never),
            Ok(Some(TransportEvent::Error(_)))
        ));
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5), &never),
            Ok(Some(TransportEvent::Error(_)))
        ));
        let started = Instant::now();
        assert_eq!(transport.close(), Ok(()));
        assert!(started.elapsed() < Duration::from_millis(250));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5), &never)
                .expect("open"),
            Some(TransportEvent::Closed)
        );
        assert!(!transport.process_alive());
        let exit = transport.process_exit().expect("exited");
        assert_eq!(exit.signal.as_deref(), Some("SIGINT"));
        assert_eq!(transport.send(&json!({})), Err("Not connected".to_string()));
    }

    #[test]
    fn spawn_failures_read_like_the_original() {
        let missing = ProcessTreeStdioClientTransport::start(
            &StdioServerParameters {
                command: "/nonexistent-dir/no-such-program".to_string(),
                args: Vec::new(),
                cwd: None,
                env: base_env(),
            },
            Arc::new(|_| {}),
            Arc::new(|_| {}),
        );
        assert_eq!(
            missing.err().as_deref(),
            Some(
                "ENOENT: no such file or directory, posix_spawn '/nonexistent-dir/no-such-program'"
            )
        );
    }

    #[test]
    fn request_meta_merges_into_requests_only() {
        let meta = json!({"k": 2}).as_object().cloned();
        assert_eq!(
            merge_request_meta(
                json!({"method": "m", "params": {"a": 1, "_meta": {"k": 1, "j": 0}}}),
                meta.as_ref()
            ),
            json!({"method": "m", "params": {"a": 1, "_meta": {"k": 2, "j": 0}}})
        );
        assert_eq!(
            merge_request_meta(json!({"id": 1, "result": {}}), meta.as_ref()),
            json!({"id": 1, "result": {}})
        );
        assert_eq!(
            merge_request_meta(json!({"method": "m"}), None),
            json!({"method": "m"})
        );
    }
}
