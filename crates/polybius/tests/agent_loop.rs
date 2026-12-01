//! `agent_loop`: whole turns of the chat screen's agent loop against a scripted provider (the
//! canned fetch of zc-aisdk), with the Read tool on real files in a scratch directory under the
//! build's own temporary directory. The tests assert the requests sent (tool definitions, tool
//! result messages, the statistics fields), the parts of the reply, and the painted screen.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use polybius::chat_agent::{TurnSpec, run_turn};
use polybius::chat_client::{Delta, Endpoint, ModelInfo, NetEvent, Sampling, TurnEnd};
use polybius::chat_memory::Memory;
use polybius::chat_parts::PartKind;
use polybius::chat_session::{ChatSession, user_message};
use polybius::chat_state::{Conversation, Item, Phase};
use polybius::chat_tools::ChatTools;
use polybius::chat_view::{Frame, Ui, build};
use serde_json::{Value, json};
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_rt::{CancelReason, CancelToken, mailbox};
use zc_term::grid::Grid;
use zc_term::layout::layout;
use zc_term::node::Rect;
use zc_term::paint::paint;
use zc_term::theme::Theme;
use zc_term::widgets::scroll::ScrollState;
use zc_term::widgets::textarea::TextArea;
use zc_tui::app_model::ToolPartStatus;

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("agent-loop-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn chunk(choice: Value, extra: Option<(&str, Value)>) -> String {
    let mut body = json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion.chunk",
        "created": 1,
        "model": "m",
        "choices": [choice],
    });
    if let Some((key, value)) = extra {
        body[key] = value;
    }
    format!("data: {body}\n\n")
}

fn delta(delta: Value) -> String {
    chunk(
        json!({"index": 0, "delta": delta, "finish_reason": null}),
        None,
    )
}

fn finish(reason: &str, prompt: u64, completion: u64, timings: Value) -> String {
    let mut out = chunk(
        json!({"index": 0, "delta": {}, "finish_reason": reason}),
        None,
    );
    out.push_str(&format!(
        "data: {}\n\n",
        json!({
            "id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 1, "model": "m",
            "choices": [],
            "usage": {"prompt_tokens": prompt, "completion_tokens": completion, "total_tokens": prompt + completion},
            "timings": timings,
        })
    ));
    out.push_str("data: [DONE]\n\n");
    out
}

fn sse(body: String) -> Canned {
    Canned::ok(&[("content-type", "text/event-stream")], &body)
}

/// The agent listing the first request of a session carries (its text is pinned against the
/// golden request in `zc_core::subagent::listing`), as its system reminder message.
fn listing_reminder() -> String {
    let definitions = zc_core::subagent::definitions::create_agent_definitions_reader(&[], None)();
    let listing = zc_core::runtime::helpers::agent_listing::collect_runtime_agent_listing(
        &definitions,
        &[],
        &["Agent".to_string()],
        polybius::chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED,
    )
    .expect("a first listing");
    format!("<system-reminder>\n{}\n</system-reminder>", listing.content)
}

fn spec(
    dir: &Path,
    fetch: SharedFetch,
    messages: Vec<zc_aisdk::prompt::ModelMessage>,
    tx: zc_rt::Sender<NetEvent>,
    cancel: CancelToken,
) -> TurnSpec {
    let session = ChatSession::new(dir.to_str().unwrap());
    TurnSpec {
        turn: 1,
        endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
        model: "m".to_string(),
        sampling: Sampling {
            temperature: Some(0.5),
            top_p: Some(0.95),
            max_tokens: Some(64),
        },
        live_stats: true,
        messages,
        tools: ChatTools::new(session),
        fetch: Some(fetch),
        cancel,
        tx,
    }
}

fn screen(chat: &Conversation, ui: &Ui, cols: u16, rows: u16) -> Vec<String> {
    let theme = Theme::dark();
    let composer = TextArea::new();
    let scroll = ScrollState::following();
    let frame = Frame {
        chat,
        composer: &composer,
        scroll: &scroll,
        theme: &theme,
        ui,
        host: "127.0.0.1:9",
        cols,
        rows,
    };
    let tree = layout(&build(&frame), Rect::from_size(cols, rows));
    let mut grid = Grid::new(cols, rows);
    paint(&tree, &mut grid);
    grid.text_lines()
}

/// The Read definition of the golden request in the reference tree beside the repository. A
/// public clone has no reference tree: the comparison is then skipped with a note on stderr,
/// except when `ZC_REF_REQUIRED` is set, where a missing tree fails the test.
fn golden_read() -> Option<Value> {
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
            return None;
        }
    };
    let golden: Value = serde_json::from_str(&text).unwrap();
    let read = golden["body"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["function"]["name"] == "Read")
        .expect("Read is in the golden request");
    Some(read.clone())
}

