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
    assert_eq!(
        body["messages"],
        json!([{"role": "user", "content": "What do the notes say?"}])
    );
    let second_body: Value = serde_json::from_str(requests[1].body.as_deref().unwrap()).unwrap();
    assert_eq!(
        second_body["messages"],
        json!([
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
    assert_eq!(kinds, ["thought", "tool", "thought", "text"]);
    let PartKind::Tool(call) = &reply.parts.parts[1].kind else {
        panic!("the second part is the tool call");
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
    assert_eq!(second_body["messages"][2]["content"], json!(expected));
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
        vec![user_message("think"), user_message("again")]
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
