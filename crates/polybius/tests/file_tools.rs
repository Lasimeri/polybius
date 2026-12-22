//! `file_tools`: Write and Edit on real files in a scratch directory under the build's own
//! temporary directory, through the screen's executor (`ChatTools::execute`) with a prompter that
//! allows, and one whole turn of the agent loop with an Edit whose diff is drawn in the tool row.
//!
//! Every expected text, display row and file content is what the original printed for the same
//! sequence of calls under bun (lanes/t3/file_tools_probe.ts; its scratch directory is `<dir>`
//! there and the test's scratch directory here).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use polybius::chat_agent::{TurnSpec, run_turn};
use polybius::chat_client::{Endpoint, Sampling, TurnEnd};
use polybius::chat_session::ChatSession;
use polybius::chat_state::Conversation;
use polybius::chat_tools::{
    ApprovalPrompter, ChatTools, PermissionAsk, ToolOutcome, ToolPermissionAnswer,
    ToolPermissionRequest,
};
use polybius::chat_view::{Frame, Ui, build};
use serde_json::{Value, json};
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_core::tool::types::ExecutableToolCall;
use zc_rt::{CancelToken, mailbox};
use zc_term::grid::Grid;
use zc_term::layout::layout;
use zc_term::node::Rect;
use zc_term::paint::paint;
use zc_term::theme::Theme;
use zc_term::widgets::scroll::ScrollState;
use zc_term::widgets::textarea::TextArea;
use zc_tui::app_model::ToolPartStatus;

const FRESH: &str = " (file state is current in your context \u{2014} no need to Read it back)";

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("file-tools-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// (lane t18 run 10) A session as `ChatSession::new` builds it, with its command output,
/// temporary files and subagent output under this test binary's scratch directory instead of
/// directories derived from HOME (`ChatSession::new_with_exec_options`).
fn scratch_session(working_directory: &str) -> ChatSession {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("session-roots-file-tools-{}", std::process::id()));
    let made = |leaf: &str| {
        let path = root.join(leaf);
        fs::create_dir_all(&path).unwrap();
        path.display().to_string()
    };
    let (output, temp) = (made("cli/exec"), made("cli/tmp"));
    ChatSession::new_with_exec_options(working_directory, move || {
        zc_adapters::exec::NodeExecutionAdapterOptions {
            output_root_dir: Some(output.clone()),
            bash_output_temp_dir: Some(temp.clone()),
            cwd_capture_dir: Some(temp.clone()),
            ..zc_adapters::exec::NodeExecutionAdapterOptions::default()
        }
    })
}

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

fn tools(dir: &Path) -> ChatTools {
    let mut tools = ChatTools::new(scratch_session(dir.to_str().unwrap()));
    tools.set_prompter(Arc::new(AllowAll));
    tools
}

fn call(tools: &ChatTools, name: &str, input: Value) -> ToolOutcome {
    tools.execute(
        &ExecutableToolCall {
            model_call_wrapper: None,
            id: "c".to_string(),
            name: name.to_string(),
            input,
        },
        &CancelToken::new(),
        None,
    )
}

/// The display rows of an outcome as `(text, tone)` pairs.
fn rows(outcome: &ToolOutcome) -> Option<Vec<(String, String)>> {
    outcome.patch.result_display.as_ref().map(|display| {
        display
            .lines
            .iter()
            .map(|line| {
                (
                    line.text.clone(),
                    serde_json::to_value(line.tone)
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_string(),
                )
            })
            .collect()
    })
}

fn pairs(rows: &[(&str, &str)]) -> Option<Vec<(String, String)>> {
    Some(
        rows.iter()
            .map(|(text, tone)| (text.to_string(), tone.to_string()))
            .collect(),
    )
}

fn ok(outcome: &ToolOutcome, model: &str) {
    assert_eq!(outcome.result.content, model);
    assert!(!outcome.result.is_error, "{model}");
    assert_eq!(outcome.patch.status, Some(ToolPartStatus::Completed));
}

fn failed(outcome: &ToolOutcome, model: &str, row_error: &str) {
    assert_eq!(outcome.result.content, model);
    assert!(outcome.result.is_error);
    assert_eq!(outcome.patch.status, Some(ToolPartStatus::Failed));
    assert_eq!(outcome.patch.error.as_deref(), Some(row_error));
}

