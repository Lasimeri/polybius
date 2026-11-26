//! `bash_tool`: the Bash tool of the chat screen end to end. Whole turns of the agent loop run
//! against a scripted provider (the canned fetch of zc-aisdk) whose model calls Bash; a prompter
//! allows every call; the commands run in real shells through the ported execution adapter in a
//! scratch directory under the build's own temporary directory (the adapter's output root,
//! capture directory and `HOME` are there too, so the user's shell setup plays no part).
//!
//! The texts the model reads are the ones the original produces for the same results
//! (lanes/coord/bash_core_probe.ts and the adapter code paths ported in zc-adapters/src/exec).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use polybius::chat_agent::{TurnSpec, run_turn};
use polybius::chat_client::{Endpoint, NetEvent, Sampling, TurnEnd};
use polybius::chat_parts::PartChange;
use polybius::chat_session::{ChatSession, user_message};
use polybius::chat_tools::{
    ApprovalPrompter, ChatTools, PermissionAsk, ToolPermissionAnswer, ToolPermissionRequest,
};
use polybius::chat_tools_exec::ExecPorts;
use serde_json::{Value, json};
use zc_adapters::exec::{NodeExecutionAdapter, NodeExecutionAdapterOptions};
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_rt::{CancelReason, CancelToken, mailbox};

struct AllowAll;

impl ApprovalPrompter for AllowAll {
    fn ask(
        &self,
        _request: &ToolPermissionRequest<'_>,
        _ask: &PermissionAsk,
        _cancel: &CancelToken,
    ) -> ToolPermissionAnswer {
        ToolPermissionAnswer::Allow
    }
}

/// A fresh scratch directory (resolved, so that the workspace root equals what `pwd -P` says).
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("bash-tool-{}-{name}", std::process::id()));
    fs::create_dir_all(dir.join("ws").join("sub")).unwrap();
    fs::create_dir_all(dir.join("home")).unwrap();
    fs::canonicalize(&dir).unwrap()
}

/// The children's environment: this process's `PATH`, a scratch `HOME`, `shell` as `SHELL`.
fn child_env(dir: &Path, shell: &str) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert(
        "PATH".to_string(),
        std::env::var("PATH").unwrap_or_default(),
    );
    env.insert("HOME".to_string(), dir.join("home").display().to_string());
    env.insert("SHELL".to_string(), shell.to_string());
    env
}

fn tools(dir: &Path) -> ChatTools {
    tools_with_shell(dir, "/bin/bash")
}

fn tools_with_shell(dir: &Path, shell: &str) -> ChatTools {
    let mut session = ChatSession::new(dir.join("ws").to_str().unwrap());
    let options = NodeExecutionAdapterOptions {
        output_root_dir: Some(dir.join("out").display().to_string()),
        cwd_capture_dir: Some(dir.join("cwd").display().to_string()),
        process_env: Some(child_env(dir, shell)),
        progress_threshold_ms: Some(100),
        progress_interval_ms: Some(100),
        ..NodeExecutionAdapterOptions::default()
    };
    session.exec = ExecPorts {
        execution: Some(Arc::new(NodeExecutionAdapter::new(options))),
        bash_background: None,
    };
    let mut tools = ChatTools::new(session);
    tools.set_prompter(Arc::new(AllowAll));
    tools
}

fn chunk(choice: Value) -> String {
    let body = json!({
        "id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 1, "model": "m",
        "choices": [choice],
    });
    format!("data: {body}\n\n")
}

fn finish(reason: &str) -> String {
    let mut out = chunk(json!({"index": 0, "delta": {}, "finish_reason": reason}));
    out.push_str("data: [DONE]\n\n");
    out
}

fn sse(body: String) -> Canned {
    Canned::ok(&[("content-type", "text/event-stream")], &body)
}

/// One model response per input (a Bash call each), then a closing text.
fn script(inputs: &[Value]) -> Vec<Canned> {
    let mut responses: Vec<Canned> = inputs
        .iter()
        .enumerate()
        .map(|(index, input)| {
            let call = json!({"tool_calls": [{"index": 0, "id": format!("call_{}", index + 1),
                "type": "function", "function": {"name": "Bash", "arguments": input.to_string()}}]});
            sse([chunk(json!({"index": 0, "delta": call, "finish_reason": null})), finish("tool_calls")].concat())
        })
        .collect();
    responses.push(sse([
        chunk(json!({"index": 0, "delta": {"content": "done"}, "finish_reason": null})),
        finish("stop"),
    ]
    .concat()));
    responses
}

