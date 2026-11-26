//! `approval`: whole turns of the chat screen's agent loop in which the model calls Write, with
//! the screen's prompter (`chat_approval::ScreenPrompter`) and this test in the screen's place:
//! it keeps the approval queue from the turn's events, paints the screen with the approval panel
//! in place of the input box, and answers with the panel's keys. Expected panel rows, statuses
//! and model texts are the original's (lanes/t3/approval_probe.ts).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use polybius::chat_agent::{TurnSpec, run_turn};
use polybius::chat_approval::{ApprovalEvent, ScreenPrompter, bottom_panel};
use polybius::chat_client::{Endpoint, NetEvent, Sampling, TurnEnd};
use polybius::chat_parts::PartKind;
use polybius::chat_session::ChatSession;
use polybius::chat_state::{Conversation, Item};
use polybius::chat_tools::ChatTools;
use polybius::chat_view::{Frame, Ui, build, panel_content_width};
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
use zc_tui::app_approval::handle_approval_key;
use zc_tui::app_model::{ApprovalPrompt, ToolPartStatus};
use zc_tui::app_permission::apply_approval_queue_update;

const COLS: u16 = 120;
const ROWS: u16 = 40;

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("approval-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn choice(delta: Value, finish: Option<&str>) -> Value {
    json!({"id": "x", "object": "chat.completion.chunk", "created": 1, "model": "m", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
}

fn sse(chunks: &[Value]) -> Canned {
    let mut body = String::new();
    for chunk in chunks {
        body.push_str(&format!("data: {chunk}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    Canned::ok(&[("content-type", "text/event-stream")], &body)
}

/// A step in which the model calls Bash.
fn bash_step(id: &str, command: &str) -> Canned {
    let arguments = json!({"command": command}).to_string();
    sse(&[
        choice(
            json!({"tool_calls": [{"index": 0, "id": id, "type": "function", "function": {"name": "Bash", "arguments": arguments}}]}),
            None,
        ),
        choice(json!({}), Some("tool_calls")),
    ])
}

/// A step in which the model calls Write.
fn write_step(id: &str, path: &str, content: &str) -> Canned {
    let arguments = json!({"file_path": path, "content": content}).to_string();
    sse(&[
        choice(
            json!({"tool_calls": [{"index": 0, "id": id, "type": "function", "function": {"name": "Write", "arguments": arguments}}]}),
            None,
        ),
        choice(json!({}), Some("tool_calls")),
    ])
}

fn answer_step(text: &str) -> Canned {
    sse(&[
        choice(json!({"content": text}), None),
        choice(json!({}), Some("stop")),
    ])
}

fn paint_screen(chat: &Conversation, ui: &Ui) -> Vec<String> {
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
        cols: COLS,
        rows: ROWS,
    };
    let tree = layout(&build(&frame), Rect::from_size(COLS, ROWS));
    let mut grid = Grid::new(COLS, ROWS);
    paint(&tree, &mut grid);
    grid.text_lines()
}

/// What happened in a turn driven by [`drive`].
struct Driven {
    end: TurnEnd,
    chat: Conversation,
    /// The painted screen at each prompt, before the keys.
    screens: Vec<Vec<String>>,
    /// The status texts after each decision.
    statuses: Vec<String>,
    /// The queue at the end.
    queue: Vec<ApprovalPrompt>,
    fetch: Arc<CannedFetch>,
}

/// Runs one turn on a worker thread with the screen's prompter; for every prompt that shows up,
/// paints the screen and presses the next key sequence of `answers` (`None`: cancel the turn
/// instead).
fn drive(dir: &Path, steps: Vec<Canned>, answers: Vec<Option<Vec<&str>>>) -> Driven {
    let fetch = CannedFetch::new(steps);
    let shared: SharedFetch = fetch.clone();
    let (tx, rx) = mailbox();
    let mut chat = Conversation::new(Some("m".to_string()), None);
    let (turn, messages) = chat.begin_turn("write the file", &[]);
    let session = ChatSession::new(dir.to_str().unwrap());
    let mut tools = ChatTools::new(session.clone());
    tools.set_prompter(Arc::new(ScreenPrompter::new(tx.clone(), turn, session)));
    let cancel = CancelToken::new();
    let spec = TurnSpec {
        turn,
        endpoint: Endpoint::new("http://127.0.0.1:9/v1", None),
        model: "m".to_string(),
        sampling: Sampling::default(),
        live_stats: false,
        messages,
        tools,
        fetch: Some(shared),
        cancel: cancel.clone(),
        tx,
    };
    let worker = std::thread::spawn(move || run_turn(spec));
    let mut queue: Vec<ApprovalPrompt> = Vec::new();
    let mut status: Option<String> = None;
    let mut answers = answers.into_iter();
    let mut screens = Vec::new();
    let mut statuses = Vec::new();
    let started = Instant::now();
    loop {
        let mut idle = true;
        while let Some(event) = rx.try_recv() {
            idle = false;
            match event {
                NetEvent::Approval { event, .. } => match event {
                    ApprovalEvent::Queue(update) => apply_approval_queue_update(&mut queue, update),
                    ApprovalEvent::Status(text) => status = Some(text),
                },
                other => {
                    chat.apply(other);
                }
            }
        }
        // A prompt is answered once its status arrived (the requester queues, then sets it).
        if let Some(first) = queue.first()
            && status.is_some()
        {
            let ui = Ui {
                panel: Some(bottom_panel(
                    first,
                    panel_content_width(COLS, true),
                    status.take(),
                )),
                ..Ui::default()
            };
            screens.push(paint_screen(&chat, &ui));
            match answers.next().expect("an answer for every prompt") {
                Some(keys) => {
                    for key in keys {
                        handle_approval_key(key, &mut queue, &mut |text| statuses.push(text), 0);
                    }
                }
                None => {
                    cancel.cancel(CancelReason::User);
                }
            }
            continue;
        }
        if idle && worker.is_finished() {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "the turn ends");
        std::thread::sleep(Duration::from_millis(2));
    }
    let end = worker.join().unwrap();
    while let Some(event) = rx.try_recv() {
        if let NetEvent::Approval {
            event: ApprovalEvent::Queue(update),
            ..
        } = event
        {
            apply_approval_queue_update(&mut queue, update);
        } else {
            chat.apply(event);
        }
    }
    Driven {
        end,
        chat,
        screens,
        statuses,
        queue,
        fetch,
    }
}

/// The text the model read for the call of the second request.
fn tool_result(fetch: &CannedFetch, request: usize) -> Value {
    let body: Value =
        serde_json::from_str(fetch.requests()[request].body.as_deref().unwrap()).unwrap();
    body["messages"].as_array().unwrap().last().unwrap().clone()
}

fn tool_rows(chat: &Conversation) -> Vec<(ToolPartStatus, Option<String>)> {
    let Some(Item::Reply(reply)) = chat.items.last() else {
        panic!("the last item is the reply");
    };
    reply
        .parts
        .parts
        .iter()
        .filter_map(|part| match &part.kind {
            PartKind::Tool(call) => Some((call.view.status, call.view.error.clone())),
            _ => None,
        })
        .collect()
}

fn find(screen: &[String], needle: &str) -> usize {
    screen
        .iter()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no row contains {needle:?} in:\n{}", screen.join("\n")))
}

#[test]
fn allow_once_runs_the_write_and_the_panel_is_the_originals() {
    let dir = scratch("once");
    let path = dir.join("a.txt").display().to_string();
    let driven = drive(
        &dir,
        vec![
            write_step("call_w", &path, "hello\n"),
            answer_step("Written."),
        ],
        vec![Some(vec!["up", "up", "return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "hello\n");
    assert_eq!(driven.statuses, ["Permission approved for Write."]);
    assert_eq!(
        tool_result(&driven.fetch, 1)["content"],
        json!(format!(
            "File created successfully at: {path} (file state is current in your context \u{2014} no need to Read it back)"
        ))
    );
    // The panel in place of the input box: title in the warning border, the reason, the input
    // as JSON, the three decisions with Deny selected, the help row; the status row says what
    // it waits for.
    let screen = &driven.screens[0];
    let top = find(screen, "Approval required: Write");
    assert!(screen[top].contains('\u{256d}'), "{}", screen[top]);
    assert!(screen[top + 2].contains("Tool has side effects and requires approval"));
    let input = json!({"file_path": path, "content": "hello\n"}).to_string();
    assert!(
        screen[top + 3].contains(&input[..40]),
        "{}\n{}",
        screen[top + 3],
        input
    );
    let once = find(screen, "  Allow once");
    assert!(screen[once + 1].contains("  Always allow in this project"));
    assert!(screen[once + 2].contains("> Deny"));
    assert!(screen[once + 3].contains("Up/Down choose, Enter confirms, Esc denies"));
    assert!(!screen.iter().any(|line| line.contains(" Input ")));
    find(screen, "Approval required for Write.");
    assert_eq!(tool_rows(&driven.chat), [(ToolPartStatus::Completed, None)]);
    assert!(driven.queue.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn deny_and_escape_tell_the_model_denied_in_tui() {
    for keys in [vec!["return"], vec!["up", "escape"]] {
        let dir = scratch("deny");
        let path = dir.join("a.txt").display().to_string();
        let driven = drive(
            &dir,
            vec![write_step("call_w", &path, "x\n"), answer_step("Fine.")],
            vec![Some(keys.clone())],
        );
        assert_eq!(driven.end, TurnEnd::Complete);
        assert!(!dir.join("a.txt").exists(), "{keys:?}");
        assert_eq!(driven.statuses, ["Permission denied for Write."]);
        let result = tool_result(&driven.fetch, 1);
        assert_eq!(result["content"], json!("Denied in TUI"), "{keys:?}");
        assert_eq!(
            tool_rows(&driven.chat),
            [(ToolPartStatus::Failed, Some("Denied in TUI".to_string()))]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn always_allow_in_this_project_remembers_the_path() {
    let dir = scratch("project");
    let path = dir.join("a.txt").display().to_string();
    let other = dir.join("b.txt").display().to_string();
    // a.txt is approved for the project; the second Write of a.txt runs without a prompt, the
    // Write of b.txt asks again.
    let driven = drive(
        &dir,
        vec![
            write_step("call_1", &path, "one\n"),
            write_step("call_2", &path, "two\n"),
            write_step("call_3", &other, "b\n"),
            answer_step("Done."),
        ],
        vec![Some(vec!["up", "return"]), Some(vec!["return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert_eq!(driven.screens.len(), 2);
    find(&driven.screens[1], "b.txt");
    assert_eq!(
        driven.statuses,
        [
            "Permission approved for this project for Write.",
            "Permission denied for Write."
        ]
    );
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "two\n");
    assert!(!dir.join("b.txt").exists());
    assert_eq!(
        tool_rows(&driven.chat),
        [
            (ToolPartStatus::Completed, None),
            (ToolPartStatus::Completed, None),
            (ToolPartStatus::Failed, Some("Denied in TUI".to_string()))
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_turn_stopped_while_the_panel_is_open_cancels_the_request() {
    let dir = scratch("cancel");
    let path = dir.join("a.txt").display().to_string();
    let driven = drive(
        &dir,
        vec![
            write_step("call_w", &path, "x\n"),
            answer_step("never sent"),
        ],
        vec![None],
    );
    assert_eq!(driven.end, TurnEnd::Stopped);
    assert!(driven.queue.is_empty());
    assert!(!dir.join("a.txt").exists());
    assert_eq!(driven.fetch.requests().len(), 1);
    assert_eq!(
        tool_rows(&driven.chat),
        [(
            ToolPartStatus::Failed,
            Some("Permission request cancelled".to_string())
        )]
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A long multi-line Bash command before it runs: as in the original
/// (lanes/t3/approval_long_command_probe.ts), the input row shows the command itself (not JSON)
/// cut at 120 cells with a visible `...`, and the scope row `Exact command only: <command>`
/// shows the whole command; on the screen every line of it is painted, none is cut off.
#[test]
fn a_long_multi_line_command_is_shown_whole_before_it_runs() {
    let dir = scratch("long-command");
    let lines: Vec<String> = (1..=8)
        .map(|n| format!("line {n}: printf 'value %d\\n' {} >> out.txt", n - 1))
        .collect();
    let command = lines.join("\n");
    let driven = drive(
        &dir,
        vec![bash_step("call_b", &command), answer_step("Not run.")],
        vec![Some(vec!["return"])],
    );
    assert_eq!(driven.end, TurnEnd::Complete);
    assert!(
        !dir.join("out.txt").exists(),
        "a denied command does not run"
    );
    let screen = &driven.screens[0];
    let top = find(screen, "Approval required: Bash");
    find(screen, "High risk tools require explicit approval");
    // The input row: the command's first lines, then the cut marked with `...` (the original's
    // 120 cells: `line 3: printf 'value %d\n' 2 >> out....`).
    let input_end = find(screen, "2 >> out....");
    assert!(input_end > top);
    // The scope row: every line of the command, in order, the first after the label.
    let scope = find(screen, "Exact command only: line 1:");
    let mut at = scope;
    for (index, line) in lines.iter().enumerate().skip(1) {
        let row = screen[at + 1..]
            .iter()
            .position(|text| text.contains(&line[..20]))
            .unwrap_or_else(|| {
                panic!(
                    "line {} of the command is on the screen:\n{}",
                    index + 1,
                    screen.join("\n")
                )
            })
            + at
            + 1;
        at = row;
    }
    // The tail of the last line is on the screen too (wrapped rows are not cut).
    assert!(
        screen[at..]
            .iter()
            .take(2)
            .any(|row| row.contains("7 >> out.txt"))
    );
    assert!(find(screen, "> Deny") > at);
    assert_eq!(driven.statuses, ["Permission denied for Bash."]);
    let _ = fs::remove_dir_all(&dir);
}