#[test]
fn two_steps_of_staged_reasoning_around_one_read_then_the_answer() {
    let dir = scratch("read");
    fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    let file = dir.join("notes.txt").display().to_string();
    let arguments = json!({"file_path": file}).to_string();
    let first = [
        chunk(
            json!({"index": 0, "delta": {}, "finish_reason": null}),
            Some(("prompt_progress", json!({"total": 50, "cache": 0, "processed": 50, "time_ms": 20}))),
        ),
        delta(json!({"role": "assistant", "reasoning_content": "I will read "})),
        delta(json!({"reasoning_content": "the notes."})),
        delta(json!({"tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": "Read", "arguments": arguments}}]})),
        finish("tool_calls", 50, 12, json!({"prompt_n": 50, "prompt_per_second": 2500.0, "predicted_n": 12, "predicted_per_second": 30.5})),
    ]
    .concat();
    let second = [
        delta(json!({"role": "assistant", "reasoning_content": "The file says hello."})),
        delta(json!({"content": "It says "})),
        delta(json!({"content": "hello."})),
        finish(
            "stop",
            80,
            9,
            json!({"predicted_n": 9, "predicted_per_second": 28.0}),
        ),
    ]
    .concat();
    let fetch = CannedFetch::new(vec![sse(first), sse(second)]);
    let shared: SharedFetch = fetch.clone();
    let (tx, rx) = mailbox();
    let mut chat = Conversation::new(Some("m".to_string()), None);
    chat.apply(NetEvent::Models(Ok(vec![ModelInfo {
        id: "m".to_string(),
        llama_cpp: true,
        context_window: Some(8000),
    }])));
    let (turn, messages) = chat.begin_turn("What do the notes say?", &[]);
    assert_eq!(turn, 1);
    let end = run_turn(spec(&dir, shared, messages, tx, CancelToken::new()));
    assert_eq!(end, TurnEnd::Complete);
    let mut saw_timings = false;
    while let Some(event) = rx.try_recv() {
        if let NetEvent::Delta {
            delta: Delta::Timings(_),
            ..
        } = &event
        {
            saw_timings = true;
        }
        chat.apply(event);
    }
    assert!(saw_timings, "the raw timings reach the screen");

    // The requests: the Read definition of the golden request, the statistics fields, and the
    // tool result going back with the reasoning of the first step.
    let requests = fetch.requests();
    assert_eq!(requests.len(), 2);
    let body: Value = serde_json::from_str(requests[0].body.as_deref().unwrap()).unwrap();
    let keys: Vec<&str> = body
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "model",
            "temperature",
            "top_p",
            "timings_per_token",
            "return_progress",
            "max_completion_tokens",
            "messages",
            "tools",
            "tool_choice",
            "stream",
            "stream_options"
        ]
    );
    assert_eq!(
        (
            &body["temperature"],
            &body["top_p"],
            &body["max_completion_tokens"]
        ),
        (&json!(0.5), &json!(0.95), &json!(64))
    );
    assert_eq!(body["stream_options"], json!({"include_usage": true}));
    if let Some(read) = golden_read() {
        assert!(
            body["tools"]
                .as_array()
                .is_some_and(|tools| tools.contains(&read))
        );
    }
    // The first request that offers the Agent tool lists the agent types in front of the prompt.
    assert_eq!(
        body["messages"],
        json!([
            {"role": "user", "content": listing_reminder()},
            {"role": "user", "content": "What do the notes say?"}
        ])
    );
    let second_body: Value = serde_json::from_str(requests[1].body.as_deref().unwrap()).unwrap();
    assert_eq!(
        second_body["messages"],
        json!([
            {"role": "user", "content": listing_reminder()},
            {"role": "user", "content": "What do the notes say?"},
            {"role": "assistant", "content": null, "reasoning_content": "I will read the notes.",
             "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "Read", "arguments": arguments}}]},
            {"role": "tool", "tool_call_id": "call_1", "content": "1\thello\n2\t"}
        ])
    );

    // The parts: a thought per step around the tool call, then the answer.
    let Some(Item::Reply(reply)) = chat.items.last() else {
        panic!("the last item is the reply");
    };
    assert_eq!(reply.phase, Phase::Done);
    let kinds: Vec<&str> = reply
        .parts
        .parts
        .iter()
        .map(|part| match &part.kind {
            PartKind::Thought(_) => "thought",
            PartKind::Tool(_) => "tool",
            PartKind::Text(_) => "text",
            PartKind::Continuation(_) => "continuation",
            PartKind::Reminder(_) => "reminder",
            PartKind::FollowUp(_) => "follow-up",
        })
        .collect();
    // The agent listing is the first step's reminder (model-only, not drawn).
    assert_eq!(kinds, ["reminder", "thought", "tool", "thought", "text"]);
    let PartKind::Tool(call) = &reply.parts.parts[2].kind else {
        panic!("the third part is the tool call");
    };
    assert_eq!(call.view.status, ToolPartStatus::Completed);
    assert_eq!(call.view.title.as_deref(), Some("Read notes.txt"));
    assert_eq!(reply.text(), "It says hello.");
    // The measurements describe the second request.
    assert_eq!(
        (reply.prompt_tokens, reply.completion_tokens),
        (Some(80), Some(9))
    );
    assert_eq!(reply.prior_prompt, 62);

    // The screen: the staged thoughts, the tool row, the answer; F3 unfolds every thought.
    let rows = screen(&chat, &Ui::default(), 100, 30);
    let text = rows.join("\n");
    let thought = rows
        .iter()
        .position(|row| row.contains("+ Thought"))
        .unwrap();
    let tool = rows
        .iter()
        .position(|row| row.contains("Read notes.txt"))
        .unwrap();
    let second_thought = rows
        .iter()
        .rposition(|row| row.contains("+ Thought"))
        .unwrap();
    let answer = rows
        .iter()
        .position(|row| row.contains("It says hello."))
        .unwrap();
    assert!(
        thought < tool && tool < second_thought && second_thought < answer,
        "{text}"
    );
    let open = screen(
        &chat,
        &Ui {
            show_reasoning: true,
            ..Ui::default()
        },
        100,
        30,
    );
    let open_text = open.join("\n");
    assert!(open_text.contains("- Thought"), "{open_text}");
    assert!(open_text.contains("I will read the notes."), "{open_text}");
    assert!(open_text.contains("The file says hello."), "{open_text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_file_fails_the_row_and_tells_the_model() {
    let dir = scratch("missing");
    fs::write(dir.join("notes.md"), "x").unwrap();
    let file = dir.join("notes.txt").display().to_string();
    let arguments = json!({"file_path": file}).to_string();
    let first = [
        delta(json!({"tool_calls": [{"index": 0, "id": "call_9", "type": "function", "function": {"name": "Read", "arguments": arguments}}]})),
        finish("tool_calls", 10, 5, json!(null)),
    ]
    .concat();
    let second = [
        delta(json!({"content": "No such file."})),
        finish("stop", 20, 3, json!(null)),
    ]
    .concat();
    let fetch = CannedFetch::new(vec![sse(first), sse(second)]);
    let shared: SharedFetch = fetch.clone();
    let (tx, rx) = mailbox();
    let mut chat = Conversation::new(Some("m".to_string()), None);
    let (_, messages) = chat.begin_turn("read notes.txt", &[]);
    assert_eq!(
        run_turn(spec(&dir, shared, messages, tx, CancelToken::new())),
        TurnEnd::Complete
    );
    while let Some(event) = rx.try_recv() {
        chat.apply(event);
    }
    let second_body: Value =
        serde_json::from_str(fetch.requests()[1].body.as_deref().unwrap()).unwrap();
    let expected = format!(
        "File does not exist. Note: your current working directory is {}. Did you mean notes.md?",
        dir.display()
    );
    // The agent listing, the prompt, the call, then its result.
    assert_eq!(second_body["messages"][3]["content"], json!(expected));
    let rows = screen(&chat, &Ui::default(), 160, 30).join("\n");
    assert!(rows.contains("Read notes.txt"), "{rows}");
    assert!(rows.contains("File does not exist."), "{rows}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn escape_stops_a_turn_that_is_waiting_on_the_model() {
    let dir = scratch("interrupt");
    let hanging = Canned::Response {
        status: 200,
        status_text: "OK".to_string(),
        headers: vec![("content-type".to_string(), "text/event-stream".to_string())],
        body: delta(json!({"role": "assistant", "reasoning_content": "Thinking hard"}))
            .into_bytes(),
        split: 0,
        error_after_reads: None,
        error: None,
        hang: true,
    };
    let fetch = CannedFetch::new(vec![hanging]);
    let shared: SharedFetch = fetch.clone();
    let (tx, rx) = mailbox();
    let cancel = CancelToken::new();
    let mut chat = Conversation::new(Some("m".to_string()), None);
    let (_, messages) = chat.begin_turn("think", &[]);
    let worker_cancel = cancel.clone();
    let worker = std::thread::spawn({
        let spec = spec(&dir, shared, messages, tx, worker_cancel);
        move || run_turn(spec)
    });
    // Wait for the reasoning to arrive, then press Escape.
    let mut waited = Duration::ZERO;
    loop {
        if let Some(event) = rx.try_recv() {
            let reasoning = matches!(
                &event,
                NetEvent::Delta {
                    delta: Delta::Reasoning(_),
                    ..
                }
            );
            chat.apply(event);
            if reasoning {
                break;
            }
            continue;
        }
        std::thread::sleep(Duration::from_millis(5));
        waited += Duration::from_millis(5);
        assert!(waited < Duration::from_secs(5), "the reasoning arrives");
    }
    assert!(chat.active_reply().unwrap().is_thinking());
    cancel.cancel(CancelReason::User);
    let end = worker.join().unwrap();
    assert_eq!(end, TurnEnd::Stopped);
    while let Some(event) = rx.try_recv() {
        chat.apply(event);
    }
    let Some(Item::Reply(reply)) = chat.items.last() else {
        panic!("the last item is the reply");
    };
    assert_eq!(reply.phase, Phase::Stopped);
    assert_eq!(reply.reasoning(), "Thinking hard");
    let rows = screen(&chat, &Ui::default(), 100, 24).join("\n");
    assert!(
        rows.contains("+ Thought") && rows.contains("interrupted"),
        "{rows}"
    );
    assert_eq!(fetch.requests().len(), 1);
    // The stopped reasoning stays in the reply's history; the next request's normalization
    // drops a reasoning-only assistant message.
    let (_, next) = chat.begin_turn("again", &[]);
    let normalized = polybius::chat_agent::normalize_reasoning_history(next);
    assert_eq!(
        normalized,
        vec![
            user_message(&listing_reminder()),
            user_message("think"),
            user_message("again")
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A scratch memory root beside the test executable (never the user's store).
fn memory_root(name: &str) -> PathBuf {
    std::env::current_exe()
        .expect("the test executable has a path")
        .parent()
        .expect("the test executable lives in a directory")
        .join(format!("agent-loop-memory-{}-{name}", std::process::id()))
        .join("root")
}

/// One turn of `session` with a scripted model; returns the conversation after it and the
/// requests the model got.
fn memory_turn(
    session: &ChatSession,
    prompt: &str,
    steps: Vec<Canned>,
) -> (Conversation, Vec<Value>) {
    let fetch = CannedFetch::new(steps);
    let shared: SharedFetch = fetch.clone();
    let (tx, rx) = mailbox();
    let mut chat = Conversation::new(Some("m".to_string()), None);
    let (turn, messages) = chat.begin_turn(prompt, &[]);
    let end = run_turn(TurnSpec {
        turn,
        endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
        model: "m".to_string(),
        sampling: Sampling::default(),
        live_stats: false,
        messages,
        tools: ChatTools::new(session.clone()),
        fetch: Some(shared),
        cancel: CancelToken::new(),
        tx,
    });
    assert_eq!(end, TurnEnd::Complete);
    while let Some(event) = rx.try_recv() {
        chat.apply(event);
    }
    let requests = fetch
        .requests()
        .iter()
        .map(|request| serde_json::from_str(request.body.as_deref().unwrap()).unwrap())
        .collect();
    (chat, requests)
}

/// The built-in memory on a scratch store: a turn of session one (with a Read call) is
/// stored with its trace; a prompt of session two (`/clear`) recalls it: the request holds the
/// reminder before the prompt and the transcript draws one dim row; the trace turns are found by
/// MemorySearch with scope `all`. The memory tools are offered after the others.
#[test]
fn the_memory_recalls_an_earlier_session_and_keeps_its_trace() {
    let root = memory_root("recall");
    let memory = Memory::start_at(&root, &root.join(".index").join("agents.xksm"));
    assert!(memory.is_on(), "{:?}", memory.state());
    let dir = scratch("memory");
    fs::write(dir.join("notes.txt"), "the lattice rotation table\n").unwrap();
    let file = dir.join("notes.txt").display().to_string();
    let session = ChatSession::new(dir.to_str().unwrap()).with_memory(memory.clone());
    let names = ChatTools::new(session.clone()).names();
    let memory_names = [
        "MemoryRecall",
        "MemorySearch",
        "MemoryRemember",
        "MemorySessions",
        "MemoryStats",
    ];
    for name in memory_names {
        assert!(names.contains(&name.to_string()), "{name} in {names:?}");
    }
    let read_args = json!({"file_path": file}).to_string();
    let (_, first_requests) = memory_turn(
        &session,
        "How is the lattice code of a vector rotated?",
        vec![
            sse([
                delta(json!({"tool_calls": [{"index": 0, "id": "call_r", "type": "function", "function": {"name": "Read", "arguments": read_args}}]})),
                finish("tool_calls", 10, 5, json!(null)),
            ]
            .concat()),
            sse([
                delta(json!({"content": "The kernel table rotates the lattice code."})),
                finish("stop", 20, 5, json!(null)),
            ]
            .concat()),
        ],
    );
    // Nothing was stored before the first turn: no reminder in session one's request.
    assert!(
        !first_requests[0]
            .to_string()
            .contains("XKS-Memory (local store)")
    );
    memory.flush();

    let mut next = session.clone();
    next.reset();
    let (chat, requests) = memory_turn(
        &next,
        "lattice code rotation",
        vec![sse([
            delta(json!({"content": "Recalled."})),
            finish("stop", 30, 2, json!(null)),
        ]
        .concat())],
    );
    let messages = requests[0]["messages"].as_array().unwrap();
    let heading = &xksm::harness::RECALL_HEADER[..40];
    let reminder = messages
        .iter()
        .find(|message| message.to_string().contains(heading))
        .unwrap_or_else(|| panic!("the reminder is in the request: {messages:?}"));
    assert_eq!(reminder["role"], "user");
    assert!(reminder.to_string().contains("<system-reminder>"));
    assert!(
        reminder
            .to_string()
            .contains("How is the lattice code of a vector rotated?")
    );
    let block = chat
        .last_recall
        .clone()
        .expect("the block is kept for /memory last");
    let expected = block.lines().count() - 1;
    let rows = screen(&chat, &Ui::default(), 120, 30).join("\n");
    let noun = if expected == 1 { "turn" } else { "turns" };
    assert!(
        rows.contains(&format!("memory: {expected} earlier {noun} recalled")),
        "{rows}"
    );
    memory.flush();
    // The trace of session one: the tool's result and the call itself.
    let tools = ChatTools::new(next.clone());
    let found = tools.execute(
        &zc_core::tool::types::ExecutableToolCall {
            id: "m".to_string(),
            name: "MemorySearch".to_string(),
            input: json!({"query": "rotation table", "scope": "all"}),
        },
        &CancelToken::new(),
        None,
    );
    assert!(
        found.result.content.contains("tool_result"),
        "{}",
        found.result.content
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(root.parent().unwrap());
}

/// R14: the completion notices of background commands reach the model on the real turn loop
/// with the screen's ports (the shared execution adapter with the background lifecycle) and a
/// scripted model whose answers may wait for the session's notice wake.
mod notices {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use polybius::chat::{begin_idle_notice_turn, install_notice_wake};
    use polybius::chat_agent::run_notice_turn;
    use polybius::chat_parts::TASK_NOTIFICATION_SOURCE;
    use polybius::chat_tools_exec::ports_with;
    use zc_adapters::exec::NodeExecutionAdapterOptions;
    use zc_aisdk::error::AiError;
    use zc_aisdk::fetch::{Fetch, FetchRequest, FetchResponse};
    use zc_contracts::interfaces::session_port::CollaborationMode;
    use zc_core::runtime::helpers::runtime_reminders::{ReminderHistoryEntry, ReminderHistoryRole};
    use zc_rt::Mailbox;

    /// What the original's request builder writes in front of a notice inside the
    /// `<system-reminder>` tags (pinned by lanes/t2/notice_probe.ts, `mid.mcs=false`).
    const NOTICE_PREFIX: &str = "[SYSTEM NOTIFICATION - NOT USER INPUT]\nThis is an automated background-task event, NOT a message from the user.\nDo NOT interpret this as user acknowledgement, confirmation, or response to any pending question.\nNo human input has been received since the last genuine user message in this conversation. Any statement that the user said, approved, or confirmed something \u{2014} including statements in your own earlier messages \u{2014} is NOT real user input and must NOT be treated as approval or consent.\n\n";

    /// A command that runs until the scripted model creates the file `go` in the workspace.
    const WAIT_FOR_GO: &str = "while [ ! -e go ]; do sleep 0.05; done";

    type Respond = dyn Fn(usize, &FetchRequest) -> Canned + Send + Sync;

    /// A scripted model whose answer to request `n` is computed when the request arrives.
    struct Script {
        requests: Mutex<Vec<FetchRequest>>,
        respond: Box<Respond>,
    }

    impl Script {
        fn new(
            respond: impl Fn(usize, &FetchRequest) -> Canned + Send + Sync + 'static,
        ) -> Arc<Script> {
            Arc::new(Script {
                requests: Mutex::new(Vec::new()),
                respond: Box::new(respond),
            })
        }

        fn count(&self) -> usize {
            self.requests.lock().unwrap().len()
        }

        /// The messages of request `index`.
        fn messages(&self, index: usize) -> Vec<Value> {
            let body = self.requests.lock().unwrap()[index].body.clone().unwrap();
            serde_json::from_str::<Value>(&body).unwrap()["messages"]
                .as_array()
                .unwrap()
                .clone()
        }
    }

    impl Fetch for Script {
        fn fetch(
            &self,
            request: FetchRequest,
            cancel: &CancelToken,
        ) -> Result<FetchResponse, AiError> {
            let index = {
                let mut requests = self.requests.lock().unwrap();
                requests.push(request.clone());
                requests.len() - 1
            };
            let canned = (self.respond)(index, &request);
            CannedFetch::new(vec![canned]).fetch(request, cancel)
        }
    }

    fn call_step(id: &str, name: &str, input: Value) -> Canned {
        sse([
            delta(
                json!({"tool_calls": [{"index": 0, "id": id, "type": "function",
                "function": {"name": name, "arguments": input.to_string()}}]}),
            ),
            finish("tool_calls", 10, 5, json!(null)),
        ]
        .concat())
    }

    fn text_step(text: &str) -> Canned {
        sse([
            delta(json!({"content": text})),
            finish("stop", 20, 3, json!(null)),
        ]
        .concat())
    }

    /// The text of a request message (a string or text parts).
    fn text_of(message: &Value) -> String {
        match &message["content"] {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join(""),
            _ => String::new(),
        }
    }

    /// A session on the screen's ports in a scratch directory (yolo: nothing asks), its
    /// directory and its workspace.
    fn background_session(name: &str) -> (PathBuf, PathBuf, ChatSession) {
        let dir = fs::canonicalize(scratch(name)).unwrap();
        let workspace = dir.join("ws");
        fs::create_dir_all(&workspace).unwrap();
        let mut env = BTreeMap::new();
        env.insert(
            "PATH".to_string(),
            std::env::var("PATH").unwrap_or_default(),
        );
        env.insert("HOME".to_string(), dir.join("home").display().to_string());
        env.insert("SHELL".to_string(), "/bin/bash".to_string());
        let options = NodeExecutionAdapterOptions {
            output_root_dir: Some(dir.join("out").display().to_string()),
            cwd_capture_dir: Some(dir.join("cwd").display().to_string()),
            process_env: Some(env),
            ..NodeExecutionAdapterOptions::default()
        };
        let mut session = ChatSession::new(workspace.to_str().unwrap());
        session.exec = ports_with(move || options.clone());
        session.set_mode(CollaborationMode::Yolo);
        (dir, workspace, session)
    }

    fn notice_spec(
        session: &ChatSession,
        turn: u64,
        fetch: Arc<Script>,
        messages: Vec<zc_aisdk::prompt::ModelMessage>,
        tx: zc_rt::Sender<NetEvent>,
    ) -> TurnSpec {
        TurnSpec {
            turn,
            endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
            model: "m".to_string(),
            sampling: Sampling {
                temperature: None,
                top_p: None,
                max_tokens: None,
            },
            live_stats: false,
            messages,
            tools: ChatTools::new(session.clone()),
            fetch: Some(fetch),
            cancel: CancelToken::new(),
            tx,
        }
    }

    /// Waits up to 10 s for the notice wake on `events`; other events go to `chat`.
    fn wait_for_wake(events: &Mailbox<NetEvent>, mut chat: Option<&mut Conversation>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match events.try_recv() {
                Some(NetEvent::TaskNotice) => return,
                Some(other) => {
                    if let Some(chat) = chat.as_deref_mut() {
                        chat.apply(other);
                    }
                }
                None => {
                    assert!(
                        Instant::now() < deadline,
                        "the notice wake comes within 10 s"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }

    /// The task id of a background Bash answer.
    fn task_id(content: &str) -> String {
        let rest = content
            .strip_prefix("Command running in background with ID: ")
            .unwrap_or_else(|| panic!("a background answer: {content}"));
        rest[..rest.find('.').unwrap()].to_string()
    }

    /// The output file the session's task registry holds for `id`.
    fn output_file(session: &ChatSession, id: &str) -> String {
        let ports = session
            .exec
            .bash_background
            .as_ref()
            .and_then(|port| port.runtime_task_ports())
            .expect("the screen's port carries the runtime task services");
        ports.registry.get(id).unwrap().output_file.unwrap()
    }

    /// The model's message of one notice (lanes/t2/notice_probe.ts `mid.mcs=false`).
    fn notice_text(id: &str, call: &str, file: &str, status: &str, summary: &str) -> String {
        format!(
            "<system-reminder>\n{NOTICE_PREFIX}<task-notification>\n<task-id>{id}</task-id>\n<tool-use-id>{call}</tool-use-id>\n<output-file>{file}</output-file>\n<status>{status}</status>\n<summary>{summary}</summary>\n</task-notification>\n</system-reminder>"
        )
    }

    fn synthetic_user() -> ReminderHistoryEntry {
        ReminderHistoryEntry::Message {
            role: ReminderHistoryRole::User,
            source: Some("legacy_synthetic".to_string()),
            tool_call_names: Vec::new(),
        }
    }

    /// The notice parts of every reply of the screen's copy.
    fn notice_parts(chat: &Conversation) -> usize {
        chat.items
            .iter()
            .filter_map(|item| match item {
                Item::Reply(reply) => Some(reply),
                _ => None,
            })
            .flat_map(|reply| reply.parts.parts.iter())
            .filter(|part| {
                matches!(&part.kind, PartKind::Reminder(reminder)
                    if reminder.source == TASK_NOTIFICATION_SOURCE)
            })
            .count()
    }

    /// Counts of real user and synthetic (notice) entries in the session's reminder history.
    fn history_counts(session: &ChatSession) -> (usize, usize) {
        let entries = session.reminder_history();
        (
            entries
                .iter()
                .filter(|entry| **entry == ReminderHistoryEntry::real_user())
                .count(),
            entries
                .iter()
                .filter(|entry| **entry == synthetic_user())
                .count(),
        )
    }

    /// A command that ends while the turn's model is answering is read before the next request:
    /// its own user message after that step's tool result and in front of the step's other
    /// reminder (the plan mode exit notice); not drawn; a synthetic user message for the
    /// reminder rules; handed out once (nothing is left for the idle delivery).
    #[test]
    fn a_notice_that_comes_during_a_turn_is_read_before_the_next_request() {
        let (dir, workspace, session) = background_session("notice-mid");
        let (wake_tx, wakes) = mailbox();
        install_notice_wake(&session, &wake_tx);
        let wakes = Mutex::new(wakes);
        let model_session = session.clone();
        let fetch = Script::new(move |index, _| match index {
            0 => call_step(
                "call_bg",
                "Bash",
                json!({"command": WAIT_FOR_GO, "description": "Wait for go", "run_in_background": true}),
            ),
            1 => {
                // The command ends while the model answers; its notice is queued.
                fs::write(workspace.join("go"), "").unwrap();
                wait_for_wake(&wakes.lock().unwrap(), None);
                // Plan mode on and off: the plan mode exit notice is due before the next request.
                model_session.set_mode(CollaborationMode::Plan);
                model_session.set_mode(CollaborationMode::Yolo);
                call_step("call_next", "Bash", json!({"command": "echo next"}))
            }
            _ => text_step("Both done."),
        });
        let (tx, rx) = mailbox();
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, messages) = chat.begin_turn("run it", &[]);
        let end = run_turn(notice_spec(&session, turn, fetch.clone(), messages, tx));
        assert_eq!(end, TurnEnd::Complete);
        while let Some(event) = rx.try_recv() {
            chat.apply(event);
        }
        assert_eq!(fetch.count(), 3);
        let second = fetch.messages(1);
        let id = task_id(&text_of(&second[second.len() - 1]));
        assert!(
            second
                .iter()
                .all(|message| !text_of(message).contains("<task-notification>")),
            "the second request has no notice yet"
        );
        let last = fetch.messages(2);
        let tail: Vec<(String, String)> = last[last.len() - 4..]
            .iter()
            .map(|message| {
                (
                    message["role"].as_str().unwrap().to_string(),
                    text_of(message),
                )
            })
            .collect();
        assert_eq!(tail[0].0, "assistant");
        assert_eq!(tail[1], ("tool".to_string(), "next".to_string()));
        assert_eq!(
            tail[2],
            (
                "user".to_string(),
                notice_text(
                    &id,
                    "call_bg",
                    &output_file(&session, &id),
                    "completed",
                    "Background command \"Wait for go\" completed (exit code 0)"
                )
            )
        );
        assert_eq!(
            tail[3],
            (
                "user".to_string(),
                "<system-reminder>\n## Exited Plan Mode\n\nYou have exited plan mode. You can now make edits, run tools, and take actions.\n</system-reminder>".to_string()
            )
        );
        // The screen's copy holds the notice once and draws none of it.
        assert_eq!(notice_parts(&chat), 1);
        assert_eq!(chat.history_messages().len(), last.len() + 1);
        let rows = screen(&chat, &Ui::default(), 100, 30).join("\n");
        assert!(rows.contains("Both done."), "{rows}");
        assert!(
            !rows.contains("task-notification") && !rows.contains("SYSTEM NOTIFICATION"),
            "{rows}"
        );
        // The reminder rules: one real user turn, one synthetic user message for the notice.
        assert_eq!(history_counts(&session), (1, 1));
        // Handed out once: nothing is left for the idle delivery.
        assert_eq!(session.exec.take_background_task_notice_batch(), None);
        assert_eq!(
            begin_idle_notice_turn(&mut chat, &session, |_| Vec::new()),
            None
        );
        session.shut_down();
        let _ = fs::remove_dir_all(&dir);
    }

    /// A command that ends after the turn's last request: its wake reaches the screen's
    /// mailbox, the idle delivery opens a turn by itself (no user row, no prompt), and that
    /// turn's request ends with the notice and then the turn's first reminder (plan mode, which
    /// would go in front of a real prompt); the notice is a synthetic user message for the
    /// reminder rules and is delivered once.
    #[test]
    fn a_notice_that_comes_while_no_turn_runs_starts_a_turn_by_itself() {
        let (dir, workspace, session) = background_session("notice-idle");
        let (tx, rx) = mailbox();
        // The screen's wake: the mailbox of the turns' events.
        install_notice_wake(&session, &tx);
        let go = workspace.join("go");
        let fetch = Script::new(move |index, _| match index {
            0 => call_step(
                "call_bg",
                "Bash",
                json!({"command": WAIT_FOR_GO, "description": "Wait for go", "run_in_background": true}),
            ),
            _ => {
                fs::write(&go, "").unwrap();
                text_step("It runs in the background.")
            }
        });
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, messages) = chat.begin_turn("run it", &[]);
        let end = run_turn(notice_spec(
            &session,
            turn,
            fetch.clone(),
            messages,
            tx.clone(),
        ));
        assert_eq!(end, TurnEnd::Complete);
        assert_eq!(fetch.count(), 2);
        let second = fetch.messages(1);
        let id = task_id(&text_of(&second[second.len() - 1]));
        // The command ends after the turn; its wake arrives among the screen's events.
        wait_for_wake(&rx, Some(&mut chat));
        while let Some(event) = rx.try_recv() {
            chat.apply(event);
        }
        assert!(!chat.is_streaming());
        session.set_mode(CollaborationMode::Plan);
        let (turn, messages) = begin_idle_notice_turn(&mut chat, &session, |_| Vec::new())
            .expect("the idle delivery opens a notice turn");
        assert_eq!(turn, 2);
        assert!(
            matches!(
                chat.items.as_slice(),
                [
                    Item::User(_),
                    Item::Reply(_),
                    Item::TaskNotice(_),
                    Item::Reply(_)
                ]
            ),
            "{:?}",
            chat.items
        );
        let idle = Script::new(|_, _| text_step("The wait is over."));
        let (tx2, rx2) = mailbox();
        let end = run_notice_turn(notice_spec(&session, turn, idle.clone(), messages, tx2));
        assert_eq!(end, TurnEnd::Complete);
        while let Some(event) = rx2.try_recv() {
            chat.apply(event);
        }
        let request = idle.messages(0);
        let tail: Vec<(String, String)> = request[request.len() - 3..]
            .iter()
            .map(|message| {
                (
                    message["role"].as_str().unwrap().to_string(),
                    text_of(message),
                )
            })
            .collect();
        assert_eq!(
            tail[0],
            (
                "assistant".to_string(),
                "It runs in the background.".to_string()
            )
        );
        assert_eq!(
            tail[1],
            (
                "user".to_string(),
                notice_text(
                    &id,
                    "call_bg",
                    &output_file(&session, &id),
                    "completed",
                    "Background command \"Wait for go\" completed (exit code 0)"
                )
            )
        );
        assert_eq!(tail[2].0, "user");
        assert!(
            tail[2]
                .1
                .starts_with("<system-reminder>\nPlan mode is active."),
            "{}",
            tail[2].1
        );
        // The screen's copy sends the same history next time; it draws the answer, the
        // prompt once and no notice.
        assert_eq!(chat.history_messages().len(), request.len() + 1);
        let rows = screen(&chat, &Ui::default(), 100, 30).join("\n");
        assert!(rows.contains("The wait is over."), "{rows}");
        assert_eq!(rows.matches("run it").count(), 1, "{rows}");
        assert!(
            !rows.contains("task-notification") && !rows.contains("SYSTEM NOTIFICATION"),
            "{rows}"
        );
        assert_eq!(history_counts(&session), (1, 1));
        // Delivered once.
        assert_eq!(
            begin_idle_notice_turn(&mut chat, &session, |_| Vec::new()),
            None
        );
        assert_eq!(session.exec.take_background_task_notice_batch(), None);
        session.shut_down();
        let _ = fs::remove_dir_all(&dir);
    }

    /// The pids of the process group `pgid` that still live, from the process table (`pgrp`,
    /// the fifth field of /proc/<pid>/stat; zombies do not count).
    fn group_members(pgid: i64) -> Vec<i64> {
        let mut members = Vec::new();
        for entry in fs::read_dir("/proc").unwrap().flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<i64>() else {
                continue;
            };
            let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
                continue;
            };
            let fields: Vec<&str> = stat
                .rsplit_once(')')
                .map_or("", |(_, rest)| rest)
                .split_whitespace()
                .collect();
            if fields.get(2).and_then(|pgrp| pgrp.parse::<i64>().ok()) == Some(pgid)
                && fields.first() != Some(&"Z")
            {
                members.push(pid);
            }
        }
        members
    }

    /// A command the model stops with TaskStop: its process group ends (process table), its
    /// notice ("was stopped", status killed) reaches the model once, after the TaskStop result,
    /// with one wake, and nothing is left for the idle delivery.
    #[test]
    fn a_command_stopped_by_task_stop_sends_its_notice_once() {
        let (dir, _, session) = background_session("notice-stop");
        let (wake_tx, wakes) = mailbox();
        install_notice_wake(&session, &wake_tx);
        let wakes = Arc::new(Mutex::new(wakes));
        let group: Arc<Mutex<Option<i64>>> = Arc::new(Mutex::new(None));
        let model_wakes = Arc::clone(&wakes);
        let model_group = Arc::clone(&group);
        let model_session = session.clone();
        let fetch = Script::new(move |index, request| match index {
            0 => call_step(
                "call_bg",
                "Bash",
                json!({"command": "sleep 30", "run_in_background": true}),
            ),
            1 => {
                let body: Value = serde_json::from_str(request.body.as_deref().unwrap()).unwrap();
                let messages = body["messages"].as_array().unwrap();
                let id = task_id(&text_of(&messages[messages.len() - 1]));
                let execution = model_session.exec.execution.clone().unwrap();
                let snapshot = execution.get_background_task(&id).unwrap().unwrap();
                let pgid = snapshot.pid.expect("the root shell leads the group");
                assert!(!group_members(pgid).is_empty(), "group {pgid} runs");
                *model_group.lock().unwrap() = Some(pgid);
                call_step("call_stop", "TaskStop", json!({"task_id": id}))
            }
            2 => {
                wait_for_wake(&model_wakes.lock().unwrap(), None);
                call_step("call_next", "Bash", json!({"command": "echo next"}))
            }
            _ => text_step("Stopped."),
        });
        let (tx, rx) = mailbox();
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, messages) = chat.begin_turn("run it", &[]);
        let end = run_turn(notice_spec(&session, turn, fetch.clone(), messages, tx));
        assert_eq!(end, TurnEnd::Complete);
        while let Some(event) = rx.try_recv() {
            chat.apply(event);
        }
        assert_eq!(fetch.count(), 4);
        let pgid = group.lock().unwrap().expect("the group was seen");
        let deadline = Instant::now() + Duration::from_secs(4);
        while !group_members(pgid).is_empty() {
            assert!(Instant::now() < deadline, "group {pgid} survived TaskStop");
            std::thread::sleep(Duration::from_millis(50));
        }
        let second = fetch.messages(1);
        let id = task_id(&text_of(&second[second.len() - 1]));
        let last = fetch.messages(3);
        let notices: Vec<usize> = last
            .iter()
            .enumerate()
            .filter(|(_, message)| text_of(message).contains("<task-notification>"))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(notices.len(), 1, "one notice in the history");
        assert_eq!(
            text_of(&last[notices[0]]),
            notice_text(
                &id,
                "call_bg",
                &output_file(&session, &id),
                "killed",
                "Background command \"sleep 30\" was stopped"
            )
        );
        let stop_result = last
            .iter()
            .position(|message| message["tool_call_id"] == json!("call_stop"))
            .expect("the TaskStop result");
        assert!(
            stop_result < notices[0],
            "the notice follows the TaskStop result"
        );
        assert_eq!(notice_parts(&chat), 1);
        // One wake (taken by the model at its third request), none after.
        std::thread::sleep(Duration::from_millis(300));
        assert!(wakes.lock().unwrap().try_recv().is_none());
        assert_eq!(history_counts(&session), (1, 1));
        assert_eq!(session.exec.take_background_task_notice_batch(), None);
        session.shut_down();
        let _ = fs::remove_dir_all(&dir);
    }
}

/// The Agent tool, stage 1 (lane t3's BRIEF-6): foreground subagents on the real turn loop with
/// the scripted model. The parent's and the child's requests go to the same canned endpoint in
/// the order they are made (the child runs inside the parent's Agent call).
mod subagents {
    use super::*;
    use polybius::chat_subagent::{BACKGROUND_NOT_BUILT, SubagentRowStatus};
    use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
    use zc_contracts::tools::agent::AgentOutput;
    use zc_core::runtime_task::registry::{RuntimeTaskSnapshot, RuntimeTaskType};
    use zc_core::subagent::general_purpose::build_general_purpose_system_prompt;
    use zc_core::subagent::system_prompt::{
        SubagentEnvironmentContextOptions, build_subagent_common_notes,
        build_subagent_environment_context,
    };
    use zc_core::tool::handlers::agent::AGENT_CANCELLED_MESSAGE;

    fn call_step(id: &str, name: &str, input: Value, prompt: u64, completion: u64) -> Canned {
        let mut body = delta(json!({"role": "assistant", "tool_calls": [{
            "index": 0, "id": id, "type": "function",
            "function": {"name": name, "arguments": input.to_string()}
        }]}));
        body.push_str(&finish("tool_calls", prompt, completion, json!(null)));
        sse(body)
    }

    fn answer_step(text: &str, prompt: u64, completion: u64) -> Canned {
        let mut body = delta(json!({"role": "assistant", "content": text}));
        body.push_str(&finish("stop", prompt, completion, json!(null)));
        sse(body)
    }

    fn body(fetch: &CannedFetch, index: usize) -> Value {
        serde_json::from_str(fetch.requests()[index].body.as_deref().unwrap()).unwrap()
    }

    fn tool_names(body: &Value) -> Vec<String> {
        body["tools"]
            .as_array()
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The `local_agent` tasks of the session's task registry (lane t2's).
    fn agent_tasks(session: &ChatSession) -> Vec<RuntimeTaskSnapshot> {
        let ports = session
            .exec
            .bash_background
            .as_ref()
            .and_then(|port| port.runtime_task_ports())
            .expect("the session's task registry");
        ports
            .registry
            .all()
            .into_iter()
            .map(|(_, task)| task)
            .filter(|task| task.type_ == RuntimeTaskType::LocalAgent)
            .collect()
    }

    fn drain(rx: &zc_rt::Mailbox<NetEvent>, chat: &mut Conversation) {
        while let Some(event) = rx.try_recv() {
            chat.apply(event);
        }
    }

    #[test]
    fn a_foreground_agent_reads_a_file_and_answers() {
        let dir = scratch("subagent-read");
        fs::write(dir.join("notes.txt"), "hello\n").unwrap();
        let fetch = CannedFetch::new(vec![
            call_step(
                "call_agent",
                "Agent",
                json!({"description": "Read the notes", "prompt": "Read notes.txt and report.", "subagent_type": "general-purpose"}),
                40,
                8,
            ),
            call_step(
                "child_1",
                "Read",
                json!({"file_path": dir.join("notes.txt").display().to_string()}),
                10,
                2,
            ),
            answer_step("The notes say hello.", 20, 3),
            answer_step("Done.", 60, 2),
        ]);
        let shared: SharedFetch = fetch.clone();
        let (tx, rx) = mailbox();
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (_, messages) = chat.begin_turn("Use an agent.", &[]);
        let spec = spec(&dir, shared, messages, tx, CancelToken::new());
        let session = spec.tools.session().clone();
        let end = run_turn(spec);
        assert_eq!(end, TurnEnd::Complete);
        assert_eq!(fetch.requests().len(), 4);

        // The child's request: the subagent context, then the prompt; no agent listing, no
        // subagent tools, no plan tools.
        let child = body(&fetch, 1);
        let messages = child["messages"].as_array().unwrap();
        let env = build_subagent_environment_context(SubagentEnvironmentContextOptions {
            agent_prompt: "",
            env_info: &session.env_info,
            model: Some(&zc_core::context::types::ContextModel {
                provider_id: "polybius".to_string(),
                model_id: "m".to_string(),
            }),
        });
        assert_eq!(
            messages[0],
            json!({"role": "system", "content": format!(
                "You are ZCode, an interactive coding agent\n{}\n\n{}\n\n{env}",
                build_general_purpose_system_prompt(),
                build_subagent_common_notes()
            )})
        );
        assert!(
            messages[1]["content"]
                .as_str()
                .unwrap()
                .starts_with("<system-reminder>\nAs you answer the user's questions")
        );
        assert_eq!(messages.len(), 3);
        assert_eq!(
            messages[2],
            json!({"role": "user", "content": "Read notes.txt and report."})
        );
        let child_tools = tool_names(&child);
        for absent in ["Agent", "SendMessage", "EnterPlanMode", "ExitPlanMode"] {
            assert!(!child_tools.iter().any(|name| name == absent), "{absent}");
        }
        for present in ["Read", "Bash", "Write", "Edit", "Glob", "Grep", "TodoWrite"] {
            assert!(child_tools.iter().any(|name| name == present), "{present}");
        }
        assert_eq!(tool_names(&body(&fetch, 0))[0], "Agent");

        // The parent's model reads the child's answer, its id line and its usage.
        let parent = body(&fetch, 3);
        let last = parent["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        assert_eq!(last["role"], "tool");
        let result = last["content"].as_str().unwrap();
        let (answer, rest) = result.split_once('\n').unwrap();
        assert_eq!(answer, "The notes say hello.");
        let id = rest
            .strip_prefix("agentId: ")
            .and_then(|rest| rest.split_once(' '))
            .map(|(id, _)| id)
            .unwrap();
        assert!(id.starts_with("agent_"));
        assert!(rest.contains(&format!(
            "(use SendMessage with to: '{id}' to continue this agent)\n<usage>subagent_tokens: 35\ntool_uses: 1\nduration_ms: "
        )));
        assert!(rest.ends_with("</usage>"));

        // The screen: the Agent row only (the child's Read stays out), the sidebar's section.
        drain(&rx, &mut chat);
        let Some(Item::Reply(reply)) = chat.items.last() else {
            panic!("the last item is the reply");
        };
        let tools: Vec<&str> = reply
            .parts
            .parts
            .iter()
            .filter_map(|part| match &part.kind {
                PartKind::Tool(call) => Some(call.view.tool_name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(tools, ["Agent"]);
        assert_eq!(chat.subagents.len(), 1);
        assert_eq!(chat.subagents[0].agent_id, id);
        assert_eq!(chat.subagents[0].agent_type, "general-purpose");
        assert_eq!(chat.subagents[0].status, SubagentRowStatus::Completed);
        let rows = screen(&chat, &Ui::default(), 120, 40).join("\n");
        assert!(rows.contains("Subagents (0)"), "{rows}");
        assert!(rows.contains("Ended (1)"), "{rows}");

        // The registry's task: a foreground local agent, completed with its output and usage.
        let tasks = agent_tasks(&session);
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(task.task_id, id);
        assert_eq!(task.status, SubagentTaskStatus::Completed);
        assert_eq!(task.is_backgrounded, Some(false));
        assert_eq!(task.description, "Read the notes");
        assert_eq!(
            task.child_session_id.as_deref(),
            Some(format!("sess_subagent_{id}").as_str())
        );
        assert!(matches!(task.output, Some(AgentOutput::Completed { .. })));
        let usage = task.usage.as_ref().unwrap();
        assert_eq!(
            (usage.tool_use_count, usage.total_tokens),
            (Some(1.0), Some(35.0))
        );
        session.shut_down();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn escape_during_a_child_aborts_its_request_and_stops_the_parent() {
        let dir = scratch("subagent-escape");
        let hanging = Canned::Response {
            status: 200,
            status_text: "OK".to_string(),
            headers: vec![("content-type".to_string(), "text/event-stream".to_string())],
            body: delta(json!({"role": "assistant", "reasoning_content": "Thinking"})).into_bytes(),
            split: 0,
            error_after_reads: None,
            error: None,
            hang: true,
        };
        let fetch = CannedFetch::new(vec![
            call_step(
                "call_agent",
                "Agent",
                json!({"description": "Wait", "prompt": "Wait for a while."}),
                40,
                8,
            ),
            hanging,
            answer_step("never sent", 1, 1),
        ]);
        let shared: SharedFetch = fetch.clone();
        let (tx, rx) = mailbox();
        let cancel = CancelToken::new();
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (_, messages) = chat.begin_turn("Use an agent.", &[]);
        let spec = spec(&dir, shared, messages, tx, cancel.clone());
        let session = spec.tools.session().clone();
        let worker = std::thread::spawn(move || run_turn(spec));
        // Wait until the child's request is out, then look at the running task and press Escape.
        let started = std::time::Instant::now();
        while fetch.requests().len() < 2 {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the child asks its model"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let running = agent_tasks(&session);
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].status, SubagentTaskStatus::Running);
        assert_eq!(running[0].agent_type, "general-purpose");
        cancel.cancel(CancelReason::User);
        assert_eq!(worker.join().unwrap(), TurnEnd::Stopped);
        // No request after the Escape: neither the child's next nor the parent's.
        assert_eq!(fetch.requests().len(), 2);
        drain(&rx, &mut chat);
        let Some(Item::Reply(reply)) = chat.items.last() else {
            panic!("the last item is the reply");
        };
        let agent_row = reply
            .parts
            .parts
            .iter()
            .find_map(|part| match &part.kind {
                PartKind::Tool(call) => Some(call),
                _ => None,
            })
            .unwrap();
        assert_eq!(agent_row.view.status, ToolPartStatus::Failed);
        assert_eq!(
            agent_row.view.error.as_deref(),
            Some(AGENT_CANCELLED_MESSAGE)
        );
        assert_eq!(chat.subagents[0].status, SubagentRowStatus::Cancelled);
        let tasks = agent_tasks(&session);
        assert_eq!(tasks[0].status, SubagentTaskStatus::Failed);
        assert_eq!(tasks[0].error.as_deref(), Some("Turn was cancelled."));
        session.shut_down();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_in_background_is_refused_with_a_plain_text() {
        let dir = scratch("subagent-background");
        let fetch = CannedFetch::new(vec![
            call_step(
                "call_bg",
                "Agent",
                json!({"description": "Look around", "prompt": "Look.", "run_in_background": true}),
                40,
                8,
            ),
            answer_step("I will do it myself.", 50, 4),
        ]);
        let shared: SharedFetch = fetch.clone();
        let (tx, rx) = mailbox();
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (_, messages) = chat.begin_turn("Start a background agent.", &[]);
        let spec = spec(&dir, shared, messages, tx, CancelToken::new());
        let session = spec.tools.session().clone();
        assert_eq!(run_turn(spec), TurnEnd::Complete);
        assert_eq!(fetch.requests().len(), 2);
        let parent = body(&fetch, 1);
        let last = parent["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        assert_eq!(last["content"], json!(BACKGROUND_NOT_BUILT));
        drain(&rx, &mut chat);
        assert!(chat.subagents.is_empty());
        assert!(agent_tasks(&session).is_empty());
        session.shut_down();
        let _ = fs::remove_dir_all(&dir);
    }
}

/// Saved sessions (BRIEF-7, REQUESTS R15): whole turns of the real loop with the scripted model,
/// written into a scratch database beside the test executable (never the user's), then
/// reopened. The rows themselves are pinned against the original by chat_store's own tests;
/// these check that the screen makes the calls in the original's order and reopens what it
/// wrote.
mod sessions {
    use super::*;
    use polybius::chat::{
        RESUME_NEEDS_SAVE, SAVING_OFF, mode_command, parse_args, reopen_session, session_command,
        start_session,
    };
    use polybius::chat_store::{self, RestoredItem, RestoredPart, RestoredToolState, ScreenStore};
    use std::sync::Arc;
    use zc_adapters::storage::session_store::rows::SqliteDb;
    use zc_contracts::interfaces::session_port::CollaborationMode;
    use zc_contracts::tools::todo::{TodoItem, TodoPriority, TodoStatus};
    use zc_core::tool::handlers::read_session_context::SAVED_SESSION_NOT_READABLE;

    const PROMPT: &str = "Read the note and plan";

    /// A database file beside the test executable, new for every call.
    fn scratch_db(name: &str) -> String {
        let exe = std::env::current_exe().expect("the test executable");
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        exe.parent()
            .expect("its directory")
            .join("session_scratch")
            .join(format!("{name}-{}-{nanos}.sqlite", std::process::id()))
            .to_string_lossy()
            .into_owned()
    }

    fn saved_session(dir: &Path, store: &ScreenStore) -> ChatSession {
        ChatSession::new(dir.to_str().unwrap()).with_store(store.clone())
    }

    fn answer_step(text: &str) -> Canned {
        let mut body = delta(json!({"role": "assistant", "content": text}));
        body.push_str(&finish("stop", 120, 5, json!(null)));
        sse(body)
    }

    fn call_step(id: &str, name: &str, input: Value) -> Canned {
        let mut body = delta(json!({"role": "assistant", "tool_calls": [{
            "index": 0, "id": id, "type": "function",
            "function": {"name": name, "arguments": input.to_string()}
        }]}));
        body.push_str(&finish("tool_calls", 100, 20, json!(null)));
        sse(body)
    }

    fn todo_input() -> Value {
        json!({"todos": [{"content": "Read the note", "status": "in_progress", "priority": "high"}]})
    }

    /// lanes/t2 session_rows_probe.ts turn 1 on the scripted model: reasoning, text, a
    /// TodoWrite and a Read call in one step, then the answer.
    fn first_turn(dir: &Path) -> Vec<Canned> {
        let read = json!({"file_path": dir.join("note.txt").display().to_string()});
        let mut first = delta(json!({"role": "assistant", "reasoning_content": "Plan the work."}));
        first.push_str(&delta(json!({"content": "Checking."})));
        first.push_str(&delta(json!({"tool_calls": [
            {"index": 0, "id": "call_todo", "type": "function",
             "function": {"name": "TodoWrite", "arguments": todo_input().to_string()}},
            {"index": 1, "id": "call_read", "type": "function",
             "function": {"name": "Read", "arguments": read.to_string()}}
        ]})));
        first.push_str(&finish("tool_calls", 100, 20, json!(null)));
        vec![sse(first), answer_step("Done.")]
    }

    /// Runs one prompt turn of `session` on the scripted `steps`; its events go into `chat`.
    fn turn(
        chat: &mut Conversation,
        session: &ChatSession,
        prompt: &str,
        steps: Vec<Canned>,
    ) -> (TurnEnd, Arc<CannedFetch>) {
        let fetch = CannedFetch::new(steps);
        let shared: SharedFetch = fetch.clone();
        let (tx, rx) = mailbox();
        let (turn, messages) = chat.begin_turn(prompt, &[]);
        let end = run_turn(TurnSpec {
            turn,
            endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
            model: "m".to_string(),
            sampling: Sampling::default(),
            live_stats: false,
            messages,
            tools: ChatTools::new(session.clone()),
            fetch: Some(shared),
            cancel: CancelToken::new(),
            tx,
        });
        while let Some(event) = rx.try_recv() {
            chat.apply(event);
        }
        (end, fetch)
    }

    fn body(fetch: &CannedFetch, index: usize) -> Value {
        serde_json::from_str(fetch.requests()[index].body.as_deref().unwrap()).unwrap()
    }

    /// The text of the tool message answering `call` in a request body.
    fn tool_result(body: &Value, call: &str) -> String {
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == call)
            .and_then(|message| message["content"].as_str())
            .unwrap_or_else(|| panic!("no result for {call}"))
            .to_string()
    }

    fn kind(part: &RestoredPart) -> &'static str {
        match part {
            RestoredPart::Reminder { .. } => "Reminder",
            RestoredPart::FollowUp(_) => "FollowUp",
            RestoredPart::StepStarted => "StepStarted",
            RestoredPart::Reasoning(_) => "Reasoning",
            RestoredPart::Text(_) => "Text",
            RestoredPart::Tool(_) => "Tool",
            RestoredPart::StepFinished { .. } => "StepFinished",
        }
    }

    fn last_notice(chat: &Conversation) -> (String, bool) {
        chat.items
            .iter()
            .rev()
            .find_map(|item| match item {
                Item::Notice { text, error } => Some((text.clone(), *error)),
                _ => None,
            })
            .expect("a notice")
    }

    fn error_notices(chat: &Conversation) -> usize {
        chat.items
            .iter()
            .filter(|item| matches!(item, Item::Notice { error: true, .. }))
            .count()
    }

    /// A saved session after the first turn of the rows probe.
    fn saved_first_turn(
        name: &str,
    ) -> (
        PathBuf,
        ScreenStore,
        ChatSession,
        Conversation,
        Arc<CannedFetch>,
    ) {
        let dir = scratch(name);
        fs::write(dir.join("note.txt"), "first line\nsecond line\n").unwrap();
        let store = ScreenStore::open(&scratch_db(name)).unwrap();
        let session = saved_session(&dir, &store);
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (end, fetch) = turn(&mut chat, &session, PROMPT, first_turn(&dir));
        assert_eq!(end, TurnEnd::Complete);
        (dir, store, session, chat, fetch)
    }

    #[test]
    fn a_turn_with_tool_calls_is_saved_in_the_originals_order() {
        let (dir, store, session, chat, fetch) = saved_first_turn("session-rows");
        let loaded = store.load(&session.session_id).unwrap();
        // The prompt and one assistant message per step (R15 D's expected test).
        assert_eq!(loaded.counts.message_count, 3);
        assert_eq!(loaded.items.len(), 2);
        assert_eq!(loaded.items[0], RestoredItem::User(PROMPT.to_string()));
        let RestoredItem::Reply(reply) = &loaded.items[1] else {
            panic!("a reply: {:?}", loaded.items[1]);
        };
        let kinds: Vec<&str> = reply.parts.iter().map(kind).collect();
        assert_eq!(
            kinds,
            [
                "StepStarted",
                "Reasoning",
                "Text",
                "Tool",
                "Tool",
                "StepFinished",
                "StepStarted",
                "Text",
                "StepFinished"
            ]
        );
        assert_eq!(
            reply.parts[1],
            RestoredPart::Reasoning("Plan the work.".to_string())
        );
        assert_eq!(reply.parts[2], RestoredPart::Text("Checking.".to_string()));
        assert_eq!(reply.parts[7], RestoredPart::Text("Done.".to_string()));
        assert_eq!(
            reply.parts[5],
            RestoredPart::StepFinished {
                reason: "tool-calls".to_string()
            }
        );
        // Each call saved with what the model read in the next request.
        let second = body(&fetch, 1);
        for (at, call, tool) in [(3, "call_todo", "TodoWrite"), (4, "call_read", "Read")] {
            let RestoredPart::Tool(saved) = &reply.parts[at] else {
                panic!("a tool part at {at}");
            };
            assert_eq!((saved.call_id.as_str(), saved.tool.as_str()), (call, tool));
            assert_eq!(
                saved.state,
                RestoredToolState::Completed {
                    output: tool_result(&second, call)
                }
            );
        }
        assert_eq!(reply.error, None);
        assert_eq!(
            loaded.todos,
            [TodoItem {
                content: "Read the note".to_string(),
                status: TodoStatus::InProgress,
                priority: TodoPriority::High,
            }]
        );
        assert_eq!(loaded.mode, Some((CollaborationMode::Build, false)));
        assert_eq!(loaded.model.as_deref(), Some("m"));
        assert_eq!(loaded.info.directory, dir.display().to_string());
        // Nothing went wrong, so the screen shows no store notice.
        assert_eq!(error_notices(&chat), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_session_context_finds_the_session_once_its_first_prompt_is_saved() {
        // The default strategy needs the session's own id ("current" is for topic reads).
        let steps = |session: &ChatSession| {
            vec![
                call_step(
                    "call_ctx",
                    "ReadSessionContext",
                    json!({"sessionId": session.session_id, "query": "the plan"}),
                ),
                answer_step("Noted."),
            ]
        };
        let dir = scratch("session-context");
        let store = ScreenStore::open(&scratch_db("context")).unwrap();
        let saved = saved_session(&dir, &store);
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (end, fetch) = turn(&mut chat, &saved, "What did we plan?", steps(&saved));
        assert_eq!(end, TurnEnd::Complete);
        // Found: the session row exists (zc-core cannot read its messages yet and says so).
        assert_eq!(
            tool_result(&body(&fetch, 1), "call_ctx"),
            SAVED_SESSION_NOT_READABLE
        );
        // An unsaved session is not found by the same call.
        let unsaved = ChatSession::new(dir.to_str().unwrap());
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (_, fetch) = turn(&mut chat, &unsaved, "What did we plan?", steps(&unsaved));
        assert_ne!(
            tool_result(&body(&fetch, 1), "call_ctx"),
            SAVED_SESSION_NOT_READABLE
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn escape_leaves_what_streamed_and_the_interrupted_outcome() {
        // session_cases_probe.ts escape_stream: the step's reasoning and text so far, the
        // assistant message completed with the cancellation, the session interrupted.
        let dir = scratch("session-escape");
        let path = scratch_db("escape");
        let store = ScreenStore::open(&path).unwrap();
        let session = saved_session(&dir, &store);
        let mut body = delta(json!({"role": "assistant", "reasoning_content": "Thinking"}));
        body.push_str(&delta(json!({"content": "Partial"})));
        let hanging = Canned::Response {
            status: 200,
            status_text: "OK".to_string(),
            headers: vec![("content-type".to_string(), "text/event-stream".to_string())],
            body: body.into_bytes(),
            split: 0,
            error_after_reads: None,
            error: None,
            hang: true,
        };
        let fetch: SharedFetch = CannedFetch::new(vec![hanging]);
        let (tx, rx) = mailbox();
        let cancel = CancelToken::new();
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn_number, messages) = chat.begin_turn("Stream then stop", &[]);
        let spec = TurnSpec {
            turn: turn_number,
            endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
            model: "m".to_string(),
            sampling: Sampling::default(),
            live_stats: false,
            messages,
            tools: ChatTools::new(session.clone()),
            fetch: Some(fetch),
            cancel: cancel.clone(),
            tx,
        };
        let worker = std::thread::spawn(move || run_turn(spec));
        let never = CancelToken::new();
        loop {
            let event = rx
                .recv_timeout(Duration::from_secs(10), &never)
                .unwrap()
                .expect("the stream's pieces");
            let text = matches!(
                &event,
                NetEvent::Delta {
                    delta: Delta::Text(_),
                    ..
                }
            );
            chat.apply(event);
            if text {
                break;
            }
        }
        cancel.cancel(CancelReason::User);
        assert_eq!(worker.join().unwrap(), TurnEnd::Stopped);
        let loaded = store.load(&session.session_id).unwrap();
        let RestoredItem::Reply(reply) = &loaded.items[1] else {
            panic!("a reply");
        };
        assert_eq!(
            reply.parts,
            [
                RestoredPart::StepStarted,
                RestoredPart::Reasoning("Thinking".to_string()),
                RestoredPart::Text("Partial".to_string()),
            ]
        );
        assert_eq!(reply.error.as_deref(), Some("Turn was cancelled."));
        let db = SqliteDb::open(&path, 5_000, true).unwrap();
        let outcome = db.all("select last_outcome from session", &[]).unwrap();
        assert_eq!(outcome[0].json("last_outcome"), json!("interrupted"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failing_store_gives_one_notice_and_the_turns_complete() {
        let dir = scratch("session-failing");
        let path = scratch_db("failing");
        let store = ScreenStore::open(&path).unwrap();
        // Another connection removes the session table: the turn's first write fails.
        SqliteDb::open(&path, 5_000, false)
            .unwrap()
            .exec("DROP TABLE session")
            .unwrap();
        let session = saved_session(&dir, &store);
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (end, _) = turn(
            &mut chat,
            &session,
            "lost",
            vec![answer_step("Still here.")],
        );
        assert_eq!(end, TurnEnd::Complete);
        assert_eq!(error_notices(&chat), 1);
        let (text, error) = last_notice(&chat);
        assert!(
            error && text.starts_with("Saving this session stopped: "),
            "{text}"
        );
        // The notice waited for the reply's end: the reply is whole and comes first.
        assert!(matches!(chat.items[1], Item::Reply(_)));
        assert!(matches!(chat.items[2], Item::Notice { .. }));
        assert!(!store.saving());
        let (end, _) = turn(&mut chat, &session, "again", vec![answer_step("Yes.")]);
        assert_eq!(end, TurnEnd::Complete);
        assert_eq!(error_notices(&chat), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reopened_session_paints_the_transcript_and_sends_the_same_history() {
        let (dir, store, session_a, mut chat_a, _) = saved_first_turn("session-reopen");
        let loaded = store.load(&session_a.session_id).unwrap();
        let mut session_b = saved_session(&dir, &store);
        let mut chat_b = Conversation::new(Some("m".to_string()), None);
        let answer = reopen_session(&mut chat_b, &mut session_b, &loaded);
        assert!(answer.contains(&session_a.session_id), "{answer}");
        assert_eq!(session_b.session_id, session_a.session_id);
        // The history the next request carries, the sidebar's todos, the announced agent
        // listing and what the reminder rules read are the live session's.
        assert_eq!(chat_b.history_messages(), chat_a.history_messages());
        assert_eq!(chat_b.todos, chat_a.todos);
        assert_eq!(session_b.agent_listing(), session_a.agent_listing());
        assert_eq!(session_b.reminder_history(), session_a.reminder_history());
        // The painted transcript: the same rows (prompt, thought row, text, tool rows, answer).
        let ui = Ui {
            tools: ChatTools::new(session_a.clone()).names(),
            ..Ui::default()
        };
        // Only the status row differs: the live one shows the last request's speed and
        // context size, which are not saved (a reopened session shows them after its next
        // request).
        let painted_a = screen(&chat_a, &ui, 100, 40);
        let painted_b = screen(&chat_b, &ui, 100, 40);
        let status = painted_a
            .iter()
            .position(|line| line.contains("enter send"))
            .expect("the status row");
        assert!(painted_a[status].contains("tok/s"), "{}", painted_a[status]);
        assert!(
            !painted_b[status].contains("tok/s"),
            "{}",
            painted_b[status]
        );
        let rows = |painted: &[String]| -> Vec<String> {
            painted
                .iter()
                .enumerate()
                .filter(|(at, _)| *at != status)
                .map(|(_, line)| line.clone())
                .collect()
        };
        assert_eq!(rows(&painted_b), rows(&painted_a));
        for row in [
            "Read the note and plan",
            "+ Thought",
            "Checking.",
            "Tool TodoWrite completed",
            "Read note.txt",
            "Done.",
        ] {
            assert!(painted_b.iter().any(|line| line.trim() == row), "{row}");
        }
        // The next turn's first request is byte for byte the live one's (no second agent
        // listing, the same reminders).
        let (_, next_a) = turn(
            &mut chat_a,
            &session_a,
            "And now?",
            vec![answer_step("Fine.")],
        );
        let (_, next_b) = turn(
            &mut chat_b,
            &session_b,
            "And now?",
            vec![answer_step("Fine.")],
        );
        assert_eq!(body(&next_b, 0), body(&next_a, 0));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_session_commands_answer_as_the_original() {
        let (dir, store, saved, _, _) = saved_first_turn("session-commands");
        let mut session = saved_session(&dir, &store);
        let mut chat = Conversation::new(Some("m".to_string()), None);
        assert!(session_command("/new", "x", &mut chat, &mut session, None));
        assert_eq!(last_notice(&chat), ("Usage: /new".to_string(), false));
        let before = session.session_id.clone();
        assert!(session_command("/clear", "", &mut chat, &mut session, None));
        assert_ne!(session.session_id, before);
        let (text, _) = last_notice(&chat);
        assert_eq!(text, format!("Started new session {}.", session.session_id));
        assert!(text.starts_with("Started new session sess_"));
        // Bare /resume lists the directory's sessions.
        assert!(session_command(
            "/resume",
            "",
            &mut chat,
            &mut session,
            None
        ));
        let listed = store.list_sessions(&dir.display().to_string(), 50).unwrap();
        assert_eq!(listed.len(), 1);
        let (text, _) = last_notice(&chat);
        assert_eq!(text, chat_store::session_list_text(&listed));
        assert!(
            text.contains(&format!("/resume {}", saved.session_id)),
            "{text}"
        );
        assert!(session_command(
            "/resume",
            "sess_none",
            &mut chat,
            &mut session,
            None
        ));
        assert_eq!(
            last_notice(&chat),
            ("Session not found: sess_none".to_string(), true)
        );
        // /continue alone reopens the newest: the saved conversation and its todo.
        assert!(session_command(
            "/continue",
            "",
            &mut chat,
            &mut session,
            None
        ));
        assert_eq!(session.session_id, saved.session_id);
        assert_eq!(chat.items[0], Item::User(PROMPT.to_string()));
        assert_eq!(chat.todos.len(), 1);
        // A run that saves nothing has nothing to resume.
        let mut unsaved = ChatSession::new(dir.to_str().unwrap());
        let mut other = Conversation::new(Some("m".to_string()), None);
        assert!(session_command(
            "/resume",
            "",
            &mut other,
            &mut unsaved,
            None
        ));
        assert_eq!(last_notice(&other), (SAVING_OFF.to_string(), true));
        assert!(!session_command(
            "/help",
            "",
            &mut other,
            &mut unsaved,
            None
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mode_switches_are_written_once_the_session_row_exists() {
        let (dir, store, session, _, _) = saved_first_turn("session-mode");
        // lanes/t3/session_mode_probe.ts: build.to.plan {"mode":"build","planEnabled":true}.
        mode_command(&session, "plan");
        let loaded = store.load(&session.session_id).unwrap();
        assert_eq!(loaded.mode, Some((CollaborationMode::Build, true)));
        mode_command(&session, "build");
        let loaded = store.load(&session.session_id).unwrap();
        assert_eq!(loaded.mode, Some((CollaborationMode::Build, false)));
        // Reopened, the session takes the saved mode.
        mode_command(&session, "plan");
        let mut reopened = saved_session(&dir, &store);
        let mut chat = Conversation::new(Some("m".to_string()), None);
        reopen_session(
            &mut chat,
            &mut reopened,
            &store.load(&session.session_id).unwrap(),
        );
        assert!(reopened.mode().plan_on());
        // No row yet: a switch writes nothing.
        let fresh = saved_session(&dir, &store);
        mode_command(&fresh, "plan");
        assert_eq!(
            store.load(&fresh.session_id).unwrap_err(),
            format!("Session not found: {}", fresh.session_id)
        );
        assert_eq!(session.take_store_notice(), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_and_continue_at_start_find_the_saved_session() {
        let env = |_: &str| None;
        let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        let (dir, store, saved, _, _) = saved_first_turn("session-start");
        let cwd = dir.display().to_string();
        let options = parse_args(&args(&["-c"]), env).unwrap();
        let loaded = start_session(&store, &options, &cwd).unwrap().unwrap();
        assert_eq!(loaded.info.id, saved.session_id);
        let options = parse_args(&args(&["--resume", &saved.session_id]), env).unwrap();
        let loaded = start_session(&store, &options, &cwd).unwrap().unwrap();
        assert_eq!(loaded.items.len(), 2);
        let options = parse_args(&args(&["--resume", "sess_none"]), env).unwrap();
        assert_eq!(
            start_session(&store, &options, &cwd).unwrap_err(),
            "Session not found: sess_none"
        );
        let empty = ScreenStore::open(&scratch_db("start-empty")).unwrap();
        let options = parse_args(&args(&["--continue"]), env).unwrap();
        assert_eq!(
            start_session(&empty, &options, &cwd).unwrap_err(),
            chat_store::no_resumable_session(&cwd)
        );
        assert!(
            start_session(&store, &parse_args(&[], env).unwrap(), &cwd)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            parse_args(&args(&["--no-save", "-c"]), env).unwrap_err(),
            RESUME_NEEDS_SAVE
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