fn spec(
    tools: ChatTools,
    fetch: SharedFetch,
    tx: zc_rt::Sender<NetEvent>,
    cancel: CancelToken,
) -> TurnSpec {
    TurnSpec {
        turn: 1,
        endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
        model: "m".to_string(),
        sampling: Sampling {
            temperature: None,
            top_p: None,
            max_tokens: None,
        },
        live_stats: false,
        messages: vec![user_message("run it")],
        tools,
        fetch: Some(fetch),
        cancel,
        tx,
    }
}

/// What a turn produced: its end, the final tool results (content, error flag) in call order,
/// and the progress outputs the tool rows received.
struct Turn {
    end: TurnEnd,
    results: Vec<(String, bool)>,
    progress: Vec<String>,
}

fn collect(end: TurnEnd, rx: &zc_rt::Mailbox<NetEvent>) -> Turn {
    let mut results = Vec::new();
    let mut progress = Vec::new();
    while let Some(event) = rx.try_recv() {
        if let NetEvent::Part {
            change: PartChange::ToolUpdate { patch, result, .. },
            ..
        } = event
        {
            match result {
                Some(result) => results.push((result.content, result.is_error)),
                None => progress.extend(patch.output),
            }
        }
    }
    Turn {
        end,
        results,
        progress,
    }
}

fn run(tools: ChatTools, inputs: &[Value]) -> Turn {
    let fetch: SharedFetch = CannedFetch::new(script(inputs));
    let (tx, rx) = mailbox();
    let end = run_turn(spec(tools, fetch, tx, CancelToken::new()));
    collect(end, &rx)
}

fn contents(turn: &Turn) -> Vec<&str> {
    turn.results
        .iter()
        .map(|(content, _)| content.as_str())
        .collect()
}

#[test]
fn the_bash_definition_is_the_golden_one() {
    let dir = scratch("definition");
    let set = tools(&dir).tool_set();
    let (_, definition) = set
        .iter()
        .find(|(name, _)| name == "Bash")
        .expect("Bash is offered");
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../ref/golden/req-001.json"
    );
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            assert!(
                std::env::var_os("ZC_REF_REQUIRED").is_none(),
                "ZC_REF_REQUIRED is set and the golden request is missing: {path}: {error}"
            );
            eprintln!("skipped: no reference tree ({path}: {error})");
            return;
        }
    };
    let golden: Value = serde_json::from_str(&text).unwrap();
    let bash = golden["body"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["function"]["name"] == "Bash")
        .expect("Bash is in the golden request");
    assert_eq!(
        definition.description.as_deref(),
        bash["function"]["description"].as_str()
    );
    assert_eq!(
        zc_json::stringify::to_string(&definition.input_schema),
        zc_json::stringify::to_string(&bash["function"]["parameters"])
    );
}

#[test]
fn echo_a_failure_and_a_time_limit() {
    let dir = scratch("basic");
    let started = Instant::now();
    let turn = run(
        tools(&dir),
        &[
            json!({"command": "echo hello", "description": "Say hello"}),
            json!({"command": "echo out; echo boom >&2; exit 2"}),
            json!({"command": "echo part; sleep 5", "timeout": 300}),
        ],
    );
    assert_eq!(turn.end, TurnEnd::Complete);
    assert_eq!(
        contents(&turn),
        [
            "hello",
            "Exit code 2\nout\nboom",
            "part\nCommand timed out after 300ms\n<error>Command was aborted before completion</error>",
        ]
    );
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "the time limit stopped the sleep"
    );
}

#[test]
fn cd_inside_the_workspace_persists_and_cd_outside_is_reset() {
    let dir = scratch("cd");
    let workspace = dir.join("ws").display().to_string();
    let turn = run(
        tools(&dir),
        &[
            json!({"command": "cd sub"}),
            json!({"command": "pwd"}),
            json!({"command": "cd /"}),
            json!({"command": "pwd"}),
        ],
    );
    assert_eq!(turn.end, TurnEnd::Complete);
    assert_eq!(
        contents(&turn),
        [
            "(Bash completed with no output)".to_string(),
            format!("{workspace}/sub"),
            format!("Shell cwd was reset to {workspace}"),
            workspace.clone(),
        ]
    );
}