#[test]
fn write_creates_replaces_after_a_read_and_refuses_unread_or_stale_files() {
    let dir = scratch("write");
    let d = dir.display().to_string();
    let tools = tools(&dir);
    let file = |name: &str| format!("{d}/{name}");
    let content = |name: &str| fs::read_to_string(dir.join(name)).unwrap();

    let w1 = call(
        &tools,
        "Write",
        json!({"file_path": file("a.txt"), "content": "hello\nworld\n"}),
    );
    ok(
        &w1,
        &format!("File created successfully at: {d}/a.txt{FRESH}"),
    );
    assert_eq!(rows(&w1), None);
    assert_eq!(content("a.txt"), "hello\nworld\n");

    let w2 = call(
        &tools,
        "Write",
        json!({"file_path": file("a.txt"), "content": "hello\nthere\nworld\n"}),
    );
    ok(
        &w2,
        &format!("The file {d}/a.txt has been updated successfully.{FRESH}"),
    );
    assert_eq!(
        rows(&w2),
        pairs(&[
            ("   1  hello", "context"),
            ("   2 +there", "addition"),
            ("   2  world", "context")
        ])
    );

    fs::write(dir.join("b.txt"), "one\ntwo\n").unwrap();
    let not_read = "File has not been read yet. Read it first before writing to it.";
    failed(
        &call(
            &tools,
            "Write",
            json!({"file_path": file("b.txt"), "content": "x\n"}),
        ),
        not_read,
        not_read,
    );
    ok(
        &call(&tools, "Read", json!({"file_path": file("b.txt")})),
        "1\tone\n2\ttwo\n3\t",
    );
    let w4 = call(
        &tools,
        "Write",
        json!({"file_path": file("b.txt"), "content": "one\n2\nthree\n"}),
    );
    ok(
        &w4,
        &format!("The file {d}/b.txt has been updated successfully.{FRESH}"),
    );
    assert_eq!(
        rows(&w4),
        pairs(&[
            ("   1  one", "context"),
            ("   2 -two", "deletion"),
            ("   2 +2", "addition"),
            ("   3 +three", "addition")
        ])
    );
    assert_eq!(content("b.txt"), "one\n2\nthree\n");

    ok(
        &call(&tools, "Read", json!({"file_path": file("b.txt")})),
        "Wasted call \u{2014} file unchanged since your last Read. Refer to that earlier tool_result instead.",
    );
    std::thread::sleep(Duration::from_millis(20));
    fs::write(dir.join("b.txt"), "changed outside\n").unwrap();
    let stale = "File has been modified since read, either by the user or by a linter. Read it again before attempting to write it.";
    failed(
        &call(
            &tools,
            "Write",
            json!({"file_path": file("b.txt"), "content": "y\n"}),
        ),
        stale,
        stale,
    );

    ok(
        &call(
            &tools,
            "Write",
            json!({"file_path": file("sub/dir/c.txt"), "content": "deep"}),
        ),
        &format!("File created successfully at: {d}/sub/dir/c.txt{FRESH}"),
    );
    assert_eq!(content("sub/dir/c.txt"), "deep");
    ok(
        &call(
            &tools,
            "Write",
            json!({"file_path": "rel.txt", "content": "r\n"}),
        ),
        &format!("File created successfully at: rel.txt{FRESH}"),
    );
    assert_eq!(content("rel.txt"), "r\n");

    let many: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    let changed: String = (1..=30)
        .map(|n| {
            if n % 2 == 0 {
                format!("LINE {n}\n")
            } else {
                format!("line {n}\n")
            }
        })
        .collect();
    call(
        &tools,
        "Write",
        json!({"file_path": file("long.txt"), "content": many}),
    );
    let long = call(
        &tools,
        "Write",
        json!({"file_path": file("long.txt"), "content": changed}),
    );
    assert_eq!(
        rows(&long),
        pairs(&[
            ("   1  line 1", "context"),
            ("   2 -line 2", "deletion"),
            ("   2 +LINE 2", "addition"),
            ("   3  line 3", "context"),
            ("   4 -line 4", "deletion"),
            ("   4 +LINE 4", "addition"),
            ("   5  line 5", "context"),
            ("   6 -line 6", "deletion"),
            ("   6 +LINE 6", "addition"),
            ("   7  line 7", "context"),
            ("   8 -line 8", "deletion"),
            ("... diff truncated", "meta")
        ])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_replaces_creates_and_fails_with_the_original_codes() {
    let dir = scratch("edit");
    let d = dir.display().to_string();
    let tools = tools(&dir);
    let file = |name: &str| format!("{d}/{name}");
    let content = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
    let envelope = |message: &str| format!("<tool_use_error>{message}</tool_use_error>");
    let edit = |name: &str, old: &str, new: &str| {
        call(
            &tools,
            "Edit",
            json!({"file_path": file(name), "old_string": old, "new_string": new}),
        )
    };
    let expect_failure = |outcome: ToolOutcome, message: &str| {
        failed(&outcome, &envelope(message), message);
    };

    fs::write(dir.join("e.txt"), "alpha beta\ngamma beta\ndelta\n").unwrap();
    expect_failure(
        edit("e.txt", "delta", "DELTA"),
        "File has not been read yet. Read it first before writing to it.",
    );
    call(&tools, "Read", json!({"file_path": file("e.txt")}));
    let e2 = edit("e.txt", "delta", "DELTA");
    ok(
        &e2,
        &format!("The file {d}/e.txt has been updated successfully.{FRESH}"),
    );
    assert_eq!(
        rows(&e2),
        pairs(&[
            ("   1  alpha beta", "context"),
            ("   2  gamma beta", "context"),
            ("   3 -delta", "deletion"),
            ("   3 +DELTA", "addition")
        ])
    );
    assert_eq!(content("e.txt"), "alpha beta\ngamma beta\nDELTA\n");
    expect_failure(
        edit("e.txt", "xyz", "q"),
        "String to replace not found in file.\nString: xyz",
    );
    expect_failure(
        edit("e.txt", "beta", "B"),
        "Found 2 matches of the string to replace, but replace_all is false. To replace all occurrences, set replace_all to true. To replace only one occurrence, please provide more context to uniquely identify the instance.\nString: beta",
    );
    let e5 = call(
        &tools,
        "Edit",
        json!({"file_path": file("e.txt"), "old_string": "beta", "new_string": "B", "replace_all": true}),
    );
    ok(
        &e5,
        &format!(
            "The file {d}/e.txt has been updated. All occurrences were successfully replaced.{FRESH}"
        ),
    );
    assert_eq!(
        rows(&e5),
        pairs(&[
            ("   1 -alpha beta", "deletion"),
            ("   2 -gamma beta", "deletion"),
            ("   1 +alpha B", "addition"),
            ("   2 +gamma B", "addition"),
            ("   3  DELTA", "context")
        ])
    );
    assert_eq!(content("e.txt"), "alpha B\ngamma B\nDELTA\n");
    expect_failure(
        edit("e.txt", "B", "B"),
        "No changes to make: old_string and new_string are exactly the same.",
    );
    expect_failure(
        edit("e.md", "a", "b"),
        &format!(
            "File does not exist. Note: your current working directory is {d}. Did you mean e.txt?"
        ),
    );
    expect_failure(
        edit("zzzzzzzz.rs", "a", "b"),
        &format!("File does not exist. Note: your current working directory is {d}."),
    );
    let e8 = edit("new.txt", "", "fresh\n");
    ok(
        &e8,
        &format!("The file {d}/new.txt has been updated successfully.{FRESH}"),
    );
    assert_eq!(rows(&e8), pairs(&[("   1 +fresh", "addition")]));
    assert_eq!(content("new.txt"), "fresh\n");
    expect_failure(
        edit("e.txt", "", "x"),
        "Cannot create new file - file already exists.",
    );

    fs::write(dir.join("del.txt"), "keep\ndrop\nkeep2\n").unwrap();
    call(&tools, "Read", json!({"file_path": file("del.txt")}));
    let e10 = edit("del.txt", "drop", "");
    assert_eq!(
        rows(&e10),
        pairs(&[
            ("   1  keep", "context"),
            ("   2 -drop", "deletion"),
            ("   3  keep2", "context")
        ])
    );
    assert_eq!(content("del.txt"), "keep\nkeep2\n");

    fs::write(dir.join("crlf.txt"), "a\r\nb\r\nc\r\n").unwrap();
    call(&tools, "Read", json!({"file_path": file("crlf.txt")}));
    let e11 = edit("crlf.txt", "b", "B");
    ok(
        &e11,
        &format!("The file {d}/crlf.txt has been updated successfully.{FRESH}"),
    );
    assert_eq!(content("crlf.txt"), "a\r\nB\r\nc\r\n");

    expect_failure(
        call(
            &tools,
            "Edit",
            json!({"file_path": "", "old_string": "a", "new_string": "b"}),
        ),
        "Tool path must not be empty",
    );
    fs::write(dir.join("n.ipynb"), "{}\n").unwrap();
    call(&tools, "Read", json!({"file_path": file("n.ipynb")}));
    expect_failure(
        edit("n.ipynb", "{}", "[]"),
        "File is a Jupyter Notebook. Use the NotebookEdit to edit this file.",
    );
    fs::write(dir.join("s.txt"), "s1\n").unwrap();
    call(&tools, "Read", json!({"file_path": file("s.txt")}));
    std::thread::sleep(Duration::from_millis(20));
    fs::write(dir.join("s.txt"), "s1 changed\n").unwrap();
    expect_failure(
        edit("s.txt", "s1", "s2"),
        "File has been modified since read, either by the user or by a linter. Read it again before attempting to write it.",
    );

    fs::write(dir.join("q.txt"), "x = 1\nx = 1\n").unwrap();
    call(&tools, "Read", json!({"file_path": file("q.txt")}));
    let e15 = call(
        &tools,
        "Edit",
        json!({"file_path": file("q.txt"), "old_string": "x = 1", "new_string": "x = 2", "replace_all": "true"}),
    );
    ok(
        &e15,
        &format!(
            "The file {d}/q.txt has been updated. All occurrences were successfully replaced.{FRESH}"
        ),
    );
    assert_eq!(content("q.txt"), "x = 2\nx = 2\n");
    let e16 = edit("q.txt", "x = 2\nx = 2", "$& and $$");
    assert_eq!(
        rows(&e16),
        pairs(&[
            ("   1 -x = 2", "deletion"),
            ("   2 -x = 2", "deletion"),
            ("   1 +$& and $$", "addition")
        ])
    );
    assert_eq!(content("q.txt"), "$& and $$\n");
    let _ = fs::remove_dir_all(&dir);
}

fn sse_body(chunks: &[Value]) -> Canned {
    let mut body = String::new();
    for chunk in chunks {
        body.push_str(&format!("data: {chunk}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    Canned::ok(&[("content-type", "text/event-stream")], &body)
}

fn choice(delta: Value, finish: Option<&str>) -> Value {
    json!({"id": "x", "object": "chat.completion.chunk", "created": 1, "model": "m", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
}

/// A turn in which the model edits a file it read: the row is titled `Edit e.txt` and shows the
/// diff rows in their tones; the model reads the original's success text.
#[test]
fn an_edit_turn_draws_the_diff_in_the_tool_row() {
    let dir = scratch("turn");
    fs::write(dir.join("e.txt"), "alpha\nbeta\n").unwrap();
    let path = dir.join("e.txt").display().to_string();
    let read_args = json!({"file_path": path}).to_string();
    let edit_args =
        json!({"file_path": path, "old_string": "beta", "new_string": "BETA"}).to_string();
    let fetch = CannedFetch::new(vec![
        sse_body(&[
            choice(
                json!({"tool_calls": [{"index": 0, "id": "call_r", "type": "function", "function": {"name": "Read", "arguments": read_args}}]}),
                None,
            ),
            choice(json!({}), Some("tool_calls")),
        ]),
        sse_body(&[
            choice(
                json!({"tool_calls": [{"index": 0, "id": "call_e", "type": "function", "function": {"name": "Edit", "arguments": edit_args}}]}),
                None,
            ),
            choice(json!({}), Some("tool_calls")),
        ]),
        sse_body(&[
            choice(json!({"content": "Done."}), None),
            choice(json!({}), Some("stop")),
        ]),
    ]);
    let shared: SharedFetch = fetch.clone();
    let (tx, rx) = mailbox();
    let mut chat = Conversation::new(Some("m".to_string()), None);
    let (_, messages) = chat.begin_turn("capitalize beta", &[]);
    let spec = TurnSpec {
        turn: 1,
        endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
        model: "m".to_string(),
        sampling: Sampling::default(),
        live_stats: false,
        messages,
        tools: tools(&dir),
        fetch: Some(shared),
        cancel: CancelToken::new(),
        tx,
    };
    assert_eq!(run_turn(spec), TurnEnd::Complete);
    while let Some(event) = rx.try_recv() {
        chat.apply(event);
    }
    assert_eq!(
        fs::read_to_string(dir.join("e.txt")).unwrap(),
        "alpha\nBETA\n"
    );
    let third: Value = serde_json::from_str(fetch.requests()[2].body.as_deref().unwrap()).unwrap();
    let messages = third["messages"].as_array().unwrap();
    assert_eq!(
        messages.last().unwrap()["content"],
        json!(format!(
            "The file {path} has been updated successfully.{FRESH}"
        ))
    );

    let theme = Theme::dark();
    let composer = TextArea::new();
    let scroll = ScrollState::following();
    let ui = Ui::default();
    let frame = Frame {
        chat: &chat,
        composer: &composer,
        scroll: &scroll,
        theme: &theme,
        ui: &ui,
        host: "127.0.0.1:9",
        cols: 160,
        rows: 40,
    };
    let tree = layout(&build(&frame), Rect::from_size(160, 40));
    let mut grid = Grid::new(160, 40);
    paint(&tree, &mut grid);
    let screen = grid.text_lines().join("\n");
    assert!(screen.contains("Edit e.txt"), "{screen}");
    assert!(screen.contains("   2 -beta"), "{screen}");
    assert!(screen.contains("   2 +BETA"), "{screen}");
    let _ = fs::remove_dir_all(&dir);
}