#[test]
fn zsh_runs_the_same_way_with_its_snapshot() {
    // zsh is what the shell selection picks for a user whose `SHELL` is neither bash nor zsh;
    // without zsh on the machine there is nothing to check.
    if !Path::new("/bin/zsh").exists() {
        eprintln!("skipped: no /bin/zsh");
        return;
    }
    let dir = scratch("zsh");
    let workspace = dir.join("ws").display().to_string();
    let turn = run(
        tools_with_shell(&dir, "/bin/zsh"),
        &[
            json!({"command": "cd sub && echo $ZSH_NAME"}),
            json!({"command": "pwd; exit 3"}),
        ],
    );
    assert_eq!(
        contents(&turn),
        ["zsh".to_string(), format!("Exit code 3\n{workspace}/sub")]
    );
    let snapshots: Vec<String> = fs::read_dir(dir.join("out").join("shell-snapshots"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        snapshots.len() == 1 && snapshots[0].starts_with("snapshot-zsh-"),
        "{snapshots:?}"
    );
}

#[test]
fn a_large_output_goes_to_its_file_behind_the_persisted_output_envelope() {
    let dir = scratch("large");
    let tools = tools(&dir);
    let session_id = tools.session().session_id.clone();
    let turn = run(tools, &[json!({"command": "seq 1 20000"})]);
    let file = dir.join("out").join(&session_id).join("call_1-stdout.log");
    let content = &turn.results[0].0;
    let head = format!(
        "<persisted-output>\nOutput too large (106.3KB). Full output saved to: {}\n\nPreview (first 2KB):\n1\n2\n3\n",
        file.display()
    );
    assert!(content.starts_with(&head), "{content:.300}");
    assert!(content.ends_with("\n...\n</persisted-output>"), "{content}");
    // `seq 1 20000` writes 108,894 bytes; the file keeps all of them.
    assert_eq!(fs::metadata(&file).unwrap().len(), 108_894);
}

#[test]
fn progress_reaches_the_tool_row_while_the_command_runs() {
    let dir = scratch("progress");
    let turn = run(tools(&dir), &[json!({"command": "echo tick; sleep 1"})]);
    assert_eq!(contents(&turn), ["tick"]);
    assert!(
        turn.progress.iter().any(|output| output.contains("tick")),
        "{:?}",
        turn.progress
    );
}

fn alive(pid: u32) -> bool {
    // A killed process may stay a zombie until its new parent reaps it.
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => !stat
            .rsplit(')')
            .next()
            .is_some_and(|rest| rest.trim_start().starts_with('Z')),
        Err(_) => false,
    }
}

#[test]
fn escape_stops_the_running_command_and_kills_its_children() {
    let dir = scratch("escape");
    let pid_file = dir.join("sleep.pid");
    let command = format!("sleep 30 & echo $! > '{}'; wait", pid_file.display());
    let fetch: SharedFetch = CannedFetch::new(script(&[json!({ "command": command })]));
    let (tx, rx) = mailbox();
    let cancel = CancelToken::new();
    let turn_spec = spec(tools(&dir), fetch, tx, cancel.clone());
    let worker = std::thread::spawn(move || run_turn(turn_spec));

    let deadline = Instant::now() + Duration::from_secs(10);
    let pid: u32 = loop {
        if let Ok(text) = fs::read_to_string(&pid_file)
            && let Ok(pid) = text.trim().parse()
        {
            break pid;
        }
        assert!(Instant::now() < deadline, "the command did not start");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(alive(pid));
    let pressed = Instant::now();
    cancel.cancel(CancelReason::User);
    let end = worker.join().unwrap();
    assert!(
        pressed.elapsed() < Duration::from_secs(2),
        "the turn ends at once"
    );
    assert_eq!(end, TurnEnd::Stopped);
    let turn = collect(end, &rx);
    let content = &turn.results[0].0;
    // The adapter's answer for a cancelled command is the interrupted output; the original's
    // executor shows its cancellation message instead (requested of the screen's executor in
    // lanes/t2/REQUESTS.md). Either way the model is told that the command was stopped.
    assert!(
        content == "Execution cancelled\n<error>Command was aborted before completion</error>"
            || content == "Bash was cancelled and the child process was asked to stop",
        "{content}"
    );
    let gone = Instant::now() + Duration::from_secs(4);
    while alive(pid) {
        assert!(
            Instant::now() < gone,
            "the background sleep {pid} survived Escape"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}
